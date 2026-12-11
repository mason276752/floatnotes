// Settings: applying them to the page and sending changes to Rust (which
// persists them, re-registers the shortcut, moves the panel, etc.).

import { send } from './bridge.js';
import { setLanguage, t } from './i18n.js';
import { render } from './render.js';
import { forceFlush, seed, store, ui } from './state.js';
import { applyTheme } from './theme.js';
import { $ } from './util.js';

const dark = window.matchMedia('(prefers-color-scheme: dark)');

export function applySettings() {
  const s = store.settings;
  const body = document.body;
  const wantDark = s.theme === 'system' ? dark.matches : s.theme !== 'light';
  // A SideNotes theme may be made for one appearance only, or insist on one.
  const isDark = applyTheme(store.theme.data, wantDark);
  body.classList.toggle('theme-dark', isDark);
  body.classList.toggle('theme-light', !isDark);
  body.classList.toggle('side-left', s.side === 'left');
  body.classList.toggle('side-right', s.side !== 'left');
  for (const size of ['s', 'm', 'l']) body.classList.toggle(`fs-${size}`, s.fontSize === size);
  setLanguage(s.language);
  applyStaticText();
}

function applyStaticText() {
  document.documentElement.lang = store.settings.language;
  $('#btn-back').title = t('tip.back');
  $('#btn-search').title = t('tip.search');
  $('#btn-close-search').title = t('tip.closeSearch');
  $('#btn-trash').title = t('tip.trash');
  $('#btn-settings').title = t('tip.settings');
  $('#grip').title = t('tip.grip');
  $('#search').placeholder = t('search.placeholder');
  $('#drop-hint div').textContent = t('drop.hint');
}

export function setSetting(key, value) {
  const prevLang = store.settings.language;
  store.settings = { ...store.settings, [key]: value };
  applySettings();
  if (key === 'language' && value !== prevLang && store.data.pristine && store.booted) {
    // Nothing written yet: show the welcome notes in the new language.
    store.data = seed();
    forceFlush();
  }
  send('settings', { settings: store.settings });
  if (ui.view === 'settings' || key === 'language') render();
}

/** Several sync settings at once (e.g. turning sync on with a provider). */
export function setSyncFields(fields) {
  store.settings = { ...store.settings, sync: { ...store.settings.sync, ...fields } };
  send('settings', { settings: store.settings });
  if (ui.view === 'settings') render();
}

export function setSync(key, value, rerender = false) {
  store.settings = { ...store.settings, sync: { ...store.settings.sync, [key]: value } };
  send('settings', { settings: store.settings });
  if (rerender && ui.view === 'settings') render();
}

dark.addEventListener('change', () => {
  if (store.settings.theme === 'system') applySettings();
});

export function errorText(err) {
  if (!err) return t('err.generic');
  return t(`err.${err.code}`, { detail: err.detail || '', key: err.key || '' });
}
