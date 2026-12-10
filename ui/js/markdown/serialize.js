// DOM -> Markdown: the rich editor's content (or HTML pasted from elsewhere)
// back to the Markdown we store. Handles everything markdown/render.js
// produces: paragraphs with line breaks, headings, nested and task lists,
// quotes, code blocks, tables, rules, images, links, footnotes, inline marks.
//
// Literal text is escaped so that typing "*", "#", "1." … in the rich editor
// never turns into formatting after a save and reload.

const BLOCK_TAGS = new Set(['DIV', 'P', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'UL', 'OL', 'LI', 'BLOCKQUOTE', 'PRE',
  'HR', 'TABLE', 'THEAD', 'TBODY', 'TFOOT', 'TR', 'TD', 'TH', 'SECTION', 'ARTICLE', 'HEADER', 'FOOTER', 'NAV', 'ASIDE',
  'FIGURE', 'FIGCAPTION', 'DL', 'DT', 'DD', 'ADDRESS', 'MAIN', 'DETAILS', 'SUMMARY']);
const SKIP_TAGS = new Set(['SCRIPT', 'STYLE', 'TEMPLATE', 'BUTTON', 'SELECT', 'TEXTAREA', 'META', 'LINK', 'TITLE',
  'NOSCRIPT', 'IFRAME', 'OBJECT', 'SVG', 'CANVAS']);
const isBlock = (n) => n.nodeType === 1 && BLOCK_TAGS.has(n.tagName);
const URL_SPLIT = /(https?:\/\/[^\s<>()]+)/g;

// ---------------------------------------------------------------- escaping

export function escapeText(v) {
  return v.split(URL_SPLIT).map((part, i) => (i % 2 ? part : part
    .replace(/\\(?=[!-/:-@[-`{-~])/g, '\\\\')
    .replace(/[`*]/g, '\\$&')
    .replace(/~~/g, '\\~\\~')
    .replace(/==/g, '\\=\\=')
    .replace(/&(?=#?[a-zA-Z0-9]+;)/g, '\\&')
    .replace(/\[(?=[^\]]*\][([:]|\^)/g, '\\[')
    .replace(/_/g, (m, idx, str) => (/[\p{L}\p{N}]/u.test(str[idx - 1] || '') && /[\p{L}\p{N}]/u.test(str[idx + 1] || '') ? '_' : '\\_'))
  )).join('');
}

/** Text that would turn into block syntax at the start of a line. */
function escapeLineStart(s) {
  return s
    .replace(/^(#{1,6})(?=\s|$)/, '\\$1')
    .replace(/^>/, '\\>')
    .replace(/^([-+])(?=\s|$)/, '\\$1')
    .replace(/^(\d{1,9})([.)])(?=\s|$)/, '$1\\$2')
    .replace(/^([-=_])(\s*\1)*\s*$/, (m) => `\\${m}`)
    .replace(/^~{3,}/, (m) => `\\${m}`);
}

function wrapMark(s, mark) {
  return s.split('\n').map((part) => {
    if (!part.trim()) return part;
    const lead = part.match(/^\s*/)[0];
    const trail = part.match(/\s*$/)[0];
    return lead + mark + part.trim() + mark + trail;
  }).join('\n');
}

function inlineCode(text) {
  const code = text.replace(/[\n\u200b]/g, '').replace(/\u00a0/g, ' ');
  if (!code) return '';
  const longest = Math.max(0, ...(code.match(/`+/g) || []).map((r) => r.length));
  const fence = '`'.repeat(longest + 1);
  const pad = /^`|`$/.test(code) ? ' ' : '';
  return `${fence}${pad}${code}${pad}${fence}`;
}

function codeFence(code, lang) {
  let fence = '```';
  while (code.includes(fence)) fence += '`';
  return `${fence}${lang}\n${code}\n${fence}`;
}

/** Text of a <pre> as the user sees it (line breaks from <br> and nested blocks). */
export function preText(pre) {
  let s = '';
  const walk = (node) => {
    for (const c of node.childNodes) {
      if (c.nodeType === 3) s += c.nodeValue;
      else if (c.nodeName === 'BR') s += '\n';
      else if (c.nodeType === 1 && c.classList.contains('cb-bar')) continue;
      else if (isBlock(c)) {
        if (s && !s.endsWith('\n')) s += '\n';
        walk(c);
      } else walk(c);
    }
  };
  walk(pre);
  return s.replace(/\u00a0/g, ' ').replace(/\u200b/g, '').replace(/\n$/, '');
}

// ---------------------------------------------------------------- inline

function inlineMd(nodes, ctx) {
  let s = '';
  for (const n of nodes) s += nodeMd(n, ctx);
  return s;
}

function nodeMd(n, ctx) {
  if (n.nodeType === 3) {
    let v = n.nodeValue;
    v = ctx.collapse ? v.replace(/[\t\n\r ]+/g, ' ') : v.replace(/\n/g, ' ');
    return escapeText(v.replace(/\u00a0/g, ' ').replace(/\u200b/g, ''));
  }
  if (n.nodeType !== 1 || SKIP_TAGS.has(n.tagName)) return '';
  const tag = n.tagName;
  if (tag === 'BR') return '\n';
  if (tag === 'INPUT') return '';
  if (tag === 'IMG') {
    const src = n.getAttribute('data-src') || n.getAttribute('src') || '';
    const alt = (n.getAttribute('alt') || '').replace(/[[\]\n]/g, '');
    return /^img\/[\w.-]+$/.test(src) || /^https:\/\//i.test(src) ? `![${alt}](${src})` : '';
  }
  if (n.classList.contains('fn-ref')) return `[^${n.getAttribute('data-fn') || n.textContent.trim()}]`;
  if (tag === 'CODE' || tag === 'KBD' || tag === 'SAMP' || tag === 'TT') return inlineCode(n.textContent);
  if (isBlock(n)) return `\n${inlineMd(n.childNodes, ctx)}\n`;
  if (tag === 'A') {
    const href = n.getAttribute('data-href') || n.getAttribute('href') || '';
    if (/^(https?:\/\/|mailto:)/i.test(href)) {
      const label = n.textContent.replace(/\s+/g, ' ').replace(/\u200b/g, '').trim();
      if (!label || label === href) return href;
      return `[${label.replace(/([[\]\\])/g, '\\$1')}](${href.replace(/[()\s]/g, encodeURIComponent)})`;
    }
  }
  const st = n.getAttribute('style') || '';
  let bold = tag === 'B' || tag === 'STRONG' || /font-weight:\s*(bold|[7-9]00)/i.test(st);
  let italic = tag === 'I' || tag === 'EM' || /font-style:\s*italic/i.test(st);
  let strike = tag === 'S' || tag === 'DEL' || tag === 'STRIKE' || /line-through/i.test(st);
  let mark = tag === 'MARK';
  bold = bold && !ctx.bold;
  italic = italic && !ctx.italic;
  strike = strike && !ctx.strike;
  mark = mark && !ctx.mark;
  const inner = inlineMd(n.childNodes, {
    ...ctx, bold: ctx.bold || bold, italic: ctx.italic || italic, strike: ctx.strike || strike, mark: ctx.mark || mark,
  });
  let r = inner;
  if (mark) r = wrapMark(r, '==');
  if (strike) r = wrapMark(r, '~~');
  if (italic) r = wrapMark(r, ctx.bold || bold ? '_' : '*');
  if (bold) r = wrapMark(r, '**');
  return r;
}

/** Inline nodes -> one paragraph (lines separated by "\n"), or null when empty. */
function paragraph(nodes, ctx) {
  const lines = inlineMd(nodes, ctx).split('\n');
  while (lines.length && !lines[lines.length - 1].trim()) lines.pop();
  while (lines.length && !lines[0].trim()) lines.shift();
  if (!lines.length) return null;
  return lines.map((l) => escapeLineStart(l.replace(/^[ \t]+/, ''))).join('\n');
}

// ---------------------------------------------------------------- blocks

const indentAll = (text, pad) => text.split('\n').map((l) => (l ? pad + l : l)).join('\n');

function listMd(list, ctx) {
  const ordered = list.tagName === 'OL';
  let n = Number(list.getAttribute('start')) || 1;
  const items = [];
  const pads = [];
  for (const child of list.children) {
    if (child.tagName === 'UL' || child.tagName === 'OL') {
      // WebKit's "indent" can leave a list directly inside a list.
      const nested = listMd(child, ctx);
      if (!nested) continue;
      if (items.length) items[items.length - 1] += `\n${indentAll(nested, pads[pads.length - 1])}`;
      else {
        items.push(nested);
        pads.push('');
      }
      continue;
    }
    if (child.tagName !== 'LI') continue;
    const marker = ordered ? `${n++}.` : '-';
    items.push(itemMd(child, marker, ctx));
    pads.push(' '.repeat(marker.length + 1));
  }
  return items.join('\n');
}

function itemMd(li, marker, ctx) {
  const box = li.querySelector(':scope > input[type="checkbox"]');
  const isTask = li.classList.contains('task') || !!box;
  const checked = li.classList.contains('task') ? li.getAttribute('data-checked') === 'true' : !!(box && box.checked);
  const head = isTask ? `${marker} [${checked ? 'x' : ' '}]` : marker;
  const pad = ' '.repeat(marker.length + 1);
  const blocks = blocksOf(li, ctx);
  const first = blocks.shift();
  let firstText = first ? first.text : '';
  if (!isTask && first && first.kind === 'p') firstText = firstText.replace(/^\[([ xX])\]/, '\\[$1]');
  let s = `${head} ${firstText.split('\n').join(`\n${pad}`)}`;
  if (!firstText && !isTask) s = `${marker} `;
  for (const b of blocks) s += (b.kind === 'list' ? '\n' : '\n\n') + indentAll(b.text, pad);
  return s;
}

function quoteMd(el, ctx) {
  const inner = blocksOf(el, ctx).map((b) => b.text).join('\n\n');
  if (!inner) return '>';
  return inner.split('\n').map((l) => (l ? `> ${l}` : '>')).join('\n');
}

function tableMd(table, ctx) {
  const rows = Array.from(table.querySelectorAll(':scope > thead > tr, :scope > tbody > tr, :scope > tfoot > tr, :scope > tr'));
  if (!rows.length) return null;
  const cellText = (c) => inlineMd(c.childNodes, ctx).replace(/\s*\n+\s*/g, ' ').trim().replace(/\|/g, '\\|');
  const cells = rows.map((tr) => Array.from(tr.children).filter((c) => c.tagName === 'TD' || c.tagName === 'TH').map(cellText));
  const width = Math.max(1, ...cells.map((r) => r.length));
  const align = Array.from(rows[0].children).map((c) => c.style.textAlign || c.getAttribute('align') || '');
  const sep = Array.from({ length: width }, (_, i) => ({ center: ':---:', right: '---:', left: ':---' }[align[i]] || '---'));
  const line = (r) => `| ${Array.from({ length: width }, (_, i) => r[i] || '').join(' | ')} |`;
  return [line(cells[0]), `| ${sep.join(' | ')} |`, ...cells.slice(1).map(line)].join('\n');
}

function blockOf(el, ctx) {
  const tag = el.tagName;
  if (el.classList.contains('codeblock')) {
    const pre = el.querySelector('pre');
    return { kind: 'code', text: codeFence(pre ? preText(pre) : '', el.getAttribute('data-lang') || '') };
  }
  if (el.classList.contains('footnotes')) {
    for (const li of el.querySelectorAll('li[data-fn]')) {
      const text = blocksOf(li, ctx).map((b) => b.text).join(' ').replace(/\n+/g, ' ');
      ctx.footnotes.push(`[^${li.getAttribute('data-fn')}]: ${text}`);
    }
    return null;
  }
  if (/^H[1-6]$/.test(tag)) {
    const text = inlineMd(el.childNodes, ctx).replace(/\s*\n+\s*/g, ' ').trim();
    return text ? { kind: 'heading', text: `${'#'.repeat(Number(tag[1]))} ${text}` } : null;
  }
  if (tag === 'UL' || tag === 'OL') {
    const text = listMd(el, ctx);
    return text ? { kind: 'list', text } : null;
  }
  if (tag === 'LI') return { kind: 'list', text: itemMd(el, '-', ctx) };
  if (tag === 'BLOCKQUOTE') return { kind: 'quote', text: quoteMd(el, ctx) };
  if (tag === 'PRE') {
    const code = el.querySelector('code');
    const m = /language-([\w+#.-]+)/.exec(`${(code && code.className) || ''} ${el.className}`);
    return { kind: 'code', text: codeFence(preText(el), m ? m[1] : '') };
  }
  if (tag === 'HR') return { kind: 'hr', text: '---' };
  if (tag === 'TABLE') {
    const text = tableMd(el, ctx);
    return text ? { kind: 'table', text } : null;
  }
  if (Array.from(el.childNodes).some(isBlock)) return blocksOf(el, ctx);
  const text = paragraph(Array.from(el.childNodes), ctx);
  return text === null ? null : { kind: 'p', text };
}

function blocksOf(parent, ctx) {
  const out = [];
  let run = [];
  const flushRun = () => {
    if (run.length) {
      const text = paragraph(run, ctx);
      if (text !== null) out.push({ kind: 'p', text });
    }
    run = [];
  };
  for (const node of parent.childNodes) {
    if (node.nodeType === 1 && (SKIP_TAGS.has(node.tagName) || node.classList.contains('cb-bar'))) continue;
    if (!isBlock(node)) {
      if (node.nodeType === 1 || node.nodeType === 3) run.push(node);
      continue;
    }
    flushRun();
    const b = blockOf(node, ctx);
    if (Array.isArray(b)) out.push(...b);
    else if (b) out.push(b);
  }
  flushRun();
  return out;
}

/**
 * Convert an element's content to Markdown. `collapse` treats whitespace the
 * way HTML does (for pasted HTML); the rich editor's own DOM has none to spare.
 */
export function domToMarkdown(root, { collapse = false } = {}) {
  const ctx = { collapse, footnotes: [] };
  const blocks = blocksOf(root, ctx).map((b) => b.text);
  if (ctx.footnotes.length) blocks.push(ctx.footnotes.join('\n'));
  return blocks.join('\n\n').replace(/\s+$/, '');
}
