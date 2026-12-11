// The folder list, a folder's notes, search results and the trash.

import { t } from '../i18n.js';
import { plain } from '../markdown/text.js';
import { folderById, store, ui } from '../state.js';
import { esc, ICON } from '../util.js';
import { ago, emptyState, folderIcon, noteCard, snippet, termsOf } from './common.js';

export function viewFolders() {
  const { folders } = store.data;
  if (!folders.length) {
    return emptyState(ICON.folder.replace('class="ico"', ''), t('empty.noFolders'), t('empty.noFoldersHtml'));
  }
  return `<div class="list-card">${folders.map((f) => {
    const name = ui.renaming === f.id
      ? `<input class="rename" value="${esc(f.name)}" spellcheck="false" maxlength="80">`
      : `<span class="name">${esc(f.name)}</span>`;
    return `<div class="row folder" data-id="${f.id}" data-kind="folder" data-nav draggable="${ui.renaming === f.id ? 'false' : 'true'}">
      ${folderIcon(f)}${name}<span class="count">${f.notes.length}</span></div>`;
  }).join('')}</div>`;
}

export function viewFolder() {
  const f = folderById(ui.folderId);
  if (!f) return '';
  if (!f.notes.length) return emptyState(ICON.note, t('empty.noNotes'), t('empty.noNotesHtml'), t('empty.noNotesHint'));
  return `<div class="notes">${f.notes.map((n) => noteCard(n)).join('')}</div>`;
}

function searchHits() {
  const terms = termsOf(ui.query);
  if (!terms.length) return { terms, folders: [], notes: [] };
  const matches = (s) => {
    const l = s.toLowerCase();
    return terms.every((term) => l.includes(term));
  };
  const folders = store.data.folders.filter((f) => matches(f.name));
  const notes = [];
  for (const f of store.data.folders) for (const n of f.notes) if (matches(plain(n.text))) notes.push({ f, n });
  notes.sort((a, b) => b.n.updated - a.n.updated);
  return { terms, folders, notes };
}

export function viewSearch() {
  const { terms, folders, notes } = searchHits();
  if (!terms.length) return emptyState(ICON.search, t('empty.search'), esc(t('empty.searchBody')));
  if (!folders.length && !notes.length) {
    return emptyState(ICON.search, t('empty.noResults'), esc(t('empty.noResultsBody', { q: ui.query })));
  }
  let html = '';
  if (folders.length) {
    html += `<div class="section">${esc(t('section.folders'))}</div>`;
    html += `<div class="list-card">${folders.map((f) => `<div class="row folder" data-id="${f.id}" data-nav>${folderIcon(f)}<span class="name">${esc(f.name)}</span><span class="count">${f.notes.length}</span></div>`).join('')}</div>`;
  }
  if (notes.length) {
    html += `<div class="section">${esc(t('section.notes', { n: notes.length }))}</div><div class="notes">`;
    html += notes.map(({ f, n }) => noteCard(n, { folder: f, snippet: snippet(n.text, terms), noDrag: true, result: true })).join('');
    html += '</div>';
  }
  return html;
}

export function viewTrash() {
  const { trash } = store.data;
  if (!trash.length) return emptyState(ICON.trashBig, t('empty.trash'), esc(t('empty.trashBody')));
  const items = [...trash].sort((a, b) => b.deletedAt - a.deletedAt);
  return `<div class="notes">${items.map((x) => {
    const color = x.note.color ? ` data-color="${x.note.color}"` : '';
    return `<div class="note trashed" data-tid="${x.id}" data-nav${color}>
      <div class="body"><div class="snippet">${snippet(x.note.text, [], 180)}</div></div>
      <div class="meta"><span class="tag"><i></i>${esc(x.folderName)}</span><span>${esc(t('trash.deleted', { ago: ago(x.deletedAt) }))}</span></div>
      <div class="actions">
        <button data-act="restore" title="${esc(t('tip.restore'))}">${ICON.restore}</button>
        <button data-act="purge" class="danger" title="${esc(t('tip.purge'))}">${ICON.close}</button>
      </div>
    </div>`;
  }).join('')}</div>`;
}
