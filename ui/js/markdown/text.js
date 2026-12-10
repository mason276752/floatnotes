// Plain-text views of a note: search, snippets, titles.

import { t } from '../i18n.js';
import { plainText } from './render.js';

const cache = new Map();

/** Readable plain text of a Markdown note (memoised; notes are re-searched on every keystroke). */
export function plain(text) {
  const key = String(text || '');
  let v = cache.get(key);
  if (v === undefined) {
    v = plainText(key);
    if (cache.size > 2000) cache.delete(cache.keys().next().value);
    cache.set(key, v);
  }
  return v;
}

export function titleOf(text) {
  const line = plain(text).split('\n').find((l) => l.trim()) || '';
  return line.replace(/^[☑☐•]\s*/, '').replace(/🖼/g, '').trim().slice(0, 80) || t('note.untitled');
}

/** Heuristic for plain-text pastes into the rich editor: is this Markdown source? */
export function looksLikeMarkdown(text) {
  return /^(#{1,6}\s|[-*+]\s|\d+[.)]\s|>\s?|```|~~~|\|.*\|\s*$)/m.test(text)
    || /\*\*[^*\n]+\*\*|`[^`\n]+`|\[[^\]\n]+\]\([^)\s]+\)|~~[^~\n]+~~/.test(text);
}
