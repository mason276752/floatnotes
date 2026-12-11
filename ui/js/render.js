// Rendering the current view and moving between views.

import { commitRename } from './actions.js';
import { send } from './bridge.js';
import { caretOffset } from './editor/caret.js';
import { activeEditor, commitEdit, mountEditor } from './editor/editor.js';
import { t } from './i18n.js';
import { folderById, store, ui } from './state.js';
import { syncErrorText } from './sync.js';
import { $, $$, colorVar, esc } from './util.js';
import { viewFolder, viewFolders, viewSearch, viewTrash } from './views/lists.js';
import { viewSettings } from './views/settings.js';
import { viewThemes } from './views/themes.js';

const view = $('#view');

export function render(anim) {
  store.pendingRender = false;
  if (ui.view === 'folder' && !folderById(ui.folderId)) {
    ui.view = 'folders';
    ui.stack = [];
    ui.editing = null;
  }
  // Keep an in-progress edit (and its caret) across the re-render.
  const ed = activeEditor();
  let caret = null;
  if (ed && ed.tagName === 'TEXTAREA') {
    caret = { kind: 'markdown', start: ed.selectionStart, end: ed.selectionEnd, focused: document.activeElement === ed };
  } else if (ed) {
    caret = { kind: 'rich', offset: caretOffset(ed), focused: document.activeElement === ed };
  }
  if (ui.caretToEnd) {
    caret = null;
    ui.caretToEnd = false;
  }
  const scroll = view.scrollTop;

  document.body.dataset.view = ui.view;
  renderHeader();
  const html = { folder: viewFolder, search: viewSearch, trash: viewTrash, settings: viewSettings, themes: viewThemes }[ui.view] || viewFolders;
  view.innerHTML = html();
  view.classList.remove('in-fwd', 'in-back');
  if (anim) {
    void view.offsetWidth;
    view.classList.add(anim);
    view.scrollTop = 0;
  } else {
    view.scrollTop = scroll;
  }
  afterRender(caret);
  renderFooter();
}

function renderHeader() {
  const v = ui.view;
  const folder = v === 'folder' ? folderById(ui.folderId) : null;
  const back = v !== 'folders' && v !== 'search';
  $('#btn-back').hidden = !back;
  $('#header').classList.toggle('has-back', back);

  const title = $('#title');
  title.hidden = v === 'search';
  if (folder) {
    title.innerHTML = (folder.color ? `<span class="dot" style="background:${colorVar(folder.color)}"></span>` : '') + esc(folder.name);
  } else {
    title.textContent = { trash: t('title.trash'), settings: t('title.settings'), themes: t('title.themes') }[v] || 'FloatNotes';
  }

  $('#search-wrap').hidden = v !== 'search';
  $('#btn-search').hidden = !(v === 'folders' || v === 'folder');
  $('#btn-close-search').hidden = v !== 'search';
  $('#btn-add').hidden = !(v === 'folders' || v === 'folder' || v === 'search');
  $('#btn-add').title = v === 'folders' ? t('tip.newFolder') : t('tip.newNote');
  const emptyBtn = $('#btn-empty-trash');
  emptyBtn.hidden = !(v === 'trash' && store.data.trash.length);
  if (!emptyBtn.classList.contains('armed')) emptyBtn.textContent = t('btn.empty');
  if (emptyBtn.hidden) disarm(emptyBtn);
}

export function renderFooter() {
  const n = store.data.trash.length;
  const badge = $('#trash-badge');
  badge.hidden = !n;
  badge.textContent = n > 99 ? '99+' : String(n);
  $('#btn-trash').classList.toggle('active', ui.view === 'trash');
  $('#btn-settings').classList.toggle('active', ui.view === 'settings');
  const info = $('#footer-info');
  if (store.settings.sync.enabled && store.syncStatus.state === 'error') {
    info.innerHTML = `<span class="sync-err" title="${esc(syncErrorText())}">⚠︎ ${esc(t('footer.syncError'))}</span>`;
    return;
  }
  const f = ui.view === 'folder' && folderById(ui.folderId);
  info.textContent = f && f.notes.length ? t('footer.notes', { n: f.notes.length }) : '';
}

function afterRender(caret) {
  // Fade the bottom of long previews.
  for (const md of $$('.note .md', view)) {
    if (md.scrollHeight > md.clientHeight + 2) md.closest('.note').classList.add('clipped');
  }
  if (ui.editing) {
    const card = view.querySelector(`.note[data-id="${ui.editing}"]:not(.result)`);
    if (card) mountEditor(card, caret);
    else ui.editing = null;
  }
  if (ui.renaming) {
    const input = $('.rename', view);
    if (input) {
      input.focus();
      input.select();
    }
  }
  if (ui.kb >= 0) markKb();
}

export function disarm(btn) {
  btn.classList.remove('armed');
  btn.textContent = t('btn.empty');
  clearTimeout(btn._t);
}

// ---------------------------------------------------------------- keyboard cursor

export const navItems = () => $$('[data-nav]', view);

export function markKb() {
  const items = navItems();
  items.forEach((el, i) => el.classList.toggle('kb', i === ui.kb));
  if (items[ui.kb]) items[ui.kb].scrollIntoView({ block: 'nearest' });
}

// ---------------------------------------------------------------- navigation

export function go(viewName, params = {}, { push = true, anim = 'in-fwd' } = {}) {
  if (ui.editing) commitEdit({ render: false });
  if (ui.renaming) commitRename({ render: false });
  if (push && ui.view !== viewName) ui.stack.push({ view: ui.view, folderId: ui.folderId });
  if (viewName === 'folders') ui.stack = [];
  if (viewName === 'folder' && params.folderId) ui.lastFolderId = params.folderId;
  ui.view = viewName;
  ui.kb = -1;
  Object.assign(ui, params);
  render(anim);
  // Themes may have been added to the folder since.
  if (viewName === 'settings') send('listThemes');
  if (viewName === 'themes') send('themeGallery');
}

export function back() {
  if (ui.editing) commitEdit({ render: false });
  let prev = ui.stack.pop();
  while (prev && prev.view === ui.view) prev = ui.stack.pop();
  if (prev && prev.view === 'folder' && !folderById(prev.folderId)) prev = null;
  if (!prev) prev = { view: 'folders' };
  ui.view = prev.view;
  ui.folderId = prev.folderId || null;
  ui.kb = -1;
  render('in-back');
}

export function openFolder(id) {
  if (folderById(id)) go('folder', { folderId: id });
}

export function openSearch() {
  const input = $('#search');
  if (ui.view === 'search') {
    input.focus();
    return;
  }
  go('search', {}, { anim: null });
  input.value = ui.query;
  input.focus();
  input.select();
}

export function closeSearch() {
  ui.query = '';
  $('#search').value = '';
  back();
}

/** Open a search result: its folder, with the note in edit mode. */
export function openResult(noteId) {
  const folder = store.data.folders.find((f) => f.notes.some((n) => n.id === noteId));
  if (!folder) return;
  ui.stack = [];
  ui.view = 'folders';
  go('folder', { folderId: folder.id, editing: noteId });
  const card = view.querySelector(`.note[data-id="${noteId}"]`);
  if (card) card.scrollIntoView({ block: 'center' });
}
