/* What the post pages share: the platform names, and an affiliate link put into a comment. */
import { useEffect, useState } from 'react';
import { api, responseError } from '../../lib/api.js';

export const PLATFORMS = { youtube: 'YouTube', facebook: 'Facebook Page', instagram: 'Instagram', threads: 'Threads' };

/* POST as api() does, for a refusal the page acts on: the error also carries the values of its code (args), which api() leaves out */
export async function postCoded(url, body) {
  const r = await fetch(url, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }), text = await r.text();
  if (r.ok) return;
  const e = responseError(r, text);
  try { e.args = JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(r.headers.get('x-i18n-args') || ''), c => c.charCodeAt(0)))); } catch { e.args = null; }
  throw e;
}

/* { link, disclosure } built by the server from a saved template */
export const affiliateLink = (template, url, sub) => api('/api/social/affiliate/link', { body: { template, url, sub } });

/* the comment with the link and its public note on new lines */
export const withLink = (text, { link, disclosure }) => [text.trim(), '👉 ' + link, disclosure].filter(Boolean).join('\n');

/* the other computers running the app on this data folder now (OneDrive, a shared folder): two schedules may post a post twice.
 The Post page and the calendar warn (the server checks every minute; posting is not blocked) */
export function useOtherMachines(active) {
  const [others, setOthers] = useState([]);
  useEffect(() => {
    if (!active) return;
    const look = () => api('/api/social/machines').then(m => setOthers(m.others || [])).catch(() => {});
    look();
    const t = setInterval(look, 60000);
    return () => clearInterval(t);
  }, [active]);
  return others;
}
