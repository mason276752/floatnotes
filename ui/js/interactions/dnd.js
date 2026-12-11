// Drag & drop: reordering folders / notes inside the panel, and text, images
// or .txt/.md files dropped in from other apps (new note, or into the open editor).

import { addNoteWithText, reorder } from '../actions.js';
import { send } from '../bridge.js';
import { activeEditor, insertImage, insertText } from '../editor/editor.js';
import { uploadImage } from '../images.js';
import { findNote, folderById, ui } from '../state.js';
import { closeMenu } from '../ui/menu.js';
import { toast } from '../ui/toast.js';
import { $, $$ } from '../util.js';

const view = $('#view');
const content = $('#content');
const dropHint = $('#drop-hint');

let drag = null; // { kind, id } for drags that started inside the panel
let dropTarget = null;
let depth = 0;

function clearDropMarks() {
  $$('.drop-before, .drop-after, .drop-into', view).forEach((el) => el.classList.remove('drop-before', 'drop-after', 'drop-into'));
  dropTarget = null;
}

function isExternal(dt) {
  const types = Array.from(dt.types || []);
  return !drag && (types.includes('Files') || types.includes('text/plain') || types.includes('text/uri-list'));
}

const overEditor = (target) => {
  const ed = activeEditor();
  return ed && target && ed.contains(target) ? ed : null;
};

const isTextFile = (f) => f.type.startsWith('text/') || /\.(md|markdown|txt)$/i.test(f.name);

function dropIntoEditor(e, ed) {
  const dt = e.dataTransfer;
  const files = Array.from(dt.files || []);
  const text = files.length ? '' : (dt.getData('text/plain') || dt.getData('text/uri-list') || '');
  if (ed.tagName !== 'TEXTAREA' && document.caretRangeFromPoint) {
    const r = document.caretRangeFromPoint(e.clientX, e.clientY);
    if (r && ed.contains(r.startContainer)) {
      const sel = getSelection();
      sel.removeAllRanges();
      sel.addRange(r);
    }
  }
  ed.focus();
  if (text) insertText(ed, text);
  for (const f of files) {
    if (f.type.startsWith('image/')) uploadImage(f).then((name) => insertImage(ed, name)).catch((err) => toast(err.message));
    else if (isTextFile(f)) f.text().then((txt) => insertText(ed, txt));
  }
}

async function createFromDrop(dt, folderId) {
  // Read the synchronous drag data before the first await.
  const files = Array.from(dt.files || []);
  const text = files.length ? '' : (dt.getData('text/plain') || dt.getData('text/uri-list') || '');
  const parts = [];
  for (const f of files) {
    try {
      if (f.type.startsWith('image/')) parts.push(`![](img/${await uploadImage(f)})`);
      else if (isTextFile(f)) parts.push(await f.text());
    } catch (err) {
      toast(err.message || String(err));
    }
  }
  if (text.trim()) parts.push(text.trim());
  if (parts.length) addNoteWithText(folderId, parts.join('\n\n'));
}

export function wireDragAndDrop() {
  view.addEventListener('dragstart', (e) => {
    const el = e.target.closest && e.target.closest('[data-kind]');
    if (!el || el.draggable === false || el.classList.contains('editing')) return;
    drag = { kind: el.dataset.kind, id: el.dataset.id };
    el.classList.add('dragging');
    e.dataTransfer.effectAllowed = 'copyMove';
    e.dataTransfer.setData('application/x-floatnotes', JSON.stringify(drag));
    if (drag.kind === 'note') {
      const hit = findNote(drag.id);
      if (hit) e.dataTransfer.setData('text/plain', hit.note.text);
    } else {
      const f = folderById(drag.id);
      if (f) e.dataTransfer.setData('text/plain', f.notes.map((n) => n.text).join('\n\n---\n\n'));
    }
    closeMenu();
  });

  view.addEventListener('dragend', () => {
    $$('.dragging', view).forEach((el) => el.classList.remove('dragging'));
    clearDropMarks();
    drag = null;
  });

  content.addEventListener('dragenter', (e) => {
    if (!isExternal(e.dataTransfer)) return;
    depth += 1;
    dropHint.hidden = !!overEditor(e.target);
  });

  content.addEventListener('dragleave', (e) => {
    if (!isExternal(e.dataTransfer)) return;
    depth = Math.max(0, depth - 1);
    if (!depth) dropHint.hidden = true;
  });

  content.addEventListener('dragover', (e) => {
    if (drag) {
      const target = e.target.closest && e.target.closest(`[data-kind="${drag.kind}"]`);
      clearDropMarks();
      e.preventDefault();
      if (!target || target.dataset.id === drag.id) return;
      e.dataTransfer.dropEffect = 'move';
      const r = target.getBoundingClientRect();
      const after = e.clientY > r.top + r.height / 2;
      target.classList.add(after ? 'drop-after' : 'drop-before');
      dropTarget = { id: target.dataset.id, after };
      return;
    }
    if (!isExternal(e.dataTransfer)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'copy';
    dropHint.hidden = !!overEditor(e.target);
    if (ui.view === 'folders') {
      const row = e.target.closest && e.target.closest('.row.folder');
      $$('.drop-into', view).forEach((el) => el !== row && el.classList.remove('drop-into'));
      if (row) row.classList.add('drop-into');
    }
  });

  content.addEventListener('drop', (e) => {
    e.preventDefault();
    depth = 0;
    dropHint.hidden = true;
    if (drag) {
      if (dropTarget) reorder(drag, dropTarget);
      clearDropMarks();
      drag = null;
      return;
    }
    // SideNotes themes are installed, not turned into notes.
    const themes = Array.from(e.dataTransfer.files || []).filter((f) => /\.sntheme$/i.test(f.name));
    if (themes.length) {
      clearDropMarks();
      for (const f of themes) f.text().then((content) => send('installTheme', { name: f.name, content }));
      return;
    }
    const ed = overEditor(e.target);
    if (ed) {
      dropIntoEditor(e, ed);
      return;
    }
    const row = e.target.closest && e.target.closest('.row.folder');
    const folderId = ui.view === 'folder' ? ui.folderId : (row ? row.dataset.id : null);
    clearDropMarks();
    createFromDrop(e.dataTransfer, folderId);
  });

  // Never let a stray file drop navigate the web view.
  document.addEventListener('dragover', (e) => e.preventDefault());
  document.addEventListener('drop', (e) => e.preventDefault());
}
