// Editing a note: mounts the rich or Markdown editor inside its card, the
// toolbar under it, and commits the result.

import { t } from '../i18n.js';
import { domToMarkdown } from '../markdown/serialize.js';
import { setSetting } from '../prefs.js';
import { render } from '../render.js';
import { findNote, save, store, ui } from '../state.js';
import { esc, ICON, now } from '../util.js';
import { mountRich, richCommand } from './rich.js';
import { mountSource, sourceCommand } from './source.js';

const view = document.getElementById('view');

export const activeEditor = () => view.querySelector('.editor');
export const editorMode = () => (store.settings.editorMode === 'markdown' ? 'markdown' : 'rich');

/** Store new text for a note (no-op when unchanged). */
export function noteChanged(id, text) {
  const hit = findNote(id);
  if (!hit || hit.note.text === text) return;
  hit.note.text = text;
  hit.note.updated = now();
  save();
}

export function mountEditor(card, caret) {
  const hit = findNote(card.dataset.id);
  if (!hit) return;
  card.classList.add('editing');
  card.classList.remove('clipped');
  card.draggable = false;
  card.removeAttribute('title');
  const mode = editorMode();
  const c = caret && caret.kind === mode ? caret : null;
  if (mode === 'rich') mountRich(card, hit.note, c);
  else mountSource(card, hit.note, c);
  card.insertAdjacentHTML('beforeend', toolbarHtml(mode));
  keepCaretVisible();
}

const TOOLBAR = [
  ['heading', 'tb.heading'], ['bold', 'tb.bold'], ['italic', 'tb.italic'], ['strike', 'tb.strike'],
  ['code', 'tb.code'], ['codeblock', 'tb.codeblock'], ['list', 'tb.list'], ['task', 'tb.task'],
  ['table', 'tb.table'],
];

function toolbarHtml(mode) {
  const buttons = TOOLBAR.map(([cmd, tip]) => `<button data-cmd="${cmd}" title="${esc(t(tip))}">${ICON[cmd]}</button>`).join('');
  return `<div class="toolbar">${buttons}<span class="sp"></span>`
    + `<button data-cmd="mode" class="mode" title="${esc(t('tb.mode'))}"><span class="${mode === 'rich' ? 'on' : ''}">Aa</span><span class="${mode === 'markdown' ? 'on' : ''}">MD</span></button>`
    + `<button data-cmd="done" class="done" title="${esc(t('tb.done'))}">${ICON.check}</button></div>`;
}

export function runEditorCommand(name) {
  if (name === 'mode') {
    toggleEditorMode();
    return;
  }
  const ed = activeEditor();
  if (!ed) return;
  if (name === 'done') {
    commitEdit();
    return;
  }
  if (ed.tagName === 'TEXTAREA') {
    sourceCommand(ed, name);
    return;
  }
  ed.focus();
  richCommand(ed, name);
  ed.dispatchEvent(new CustomEvent('floatnotes:changed'));
}

export function toggleEditorMode() {
  ui.caretToEnd = true;
  setSetting('editorMode', editorMode() === 'markdown' ? 'rich' : 'markdown');
  if (ui.editing && ui.view !== 'settings') render();
}

export function commitEdit({ render: rerender = true } = {}) {
  const id = ui.editing;
  if (!id) return;
  const ed = activeEditor();
  if (ed && ed.classList.contains('editor-rich')) noteChanged(id, domToMarkdown(ed));
  ui.editing = null;
  const hit = findNote(id);
  if (hit && !hit.note.text.trim()) {
    hit.folder.notes.splice(hit.index, 1); // an untouched new note just disappears
    save();
  }
  if (rerender || store.pendingRender) render();
}

export function startEdit(id) {
  if (ui.editing === id) return;
  if (ui.editing) commitEdit({ render: false });
  ui.editing = id;
  render();
}

/** Scroll the panel so the caret stays in view (editors grow instead of scrolling). */
export function keepCaretVisible() {
  const ed = activeEditor();
  if (!ed) return;
  let rect = null;
  if (ed.tagName === 'TEXTAREA') {
    const before = ed.value.slice(0, ed.selectionEnd).split('\n').length;
    const lh = parseFloat(getComputedStyle(ed).lineHeight) || 20;
    const y = ed.getBoundingClientRect().top + before * lh;
    rect = { top: y - lh, bottom: y };
  } else {
    const sel = getSelection();
    if (!sel.rangeCount || !ed.contains(sel.anchorNode)) return;
    rect = sel.getRangeAt(0).getClientRects()[0] || null;
    if (!rect || (!rect.top && !rect.bottom)) {
      const node = sel.anchorNode;
      const el = (node.nodeType === 1 ? node : node.parentElement) || ed;
      rect = el.getBoundingClientRect();
    }
  }
  const box = view.getBoundingClientRect();
  if (rect.bottom > box.bottom - 12) view.scrollTop += rect.bottom - box.bottom + 24;
  else if (rect.top < box.top + 4) view.scrollTop -= box.top - rect.top + 8;
}

// ---------------------------------------------------------------- inserting into either editor

export function insertText(ed, text) {
  ed.focus();
  if (ed.tagName === 'TEXTAREA') {
    const s = ed.selectionStart;
    ed.setSelectionRange(s, ed.selectionEnd);
  }
  document.execCommand('insertText', false, text);
}

export function insertImage(ed, name) {
  ed.focus();
  if (ed.tagName === 'TEXTAREA') {
    const s = ed.selectionStart;
    const pre = s && !ed.value.slice(0, s).endsWith('\n') ? '\n' : '';
    document.execCommand('insertText', false, `${pre}![](img/${name})\n`);
  } else {
    document.execCommand('insertHTML', false, `<img src="img/${esc(name)}" data-src="img/${esc(name)}" alt="">`);
  }
}
