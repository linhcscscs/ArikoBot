/* Cover-picture layout, kept free of the DOM so node can test it: crop maths, text wrapping/shrinking, presets. */

export const SIZES = { yt: [1280, 720], vertical: [1080, 1920], square: [1080, 1080] };
export const MIN_SIZE = 0.035; // smallest text height; sizes are fractions of the shorter side, so a vertical picture does not get giant text
export const margin = (w, h) => Math.round(Math.min(w, h) * 0.05);
const clamp = (n, a, b) => Math.min(b, Math.max(a, n));

/* the video frame scaled to cover the picture; pan 0..1 per axis picks which part of the overflow is kept (0.5 = centre) */
export function coverRect(srcW, srcH, outW, outH, panX = 0.5, panY = 0.5) {
  const k = Math.max(outW / srcW, outH / srcH), dw = srcW * k, dh = srcH * k;
  return { dx: (outW - dw) * clamp(panX, 0, 1) + 0, dy: (outH - dh) * clamp(panY, 0, 1) + 0, dw, dh }; // + 0 turns -0 into 0
}

/* words to lines no wider than max; a word wider than max on its own (or text without spaces, such as Chinese) breaks between characters */
export function wrap(text, max, measure) {
  const lines = [];
  for (const para of String(text).split('\n')) {
    let line = '';
    const push = piece => { const next = line ? line + ' ' + piece : piece; if (!line || measure(next) <= max) line = next; else { lines.push(line); line = piece; } };
    for (const word of para.split(/\s+/).filter(Boolean)) {
      if (measure(word) <= max) { push(word); continue; }
      for (const ch of [...word]) { // a piece that does not fit even alone: one character at a time
        const next = line + ch;
        if (!line || measure(next) <= max) line = next; else { lines.push(line); line = ch; }
      }
    }
    lines.push(line);
  }
  return lines;
}

/* biggest size from `size` down to `min` (steps of 8 %) at which the text fits `max` wide in at most `maxLines` lines;
   at `min` it is wrapped anyway. measure(str, size) -> width in pixels */
export function fitText(text, max, size, min, measure, maxLines = 4) {
  let s = Math.max(size, min), lines = wrap(text, max, t => measure(t, s));
  while (s > min && (lines.length > maxLines || lines.some(l => measure(l, s) > max))) {
    s = Math.max(min, Math.floor(s * 0.92)); lines = wrap(text, max, t => measure(t, s));
  }
  return { size: s, lines };
}

/* where a block's text goes: width available from its anchor x, then fit; returns the lines and the box they fill (pixels) */
export function layoutBlock(b, w, h, measure) {
  const m = margin(w, h), ax = b.x * w, base = Math.min(w, h);
  const room = b.align === 'left' ? w - m - ax : b.align === 'right' ? ax - m : 2 * Math.min(ax - m, w - m - ax);
  const max = Math.max(room, h * 0.1);
  const { size, lines } = fitText(b.text, max, b.size * base, Math.min(b.size * base, MIN_SIZE * base), (t, s) => measure(t, s, b));
  const lh = size * 1.15, bh = lines.length * lh, bw = Math.min(max, Math.max(0, ...lines.map(l => measure(l, size, b))));
  const x0 = b.align === 'left' ? ax : b.align === 'right' ? ax - bw : ax - bw / 2;
  const y0 = clamp(b.y * h - bh / 2, m, Math.max(m, h - m - bh)); // the block never leaves the safe margins vertically
  return { lines, size, lh, x0, y0, bw, bh };
}

const BASE = { text: '', size: 0.12, color: '#ffffff', outline: 0.14, outlineColor: '#000000', band: false, bandColor: '#000000', bandOpacity: 0.6, x: 0.5, y: 0.5, align: 'center' };
export const newBlock = o => ({ ...BASE, ...o });

/* presets: the blocks they start with; positions are fractions of the picture, text comes from the user */
export const PRESETS = {
  bottom: () => [newBlock({ size: 0.13, y: 0.82 })],
  topBottom: () => [newBlock({ size: 0.1, y: 0.14 }), newBlock({ size: 0.1, y: 0.86 })],
  middle: () => [newBlock({ size: 0.15, y: 0.5 })],
};

/* keep a dragged block's anchor inside the safe area */
export function moveBlock(b, x, y, w, h) {
  const m = margin(w, h);
  return { ...b, x: clamp(x, m / w, 1 - m / w), y: clamp(y, m / h, 1 - m / h) };
}
