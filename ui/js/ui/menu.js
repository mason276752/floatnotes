// Context menus (folders, notes, trash) drawn inside the panel.

import {
  deleteFolder, duplicateNote, moveNote, moveToTop, newFolder, newNote, purgeTrash, restoreTrash,
  setFolderColor, setNoteColor, startRename, trashNote,
} from '../actions.js';
import { copyText } from '../clipboard.js';
import { activeEditor, startEdit } from '../editor/editor.js';
import { t } from '../i18n.js';
import { openFolder, render } from '../render.js';
import { findNote, folderById, store, ui } from '../state.js';
import { clamp, colorVar, COLORS, esc } from '../util.js';

const menu = document.getElementById('menu');

export const menuOpen = () => !menu.hidden;

/**
 * items: '-' | { header, className } | { swatches, current, pick(color) }
 *      | { label, action, kbd, danger, disabled, dot, keepOpen }
 */
export function openMenu(x, y, items) {
  menu.innerHTML = '';
  for (const it of items) {
    if (!it) continue;
    if (it === '-') {
      menu.insertAdjacentHTML('beforeend', '<div class="sep"></div>');
    } else if (it.header) {
      const d = document.createElement('div');
      d.className = it.className || 'hdr';
      d.textContent = it.header;
      menu.appendChild(d);
    } else if (it.swatches) {
      const row = document.createElement('div');
      row.className = 'swatches';
      for (const c of ['', ...COLORS]) {
        const b = document.createElement('button');
        b.className = `sw${c ? '' : ' none'}${it.current === c ? ' on' : ''}`;
        if (c) b.style.setProperty('--fc', colorVar(c));
        b.title = t(`color.${c || 'none'}`);
        b.addEventListener('click', () => {
          closeMenu();
          it.pick(c);
        });
        row.appendChild(b);
      }
      menu.appendChild(row);
    } else {
      const d = document.createElement('div');
      d.className = `mi${it.danger ? ' danger' : ''}${it.disabled ? ' disabled' : ''}`;
      d.innerHTML = (it.dot !== undefined ? `<span class="dot" style="--fc:${colorVar(it.dot)}"></span>` : '')
        + `<span>${esc(it.label)}</span>${it.kbd ? `<span class="k">${esc(it.kbd)}</span>` : ''}`;
      d.addEventListener('click', (ev) => {
        ev.stopPropagation();
        if (it.keepOpen) it.action();
        else {
          closeMenu();
          it.action();
        }
      });
      menu.appendChild(d);
    }
  }
  menu.hidden = false;
  const r = menu.getBoundingClientRect();
  menu.style.left = `${clamp(x, 6, window.innerWidth - r.width - 6)}px`;
  menu.style.top = `${y + r.height > window.innerHeight - 6 ? Math.max(6, y - r.height) : y}px`;
}

export function closeMenu() {
  if (menu.hidden) return;
  menu.hidden = true;
  menu.innerHTML = '';
  const ed = activeEditor();
  if (ed && ui.editing) ed.focus({ preventScroll: true });
  if (store.pendingRender && !ui.editing && !ui.renaming) render();
}

export function folderMenu(f, x, y) {
  openMenu(x, y, [
    { label: t('menu.open'), action: () => openFolder(f.id) },
    { label: t('menu.newNote'), kbd: '⌘N', action: () => newNote(f.id) },
    { label: t('menu.rename'), action: () => startRename(f.id) },
    { header: t('menu.color') },
    { swatches: true, current: f.color, pick: (c) => setFolderColor(f, c) },
    '-',
    {
      label: t('menu.deleteFolder'), danger: true, keepOpen: true,
      action: () => openMenu(x, y, [
        {
          header: f.notes.length
            ? t('menu.deleteFolderConfirm', { name: f.name, n: f.notes.length })
            : t('menu.deleteFolderConfirmEmpty', { name: f.name }),
          className: 'note-text',
        },
        { label: t('menu.delete'), danger: true, action: () => deleteFolder(f.id) },
        { label: t('menu.cancel'), action: () => {} },
      ]),
    },
  ]);
}

export function noteMenu(id, x, y) {
  const hit = findNote(id);
  if (!hit) return;
  const others = store.data.folders.filter((f) => f !== hit.folder);
  openMenu(x, y, [
    { header: t('menu.color') },
    { swatches: true, current: hit.note.color, pick: (c) => setNoteColor(id, c) },
    '-',
    { label: t('menu.edit'), action: () => startEdit(id) },
    {
      label: t('menu.moveTo'), disabled: !others.length, keepOpen: true,
      action: () => openMenu(x, y, [
        { header: t('menu.moveToHeader') },
        ...others.map((f) => ({ label: f.name, dot: f.color, action: () => moveNote(id, f.id) })),
      ]),
    },
    { label: t('menu.moveTop'), disabled: hit.index === 0, action: () => moveToTop(id) },
    { label: t('menu.duplicate'), action: () => duplicateNote(id) },
    { label: t('menu.copyText'), action: () => copyText(hit.note.text) },
    '-',
    { label: t('menu.delete'), kbd: '⌘⌫', danger: true, action: () => trashNote(id) },
  ]);
}

export function trashMenu(tid, x, y) {
  openMenu(x, y, [
    { label: t('menu.putBack'), action: () => restoreTrash(tid) },
    { label: t('menu.deletePermanently'), danger: true, action: () => purgeTrash(tid) },
  ]);
}

export function backgroundMenu(x, y) {
  if (ui.view === 'folders') openMenu(x, y, [{ label: t('menu.newFolder'), kbd: '⇧⌘N', action: newFolder }]);
  else if (ui.view === 'folder' && folderById(ui.folderId)) {
    openMenu(x, y, [{ label: t('menu.newNote'), kbd: '⌘N', action: () => newNote(ui.folderId) }]);
  }
}
