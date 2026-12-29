/* The text of a post against the limits of each platform (the table lives on the server: GET /api/post/limits), and the
   affiliate disclosure line. Pure functions, no React. */
import { api } from './api.js';

const bytes = text => new TextEncoder().encode(text).length;
/* as the platform counts (PostText.Size on the server): bytes, or characters with one outside the BMP (an emoji) as its 4 UTF-8 bytes */
const size = (text, limit) => limit.bytes ? bytes(text) : text.length + (limit.wideBytes ? 2 * (text.match(/[\u{10000}-\u{10FFFF}]/gu) || []).length : 0);
export const hashtagCount = text => (text.match(/(^|\s)[#＃][\p{L}\p{N}_]+/gu) || []).length;

/* a platform without a title field gets the title as the first line of its text, as the server joins them when posting */
export function effective(limit, title, description) {
  const t = (title || '').trim(), d = (description || '').trim();
  return limit.hasTitle ? { title: t, description: d } : { title: '', description: [t, d].filter(Boolean).join('\n\n') };
}

/* what is used of each limit; over = something is too long */
export function check(limit, title, description) {
  const e = effective(limit, title, description);
  const t = limit.hasTitle ? { used: e.title.length, max: limit.title } : null;
  const d = { used: size(e.description, limit), max: limit.description, bytes: limit.bytes };
  const g = { used: hashtagCount(e.description), max: limit.tags };
  for (const x of [t, d, g]) if (x) x.over = x.used > x.max;
  return { title: t, description: d, tags: g, over: !!(t?.over || d.over || g.over) };
}

const squash = text => (text || '').toLowerCase().replace(/\s+/g, ' ').trim();
export const hasDisclosure = (text, line) => !!squash(line) && squash(text).includes(squash(line));

/* The line (and #ad where the platform keeps hashtags) appended to the description, once. status:
   none (nothing to add), already (it is there), added, nofit (it does not fit the limit: the description is left as it is) */
export function withDisclosure(limit, title, description, line) {
  const core = (line || '').trim();
  if (!core) return { description, status: 'none' };
  if (hasDisclosure(effective(limit, title, description).description, core)) return { description, status: 'already' };
  const wantTag = limit.tags > 0 && !/(^|\s)#ad(\s|$)/i.test(description || '');
  for (const tag of wantTag ? [' #ad', ''] : ['']) {
    if (tag && hashtagCount(effective(limit, title, description).description) >= limit.tags) continue;
    const next = [(description || '').trim(), core + tag].filter(Boolean).join('\n\n');
    if (!check(limit, title, next).description.over) return { description: next, status: 'added' };
  }
  return { description, status: 'nofit' };
}

/* the fixed part of a template: where its link goes, or its first fixed parameter */
export function templateMarkers(templates) {
  return (templates || []).flatMap(t => {
    const s = (t.template || '').trim();
    if (/\{url(_enc)?\}/.test(s)) { const head = s.split('{')[0]; return /^https?:\/\/.{4,}/.test(head) ? [head] : []; }
    return s.split('&').map(x => x.trim()).filter(x => /^[\w.-]+=[^{}]+$/.test(x)).slice(0, 1);
  });
}

/* does a text hold a link the app made: one it inserted (links) or one built from a saved template */
export function hasAffiliate(texts, links = [], templates = []) {
  const all = texts.filter(Boolean).join('\n');
  return [...links.filter(Boolean), ...templateMarkers(templates)].some(m => all.includes(m));
}

/* the own text of each platform belongs to the common title and description it came with: once those change, it no longer applies */
export const perKey = (title, description) => (title || '') + '\u0001' + (description || '');

/* POST /api/jobs/{id}/metadata: no AI chosen = made from the subtitles on this machine */
export const suggestText = (jobId, s, lang) => api(`/api/jobs/${jobId}/metadata`, { body: { provider: s.refine || '', url: s.rurl, model: s.rmodel, key: s.rkey, lang: lang || undefined, fallback: true } });
