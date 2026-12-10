// The pill beside the panel: drag to resize, click to hide.

import { send } from '../bridge.js';
import { store } from '../state.js';
import { $, clamp, GRIP, MAX_W, MIN_W, PAD } from '../util.js';

export function wireGrip() {
  const grip = $('#grip');
  grip.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    grip.setPointerCapture(e.pointerId);
    grip.classList.add('dragging');
    const startX = e.clientX;
    const startW = store.settings.width;
    let moved = false;
    let width = startW;
    let raf = 0;
    const onMove = (ev) => {
      if (!moved && Math.abs(ev.clientX - startX) < 3) return;
      moved = true;
      // On the right edge the window grows to the left, so the grip keeps its
      // client x; measure against the current window width.
      const current = window.innerWidth - GRIP - 2 * PAD;
      width = store.settings.side === 'left' ? startW + (ev.clientX - startX) : current - (ev.clientX - startX);
      width = Math.round(clamp(width, MIN_W, MAX_W));
      if (!raf) {
        raf = requestAnimationFrame(() => {
          raf = 0;
          send('resize', { width });
        });
      }
    };
    const onUp = () => {
      grip.removeEventListener('pointermove', onMove);
      grip.removeEventListener('pointerup', onUp);
      grip.removeEventListener('pointercancel', onUp);
      grip.classList.remove('dragging');
      if (!moved) {
        send('hide');
        return;
      }
      store.settings.width = width;
      send('resize', { width, done: true });
    };
    grip.addEventListener('pointermove', onMove);
    grip.addEventListener('pointerup', onUp);
    grip.addEventListener('pointercancel', onUp);
  });
}
