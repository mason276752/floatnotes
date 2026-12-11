// Entry point: wires the UI and answers messages from Rust.

import { commitRename, newNote } from './actions.js';
import { on, send } from './bridge.js';
import { commitEdit } from './editor/editor.js';
import { t } from './i18n.js';
import { wireDragAndDrop } from './interactions/dnd.js';
import { wireGrip } from './interactions/grip.js';
import { wireKeyboard } from './interactions/keyboard.js';
import { wireSwipe } from './interactions/swipe.js';
import { flushSecretInput, flushAll, wireView } from './interactions/view.js';
import { toHtml } from './markdown/render.js';
import { domToMarkdown } from './markdown/serialize.js';
import { plain } from './markdown/text.js';
import { applySettings, errorText } from './prefs.js';
import { go, render, renderFooter } from './render.js';
import { flush, forceFlush, normalize, seed, store, ui } from './state.js';
import { mergeDocs, onSyncRemote, showSyncStatus, syncErrorText } from './sync.js';
import { closeMenu } from './ui/menu.js';
import { hideToast, toast } from './ui/toast.js';

const view = document.getElementById('view');

on('init', (msg) => {
  const incoming = msg.settings || {};
  store.settings = { ...store.settings, ...incoming, sync: { ...store.settings.sync, ...(incoming.sync || {}) } };
  store.secretSaved = !!msg.secretSaved;
  store.meta = { version: msg.version || '', dataDir: msg.dataDir || '' };
  if (msg.theme) setTheme(msg.theme);
  applySettings();
  const loaded = normalize(msg.data);
  store.data = loaded || seed();
  store.booted = true;
  if (!loaded) forceFlush();
  render();
  if (msg.hotkeyError) toast(errorText(msg.hotkeyError));
});

on('shown', (msg) => {
  const active = document.activeElement;
  if (msg.focused && !(active && active.closest && active.closest('textarea, input, [contenteditable="true"]'))) {
    view.focus({ preventScroll: true });
  }
});

on('hidden', () => {
  closeMenu();
  hideToast();
  ui.recording = false;
  if (ui.editing) commitEdit();
  if (ui.renaming) commitRename();
  flushSecretInput();
  flush();
  if (store.pendingRender) render();
});

on('settings', (msg) => {
  store.settings = { ...store.settings, ...(msg.settings || {}) };
  if (typeof msg.secretSaved === 'boolean') store.secretSaved = msg.secretSaved;
  applySettings();
  // Don't re-render the settings page under a field that is being typed in.
  const active = document.activeElement;
  const typing = active && view.contains(active) && active.matches('input, select');
  if (ui.view === 'settings' && !typing) render();
  renderFooter();
  if (msg.error) toast(errorText(msg.error));
});

on('syncStatus', (msg) => {
  store.syncStatus = { state: msg.state || 'idle', lastSync: msg.lastSync ?? null, code: msg.code || null, detail: msg.detail || null };
  showSyncStatus();
});

function setTheme(msg) {
  if (msg.data !== undefined) store.theme = { name: msg.name || '', data: msg.data || null };
  if (Array.isArray(msg.themes)) store.themes = msg.themes;
}

// The active theme changed (picked, installed, or its file was edited).
on('theme', (msg) => {
  setTheme(msg);
  applySettings();
  if (ui.view === 'settings' || ui.view === 'themes') render();
});

on('themes', (msg) => {
  if (msg.gallery) {
    store.gallery = msg.themes;
    store.downloadingThemes = false;
    store.themes = msg.themes.map(({ name, bundled }) => ({ name, bundled }));
  } else {
    setTheme(msg);
  }
  if (ui.view === 'settings' || ui.view === 'themes') render();
});

on('themesDownloaded', (msg) => {
  const n = (msg.added || []).length;
  toast(n ? t('toast.themesDownloaded', { n }) : t('toast.themesUpToDate'));
});

on('themeInstalled', (msg) => toast(t('toast.themeInstalled', { name: (msg.name || '').replace(/\.sntheme$/i, '') })));

on('syncRemote', onSyncRemote);

on('syncTest', (msg) => {
  if (msg.ok) toast(msg.found ? t('set.sync.test.ok') : t('set.sync.test.okEmpty'));
  else toast(t('set.sync.test.fail', { msg: syncErrorText(msg.code, msg.detail) }));
});

on('imagesUpdated', () => {
  if (ui.editing || ui.renaming) store.pendingRender = true;
  else render();
});

on('command', (msg) => {
  if (msg.name === 'newNote') newNote(ui.view === 'folder' ? ui.folderId : null);
  else if (msg.name === 'settings' && ui.view !== 'settings') go('settings');
});

on('exported', () => toast(t('toast.exported')));

on('flushAndQuit', () => {
  flushAll();
  send('quit');
});

on('error', (msg) => {
  if (msg.code === 'themesDownload' && store.downloadingThemes) {
    store.downloadingThemes = false;
    if (ui.view === 'themes') render();
  }
  toast(errorText(msg));
});

wireView();
wireKeyboard();
wireDragAndDrop();
wireGrip();
wireSwipe();

// Pure functions exposed for the end-to-end checks.
window.FN_TEST = { toHtml, domToMarkdown, mergeDocs, normalize, plain, getData: () => store.data };

applySettings();
send('ready');
