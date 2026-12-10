// Selection helpers for the contenteditable editor.

export const caretNode = () => {
  const sel = getSelection();
  return sel && sel.rangeCount ? sel.anchorNode : null;
};

/** Closest ancestor (or self) matching `selector`, strictly inside `root`. */
export function closestIn(node, selector, root) {
  let el = node && (node.nodeType === 1 ? node : node.parentElement);
  el = el && el.closest(selector);
  return el && root.contains(el) && el !== root ? el : null;
}

/** Caret position as a character offset into root's text. */
export function caretOffset(root) {
  const sel = getSelection();
  if (!sel.rangeCount) return null;
  const r = sel.getRangeAt(0);
  if (!root.contains(r.endContainer)) return null;
  const pre = document.createRange();
  pre.selectNodeContents(root);
  pre.setEnd(r.endContainer, r.endOffset);
  return pre.toString().length;
}

function select(range) {
  const sel = getSelection();
  sel.removeAllRanges();
  sel.addRange(range);
}

/** Put the caret at a text offset, or after the last character when offset is null. */
export function placeCaret(root, offset) {
  const range = document.createRange();
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (n) => (n.parentElement && n.parentElement.closest('.cb-bar') ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT),
  });
  let node;
  let placed = false;
  if (offset == null) {
    let last = null;
    while ((node = walker.nextNode())) if (node.nodeValue.trim()) last = node;
    if (last) {
      range.setStart(last, last.nodeValue.length);
      placed = true;
    }
  } else {
    let left = offset;
    while ((node = walker.nextNode())) {
      const len = node.nodeValue.length;
      if (left <= len) {
        range.setStart(node, left);
        placed = true;
        break;
      }
      left -= len;
    }
  }
  if (!placed) range.setStart(root.querySelector('p, li, h1, h2, h3, h4, h5, h6, td, th, code') || root, 0);
  range.collapse(true);
  select(range);
}

/** Select all of an element's content (typing then replaces it). */
export function selectContents(el) {
  const range = document.createRange();
  range.selectNodeContents(el);
  select(range);
}

/** Caret at the start (or end) of an element's content. */
export function caretInto(el, atEnd = false) {
  const range = document.createRange();
  range.selectNodeContents(el);
  range.collapse(!atEnd);
  select(range);
}
