// Clicks, form changes and context menus inside the panel (header, list, settings).

import {
  commitRename, emptyTrash, exportAll, newFolder, newNote, purgeTrash, restoreTrash, startRename, toggleTask,
} from '../actions.js';
import { send } from '../bridge.js';
import { copyCode } from '../clipboard.js';
import { commitEdit, runEditorCommand, startEdit } from '../editor/editor.js';
import { t } from '../i18n.js';
import { setSetting, setSync, setSyncFields } from '../prefs.js';
import {
  back, closeSearch, disarm, go, openFolder, openResult, openSearch, render,
} from '../render.js';
import { folderById, forceFlush, store, ui } from '../state.js';
import {
  backgroundMenu, closeMenu, folderMenu, menuOpen, noteMenu, trashMenu,
} from '../ui/menu.js';
import { $ } from '../util.js';

const view = $('#view');

/** The secret field is sent on its own (to the Keychain), then cleared. */
export function flushSecretInput() {
  const secret = $('#sync-secret', view);
  if (secret && secret.value.trim()) {
    send('setSecret', { secret: secret.value.trim() });
    secret.value = '';
  }
}

export function flushAll() {
  if (ui.editing) commitEdit({ render: false });
  if (ui.renaming) commitRename({ render: false });
  forceFlush();
}

function onViewClick(e) {
  const tgt = e.target;
  const tb = tgt.closest('.toolbar [data-cmd]');
  if (tb) {
    runEditorCommand(tb.dataset.cmd);
    return;
  }
  if (tgt.closest('.editor') || tgt.closest('.rename') || tgt.closest('.toolbar')) return;

  const copy = tgt.closest('.cb-copy');
  if (copy) {
    copyCode(copy.closest('.codeblock'));
    return;
  }
  const taskLi = tgt.closest('.md li.task[data-line]');
  if (taskLi && e.clientX < taskLi.getBoundingClientRect().left) {
    e.preventDefault();
    toggleTask(taskLi.closest('.note').dataset.id, Number(taskLi.dataset.line));
    return;
  }
  const link = tgt.closest('a[data-href]');
  if (link) {
    e.preventDefault();
    send('openUrl', { url: link.dataset.href });
    return;
  }
  const act = tgt.closest('[data-act]');
  if (act) {
    const card = act.closest('[data-tid]');
    switch (act.dataset.act) {
      case 'restore': restoreTrash(card.dataset.tid); break;
      case 'purge': purgeTrash(card.dataset.tid); break;
      case 'reveal': send('revealData'); break;
      case 'revealThemes': send('revealThemes'); break;
      case 'openThemes': go('themes'); break;
      case 'chooseGitDir': send('chooseGitDir', { message: t('set.sync.chooseTitle') }); break;
      case 'downloadThemes':
        store.downloadingThemes = true;
        send('downloadThemes');
        render();
        break;
      case 'export': exportAll(); break;
      case 'quit': flushAll(); send('quit'); break;
      case 'syncTest': flushSecretInput(); send('syncTest'); break;
      case 'syncNow': flushSecretInput(); send('syncNow'); break;
      default: break;
    }
    return;
  }
  const modeBtn = tgt.closest('.seg[data-sync-mode] button');
  if (modeBtn) {
    flushSecretInput();
    const v = modeBtn.dataset.val;
    setSyncFields(v === 'off' ? { enabled: false } : { enabled: true, provider: v });
    return;
  }
  const pick = tgt.closest('[data-theme-pick]');
  if (pick) {
    setSetting('colorTheme', pick.dataset.themePick);
    return;
  }
  const segBtn = tgt.closest('.seg button');
  if (segBtn) {
    setSetting(segBtn.parentElement.dataset.key, segBtn.dataset.val);
    return;
  }
  const sw = tgt.closest('[data-toggle]');
  if (sw) {
    setSetting(sw.dataset.toggle, !store.settings[sw.dataset.toggle]);
    return;
  }
  const ssw = tgt.closest('[data-sync-toggle]');
  if (ssw) {
    flushSecretInput();
    setSync(ssw.dataset.syncToggle, !store.settings.sync[ssw.dataset.syncToggle], true);
    return;
  }
  if (tgt.closest('#hotkey-rec')) {
    ui.recording = !ui.recording;
    render();
    return;
  }
  if (tgt.closest('#hotkey-clear')) {
    setSetting('hotkey', '');
    return;
  }
  const row = tgt.closest('.row.folder');
  if (row) {
    openFolder(row.dataset.id);
    return;
  }
  const result = tgt.closest('.note.result');
  if (result) {
    openResult(result.dataset.id);
    return;
  }
  const card = tgt.closest('.note[data-id]');
  if (card) {
    startEdit(card.dataset.id);
    return;
  }
  if (tgt.closest('.note.trashed') || tgt.closest('.settings')) return;
  // A click on empty space ends editing / renaming.
  if (ui.editing) commitEdit();
  if (ui.renaming) commitRename();
}

function onViewChange(e) {
  const el = e.target;
  if (el.matches('[data-sync]')) setSync(el.dataset.sync, el.value.trim());
  else if (el.id === 'sync-secret') flushSecretInput();
  else if (el.matches('[data-sync-select]')) setSync(el.dataset.syncSelect, Number(el.value));
  else if (el.matches('[data-select]')) setSetting(el.dataset.select, el.value);
  else if (el.matches('[data-range]')) {
    const v = Number(el.value);
    const percent = el.dataset.range === 'handlePosition' || el.dataset.range === 'opacity';
    setSetting(el.dataset.range, percent ? v / 100 : v);
  }
}

function onViewInput(e) {
  const r = e.target.closest && e.target.closest('[data-range]');
  if (!r) return;
  const v = Number(r.value);
  if (r.dataset.range === 'width') {
    store.settings.width = v;
    send('resize', { width: v });
  } else if (r.dataset.range === 'opacity') {
    store.settings.opacity = v / 100;
    send('opacity', { value: v / 100 });
  } else {
    store.settings.handlePosition = v / 100;
  }
}

function onViewKeydown(e) {
  if (e.isComposing || e.keyCode === 229) return;
  if (e.target.closest && e.target.closest('.rename')) {
    if (e.key === 'Enter') {
      e.preventDefault();
      commitRename();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      commitRename({ cancel: true });
    }
    return;
  }
  if (e.target.matches && e.target.matches('.field input') && e.key === 'Enter') {
    e.preventDefault();
    e.target.blur();
  }
}

function onContextMenu(e) {
  const tgt = e.target;
  // Text fields and the rich editor keep the native Copy / Paste menu.
  if (tgt.closest('textarea, input, .rename, #search, .editor-rich, select')) return;
  e.preventDefault();
  const row = tgt.closest('.row.folder');
  if (row && ui.view === 'folders') {
    folderMenu(folderById(row.dataset.id), e.clientX, e.clientY);
    return;
  }
  const card = tgt.closest('.note[data-id]');
  if (card) {
    noteMenu(card.dataset.id, e.clientX, e.clientY);
    return;
  }
  const trashed = tgt.closest('.note.trashed');
  if (trashed) {
    trashMenu(trashed.dataset.tid, e.clientX, e.clientY);
    return;
  }
  if (tgt.closest('#view')) backgroundMenu(e.clientX, e.clientY);
}

export function wireView() {
  // Toolbar buttons and code-block copy buttons must not steal focus / selection from the editor.
  view.addEventListener('mousedown', (e) => {
    if (e.target.closest && e.target.closest('.toolbar button, .cb-ui')) e.preventDefault();
  });
  view.addEventListener('click', onViewClick);
  view.addEventListener('change', onViewChange);
  view.addEventListener('input', onViewInput);
  view.addEventListener('keydown', onViewKeydown);
  view.addEventListener('scroll', () => closeMenu(), { passive: true });
  document.addEventListener('contextmenu', onContextMenu);
  document.addEventListener('mousedown', (e) => {
    if (menuOpen() && !$('#menu').contains(e.target)) closeMenu();
  }, true);

  $('#btn-back').addEventListener('click', back);
  $('#btn-search').addEventListener('click', openSearch);
  $('#btn-close-search').addEventListener('click', closeSearch);
  $('#btn-add').addEventListener('click', () => {
    if (ui.view === 'folders') newFolder();
    else newNote(ui.view === 'folder' ? ui.folderId : null);
  });
  $('#btn-trash').addEventListener('click', () => (ui.view === 'trash' ? back() : go('trash')));
  $('#btn-settings').addEventListener('click', () => (ui.view === 'settings' ? back() : go('settings')));
  $('#footer-info').addEventListener('click', (e) => {
    if (e.target.closest('.sync-err') && ui.view !== 'settings') go('settings');
  });
  $('#btn-empty-trash').addEventListener('click', (e) => {
    const btn = e.currentTarget;
    if (!btn.classList.contains('armed')) {
      btn.classList.add('armed');
      btn.textContent = t('btn.emptyConfirm');
      btn._t = setTimeout(() => disarm(btn), 3000);
      return;
    }
    disarm(btn);
    emptyTrash();
  });
  $('#title').addEventListener('dblclick', () => {
    if (ui.view === 'folder') startRename(ui.folderId);
  });

  // Images load after layout: re-check whether their note needs the bottom fade.
  view.addEventListener('load', (e) => {
    if (e.target.tagName !== 'IMG') return;
    const card = e.target.closest('.note');
    const md = card && !card.classList.contains('editing') && card.querySelector('.md');
    if (md) card.classList.toggle('clipped', md.scrollHeight > md.clientHeight + 2);
  }, true);
}
