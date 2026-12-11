// What-you-see-is-what-you-get editor: a contenteditable rendered from the
// note's Markdown (markdown/render.js) and serialised back on every change
// (markdown/serialize.js).
//
// Typing shortcuts, as in most Markdown-aware editors:
//   line start + space : "- " "* " "1. " "[] " "- [ ] " "# "…"###### " "> "
//   line + Enter       : "```lang" -> code block, "---" -> rule
//   closing marker     : `code` **bold** *italic* _italic_ ~~strike~~ ==mark==
//   Tab                : next table cell (adds a row at the end) / indent list item

import { send } from '../bridge.js';
import { copyCode } from '../clipboard.js';
import { t } from '../i18n.js';
import { uploadImage } from '../images.js';
import { codeBlockHtml, syncLineNumbers, toHtml } from '../markdown/render.js';
import { domToMarkdown, preText } from '../markdown/serialize.js';
import { looksLikeMarkdown } from '../markdown/text.js';
import { toast } from '../ui/toast.js';
import { esc } from '../util.js';
import { caretInto, caretNode, closestIn, placeCaret, selectContents } from './caret.js';
import { commitEdit, insertImage, keepCaretVisible, noteChanged } from './editor.js';

const BLOCKS = 'p, div:not(.codeblock), li, h1, h2, h3, h4, h5, h6, blockquote, pre, td, th';

export function mountRich(card, note, caret) {
  const id = note.id;
  const body = card.querySelector('.body');
  body.innerHTML = '';
  const ed = document.createElement('div');
  ed.className = 'md editor editor-rich';
  ed.contentEditable = 'true';
  ed.spellcheck = false;
  ed.dataset.placeholder = t('note.placeholder');
  ed.innerHTML = toHtml(note.text, { editable: true });
  body.appendChild(ed);
  ed.classList.toggle('is-empty', isEmpty(ed));
  if (!caret || caret.focused !== false) {
    ed.focus({ preventScroll: true });
    placeCaret(ed, caret ? caret.offset : null);
  }

  let applying = false;
  ed.addEventListener('input', (e) => {
    if (applying) return; // nested events from our own execCommand calls
    applying = true;
    try {
      if (e.inputType === 'insertParagraph') uncheckFreshTask(ed);
      if (e.inputType === 'insertText' && e.data === ' ') blockShortcut(ed);
      else if (e.inputType === 'insertText' && e.data && e.data.length === 1) inlineShortcut(ed, e.data);
    } finally {
      applying = false;
    }
    changed(ed, id);
  });
  ed.addEventListener('floatnotes:changed', () => changed(ed, id));
  ed.addEventListener('keydown', (e) => keydown(e, ed, id));
  ed.addEventListener('paste', onPaste);
  ed.addEventListener('mousedown', (e) => {
    if (e.target.closest('.cb-ui')) {
      e.preventDefault();
      return;
    }
    // The checkbox is drawn in the list item's gutter; clicking it toggles.
    const li = e.target.closest('li.task');
    if (!li || !ed.contains(li) || e.clientX >= li.getBoundingClientRect().left) return;
    e.preventDefault();
    li.setAttribute('data-checked', li.getAttribute('data-checked') === 'true' ? 'false' : 'true');
    changed(ed, id);
  });
  ed.addEventListener('click', (e) => {
    const copy = e.target.closest('.cb-copy');
    if (copy) {
      e.preventDefault();
      copyCode(copy.closest('.codeblock'));
      return;
    }
    const a = e.target.closest('a');
    if (!a) return;
    e.preventDefault();
    if (e.metaKey) send('openUrl', { url: a.getAttribute('data-href') || a.getAttribute('href') || '' });
  });
}

function changed(ed, id) {
  for (const block of ed.querySelectorAll('.codeblock')) {
    const pre = block.querySelector('pre');
    if (pre) syncLineNumbers(block, preText(pre));
  }
  noteChanged(id, domToMarkdown(ed));
  ed.classList.toggle('is-empty', isEmpty(ed));
  keepCaretVisible();
}

function isEmpty(ed) {
  return !ed.textContent.replace(/​/g, '').trim()
    && !ed.querySelector('img, hr, li, table, .codeblock, h1, h2, h3, h4, h5, h6, blockquote');
}

function markTask(li, checked) {
  li.classList.add('task');
  li.setAttribute('data-checked', checked ? 'true' : 'false');
}

function uncheckFreshTask(ed) {
  const li = closestIn(caretNode(), 'li', ed);
  if (li && li.classList.contains('task') && !li.textContent.trim()) li.setAttribute('data-checked', 'false');
}

/** The child of `ed` that contains `node`. */
function topBlock(ed, node) {
  let el = node && (node.nodeType === 1 ? node : node.parentElement);
  while (el && el.parentElement !== ed) el = el.parentElement;
  return el && ed.contains(el) ? el : null;
}

const newParagraph = () => {
  const p = document.createElement('p');
  p.innerHTML = '<br>';
  return p;
};

function codeBlockElement(code, lang) {
  const tmp = document.createElement('div');
  tmp.innerHTML = codeBlockHtml(code, lang, true);
  return tmp.firstChild;
}

function ensureParagraphAfter(el) {
  if (!el.nextElementSibling) el.after(newParagraph());
}

// ---------------------------------------------------------------- typing shortcuts

function blockShortcut(ed) {
  const sel = getSelection();
  if (!sel.rangeCount || !sel.isCollapsed) return;
  const r = sel.getRangeAt(0);
  const block = closestIn(r.startContainer, BLOCKS, ed);
  if (block && /^(PRE|TD|TH)$/.test(block.tagName)) return;
  const start = document.createRange();
  start.setStart(block || ed, 0);
  start.setEnd(r.startContainer, r.startOffset);
  const before = start.toString().replace(/ /g, ' ');
  const inLi = block && block.tagName === 'LI';
  let action = null;
  if (inLi) {
    if (/^\[( |x)?\] $/i.test(before)) action = 'task';
  } else if (!block || /^(P|DIV)$/.test(block.tagName)) {
    if (/^[-*+] $/.test(before)) action = 'ul';
    else if (/^1[.)] $/.test(before)) action = 'ol';
    else if (/^([-*+] ?)?\[( |x)?\] $/i.test(before)) action = 'task';
    else if (/^#{1,6} $/.test(before)) action = `h${before.length - 1}`;
    else if (before === '> ') action = 'quote';
  }
  if (!action) return;
  const checked = /x\]/i.test(before);
  sel.removeAllRanges();
  sel.addRange(start);
  document.execCommand('delete');
  if (action === 'ul') document.execCommand('insertUnorderedList');
  else if (action === 'ol') document.execCommand('insertOrderedList');
  else if (action === 'quote') document.execCommand('formatBlock', false, '<blockquote>');
  else if (action.startsWith('h')) document.execCommand('formatBlock', false, `<${action}>`);
  else if (action === 'task') {
    if (!inLi) document.execCommand('insertUnorderedList');
    const li = closestIn(caretNode(), 'li', ed);
    if (li) markTask(li, checked);
  }
}

const INLINE_RULES = [
  { re: /`([^`\s][^`]*?)`$/, tag: 'code' },
  { re: /\*\*([^*\s][^*]*?)\*\*$/, tag: 'strong' },
  { re: /~~([^~\s][^~]*?)~~$/, tag: 'del' },
  { re: /==([^=\s][^=]*?)==$/, tag: 'mark' },
  { re: /(^|[^*\w\\])\*([^*\s][^*]*?)\*$/, tag: 'em', lead: true },
  { re: /(^|[^_\w\\])_([^_\s][^_]*?)_$/, tag: 'em', lead: true },
];

function inlineShortcut(ed, ch) {
  if (!'`*~=_'.includes(ch)) return;
  const sel = getSelection();
  if (!sel.rangeCount || !sel.isCollapsed) return;
  const r = sel.getRangeAt(0);
  const tn = r.startContainer;
  if (tn.nodeType !== 3 || closestIn(tn, 'code, pre', ed)) return;
  const before = tn.data.slice(0, r.startOffset);
  for (const rule of INLINE_RULES) {
    const m = before.match(rule.re);
    if (!m) continue;
    // The regexes' \s doesn't cover the zero-width spaces we leave after inline
    // elements: "`" + ZWSP + "`" must not become an empty (but visible) pill
    // that the serializer then drops.
    const inner = (rule.lead ? m[2] : m[1]).replace(/​/g, '');
    if (!inner.trim()) continue;
    const start = before.length - m[0].length + (rule.lead ? m[1].length : 0);
    const range = document.createRange();
    range.setStart(tn, start);
    range.setEnd(tn, r.startOffset);
    sel.removeAllRanges();
    sel.addRange(range);
    // The zero-width space lets typing continue outside the new element; it is never saved.
    document.execCommand('insertHTML', false, `<${rule.tag}>${esc(inner)}</${rule.tag}>​`);
    return;
  }
}

/** Enter on "```lang" makes a code block, on "---" a horizontal rule. */
function enterShortcut(ed, e) {
  const node = caretNode();
  if (closestIn(node, 'li, blockquote, td, th, pre', ed)) return false;
  const block = closestIn(node, 'p, div:not(.codeblock)', ed);
  if (!block) return false;
  const text = block.textContent.replace(/​/g, '').trim();
  const fence = /^(```|~~~)\s*([\w+#.-]*)$/.exec(text);
  if (fence) {
    e.preventDefault();
    const cb = codeBlockElement('', fence[2]);
    block.replaceWith(cb);
    ensureParagraphAfter(cb);
    caretInto(cb.querySelector('code'));
    return true;
  }
  if (/^(-{3,}|\*{3,}|_{3,})$/.test(text)) {
    e.preventDefault();
    const hr = document.createElement('hr');
    const p = newParagraph();
    block.replaceWith(hr);
    hr.after(p);
    caretInto(p);
    return true;
  }
  return false;
}

/** Tab / Shift-Tab between table cells; Tab in the last cell adds a row. */
function tableTab(ed, e) {
  const cell = closestIn(caretNode(), 'td, th', ed);
  if (!cell) return false;
  e.preventDefault();
  const table = cell.closest('table');
  let cells = Array.from(table.querySelectorAll('th, td'));
  const i = cells.indexOf(cell) + (e.shiftKey ? -1 : 1);
  if (i >= cells.length) {
    const width = cell.closest('tr').children.length;
    const row = document.createElement('tr');
    for (let k = 0; k < width; k += 1) row.insertAdjacentHTML('beforeend', '<td><br></td>');
    (table.tBodies[0] || table.appendChild(document.createElement('tbody'))).appendChild(row);
    cells = Array.from(table.querySelectorAll('th, td'));
  }
  // Like a spreadsheet: the next cell's text is selected, so typing replaces it.
  const next = cells[Math.max(0, i)];
  if (next.textContent.trim()) selectContents(next);
  else caretInto(next);
  return true;
}

// ---------------------------------------------------------------- commands (toolbar & shortcuts)

export function richCommand(ed, name) {
  const node = caretNode();
  switch (name) {
    case 'bold': document.execCommand('bold'); break;
    case 'italic': document.execCommand('italic'); break;
    case 'strike': document.execCommand('strikeThrough'); break;
    case 'code': {
      const code = closestIn(node, 'code', ed);
      if (code && !closestIn(node, 'pre', ed)) {
        const r = document.createRange();
        r.selectNode(code);
        const sel = getSelection();
        sel.removeAllRanges();
        sel.addRange(r);
        document.execCommand('insertText', false, code.textContent.replace(/​/g, ''));
      } else {
        const text = getSelection().toString().replace(/\n/g, ' ');
        if (text) document.execCommand('insertHTML', false, `<code>${esc(text)}</code>​`);
      }
      break;
    }
    case 'codeblock': toggleCodeBlock(ed, node); break;
    case 'heading': {
      if (closestIn(node, 'li, td, th, pre', ed)) break;
      const block = closestIn(node, 'h1, h2, h3', ed);
      const next = { H1: 'h2', H2: 'h3', H3: 'p' }[block && block.tagName] || 'h1';
      document.execCommand('formatBlock', false, `<${next}>`);
      break;
    }
    case 'list': document.execCommand('insertUnorderedList'); break;
    case 'task': {
      const li = closestIn(node, 'li', ed);
      if (li && li.classList.contains('task')) {
        li.classList.remove('task');
        li.removeAttribute('data-checked');
      } else if (li) {
        markTask(li, false);
      } else {
        document.execCommand('insertUnorderedList');
        const fresh = closestIn(caretNode(), 'li', ed);
        if (fresh) markTask(fresh, false);
      }
      break;
    }
    case 'check': {
      const li = closestIn(node, 'li', ed);
      if (li && li.classList.contains('task')) {
        li.setAttribute('data-checked', li.getAttribute('data-checked') === 'true' ? 'false' : 'true');
      } else richCommand(ed, 'task');
      break;
    }
    case 'quote': {
      const bq = closestIn(node, 'blockquote', ed);
      if (!bq) {
        document.execCommand('formatBlock', false, '<blockquote>');
        break;
      }
      // Unwrap: inline content becomes a paragraph, blocks are kept as they are.
      const blocks = Array.from(bq.childNodes).some((c) => c.nodeType === 1 && /^(P|DIV|UL|OL|H\d|PRE|TABLE)$/.test(c.tagName));
      if (blocks) bq.replaceWith(...bq.childNodes);
      else {
        const p = document.createElement('p');
        p.append(...bq.childNodes);
        bq.replaceWith(p);
        caretInto(p, true);
      }
      break;
    }
    case 'table': {
      const head = [1, 2].map((n) => `<th>${esc(t('table.col', { n }))}</th>`).join('');
      document.execCommand('insertHTML', false, `<table><thead><tr>${head}</tr></thead><tbody><tr><td><br></td><td><br></td></tr></tbody></table><p><br></p>`);
      break;
    }
    default: break;
  }
}

function toggleCodeBlock(ed, node) {
  const current = closestIn(node, '.codeblock', ed);
  if (current) {
    // Back to plain paragraphs, one per line.
    const lines = preText(current.querySelector('pre')).split('\n');
    const paragraphs = lines.map((l) => {
      const p = newParagraph();
      if (l) p.textContent = l;
      return p;
    });
    current.replaceWith(...paragraphs);
    caretInto(paragraphs[paragraphs.length - 1], true);
    return;
  }
  // A selection becomes the code; otherwise the current paragraph does.
  const sel = getSelection();
  const selected = sel.isCollapsed ? '' : sel.toString();
  let block = topBlock(ed, node);
  let text = selected;
  let replace = false;
  if (selected) {
    document.execCommand('delete');
    block = topBlock(ed, caretNode());
    replace = !!block && !block.textContent.replace(/​/g, '').trim() && !block.querySelector('img, hr, table');
  } else if (block && /^(P|DIV|H\d|BLOCKQUOTE)$/.test(block.tagName)) {
    text = block.textContent.replace(/​/g, '');
    replace = true;
  }
  const cb = codeBlockElement(text, '');
  if (block && replace) block.replaceWith(cb);
  else if (block) block.after(cb);
  else ed.appendChild(cb);
  ensureParagraphAfter(cb);
  caretInto(cb.querySelector('code'), true);
}

function keydown(e, ed, id) {
  if (e.isComposing || e.keyCode === 229) return;
  const key = e.key;
  const cmd = e.metaKey && !e.ctrlKey && !e.altKey;
  if (key === 'Escape' || (cmd && key === 'Enter')) {
    e.preventDefault();
    e.stopPropagation();
    commitEdit();
    return;
  }
  const lower = key.length === 1 ? key.toLowerCase() : key;
  let command = null;
  if (cmd && !e.shiftKey && lower === 'b') command = 'bold';
  else if (cmd && !e.shiftKey && lower === 'i') command = 'italic';
  else if (cmd && e.shiftKey && lower === 'x') command = 'strike';
  else if (cmd && !e.shiftKey && lower === 'e') command = 'code';
  else if (cmd && lower === 'l') command = 'check';
  else if (cmd && lower === 'u') {
    e.preventDefault(); // no underline in Markdown
    return;
  }
  if (command) {
    e.preventDefault();
    richCommand(ed, command);
    changed(ed, id);
    return;
  }
  const node = caretNode();
  const pre = closestIn(node, 'pre', ed);
  if (key === 'Enter' && !cmd) {
    if (pre) {
      e.preventDefault();
      document.execCommand('insertLineBreak');
      return;
    }
    if (!e.shiftKey && enterShortcut(ed, e)) {
      changed(ed, id);
      return;
    }
  }
  if (key === 'Backspace' && pre && !preText(pre)) {
    // Backspace in an empty code block turns it back into a paragraph.
    e.preventDefault();
    const p = newParagraph();
    pre.closest('.codeblock').replaceWith(p);
    caretInto(p);
    changed(ed, id);
    return;
  }
  if (key === 'Tab' && !cmd) {
    if (tableTab(ed, e)) {
      changed(ed, id);
      return;
    }
    e.preventDefault();
    if (pre) document.execCommand('insertText', false, '  ');
    else if (closestIn(node, 'li', ed)) document.execCommand(e.shiftKey ? 'outdent' : 'indent');
  }
}

// ---------------------------------------------------------------- paste

/** Insert Markdown at the caret as rich content. */
export function insertMarkdown(md) {
  let html = toHtml(md, { editable: true, trailing: false });
  if (/^<p>(?:(?!<\/?p>).)*<\/p>$/.test(html)) html = html.slice(3, -4); // a single paragraph goes inline
  document.execCommand('insertHTML', false, html);
}

function onPaste(e) {
  const ed = e.currentTarget;
  const cd = e.clipboardData;
  if (!cd) return;
  const files = Array.from(cd.items || [])
    .filter((it) => it.kind === 'file' && it.type.startsWith('image/'))
    .map((it) => it.getAsFile())
    .filter(Boolean);
  e.preventDefault();
  if (files.length) {
    for (const file of files) uploadImage(file).then((name) => insertImage(ed, name)).catch((err) => toast(err.message));
    return;
  }
  const html = cd.getData('text/html');
  const text = cd.getData('text/plain');
  if (closestIn(caretNode(), 'pre', ed)) {
    document.execCommand('insertText', false, text);
    return;
  }
  if (html) {
    const doc = new DOMParser().parseFromString(html, 'text/html');
    // Code copied from an editor (VS Code, Xcode…) arrives as styled monospace HTML.
    const codeish = text.includes('\n') && /white-space:\s*pre/i.test(html)
      && !doc.body.querySelector('p, li, h1, h2, h3, h4, h5, h6, table, img');
    if (codeish) {
      document.execCommand('insertHTML', false, `${codeBlockHtml(text.replace(/\n$/, ''), '', true)}<p><br></p>`);
      return;
    }
    const md = domToMarkdown(doc.body, { collapse: true });
    if (md.trim()) {
      insertMarkdown(md);
      return;
    }
  }
  if (!text) return;
  if (looksLikeMarkdown(text)) insertMarkdown(text);
  else document.execCommand('insertText', false, text);
}
