// Operations on folders and notes. Each one updates the document, schedules a
// save and re-renders. Timestamps matter for sync: `updated` on a note or
// folder is "last change", and permanent deletions leave a tombstone.

import { send } from './bridge.js';
import { commitEdit } from './editor/editor.js';
import { t } from './i18n.js';
import { titleOf } from './markdown/text.js';
import { go, openFolder, render } from './render.js';
import { findNote, folderById, save, store, ui } from './state.js';
import { toast } from './ui/toast.js';
import { now, uid } from './util.js';

const view = document.getElementById('view');

// ---------------------------------------------------------------- folders

export function newFolder() {
  if (ui.renaming) commitRename({ render: false });
  if (ui.view !== 'folders') go('folders', {}, { anim: 'in-back' });
  const ts = now();
  const f = { id: uid(), name: t('folder.new'), color: '', created: ts, updated: ts, notes: [] };
  store.data.folders.push(f);
  ui.renaming = f.id;
  save();
  render();
  const row = view.querySelector(`.row[data-id="${f.id}"]`);
  if (row) row.scrollIntoView({ block: 'nearest' });
}

export function commitRename({ render: rerender = true, cancel = false } = {}) {
  const id = ui.renaming;
  if (!id) return;
  const input = view.querySelector('.rename');
  const f = folderById(id);
  ui.renaming = null;
  if (f && input && !cancel) {
    const name = input.value.trim();
    if (name && name !== f.name) {
      f.name = name;
      f.updated = now();
      save();
    }
  }
  if (rerender || store.pendingRender) render();
}

export function startRename(id) {
  if (ui.renaming) commitRename({ render: false });
  if (ui.view !== 'folders') go('folders', {}, { anim: 'in-back' });
  ui.renaming = id;
  render();
}

export function setFolderColor(folder, color) {
  folder.color = color;
  folder.updated = now();
  save();
  render();
}

export function deleteFolder(id) {
  const index = store.data.folders.findIndex((f) => f.id === id);
  if (index < 0) return;
  const folder = store.data.folders[index];
  const ts = now();
  const trashed = folder.notes.filter((n) => n.text.trim()).map((note) => ({
    id: uid(), note, folderId: folder.id, folderName: folder.name, deletedAt: ts,
  }));
  store.data.folders.splice(index, 1);
  store.data.trash.push(...trashed);
  store.data.tombstones[folder.id] = ts;
  save();
  if (ui.view === 'folder' && ui.folderId === id) go('folders', {}, { anim: 'in-back' });
  else render();
  const msg = trashed.length
    ? t('toast.folderDeletedNotes', { name: folder.name, n: trashed.length })
    : t('toast.folderDeleted', { name: folder.name });
  toast(msg, {
    label: t('toast.undo'),
    fn: () => {
      const ids = new Set(trashed.map((x) => x.id));
      store.data.trash = store.data.trash.filter((x) => !ids.has(x.id));
      delete store.data.tombstones[folder.id];
      const at = now();
      folder.updated = at;
      folder.notes.forEach((n) => { n.updated = Math.max(n.updated, at); });
      store.data.folders.splice(Math.min(index, store.data.folders.length), 0, folder);
      save();
      render();
    },
  });
}

/** The folder new notes go to when none is open; creates one if there are none. */
export function ensureFolder() {
  let f = folderById(ui.folderId) || folderById(ui.lastFolderId) || store.data.folders[0];
  if (!f) {
    const ts = now();
    f = { id: uid(), name: t('folder.notes'), color: '', created: ts, updated: ts, notes: [] };
    store.data.folders.push(f);
  }
  return f;
}

// ---------------------------------------------------------------- notes

export function newNote(folderId, text = '') {
  const folder = folderById(folderId) || ensureFolder();
  const ts = now();
  const note = { id: uid(), text, color: '', created: ts, updated: ts };
  folder.notes.unshift(note);
  if (text) save();
  if (ui.view !== 'folder' || ui.folderId !== folder.id) {
    ui.editing = null;
    go('folder', { folderId: folder.id, editing: note.id });
  } else {
    if (ui.editing) commitEdit({ render: false });
    ui.editing = note.id;
    render();
  }
  view.scrollTop = 0;
  return note;
}

export function trashNote(id) {
  const hit = findNote(id);
  if (!hit) return;
  if (ui.editing === id) ui.editing = null;
  hit.folder.notes.splice(hit.index, 1);
  let entry = null;
  if (hit.note.text.trim()) {
    entry = { id: uid(), note: hit.note, folderId: hit.folder.id, folderName: hit.folder.name, deletedAt: now() };
    store.data.trash.push(entry);
  }
  save();
  render();
  if (!entry) return;
  toast(t('toast.trashed'), {
    label: t('toast.undo'),
    fn: () => {
      store.data.trash = store.data.trash.filter((x) => x.id !== entry.id);
      const f = folderById(hit.folder.id) || ensureFolder();
      hit.note.updated = now();
      f.notes.splice(Math.min(hit.index, f.notes.length), 0, hit.note);
      save();
      render();
    },
  });
}

/** Tick / untick the checklist item on source line `line` (from the preview). */
export function toggleTask(noteId, line) {
  const hit = findNote(noteId);
  if (!hit) return;
  const lines = hit.note.text.split('\n');
  if (line < 0 || line >= lines.length) return;
  lines[line] = lines[line].replace(/^((?:\s*>)*\s*(?:[-*+]|\d+[.)])\s+)\[([ xX])\]/, (_, pre, mark) => `${pre}[${mark === ' ' ? 'x' : ' '}]`);
  hit.note.text = lines.join('\n');
  hit.note.updated = now();
  save();
  render();
}

export function setNoteColor(id, color) {
  const hit = findNote(id);
  if (!hit) return;
  hit.note.color = color;
  hit.note.updated = now();
  save();
  render();
}

export function moveNote(noteId, folderId) {
  const hit = findNote(noteId);
  const target = folderById(folderId);
  if (!hit || !target || hit.folder === target) return;
  hit.folder.notes.splice(hit.index, 1);
  hit.note.updated = now();
  target.notes.unshift(hit.note);
  save();
  render();
  toast(t('toast.moved', { name: target.name }), { label: t('toast.open'), fn: () => openFolder(target.id) });
}

export function moveToTop(id) {
  const hit = findNote(id);
  if (!hit || hit.index === 0) return;
  hit.folder.notes.splice(hit.index, 1);
  hit.folder.notes.unshift(hit.note);
  save();
  render();
}

export function duplicateNote(id) {
  const hit = findNote(id);
  if (!hit) return;
  const ts = now();
  hit.folder.notes.splice(hit.index + 1, 0, { ...hit.note, id: uid(), created: ts, updated: ts });
  save();
  render();
}

/** Drag-and-drop reordering of folders, or of notes within a folder. */
export function reorder(src, target) {
  let list;
  if (src.kind === 'folder') list = store.data.folders;
  else {
    const hit = findNote(src.id);
    list = hit && hit.folder.notes;
  }
  if (!list) return;
  const from = list.findIndex((x) => x.id === src.id);
  if (from < 0) return;
  const [item] = list.splice(from, 1);
  let to = list.findIndex((x) => x.id === target.id);
  if (to < 0) {
    list.splice(from, 0, item);
    return;
  }
  if (target.after) to += 1;
  list.splice(to, 0, item);
  save();
  render();
}

/** A new note from dropped text / files, in `folderId` (or the current folder). */
export function addNoteWithText(folderId, text) {
  const folder = folderById(folderId) || ensureFolder();
  const ts = now();
  folder.notes.unshift({ id: uid(), text, color: '', created: ts, updated: ts });
  save();
  if (ui.view === 'folder' && ui.folderId === folder.id) render();
  else go('folder', { folderId: folder.id });
}

// ---------------------------------------------------------------- trash

export function restoreTrash(tid) {
  const i = store.data.trash.findIndex((x) => x.id === tid);
  if (i < 0) return;
  const [entry] = store.data.trash.splice(i, 1);
  let folder = folderById(entry.folderId) || store.data.folders.find((f) => f.name === entry.folderName);
  const ts = now();
  if (!folder) {
    folder = { id: entry.folderId || uid(), name: entry.folderName || t('folder.notes'), color: '', created: ts, updated: ts, notes: [] };
    delete store.data.tombstones[folder.id];
    store.data.folders.push(folder);
  }
  entry.note.updated = ts; // newer than the deletion, so sync keeps it restored
  folder.notes.unshift(entry.note);
  save();
  render();
  toast(t('toast.restored', { name: folder.name }), { label: t('toast.open'), fn: () => openFolder(folder.id) });
}

export function purgeTrash(tid) {
  const entry = store.data.trash.find((x) => x.id === tid);
  store.data.trash = store.data.trash.filter((x) => x.id !== tid);
  if (entry) store.data.tombstones[entry.note.id] = now();
  save();
  render();
}

export function emptyTrash() {
  const ts = now();
  for (const x of store.data.trash) store.data.tombstones[x.note.id] = ts;
  store.data.trash = [];
  save();
  render();
}

// ---------------------------------------------------------------- export

export function exportAll() {
  const files = [];
  for (const f of store.data.folders) {
    for (const n of f.notes) if (n.text.trim()) files.push({ folder: f.name, title: titleOf(n.text), content: n.text });
  }
  if (!files.length) toast(t('toast.nothingToExport'));
  else send('export', { files });
}
