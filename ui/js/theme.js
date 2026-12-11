// SideNotes themes (*.sntheme): JSON described by
// https://www.apptorium.com/schemas/sntheme.json, turned into CSS custom
// properties and a few rules on body.sn (see css/base.css and css/notes.css
// for what they feed).
//
//   { "any": {...}, "light": {...}, "dark": {...} }   light / dark inherit from any
//   folders.header / folder.header   the header pill (folder list / one folder)
//   folders.list                     the folder list card; cleanFolderColor
//   folder.notes.clean               every note; colors[0..5] inherit from it
//   search.searchField               the search field
//
// A SideNotes note color is a slot (0-5) whose look the theme decides; the
// first six FloatNotes colors map onto those slots in order. Pink and gray have
// no slot and are tinted from the theme's plain note instead.
//
// Every value is validated (hex colors, clamped numbers, fixed keywords), so a
// theme file can't inject arbitrary CSS.

import { COLORS } from './util.js';

export const SLOTS = COLORS.slice(0, 6);

const HEX = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const color = (v) => (typeof v === 'string' && HEX.test(v.trim()) ? v.trim() : null);
const isObj = (v) => !!v && typeof v === 'object' && !Array.isArray(v);
const num = (v, lo, hi) => (Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : 0);

/** Deep merge; arrays merge item by item (light.folder.notes.colors over any's). */
export function merge(base, over) {
  if (Array.isArray(base) && Array.isArray(over)) {
    return Array.from({ length: Math.max(base.length, over.length) }, (_, i) => merge(base[i], over[i]));
  }
  if (!isObj(base) || !isObj(over)) return over === undefined ? base : over;
  const out = { ...base };
  for (const [k, v] of Object.entries(over)) out[k] = merge(base[k], v);
  return out;
}

/**
 * The appearance section to use and whether it is dark. `wantDark` is the
 * user's light / dark / system choice; a theme made for one appearance only,
 * or one that sets systemAppearance, wins over it.
 */
export function resolveTheme(theme, wantDark) {
  if (!isObj(theme)) return null;
  const any = isObj(theme.any) ? theme.any : {};
  const section = (dark) => (isObj(theme[dark ? 'dark' : 'light']) ? theme[dark ? 'dark' : 'light'] : null);
  let dark = wantDark;
  if (!section(dark) && section(!dark)) dark = !dark;
  let sec = merge(any, section(dark) || {});
  const forced = sec.systemAppearance;
  if ((forced === 'dark' || forced === 'light') && (forced === 'dark') !== dark) {
    dark = forced === 'dark';
    sec = merge(any, section(dark) || section(!dark) || {});
  }
  return { dark, sec };
}

/** Relative luminance of a hex color (alpha ignored), 0..1. */
function luminance(hex) {
  let h = hex.slice(1);
  if (h.length <= 4) h = [...h.slice(0, 3)].map((c) => c + c).join('');
  const lin = (i) => {
    const c = parseInt(h.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(0) + 0.7152 * lin(2) + 0.0722 * lin(4);
}

/** A title in the card's own hue: dark on a light card, light on a dark one. */
const titleFor = (bg) => `hsl(from ${bg} h s ${luminance(bg) > 0.4 ? '30%' : '78%'})`;

function gradient(a) {
  const g = isObj(a.backgroundGradient) ? a.backgroundGradient : null;
  const start = g && color(g.start);
  const end = g && color(g.end);
  return start && end ? `linear-gradient(${start}, ${end})` : null;
}

// Markdown styles a note appearance can set (textAppearance objects).
const TEXT = {
  header: ['h1', 'h2', 'h3', 'h4', 'h5', 'h6', '> p:first-child::first-line'],
  quote: ['blockquote'],
  italic: ['em'],
  bold: ['strong'],
  boldItalic: ['strong em', 'em strong'],
  strikethrough: ['del'],
  mark: ['mark'],
  code: [':not(pre) > code'],
};

function textDecls(t, withColor) {
  const flag = (v, on, off) => (v === true ? on : v === false ? off : null);
  return {
    color: withColor ? color(t.textColor) : null,
    background: color(t.backgroundColor),
    'font-weight': flag(t.isBold, '700', '400'),
    'font-style': flag(t.isItalic, 'italic', 'normal'),
    'text-decoration': flag(t.isStrikethrough, 'line-through', 'none'),
    'font-family': t.isMonospaced === true ? 'var(--mono)' : null,
  };
}

/** The CSS for a resolved appearance section. */
export function themeCss(sec) {
  const out = [];
  const rule = (sel, decls) => {
    const d = Object.entries(decls).filter(([, v]) => v != null);
    if (d.length) out.push(`${sel} { ${d.map(([k, v]) => `${k}: ${v}`).join('; ')}; }`);
  };
  const folders = isObj(sec.folders) ? sec.folders : {};
  const folder = isObj(sec.folder) ? sec.folder : {};
  const notes = isObj(folder.notes) ? folder.notes : {};
  const clean = isObj(notes.clean) ? notes.clean : {};

  // Header pill (and the footer / section pills that share its color).
  const header = (h) => (isObj(h) ? {
    '--hdr-bg': color(h.backgroundColor), '--hdr-text': color(h.textColor), '--hdr-btn': color(h.buttonColor),
  } : {});
  rule('body.sn[data-view="folders"]', header(folders.header));
  rule('body.sn:not([data-view="folders"])', header(folder.header));
  rule('body.sn #header .icon-btn', { color: 'var(--hdr-btn)' });

  const list = isObj(folders.list) ? folders.list : {};
  const slotColors = {};
  (Array.isArray(notes.colors) ? notes.colors : []).slice(0, SLOTS.length).forEach((c, i) => {
    const a = merge(clean, isObj(c) ? c : {});
    slotColors[`--c-${SLOTS[i]}`] = color(a.barColor) || color(a.backgroundColor) || color(a.backgroundGradient?.start);
  });
  rule('body.sn', {
    '--card-bg': color(list.backgroundColor),
    '--list-text': color(list.textColor),
    '--list-dim': color(list.secondaryTextColor),
    '--folder-ico': color(folders.cleanFolderColor),
    '--accent': color(sec.accentColor),
    // The plain note, which every note starts from.
    '--note-bg': color(clean.backgroundColor) || color(clean.backgroundGradient?.start),
    '--note-text': color(clean.textColor),
    '--note-dim': color(clean.secondaryTextColor),
    '--note-faint': color(clean.tertiaryTextColor),
    '--note-link': color(clean.linkColor),
    '--note-btn': color(clean.buttonColor),
    '--note-title': isObj(clean.header) ? color(clean.header.textColor) : null,
    // Swatches and folder icons show the theme's slot colors.
    ...slotColors,
  });

  // Search field.
  const field = isObj(sec.search) && isObj(sec.search.searchField) ? sec.search.searchField : {};
  const sh = isObj(field.shadow) ? field.shadow : null;
  const shColor = sh && (color(sh.color) || color(sh.backgroundColor));
  rule('body.sn #search-wrap', {
    background: color(field.backgroundColor),
    // AppKit's y axis points up.
    'box-shadow': shColor ? `${num(sh.offsetX, -100, 100)}px ${-num(sh.offsetY, -100, 100)}px ${num(sh.blurRadius, 0, 100)}px ${shColor}` : null,
  });
  rule('body.sn #search', { color: color(field.textColor) });

  const noteRules = (scope, a, slot) => {
    const bg = color(a.backgroundColor) || color(a.backgroundGradient?.start);
    const headerColor = isObj(a.header) ? color(a.header.textColor) : null;
    rule(scope, slot ? {
      '--n-bg': bg,
      '--n-grad': gradient(a) || 'none',
      '--n-text': color(a.textColor),
      '--n-dim': color(a.secondaryTextColor),
      '--n-faint': color(a.tertiaryTextColor),
      '--n-link': color(a.linkColor),
      '--n-btn': color(a.buttonColor),
      '--n-title': headerColor || (bg ? titleFor(bg) : null),
    } : { '--n-grad': gradient(a) });
    for (const [key, subs] of Object.entries(TEXT)) {
      if (isObj(a[key])) rule(subs.map((s) => `${scope} .md ${s}`).join(', '), textDecls(a[key], key !== 'header'));
    }
    if (isObj(a.codeBlock)) {
      rule(`${scope} .md .codeblock`, { '--cb-bg': color(a.codeBlock.backgroundColor), '--hl-text': color(a.codeBlock.textColor) });
    }
    if (isObj(a.checkMark)) {
      const m = a.checkMark;
      rule(scope, {
        '--chk-bg': color(m.backgroundColor),
        '--chk-border': color(m.borderColor),
        '--chk-mark': color(m.checkMarkColor),
        '--chk-done-bg': color(m.doneBackgroundColor),
        '--chk-done-border': color(m.doneBorderColor),
      });
    }
  };
  noteRules('body.sn .note', clean, false);
  // Pink and gray: tinted from the plain note, without its gradient.
  rule('body.sn .note[data-color]', { '--n-grad': 'none' });
  (Array.isArray(notes.colors) ? notes.colors : []).slice(0, SLOTS.length).forEach((c, i) => {
    noteRules(`body.sn .note[data-color="${SLOTS[i]}"]`, merge(clean, isObj(c) ? c : {}), true);
  });
  return out.join('\n');
}

// The built-in look's colors (css/base.css), for its preview tile.
const BUILTIN = {
  dark: { hdrBg: '#3a3e41', hdrText: '#e8e9ea', listBg: '#2b2f32', noteBg: '#34383b', text: '#e8e9ea', tint: 24, titleL: '76%' },
  light: { hdrBg: '#f2f2f3', hdrText: '#1e2124', listBg: '#ffffff', noteBg: '#f5f5f6', text: '#1e2124', tint: 30, titleL: '31%' },
};
const BUILTIN_HUES = { red: '#ff5f57', yellow: '#ffd60a', blue: '#0a84ff' };

/**
 * Colors for a theme's preview tile, as the panel would show it for the given
 * appearance: { dark, hdrBg, hdrText, listBg, cards: [{ bg, grad, text, title }] }
 * (a plain note, then the first three color slots). theme = null: built-in.
 * Every value is a validated color or a CSS function of one.
 */
export function themePreview(theme, wantDark) {
  if (!theme) {
    const b = BUILTIN[wantDark ? 'dark' : 'light'];
    const tinted = (hue) => ({
      bg: `color-mix(in srgb, ${hue} ${b.tint}%, ${b.noteBg})`, grad: 'none', text: b.text, title: `hsl(from ${hue} h s ${b.titleL})`,
    });
    return {
      dark: wantDark, hdrBg: b.hdrBg, hdrText: b.hdrText, listBg: b.listBg,
      cards: [{ bg: b.noteBg, grad: 'none', text: b.text, title: b.text }, ...Object.values(BUILTIN_HUES).map(tinted)],
    };
  }
  const resolved = resolveTheme(theme, wantDark);
  if (!resolved) return null;
  const { dark, sec } = resolved;
  const b = BUILTIN[dark ? 'dark' : 'light'];
  const folder = isObj(sec.folder) ? sec.folder : {};
  const hdr = isObj(folder.header) ? folder.header : {};
  const list = isObj(sec.folders) && isObj(sec.folders.list) ? sec.folders.list : {};
  const notes = isObj(folder.notes) ? folder.notes : {};
  const clean = isObj(notes.clean) ? notes.clean : {};
  const card = (a, slot) => {
    const bg = color(a.backgroundColor) || color(a.backgroundGradient?.start) || b.noteBg;
    const text = color(a.textColor) || b.text;
    const header = isObj(a.header) ? color(a.header.textColor) : null;
    return { bg, grad: gradient(a) || 'none', text, title: header || (slot ? titleFor(bg) : text) };
  };
  const slots = (Array.isArray(notes.colors) ? notes.colors : []).slice(0, 3).map((c) => card(merge(clean, isObj(c) ? c : {}), true));
  return {
    dark,
    hdrBg: color(hdr.backgroundColor) || b.hdrBg,
    hdrText: color(hdr.textColor) || b.hdrText,
    listBg: color(list.backgroundColor) || b.listBg,
    cards: [card(clean, false), ...slots],
  };
}

let styleEl = null;

/** Apply a theme (or none); returns whether the panel should look dark. */
export function applyTheme(theme, wantDark) {
  const resolved = resolveTheme(theme, wantDark);
  document.body.classList.toggle('sn', !!resolved);
  if (!styleEl) {
    styleEl = document.createElement('style');
    styleEl.id = 'sn-theme';
    document.head.appendChild(styleEl);
  }
  styleEl.textContent = resolved ? themeCss(resolved.sec) : '';
  return resolved ? resolved.dark : wantDark;
}
