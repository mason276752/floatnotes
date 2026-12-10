// Markdown source editor: a self-sizing textarea with list continuation and
// the same toolbar commands as the rich editor, applied as Markdown syntax.

import { t } from '../i18n.js';
import { uploadImage } from '../images.js';
import { toast } from '../ui/toast.js';
import { commitEdit, insertImage, keepCaretVisible, noteChanged } from './editor.js';

export function mountSource(card, note, caret) {
  const id = note.id;
  const body = card.querySelector('.body');
  body.innerHTML = '';
  const ta = document.createElement('textarea');
  ta.className = 'editor editor-md';
  ta.value = note.text;
  ta.rows = 1;
  ta.spellcheck = false;
  ta.placeholder = t('note.placeholder');
  body.appendChild(ta);
  autosize(ta);
  if (!caret || caret.focused !== false) {
    const end = ta.value.length;
    ta.focus({ preventScroll: true });
    ta.setSelectionRange(caret ? caret.start : end, caret ? caret.end : end);
  }
  ta.addEventListener('input', () => {
    noteChanged(id, ta.value);
    autosize(ta);
    keepCaretVisible();
  });
  ta.addEventListener('keydown', keydown);
  ta.addEventListener('paste', (e) => {
    const files = Array.from((e.clipboardData && e.clipboardData.items) || [])
      .filter((it) => it.kind === 'file' && it.type.startsWith('image/'))
      .map((it) => it.getAsFile())
      .filter(Boolean);
    if (!files.length) return; // text: native paste
    e.preventDefault();
    for (const file of files) uploadImage(file).then((name) => insertImage(ta, name)).catch((err) => toast(err.message));
  });
}

export function autosize(ta) {
  ta.style.height = 'auto';
  ta.style.height = `${ta.scrollHeight}px`;
}

/** Replace a range through execCommand so the native undo stack keeps working. */
function replaceRange(ta, start, end, text) {
  ta.focus();
  ta.setSelectionRange(start, end);
  if (!document.execCommand('insertText', false, text)) {
    ta.setRangeText(text, start, end, 'end');
    ta.dispatchEvent(new Event('input'));
  }
}

function lineBounds(value, pos) {
  const start = value.lastIndexOf('\n', pos - 1) + 1;
  let end = value.indexOf('\n', pos);
  if (end < 0) end = value.length;
  return [start, end];
}

export function sourceCommand(ta, name) {
  const v = ta.value;
  const s = ta.selectionStart;
  const e = ta.selectionEnd;
  const [ls, le] = lineBounds(v, s);
  const line = v.slice(ls, le);
  const wrapSel = (m) => {
    replaceRange(ta, s, e, m + v.slice(s, e) + m);
    ta.setSelectionRange(s + m.length, e + m.length);
  };
  const setLine = (next) => {
    replaceRange(ta, ls, le, next);
    const p = ls + next.length;
    ta.setSelectionRange(p, p);
  };
  const blockAround = (text, caretOffset) => {
    const before = ls > 0 && v[ls - 1] !== '\n' ? '\n' : '';
    replaceRange(ta, s, e, before + text);
    const p = s + before.length + caretOffset;
    ta.setSelectionRange(p, p);
  };
  switch (name) {
    case 'bold': wrapSel('**'); break;
    case 'italic': wrapSel('*'); break;
    case 'strike': wrapSel('~~'); break;
    case 'code': wrapSel('`'); break;
    case 'codeblock': {
      const body = v.slice(s, e);
      blockAround(`\`\`\`\n${body}\n\`\`\`\n`, 4 + body.length);
      break;
    }
    case 'table': {
      const tpl = `| ${t('table.col', { n: 1 })} | ${t('table.col', { n: 2 })} |\n| --- | --- |\n|  |  |\n`;
      blockAround(tpl, tpl.length - 6);
      break;
    }
    case 'heading': {
      const m = line.match(/^(#{1,6})\s+/);
      const level = m ? m[1].length : 0;
      const rest = line.replace(/^#{1,6}\s+/, '');
      setLine(level >= 3 ? rest : `${'#'.repeat(level + 1)} ${rest}`);
      break;
    }
    case 'list':
      setLine(/^\s*[-*+]\s+/.test(line) ? line.replace(/^(\s*)[-*+]\s+(\[[ xX]\]\s+)?/, '$1') : line.replace(/^(\s*)/, '$1- '));
      break;
    case 'task':
    case 'check': {
      let next;
      if (/^(\s*[-*+]\s+)\[[xX]\]/.test(line)) next = line.replace(/^(\s*[-*+]\s+)\[[xX]\]\s?/, '$1');
      else if (/^(\s*[-*+]\s+)\[ \]/.test(line)) next = line.replace(/^(\s*[-*+]\s+)\[ \]/, '$1[x]');
      else if (/^\s*[-*+]\s+/.test(line)) next = line.replace(/^(\s*[-*+]\s+)/, '$1[ ] ');
      else next = line.replace(/^(\s*)/, '$1- [ ] ');
      setLine(next);
      break;
    }
    case 'quote': setLine(/^>\s?/.test(line) ? line.replace(/^>\s?/, '') : `> ${line}`); break;
    default: break;
  }
}

function keydown(e) {
  const ta = e.currentTarget;
  if (e.isComposing || e.keyCode === 229) return;
  const key = e.key;
  const cmd = e.metaKey && !e.ctrlKey && !e.altKey;
  if (key === 'Escape' || (cmd && key === 'Enter')) {
    e.preventDefault();
    e.stopPropagation();
    commitEdit();
    return;
  }
  const value = ta.value;
  const pos = ta.selectionStart;
  const [ls, le] = lineBounds(value, pos);
  const line = value.slice(ls, le);

  if (key === 'Enter' && !e.shiftKey && !cmd && !e.altKey && !e.ctrlKey && ta.selectionStart === ta.selectionEnd) {
    // Continue lists, quotes and checklists; an empty item ends the list.
    const m = line.match(/^(\s*(?:>\s?)*)([-*+]|(\d+)[.)])\s+(\[[ xX]\]\s+)?/) || line.match(/^(\s*(?:>\s?)+)()/);
    if (m && pos >= ls + m[0].length) {
      e.preventDefault();
      if (line.slice(m[0].length).trim() === '' && pos === le) {
        replaceRange(ta, ls, le, '');
        return;
      }
      const marker = m[2] ? `${m[3] ? `${Number(m[3]) + 1}${m[2].slice(-1)}` : m[2]} ` : '';
      replaceRange(ta, pos, pos, `\n${m[1]}${marker}${m[4] ? '[ ] ' : ''}`);
    }
    return;
  }
  if (key === 'Tab' && !cmd) {
    e.preventDefault();
    if (e.shiftKey) {
      const n = line.match(/^ {1,2}|^\t/);
      if (n) {
        replaceRange(ta, ls, ls + n[0].length, '');
        const p = Math.max(ls, pos - n[0].length);
        ta.setSelectionRange(p, p);
      }
    } else if (/^\s*([-*+]|\d+[.)])\s/.test(line)) {
      replaceRange(ta, ls, ls, '  ');
      ta.setSelectionRange(pos + 2, pos + 2);
    } else {
      replaceRange(ta, pos, ta.selectionEnd, '  ');
    }
    return;
  }
  const lower = key.length === 1 ? key.toLowerCase() : key;
  let command = null;
  if (cmd && !e.shiftKey && lower === 'b') command = 'bold';
  else if (cmd && !e.shiftKey && lower === 'i') command = 'italic';
  else if (cmd && e.shiftKey && lower === 'x') command = 'strike';
  else if (cmd && !e.shiftKey && lower === 'e') command = 'code';
  else if (cmd && lower === 'l') command = 'check';
  if (command) {
    e.preventDefault();
    sourceCommand(ta, command);
  }
}
