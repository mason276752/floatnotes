// A two-finger swipe towards the screen edge (right for a right-side panel)
// slides the panel away. The pull tab handles the opposite swipe (see
// HANDLE_HTML in main.rs).

import { send } from '../bridge.js';
import { store } from '../state.js';

/** A pause this long between wheel events starts a new gesture. */
const GAP_MS = 180;
/** Horizontal finger travel, in px, that counts as a swipe. */
const DISTANCE = 60;

let outward = 0;
let cross = 0;
let last = -Infinity;
let done = false;

/** Something under the pointer that scrolls sideways (a wide table, a text field) keeps the gesture. */
function scrollsSideways(el) {
  for (; el && el !== document.body; el = el.parentElement) {
    if (el.matches('input, textarea, select')) return true;
    if (el.scrollWidth > el.clientWidth + 1 && /auto|scroll/.test(getComputedStyle(el).overflowX)) return true;
  }
  return false;
}

function onWheel(e) {
  if (e.timeStamp - last > GAP_MS) {
    outward = 0;
    cross = 0;
    done = scrollsSideways(e.target);
  }
  last = e.timeStamp;
  if (done) return;
  const unit = e.deltaMode === 1 ? 16 : 1;
  // Wheel deltas follow the content; with natural scrolling that is opposite to the fingers.
  const fingers = (e.webkitDirectionInvertedFromDevice === false ? e.deltaX : -e.deltaX) * unit;
  outward += store.settings.side === 'left' ? -fingers : fingers;
  cross += Math.abs(e.deltaY) * unit;
  if (outward >= DISTANCE && outward > 1.5 * cross) {
    done = true;
    send('hide');
  } else if (cross > DISTANCE && cross > 2 * Math.abs(outward)) {
    done = true; // a vertical scroll that drifted sideways
  }
}

export function wireSwipe() {
  window.addEventListener('wheel', onWheel, { passive: true });
}
