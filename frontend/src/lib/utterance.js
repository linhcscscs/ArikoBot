/* Cuts a live sound stream into sentences at the pauses, and packs them for the server. No DOM: tested in Node. */
export const RATE = 16000;

/* feed it frames; it returns the samples of one finished sentence, or null. A sentence ends at a pause, or at max seconds. */
export function segmenter({ threshold, pause = 0.6, min = 0.4, max = 10 }) {
  let parts = [], voiced = 0, quiet = 0, length = 0, before = null;
  return frame => {
    const loud = Math.sqrt(frame.reduce((n, v) => n + v * v, 0) / frame.length) > threshold;
    const seconds = frame.length / RATE;
    if (!parts.length) {
      if (!loud) { before = frame.slice(); return null; }
      if (before) { parts.push(before); length += before.length / RATE; } // the start of the first word
    }
    parts.push(frame.slice());
    length += seconds;
    if (loud) { voiced += seconds; quiet = 0; } else quiet += seconds;
    if (quiet < pause && length < max) return null;
    const done = voiced >= min ? parts : null;
    parts = []; voiced = quiet = length = 0; before = null;
    if (!done) return null;
    const all = new Float32Array(done.reduce((n, p) => n + p.length, 0));
    done.reduce((at, p) => (all.set(p, at), at + p.length), 0);
    return all;
  };
}

/* 16-bit PCM as base64, what videotranslator/voice.py reads */
export function pcm(samples) {
  const bytes = new Uint8Array(samples.length * 2), view = new DataView(bytes.buffer);
  samples.forEach((v, i) => view.setInt16(i * 2, Math.max(-1, Math.min(1, v)) * 32767, true));
  let text = '';
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}
