// Panel-wide keyboard shortcuts, list navigation, search box keys and
// recording the global show / hide shortcut.

import { commitRename, newFolder, newNote, trashNote } from '../actions.js';
import { send } from '../bridge.js';
import { activeEditor, startEdit, toggleEditorMode } from '../editor/editor.js';
import { autosize } from '../editor/source.js';
import { t } from '../i18n.js';
import { setSetting } from '../prefs.js';
import {
  back, closeSearch, markKb, navItems, openFolder, openResult, openSearch, render,
} from '../render.js';
import { ui } from '../state.js';
import { closeMenu, menuOpen } from '../ui/menu.js';
import { toast } from '../ui/toast.js';
import { $, $$, clamp } from '../util.js';
import { flushAll } from './view.js';

function moveKb(delta) {
  const n = navItems().length;
  if (!n) return;
  ui.kb = ui.kb < 0 ? (delta > 0 ? 0 : n - 1) : clamp(ui.kb + delta, 0, n - 1);
  markKb();
}

function activateKb() {
  const el = navItems()[ui.kb];
  if (!el) return false;
  if (el.classList.contains('folder')) openFolder(el.dataset.id);
  else if (el.classList.contains('result')) openResult(el.dataset.id);
  else if (el.dataset.id) startEdit(el.dataset.id);
  else return false;
  return true;
}

const MODIFIER_CODES = /^(Shift|Control|Alt|Meta|OS|CapsLock|Fn)/;

function recordHotkey(e) {
  e.preventDefault();
  e.stopPropagation();
  if (e.key === 'Escape') {
    ui.recording = false;
    render();
    return;
  }
  if (MODIFIER_CODES.test(e.code)) return;
  const mods = [];
  if (e.ctrlKey) mods.push('Control');
  if (e.altKey) mods.push('Alt');
  if (e.shiftKey) mods.push('Shift');
  if (e.metaKey) mods.push('Super');
  if (!/^F\d{1,2}$/.test(e.code) && !(e.ctrlKey || e.altKey || e.metaKey)) {
    toast(t('toast.hotkeyNeedsMod'));
    return;
  }
  ui.recording = false;
  setSetting('hotkey', [...mods, e.code].join('+'));
}

function onKeydown(e) {
  if (ui.recording) {
    recordHotkey(e);
    return;
  }
  if (e.isComposing || e.keyCode === 229) return;
  const key = e.key;
  const lower = key.length === 1 ? key.toLowerCase() : key;
  const cmd = e.metaKey && !e.ctrlKey && !e.altKey;
  const inField = !!(e.target.closest && e.target.closest('textarea, input, select, [contenteditable="true"]'));

  if (menuOpen() && key === 'Escape') {
    e.preventDefault();
    closeMenu();
    return;
  }
  if (cmd && e.shiftKey && lower === 'm') {
    e.preventDefault();
    toggleEditorMode();
    return;
  }
  if (cmd && !e.shiftKey && lower === 'n') {
    e.preventDefault();
    newNote(ui.view === 'folder' ? ui.folderId : null);
    return;
  }
  if (cmd && e.shiftKey && lower === 'n') {
    e.preventDefault();
    newFolder();
    return;
  }
  if (cmd && lower === 'f') {
    e.preventDefault();
    openSearch();
    return;
  }
  if (cmd && lower === 'r') {
    // Reload the UI (handy with FLOATNOTES_UI_DIR). State is flushed first and
    // Rust handles IPC in order, so the save lands before the new "ready".
    e.preventDefault();
    flushAll();
    location.reload();
    return;
  }
  if (cmd && key === 'Backspace' && !inField) {
    const el = navItems()[ui.kb];
    if (el && el.dataset.kind === 'note') {
      e.preventDefault();
      trashNote(el.dataset.id);
    }
    return;
  }
  if (inField) return;

  if (key === 'Escape') {
    e.preventDefault();
    if (ui.renaming) commitRename({ cancel: true });
    else if (ui.view === 'search') closeSearch();
    else if (ui.view !== 'folders') back();
    else send('hide');
  } else if (key === 'ArrowDown' || key === 'ArrowUp') {
    e.preventDefault();
    moveKb(key === 'ArrowDown' ? 1 : -1);
  } else if (key === 'Enter' && ui.kb >= 0) {
    if (activateKb()) e.preventDefault();
  } else if ((key === 'ArrowLeft' || key === 'Backspace') && ui.view !== 'folders') {
    e.preventDefault();
    back();
  } else if (key === 'ArrowRight' && ui.kb >= 0) {
    const el = navItems()[ui.kb];
    if (el && el.classList.contains('folder')) openFolder(el.dataset.id);
  }
}

export function wireKeyboard() {
  window.addEventListener('keydown', onKeydown);
  window.addEventListener('blur', () => {
    closeMenu();
    if (ui.recording) {
      ui.recording = false;
      if (ui.view === 'settings') render();
    }
  });

  const search = $('#search');
  search.addEventListener('input', () => {
    ui.query = search.value;
    ui.kb = -1;
    render();
  });
  search.addEventListener('keydown', (e) => {
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      if (ui.query) {
        ui.query = '';
        search.value = '';
        render();
      } else {
        closeSearch();
      }
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      moveKb(e.key === 'ArrowDown' ? 1 : -1);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (ui.kb < 0) ui.kb = 0;
      activateKb();
    }
  });

  // Width changes reflow text: re-fit the Markdown editor and the long-note fades.
  let raf = 0;
  window.addEventListener('resize', () => {
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(() => {
      const ed = activeEditor();
      if (ed && ed.tagName === 'TEXTAREA') autosize(ed);
      for (const md of $$('.note:not(.editing) .md', $('#view'))) {
        md.closest('.note').classList.toggle('clipped', md.scrollHeight > md.clientHeight + 2);
      }
    });
  });
}
