// Markdown -> HTML, for the read-only preview and the rich editor alike, so a
// note looks the same before and while it is edited.
//
// markdown-it gives CommonMark + GFM tables / strikethrough / autolinks; plugins
// add ==mark== and footnotes; the rules below add task lists, code blocks with
// line numbers, a copy button and syntax highlighting, and links / images that
// are safe inside the panel.

import markdownit from '../../vendor/markdown-it.mjs';
import markPlugin from '../../vendor/markdown-it-mark.mjs';
import footnotePlugin from '../../vendor/markdown-it-footnote.mjs';
import hljs from '../../vendor/highlight.mjs';
import { t } from '../i18n.js';
import { esc, ICON } from '../util.js';

const md = markdownit({ html: false, linkify: true, breaks: true, typographer: false });
md.linkify.set({ fuzzyLink: false, fuzzyEmail: false });
md.use(markPlugin).use(footnotePlugin).use(taskLists);

// ---------------------------------------------------------------- task lists

/** "- [ ] x" / "- [x] x" list items become <li class="task" data-checked>. */
function taskLists(mdi) {
  mdi.core.ruler.push('floatnotes_tasks', (state) => {
    const toks = state.tokens;
    for (let i = 2; i < toks.length; i += 1) {
      const inline = toks[i];
      if (inline.type !== 'inline' || toks[i - 1].type !== 'paragraph_open' || toks[i - 2].type !== 'list_item_open') continue;
      const m = /^\[([ xX])\](?:[  ]|$)/.exec(inline.content);
      if (!m) continue;
      const li = toks[i - 2];
      li.attrJoin('class', 'task');
      li.attrSet('data-checked', m[1] === ' ' ? 'false' : 'true');
      if (!state.env.editable && li.map) li.attrSet('data-line', String(li.map[0]));
      const first = inline.children[0];
      if (first && first.type === 'text') first.content = first.content.replace(/^\[[ xX]\][  ]?/, '');
    }
  });
}

// ---------------------------------------------------------------- links & images

// The panel never navigates: links carry data-href and Rust opens them in the browser.
md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
  const tok = tokens[idx];
  const href = tok.attrGet('href') || '';
  tok.attrs = (tok.attrs || []).filter(([k]) => k !== 'href');
  tok.attrSet('data-href', href);
  if (!tok.attrGet('title')) tok.attrSet('title', href);
  return self.renderToken(tokens, idx, options);
};

const defaultImage = md.renderer.rules.image;
md.renderer.rules.image = (tokens, idx, options, env, self) => {
  const tok = tokens[idx];
  const src = tok.attrGet('src') || '';
  // Only our own stored images and https images; anything else stays as text.
  if (!/^img\/[\w.-]+$/.test(src) && !/^https:\/\//i.test(src)) return esc(`![${tok.content}](${src})`);
  tok.attrSet('data-src', src);
  tok.attrSet('loading', 'lazy');
  tok.attrSet('draggable', 'false');
  return defaultImage(tokens, idx, options, env, self);
};

// ---------------------------------------------------------------- footnotes

const fnLabel = (tok) => (tok.meta.label !== undefined ? tok.meta.label : String(tok.meta.id + 1));
md.renderer.rules.footnote_ref = (tokens, idx, options, env) => {
  const tok = tokens[idx];
  return `<sup class="fn-ref" data-fn="${esc(fnLabel(tok))}"${env.editable ? ' contenteditable="false"' : ''}>${tok.meta.id + 1}</sup>`;
};
md.renderer.rules.footnote_block_open = () => '<section class="footnotes"><ol>';
md.renderer.rules.footnote_block_close = () => '</ol></section>';
md.renderer.rules.footnote_open = (tokens, idx) => `<li data-fn="${esc(fnLabel(tokens[idx]))}">`;
md.renderer.rules.footnote_close = () => '</li>';
md.renderer.rules.footnote_anchor = () => '';

// ---------------------------------------------------------------- code blocks

const highlightCache = new Map();

function highlight(code, lang) {
  const key = `${lang}\u0000${code}`;
  if (highlightCache.has(key)) return highlightCache.get(key);
  let html = null;
  try {
    if (lang && hljs.getLanguage(lang)) {
      html = hljs.highlight(code, { language: lang, ignoreIllegals: true }).value;
    } else if (!lang && code.length < 20000) {
      const auto = hljs.highlightAuto(code);
      if (auto.relevance >= 5) html = auto.value;
    }
  } catch {
    html = null;
  }
  if (html === null) html = esc(code);
  if (highlightCache.size > 300) highlightCache.delete(highlightCache.keys().next().value);
  highlightCache.set(key, html);
  return html;
}

/**
 * Line numbers: an invisible copy of the code, one <div> per line, laid over the
 * <pre> (see code.css) so each number sits beside the first row of its line even
 * when the line wraps. It lives in the non-editable .cb-ui, so copying, the
 * editor and the Markdown serializer never see it.
 */
export function lineNumbersHtml(lines) {
  return lines.map((line) => `<div>${esc(line)}</div>`).join('');
}

const digits = (lines) => String(lines.length).length;

/**
 * A code block: line numbers, and a copy button that shows on hover. The
 * language is kept in data-lang (for the Markdown fence) and used for highlighting.
 */
export function codeBlockHtml(code, lang, editable) {
  // Line breaks as &#10; when editable, so toHtml's whitespace trimming can't eat
  // blank lines at either end.
  const text = editable ? esc(code).replace(/\n/g, '&#10;') : highlight(code, lang);
  // A final line break doesn't show a line of its own: give an empty code block,
  // or one ending in a blank line, a <br> so every line shows (and gets a number).
  const body = text + (code === '' || code.endsWith('\n') ? '<br>' : '');
  const lines = code.split('\n');
  return `<div class="codeblock"${lang ? ` data-lang="${esc(lang)}"` : ''} style="--ln-digits:${digits(lines)}">`
    + `<div class="cb-ui" contenteditable="false">`
    + `<button class="cb-copy" title="${esc(t('code.copy'))}" tabindex="-1">${ICON.copy}</button>`
    + `<div class="cb-lines" aria-hidden="true">${lineNumbersHtml(lines)}</div></div>`
    + `<pre><code class="hljs${lang ? ` language-${esc(lang)}` : ''}">${body}</code></pre></div>`;
}

/** Re-number a code block edited in place; `text` comes from preText(), which already drops the final break. */
export function syncLineNumbers(block, text) {
  const ghost = block.querySelector('.cb-lines');
  if (!ghost || ghost._text === text) return;
  const lines = text.split('\n');
  ghost.innerHTML = lineNumbersHtml(lines);
  ghost._text = text;
  block.style.setProperty('--ln-digits', String(digits(lines)));
}

md.renderer.rules.fence = (tokens, idx, options, env) => {
  const tok = tokens[idx];
  const lang = (tok.info || '').trim().split(/\s+/)[0] || '';
  return codeBlockHtml(tok.content.replace(/\n$/, ''), lang, env.editable);
};
md.renderer.rules.code_block = (tokens, idx, options, env) => codeBlockHtml(tokens[idx].content.replace(/\n$/, ''), '', env.editable);

// ---------------------------------------------------------------- entry points

/**
 * Render Markdown. With `editable`, the HTML is shaped for contenteditable:
 * no whitespace between tags, empty blocks get a <br> so the caret can enter
 * them, and (unless `trailing: false`) a plain paragraph is kept at the end so
 * the caret can always leave a list, quote, table or code block.
 */
export function toHtml(src, { editable = false, trailing = true } = {}) {
  let html = md.render(String(src || ''), { editable });
  if (!editable) return html;
  html = html.replace(/>\n/g, '>').replace(/\n</g, '<');
  html = html.replace(/<(li|h[1-6]|td|th|p)([^>]*)><\/\1>/g, '<$1$2><br></$1>');
  html = html.replace(/<blockquote><\/blockquote>/g, '<blockquote><p><br></p></blockquote>');
  if (!html) return '<p><br></p>';
  if (trailing && !/<\/p>$/.test(html)) html += '<p><br></p>';
  return html;
}

export function tokenize(src) {
  return md.parse(String(src || ''), {});
}

function inlinePlain(children) {
  let s = '';
  for (const c of children || []) {
    if (c.type === 'text' || c.type === 'code_inline') s += c.content;
    else if (c.type === 'softbreak' || c.type === 'hardbreak') s += '\n';
    else if (c.type === 'image') s += '🖼';
    else if (c.type === 'footnote_ref') s += `[${c.meta.id + 1}]`;
  }
  return s;
}

/** Markdown -> readable plain text (search, snippets, titles, trash). */
export function plainText(src) {
  let out = '';
  let cells = 0;
  for (const tok of tokenize(src)) {
    switch (tok.type) {
      case 'inline': out += inlinePlain(tok.children); break;
      case 'paragraph_close': case 'heading_close': out += '\n'; break;
      case 'list_item_open': {
        const checked = tok.attrGet('data-checked');
        out += checked === 'true' ? '☑ ' : checked === 'false' ? '☐ ' : '• ';
        break;
      }
      case 'fence': case 'code_block': out += `${tok.content}`; break;
      case 'hr': out += '—\n'; break;
      case 'tr_open': cells = 0; break;
      case 'th_open': case 'td_open': out += cells++ ? ' | ' : ''; break;
      case 'tr_close': out += '\n'; break;
      default: break;
    }
  }
  return out.replace(/[ \t]+\n/g, '\n').replace(/\n{3,}/g, '\n\n').trim();
}
