// Building blocks shared by the views (all return HTML strings).

import { language, t } from '../i18n.js';
import { toHtml } from '../markdown/render.js';
import { plain } from '../markdown/text.js';
import { ui } from '../state.js';
import { colorVar, esc, ICON, now } from '../util.js';

export function ago(ts) {
  const s = (now() - ts) / 1000;
  if (s < 45) return t('time.now');
  if (s < 3600) return t('time.m', { n: Math.max(1, Math.round(s / 60)) });
  if (s < 86400) return t('time.h', { n: Math.round(s / 3600) });
  if (s < 86400 * 7) return t('time.d', { n: Math.round(s / 86400) });
  return new Date(ts).toLocaleDateString(language(), { month: 'short', day: 'numeric', year: 'numeric' });
}

export const folderIcon = (f) => (f.color
  ? ICON.folder.replace('class="ico"', `class="ico colored" style="--fc:${colorVar(f.color)}"`)
  : ICON.folder);

export function emptyState(icon, title, bodyHtml, hint = '') {
  return `<div class="empty">${icon}<b>${esc(title)}</b>${bodyHtml}${hint ? `<small>${esc(hint)}</small>` : ''}</div>`;
}

export function noteCard(n, opts = {}) {
  const editing = ui.editing === n.id;
  const color = n.color ? ` data-color="${n.color}"` : '';
  const body = opts.snippet ? `<div class="snippet">${opts.snippet}</div>` : `<div class="md">${toHtml(n.text)}</div>`;
  const meta = opts.folder
    ? `<div class="meta"><span class="tag" style="--fc:${colorVar(opts.folder.color) || 'var(--text-faint)'}"><i></i>${esc(opts.folder.name)}</span><span>${esc(ago(n.updated))}</span></div>`
    : '';
  return `<div class="note${opts.result ? ' result' : ''}" data-id="${n.id}" data-kind="note" data-nav${color} draggable="${editing || opts.noDrag ? 'false' : 'true'}" title="${esc(t('note.edited', { ago: ago(n.updated) }))}">
    <div class="body">${body}</div>${meta}
  </div>`;
}

export const termsOf = (q) => q.toLowerCase().split(/\s+/).filter(Boolean);

/** A plain-text excerpt around the first search term, with matches marked. */
export function snippet(text, terms, max = 220) {
  const flat = plain(text);
  const lower = flat.toLowerCase();
  let start = 0;
  if (terms.length) {
    const hit = lower.indexOf(terms[0]);
    if (hit > 60) start = flat.lastIndexOf('\n', hit) + 1 || hit - 40;
    if (hit - start > 80) start = hit - 40;
  }
  let html = esc(flat.slice(start, start + max));
  for (const term of terms) {
    const re = new RegExp(esc(term).replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gi');
    html = html.replace(re, (x) => `<mark>${x}</mark>`);
  }
  return (start > 0 ? '…' : '') + html + (start + max < flat.length ? '…' : '');
}
