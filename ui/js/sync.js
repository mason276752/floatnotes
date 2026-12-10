// Sync: Rust reads the bucket (manifest.json + one Markdown file per note),
// rebuilds the notes document and hands it here (syncRemote); we merge it with
// the local document and send the result back (syncMerged), which Rust stores
// locally and writes back as files (see src/sync).

import { send } from './bridge.js';
import { t } from './i18n.js';
import { render, renderFooter } from './render.js';
import { normalize, store, ui } from './state.js';
import { menuOpen } from './ui/menu.js';
import { deepEqual, now, uid } from './util.js';
import { ago } from './views/common.js';

export function syncErrorText(code = store.syncStatus.code, detail = store.syncStatus.detail) {
  let d = detail || '';
  if (code === 'config' && d) d = t(`sync.field.${d}`);
  return t(`sync.err.${code}`, { detail: d }).replace(/（）|\(\)/g, '').trim();
}

export function syncStatusText() {
  const s = store.syncStatus;
  if (s.state === 'syncing') return t('set.sync.status.syncing');
  if (s.state === 'error') return t('set.sync.status.error', { msg: syncErrorText() });
  return s.lastSync ? t('set.sync.status.ok', { ago: ago(s.lastSync * 1000) }) : t('set.sync.status.idle');
}

export function showSyncStatus() {
  const el = document.getElementById('sync-status');
  if (el) {
    const enabled = store.settings.sync.enabled;
    el.className = `sync-status ${enabled ? store.syncStatus.state : 'idle'}`;
    el.textContent = enabled ? syncStatusText() : '';
  }
  renderFooter();
}

// Order of `primary`, with items only `secondary` knows about slotted in after
// the item that precedes them there.
function mergeOrder(primary, secondary) {
  const out = [...primary];
  secondary.forEach((id, i) => {
    if (out.includes(id)) return;
    const prev = secondary.slice(0, i).reverse().find((x) => out.includes(x));
    out.splice(prev ? out.indexOf(prev) + 1 : 0, 0, id);
  });
  return out;
}

/**
 * Merge the local document with the remote one. Per note, the most recent
 * change wins (edit, move, trash or restore); permanent deletions win over
 * anything older via tombstones. When both sides edited the same note since
 * the last sync (`rawBase`), the losing version is kept as a conflicted copy.
 * The note being edited (`editingId`) always keeps its local text.
 */
export function mergeDocs(L, rawRemote, rawBase, editingId) {
  const R = normalize(rawRemote);
  if (!R) return L; // empty bucket: ours goes up as is
  if (L.pristine) return R; // only welcome notes here: adopt the bucket
  if (R.pristine) return L; // only the other device's welcome notes there
  const B = normalize(rawBase);

  const tomb = { ...R.tombstones };
  for (const [k, v] of Object.entries(L.tombstones)) tomb[k] = Math.max(tomb[k] || 0, v);
  const [first, second] = R.modified > L.modified ? [R, L] : [L, R];

  // Latest state of every note.
  const states = new Map();
  const offer = (id, s) => {
    const cur = states.get(id);
    if (id === editingId && cur && cur.side === 'L') return;
    if (!cur || s.time > cur.time || (id === editingId && s.side === 'L')) states.set(id, s);
  };
  for (const doc of [first, second]) {
    const side = doc === L ? 'L' : 'R';
    for (const f of doc.folders) for (const n of f.notes) offer(n.id, { note: n, folderId: f.id, trash: null, time: n.updated, side });
    for (const x of doc.trash) offer(x.note.id, { note: x.note, folderId: x.folderId, trash: x, time: Math.max(x.deletedAt, x.note.updated), side });
  }
  for (const [id, s] of states) if (tomb[id] && tomb[id] >= s.time) states.delete(id);

  // Both sides changed the same note since the last sync: keep the loser too.
  const conflicts = [];
  if (B) {
    const baseText = new Map();
    for (const f of B.folders) for (const n of f.notes) baseText.set(n.id, n.text);
    for (const x of B.trash) baseText.set(x.note.id, x.note.text);
    const index = (doc) => {
      const m = new Map();
      for (const f of doc.folders) for (const n of f.notes) m.set(n.id, { note: n, folderId: f.id });
      return m;
    };
    const li = index(L);
    const ri = index(R);
    for (const [id, l] of li) {
      const r = ri.get(id);
      const winner = states.get(id);
      if (!r || !winner || l.note.text === r.note.text) continue;
      const b = baseText.get(id);
      if (b === undefined || b === l.note.text || b === r.note.text) continue;
      const loser = winner.side === 'L' ? r : l;
      const text = loser.note.text.replace(/^(.*)/, (m) => `${m} ${t('conflict.suffix')}`);
      conflicts.push({ after: id, folderId: loser.folderId, note: { ...loser.note, id: uid(), text } });
    }
  }

  // Folders: newest name / colour wins; deleted ones go unless they still hold live notes.
  const folderObj = new Map();
  for (const doc of [first, second]) {
    for (const f of doc.folders) {
      const cur = folderObj.get(f.id);
      if (!cur || f.updated > cur.updated) folderObj.set(f.id, f);
    }
  }
  const liveNotes = [...states.values()].filter((s) => !s.trash);
  const placed = new Set();
  const folders = [];
  const idsIn = (doc, fid) => (doc.folders.find((f) => f.id === fid) || { notes: [] }).notes.map((n) => n.id);
  for (const fid of mergeOrder(first.folders.map((f) => f.id), second.folders.map((f) => f.id))) {
    const f = folderObj.get(fid);
    const hasLive = liveNotes.some((s) => s.folderId === fid);
    if (tomb[fid] && tomb[fid] >= f.updated && !hasLive) continue;
    const notes = [];
    for (const id of mergeOrder(idsIn(first, fid), idsIn(second, fid))) {
      const s = states.get(id);
      if (s && !s.trash && s.folderId === fid && !placed.has(id)) {
        notes.push(s.note);
        placed.add(id);
      }
    }
    folders.push({ id: f.id, name: f.name, color: f.color, created: f.created, updated: f.updated, notes });
  }
  for (const s of liveNotes) {
    if (placed.has(s.note.id)) continue;
    let f = folders.find((x) => x.id === s.folderId) || folders[0];
    if (!f) {
      const ts = now();
      f = { id: uid(), name: t('folder.recovered'), color: '', created: ts, updated: ts, notes: [] };
      folders.push(f);
    }
    f.notes.unshift(s.note);
    placed.add(s.note.id);
  }
  for (const c of conflicts) {
    const f = folders.find((x) => x.id === c.folderId) || folders.find((x) => x.notes.some((n) => n.id === c.after)) || folders[0];
    if (!f) continue;
    const at = f.notes.findIndex((n) => n.id === c.after);
    f.notes.splice(at < 0 ? 0 : at + 1, 0, c.note);
  }

  const trash = [...states.values()].filter((s) => s.trash).map((s) => ({ ...s.trash, note: s.note }));
  const cutoff = now() - 180 * 86400 * 1000;
  const tombstones = {};
  for (const [k, v] of Object.entries(tomb)) if (v >= cutoff) tombstones[k] = v;
  return {
    version: 1,
    modified: Math.max(L.modified, R.modified) + (conflicts.length ? 1 : 0),
    pristine: false,
    folders,
    trash,
    tombstones,
  };
}

export function onSyncRemote(msg) {
  const merged = mergeDocs(store.data, msg.remote, msg.base, ui.editing);
  const remote = normalize(msg.remote);
  const changedHere = !deepEqual(merged, store.data);
  store.data = merged;
  if (changedHere) {
    if (ui.editing || ui.renaming || menuOpen()) store.pendingRender = true;
    else render();
  }
  send('syncMerged', { token: msg.token, data: store.data, push: !remote || !deepEqual(merged, remote) });
}
