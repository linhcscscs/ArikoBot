/* Suggest parts of a finished video that may work as shorts, from its subtitles alone (no AI, runs in the page). */
const sec = t => t.trim().replace(',', '.').split(':').reduce((a, p) => a * 60 + Number(p), 0);

export const parseSrt = text => text.replace(/\r/g, '').split(/\n\n+/).map(block => {
  const lines = block.split('\n').filter(Boolean), i = lines.findIndex(l => l.includes('-->'));
  if (i < 0) return null;
  const [a, b] = lines[i].split('-->');
  return { start: sec(a), end: sec(b), text: lines.slice(i + 1).join(' ') };
}).filter(Boolean);

const ENDS = /[.!?…。！？]["'”)]*$/;

/* score per second: dense speech, questions and exclamations, numbers; a window should open and close on a sentence */
export function highlights(lines, count = 3, min = 20, max = 45) {
  const windows = [];
  for (let i = 0; i < lines.length; i++) {
    if (i && !ENDS.test(lines[i - 1].text)) continue;
    let chars = 0, hooks = 0;
    for (let j = i; j < lines.length; j++) {
      const length = lines[j].end - lines[i].start;
      if (length > max) break;
      chars += lines[j].text.length;
      hooks += (lines[j].text.match(/[!?！？]/g) || []).length * 2 + (/\d/.test(lines[j].text) ? 1 : 0);
      if (length >= min && (ENDS.test(lines[j].text) || j === lines.length - 1))
        windows.push({ start: lines[i].start, end: lines[j].end, text: lines[i].text, score: chars / length + hooks * 30 / length });
    }
  }
  const best = [];
  for (const w of windows.sort((a, b) => b.score - a.score)) {
    if (best.every(o => w.end <= o.start || w.start >= o.end)) best.push(w);
    if (best.length === count) break;
  }
  return best.sort((a, b) => a.start - b.start);
}

export const clock = s => `${Math.floor(s / 60)}:${(s % 60).toFixed(1).padStart(4, '0')}`;
