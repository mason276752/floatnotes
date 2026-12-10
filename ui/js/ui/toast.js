// Transient message at the bottom of the panel, optionally with one action (Undo, Open…).

import { esc } from '../util.js';

const el = document.getElementById('toast');
let timer = null;

export function toast(text, action) {
  clearTimeout(timer);
  el.innerHTML = `<span>${esc(text)}</span>${action ? `<button>${esc(action.label)}</button>` : ''}`;
  el.hidden = false;
  el.style.animation = 'none';
  void el.offsetWidth;
  el.style.animation = '';
  if (action) {
    el.querySelector('button').addEventListener('click', () => {
      hideToast();
      action.fn();
    });
  }
  timer = setTimeout(hideToast, action ? 5000 : 2800);
}

export function hideToast() {
  clearTimeout(timer);
  el.hidden = true;
}
