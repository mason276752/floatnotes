// Copying text, and the copy button of code blocks.

import { t } from './i18n.js';
import { preText } from './markdown/serialize.js';
import { toast } from './ui/toast.js';
import { ICON } from './util.js';

export function copyText(text, message = t('toast.copied')) {
  const done = () => toast(message);
  const fallback = () => {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    document.execCommand('copy');
    ta.remove();
    done();
  };
  if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(text).then(done, fallback);
  else fallback();
}

/** Copy a code block's text; the button briefly turns into a check mark. */
export function copyCode(block) {
  const pre = block && block.querySelector('pre');
  if (!pre) return;
  copyText(preText(pre), t('toast.codeCopied'));
  const btn = block.querySelector('.cb-copy');
  if (!btn) return;
  btn.classList.add('copied');
  btn.innerHTML = ICON.check;
  clearTimeout(btn._t);
  btn._t = setTimeout(() => {
    btn.classList.remove('copied');
    btn.innerHTML = ICON.copy;
  }, 1400);
}
