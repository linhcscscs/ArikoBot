/* Date logic of the content calendar. Everything is in the machine's local zone; days are stepped by calendar
   (new Date(y, m, d + n)), never by 24 hours, so a daylight-saving change cannot shift or repeat a day. */
export const DAY = 864e5, CLASH_MIN = 30, USUAL_POSTS = 6, USUAL_DAYS = 30;

export const dayKey = d => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
export const addDays = (d, n) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
export const startOfWeek = d => addDays(d, -((d.getDay() + 6) % 7)); // Monday
export const sameDay = (a, b) => dayKey(a) === dayKey(b);

/* the days a month view shows: whole weeks from the Monday on or before the 1st to the Sunday on or after the last day */
export function monthGrid(year, month) {
  const first = new Date(year, month, 1), last = new Date(year, month + 1, 0);
  const from = startOfWeek(first), to = addDays(startOfWeek(last), 6), days = [];
  for (let d = from; d <= to; d = addDays(d, 1)) days.push(d);
  return days;
}
export const weekDays = d => { const m = startOfWeek(d); return Array.from({ length: 7 }, (_, i) => addDays(m, i)); };

/* { 'YYYY-MM-DD': posts sorted by time } by the local day of each post */
export function groupByDay(posts) {
  const out = {};
  for (const p of posts) (out[dayKey(new Date(p.publishAt))] ||= []).push(p);
  for (const l of Object.values(out)) l.sort((a, b) => new Date(a.publishAt) - new Date(b.publishAt));
  return out;
}

/* Platforms that usually post: at least USUAL_POSTS posts in the USUAL_DAYS days before `now` (an upcoming or failed post is not "posted"). */
export function usualPlatforms(posts, now) {
  const count = {}, from = now - USUAL_DAYS * DAY;
  for (const p of posts) { const t = +new Date(p.publishAt); if (p.status === 'done' && t >= from && t <= now) count[p.platform] = (count[p.platform] || 0) + 1; }
  return Object.keys(count).filter(k => count[k] >= USUAL_POSTS);
}

/* [{ platform, day }]: a day of `days` with no post at all (any state) for a platform that usually posts */
export function gaps(posts, days, usual) {
  const has = new Set(posts.map(p => p.platform + '|' + dayKey(new Date(p.publishAt))));
  return usual.flatMap(platform => days.filter(d => !has.has(platform + '|' + dayKey(d))).map(d => ({ platform, day: dayKey(d) })));
}

/* [{ platform, a, b }]: two posts of one platform that are at most CLASH_MIN minutes apart (neighbours in time order) */
export function clashes(posts) {
  const by = {}, out = [];
  for (const p of posts) (by[p.platform] ||= []).push(p);
  for (const [platform, l] of Object.entries(by)) {
    l.sort((a, b) => new Date(a.publishAt) - new Date(b.publishAt));
    for (let i = 1; i < l.length; i++) if (new Date(l[i].publishAt) - new Date(l[i - 1].publishAt) <= CLASH_MIN * 60000) out.push({ platform, a: l[i - 1], b: l[i] });
  }
  return out;
}

/* value of <input type="datetime-local"> for a date (local), and back */
export const toInput = d => `${dayKey(d)}T${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
/* keep the hour of a post when it is moved to another day */
export const atDay = (day, time) => new Date(day.getFullYear(), day.getMonth(), day.getDate(), time.getHours(), time.getMinutes());
