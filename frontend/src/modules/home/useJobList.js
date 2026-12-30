/* The job list of the Overview and Jobs pages: the shell's one poll of /api/jobs (shell/JobPill.jsx), read through JobsCtx. */
import { use, useEffect } from 'react';
import { JobsCtx } from '../../state/AppContext.jsx';

export const isLive = j => j.status === 'queued' || j.status === 'running';

export function useJobList(active) {
  const feed = use(JobsCtx);
  // a page that opens asks now: files queued from the Video page, a workflow or a bot are not in a list up to 15 s old
  useEffect(() => { if (active && feed.loaded) feed.refresh(); }, [active]); // eslint-disable-line react-hooks/exhaustive-deps
  return { jobs: feed.loaded ? feed.list : null, error: feed.error, reload: feed.refresh }; // jobs: null until the first answer
}
