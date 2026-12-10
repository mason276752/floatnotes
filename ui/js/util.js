// Small shared helpers: DOM lookups, escaping, ids, icons.

export const $ = (sel, el = document) => el.querySelector(sel);
export const $$ = (sel, el = document) => Array.from(el.querySelectorAll(sel));

const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
export const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ESC[c]);

export const uid = () => Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
export const now = () => Date.now();
export const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

// Layout constants; keep in sync with css/base.css (--pad, --grip) and src/main.rs.
export const PAD = 16;
export const GRIP = 18;
export const MIN_W = 260;
export const MAX_W = 640;

export const COLORS = ['red', 'orange', 'yellow', 'green', 'blue', 'purple', 'pink', 'gray'];
export const colorVar = (c) => (c ? `var(--c-${c})` : '');

const svg = (d) => `<svg viewBox="0 0 24 24">${d}</svg>`;

export const ICON = {
  folder: '<svg class="ico" viewBox="0 0 24 24"><path d="M3.5 6.5a1.5 1.5 0 0 1 1.5-1.5h4.2l2 2.2H19a1.5 1.5 0 0 1 1.5 1.5v9.3A1.5 1.5 0 0 1 19 19.5H5a1.5 1.5 0 0 1-1.5-1.5z"/></svg>',
  restore: svg('<path d="M4 12a8 8 0 1 0 2.4-5.7M4 4v4.5h4.5"/>'),
  close: svg('<path d="M6 6l12 12M18 6L6 18"/>'),
  note: svg('<path d="M6 3.5h8.5L19 8v12.5H6z"/><path d="M14 3.5V8.5h5M9 12.5h7M9 16h5"/>'),
  search: svg('<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5l5 5"/>'),
  trashBig: svg('<path d="M4.5 7h15M9.5 7V4.8h5V7M6.5 7l.9 12.2h9.2L17.5 7M10.2 10.5v5.5M13.8 10.5v5.5"/>'),
  heading: svg('<path d="M6 5v14M18 5v14M6 12h12"/>'),
  bold: svg('<path d="M7 5h6a3.5 3.5 0 0 1 0 7H7zM7 12h7a3.5 3.5 0 0 1 0 7H7z"/>'),
  italic: svg('<path d="M14 5h-4M14 19h-4M14.5 5l-5 14"/>'),
  strike: svg('<path d="M5 12h14M16 7.5C15.4 6 13.9 5 12 5c-2.5 0-4 1.3-4 3 0 3.5 8 2.5 8 7 0 1.9-1.8 3.5-4 3.5-2.2 0-3.7-1-4.3-2.6"/>'),
  code: svg('<path d="M9 7l-5 5 5 5M15 7l5 5-5 5"/>'),
  codeblock: svg('<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><path d="M10.5 10l-2.5 2.5 2.5 2.5M13.5 10l2.5 2.5-2.5 2.5"/>'),
  list: svg('<path d="M9 6h11M9 12h11M9 18h11"/><circle cx="4.5" cy="6" r="1"/><circle cx="4.5" cy="12" r="1"/><circle cx="4.5" cy="18" r="1"/>'),
  task: svg('<rect x="3.5" y="4" width="7" height="7" rx="1.5"/><path d="M5.2 7.6l1.4 1.4 2.4-2.6M14 7.5h6.5M3.5 13h7v7h-7zM14 16.5h6.5"/>'),
  quote: svg('<path d="M5 7h5v5H7l-2 4M14 7h5v5h-3l-2 4"/>'),
  table: svg('<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="M3.5 10h17M3.5 14.5h17M10 5v14"/>'),
  check: svg('<path d="M5 12.5l4.5 4.5L19 7.5"/>'),
  copy: svg('<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6a1.5 1.5 0 0 0-1.5-1.5H6A1.5 1.5 0 0 0 4.5 6v8A1.5 1.5 0 0 0 6 15.5h2.5"/>'),
};

const KEY_LABELS = {
  Space: 'Space', Backquote: '`', Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']',
  Backslash: '\\', Semicolon: ';', Quote: "'", Comma: ',', Period: '.', Slash: '/',
  ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→', Enter: '↩', Tab: '⇥',
};

/** "Control+Alt+KeyN" -> "⌃⌥N" */
export function hotkeyLabel(spec) {
  if (!spec) return '';
  return spec.split('+').map((p) => {
    switch (p.toLowerCase()) {
      case 'control': case 'ctrl': return '⌃';
      case 'alt': case 'option': return '⌥';
      case 'shift': return '⇧';
      case 'super': case 'cmd': case 'command': case 'meta': return '⌘';
      default: {
        const k = p.replace(/^Key|^Digit/, '');
        return KEY_LABELS[k] || k;
      }
    }
  }).join('');
}

export function deepEqual(a, b) {
  if (a === b) return true;
  if (typeof a !== typeof b || a === null || b === null || typeof a !== 'object') return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  if (Array.isArray(a)) return a.length === b.length && a.every((x, i) => deepEqual(x, b[i]));
  const ka = Object.keys(a);
  const kb = Object.keys(b);
  return ka.length === kb.length && ka.every((k) => Object.prototype.hasOwnProperty.call(b, k) && deepEqual(a[k], b[k]));
}
