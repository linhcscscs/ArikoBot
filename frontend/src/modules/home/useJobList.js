/* The job list of the Overview and Jobs pages: the shell's one poll of /api/jobs (shell/JobPill.jsx), read through JobsCtx. */
import { use, useEffect } from 'react';
import { JobsCtx } from '../../context.jsx';

export const isLive = j => j.status === 'queued' || j.status === 'running';
/* a job's date and time, the same on the overview and the jobs page, in the language of the app (set on <html lang>) */
export const when = t => new Date(t).toLocaleString(document.documentElement.lang || 'vi', { dateStyle: 'short', timeStyle: 'short' });

export function useJobList(active) {
  const feed = use(JobsCtx);
  // a page that opens asks now: files queued from the Video page, a workflow or a bot are not in a list up to 15 s old
  useEffect(() => { if (active && feed.loaded) feed.refresh(); }, [active]); // eslint-disable-line react-hooks/exhaustive-deps
  return { jobs: feed.loaded ? feed.list : null, error: feed.error, reload: feed.refresh }; // jobs: null until the first answer
}
