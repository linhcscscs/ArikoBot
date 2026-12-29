/* Time and subtitle-line helpers: no UI, so node can test them. */
export const toSec = t => String(t).trim().split(':').reduce((sum, p) => sum * 60 + Number(p || 0), 0);

/* the "from-to" the server cuts; a trial is the first 30 s of that range */
export function clipRange(from, to, trial) {
  if (!trial) return from.trim() || to.trim() ? `${from.trim()}-${to.trim()}` : '';
  const start = toSec(from);
  return `${start}-${to.trim() ? Math.min(start + 30, toSec(to)) : start + 30}`;
}

/* Review table edits. Rows are {start, end, source, text} with times as the strings shown in the inputs. */
const cut = (text, fraction) => {
  const at = Math.round(text.length * fraction);
  const spaces = [...text.matchAll(/\s+/g)].map(m => m.index);
  const i = spaces.length ? spaces.reduce((a, b) => Math.abs(b - at) < Math.abs(a - at) ? b : a) : at; // no spaces (ja/zh): cut by position
  return [text.slice(0, i).trim(), text.slice(i).trim()];
};

/* split line i at time `at` (the player position) when it lies inside the line, else in the middle */
export function splitRow(rows, i, at) {
  const r = rows[i], start = parseFloat(r.start), end = parseFloat(r.end);
  if (!(end - start >= 0.4)) return rows;
  const t = at > start + 0.2 && at < end - 0.2 ? at : (start + end) / 2;
  const [text, rest] = cut(r.text, (t - start) / (end - start)), [source, sourceRest] = cut(r.source, (t - start) / (end - start));
  return [...rows.slice(0, i), { start: r.start, end: t.toFixed(2), source, text }, { start: t.toFixed(2), end: r.end, source: sourceRest, text: rest }, ...rows.slice(i + 1)];
}

export function mergeRows(rows, i) {
  const a = rows[i], b = rows[i + 1];
  if (!b) return rows;
  const join = (x, y) => [x, y].filter(Boolean).join(' ');
  return [...rows.slice(0, i), { start: a.start, end: b.end, source: join(a.source, b.source), text: join(a.text, b.text) }, ...rows.slice(i + 2)];
}

/* index of the first line the server would refuse (times are plain seconds, start before end), or -1 */
const seconds = t => /^\s*(\d+\.?\d*|\.\d+)\s*$/.test(t) ? parseFloat(t) : NaN;
export const badRow = rows => rows.findIndex(r => !(seconds(r.start) < seconds(r.end)));

/* seconds of a PCM .wav from its header (byte 28: bytes per second); the browser's media events are not reliable for this */
export const wavSeconds = buffer => Math.max(0, buffer.byteLength - 44) / new DataView(buffer).getUint32(28, true);
