// The theme gallery: a live preview tile per theme; clicking one applies it.

import { t } from '../i18n.js';
import { store } from '../state.js';
import { themePreview } from '../theme.js';
import { esc } from '../util.js';

const dark = window.matchMedia('(prefers-color-scheme: dark)');

const label = (name) => name.replace(/\.sntheme$/i, '');

function tile(name, data, { bundled = true } = {}) {
  const s = store.settings;
  const wantDark = s.theme === 'system' ? dark.matches : s.theme !== 'light';
  const p = themePreview(data, wantDark);
  if (!p) return '';
  const on = (s.colorTheme || '') === name;
  const cards = p.cards.map((c) => `<div class="tp-card" style="background-color:${c.bg};background-image:${c.grad};color:${c.text}">`
    + `<b style="color:${c.title}"></b><i></i><i></i></div>`).join('');
  return `<button class="theme-tile${on ? ' on' : ''}" data-theme-pick="${esc(name)}" title="${esc(name ? label(name) : t('set.colorTheme.builtin'))}">
    <div class="tp" style="background:${p.listBg}">
      <div class="tp-hdr" style="background:${p.hdrBg};color:${p.hdrText}"><b></b></div>${cards}
    </div>
    <span class="tp-name">${esc(name ? label(name) : t('set.colorTheme.builtin'))}${bundled ? '' : ` <em>${esc(t('themes.mine'))}</em>`}</span>
  </button>`;
}

export function viewThemes() {
  const themes = store.gallery || [];
  return `<div class="themes">
    <div class="theme-grid">
      ${tile('', null)}
      ${themes.map((x) => tile(x.name, x.data, { bundled: x.bundled })).join('')}
    </div>
    ${store.gallery ? '' : `<div class="hint-block">${esc(t('themes.loading'))}</div>`}
    <div class="set-group">
      <div class="set-row"><span class="lbl">${esc(t('themes.more'))}<span class="hint">${esc(t('themes.more.hint'))}</span></span>
        <button class="btn" data-act="downloadThemes"${store.downloadingThemes ? ' disabled' : ''}>${esc(t(store.downloadingThemes ? 'themes.downloading' : 'themes.download'))}</button></div>
      <div class="set-row"><span class="lbl">${esc(t('set.themesFolder'))}<span class="hint">${esc(t('set.themesFolder.hint'))}</span></span>
        <button class="btn" data-act="revealThemes">${esc(t('set.revealBtn'))}</button></div>
    </div>
    <div class="hint-block credit">${esc(t('themes.credit'))}</div>
  </div>`;
}
