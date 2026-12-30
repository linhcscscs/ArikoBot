/* Helpers and local storage state for PostPage (pending affiliate link bindings, disclosure prefs, status maps). */
import { tx, fromServer } from '../../../i18n/core.js';
import { api } from '../../../lib/api.js';
import { PLATFORMS } from '../social.js';
import { when } from '../../../lib/format.js';

export const STATUS = {
  scheduled: tx('SCHEDULED_2'),
  uploading: tx('POSTING'),
  done: tx('POSTED'),
  error: tx('ERROR_2'),
  missed: tx('OVERDUE_APP_WAS_OFF'),
};
export const TONE = { scheduled: 'run', uploading: 'run', done: 'ok', error: 'err', missed: 'warn' };
export const UNSURE = ['PUBLISH_RESULT_UNKNOWN_CHECK_PAGE', 'APP_CLOSED_WHILE_POSTING_CHECK_PAGE'];

export const loadPending = () => {
  try { return JSON.parse(localStorage.getItem('vt-post-links')) || []; } catch { return []; }
};
export const savePending = l => {
  try { localStorage.setItem('vt-post-links', JSON.stringify(l.map(w => w.at ? w : { ...w, at: Date.now() }))); } catch { /* full */ }
};
export const loadDisclosure = () => {
  try {
    const d = JSON.parse(localStorage.getItem('vt-post-disclosure'));
    return { on: d?.on !== false, texts: d?.texts || {} };
  } catch { return { on: true, texts: {} }; }
};
export const postText = p => [
  when(p.publishAt), PLATFORMS[p.platform] || p.platform, p.title, p.link, p.remoteId,
  STATUS[p.status] || p.status, fromServer(p.errorCode, p.errorArgs, p.error),
].join(' ');

export const tellBook = async (posts, asked) => {
  const finished = new Set();
  for (const w of loadPending()) {
    const mine = posts.filter(p => w.posts.includes(p.id));
    const on = mine.find(p => p.status === 'done' && (p.remoteId || p.link));
    if (!mine.length && (w.at || 0) < asked) finished.add(w.posts.join());
    if (!on) continue;
    try {
      await Promise.all(w.links.map(id => api('/api/products/links/' + id, {
        method: 'PUT',
        body: { platform: on.platform, postId: on.remoteId || '', postLink: on.link || '' },
      })));
      finished.add(w.posts.join());
    } catch (e) { if (e.status === 404) finished.add(w.posts.join()); }
  }
  if (finished.size) savePending(loadPending().filter(w => !finished.has(w.posts.join())));
};
