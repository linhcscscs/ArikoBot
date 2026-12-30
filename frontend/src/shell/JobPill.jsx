/* Neko on duty: the pill in the top bar is the machine's status light (the running job's step and percent, on every page);
   it opens a panel with that job, Cancel, and the queue. One message at a time. */
import { tx, fromServer, named, along } from '../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { api } from '../lib/api.js';
import { useDialog } from '../lib/dialog.js';
import { cancelJob, JOB_STARTED } from '../components/job.jsx';
import { timeLeft } from '../components/Progress.jsx';
import Mascot from '../components/Mascot.jsx';
import MidCut from '../components/MidCut.jsx';

const live = j => j.status === 'running' || j.status === 'queued';
const nameOf = j => j.stem || j.id;

/* The one poll of GET /api/jobs (the Overview and Jobs pages read it through JobsCtx). Every 3 s while something runs, every 15 s when idle, not at all while the window is hidden */
export function useJobs() {
  const [got, setGot] = useState({ list: [], loaded: false, error: '' }); // loaded: the first answer came; error: the last ask failed
  const list = got.list;
  const seen = useRef(new Set()); // jobs that were running or waiting while this window was open
  const timer = useRef(0), busy = useRef(false), again = useRef(false);
  const look = useCallback(async () => {
    clearTimeout(timer.current);
    if (busy.current) { again.current = true; return; } // a request in flight may have left before the job existed
    if (document.hidden) return;
    busy.current = true;
    let jobs = null, error = '';
    try { jobs = await api('/api/jobs'); } catch (e) { error = e.message || String(e); } // server away: ask again later
    busy.current = false;
    if (jobs) { jobs.filter(live).forEach(j => seen.current.add(j.id)); setGot({ list: jobs, loaded: true, error: '' }); }
    else setGot(g => ({ ...g, error }));
    timer.current = setTimeout(look, again.current ? 0 : jobs?.some(live) ? 3000 : 15000);
    again.current = false;
  }, []);
  useEffect(() => {
    look();
    document.addEventListener('visibilitychange', look);
    window.addEventListener(JOB_STARTED, look);
    return () => { clearTimeout(timer.current); document.removeEventListener('visibilitychange', look); window.removeEventListener(JOB_STARTED, look); };
  }, [look]);
  const waiting = list.filter(j => j.status === 'queued').reverse(); // the list is newest first; the queue runs oldest first
  const run = list.find(j => j.status === 'running') || waiting.shift();
  return { list, loaded: got.loaded, error: got.error, run, waiting, ended: !run && list.find(j => seen.current.has(j.id)), refresh: look };
}

/* m: mascot motion, c: pill class, p: pill text, t: title, h: the one sentence */
function duty({ list, run, ended }) {
  if (run) {
    const step = fromServer(run.stepCode, run.stepArgs, run.step);
    return { m: 'working', c: 'work', p: run.percent != null ? run.percent + '%' : step, s: run.percent != null && step,
      t: run.percent != null ? along(step, run.percent + '%') : step, h: along(nameOf(run), timeLeft(run)) };
  }
  if (ended?.status === 'error') return { m: 'error', c: 'err', p: tx('DUTY_STOPPED'), t: tx('DUTY_STOPPED'), h: named(nameOf(ended), fromServer(ended.errorCode, ended.errorArgs, ended.error)) };
  if (ended) return { m: 'success', c: 'ok', p: tx('DUTY_DONE'), t: tx('DUTY_DONE_TITLE'), h: tx('DUTY_DONE_HINT', nameOf(ended)) };
  if (list.length) return { m: 'idle', c: 'idle', p: tx('DUTY_IDLE'), t: tx('DUTY_IDLE'), h: tx('QUEUE_EMPTY') };
  return { m: 'sleep', c: 'idle', p: tx('DUTY_NONE'), t: tx('DUTY_NONE_TITLE'), h: tx('DUTY_NONE_HINT') };
}

const Bar = ({ pct, ...rest }) => <span className={'bar' + (pct == null ? ' indet' : '')} {...rest}><i style={pct != null ? { width: pct + '%', animation: 'none' } : undefined} /></span>;

export default function JobPill({ jobs, go, history }) {
  const { run, waiting, refresh } = jobs, d = duty(jobs);
  const [open, setOpen] = useState(false);
  const box = useDialog(open, () => setOpen(false));
  const here = useRef(null);
  useEffect(() => { // a press outside closes it
    if (!open) return;
    const out = e => { if (!here.current.contains(e.target)) setOpen(false); };
    document.addEventListener('mousedown', out);
    return () => document.removeEventListener('mousedown', out);
  }, [open]);
  const cancel = id => cancelJob(id).then(refresh);
  return <div className="duty" ref={here}>
    <button type="button" className={'pill ' + d.c + (run?.percent != null ? ' has-pct' : '')} id="duty" aria-haspopup="dialog" aria-expanded={open} aria-controls={open ? 'duty-panel' : undefined}
      title={along(d.t, d.h)}
      aria-label={along(tx('NEKO_ON_DUTY', d.t), waiting.length > 0 && tx('DUTY_WAITING_N', waiting.length))} onClick={() => setOpen(!open)}>
      <Mascot motion={d.m} size={32} /><i className="lamp" aria-hidden="true" />
      <b>{d.p}</b>{d.s && <span className="cut stage-name">{d.s}</span>}
      {run && <Bar pct={run.percent} aria-hidden="true" />}
      {waiting.length > 0 && <span className="q">{tx('DUTY_WAITING_N', waiting.length)}</span>}
    </button>
    {/* the end of a job, on whatever page the user is */}
    <span className="hm-sr" role="status">{!run && jobs.ended ? named(nameOf(jobs.ended), d.t) : ''}</span>
    {open && <section className="dlg dpanel" id="duty-panel" role="dialog" aria-modal="true" aria-label={tx('NEKO_PANEL')} tabIndex={-1} ref={box}>
      <div className="stage"><Mascot motion={d.m} size={72} /><div><b>{d.t}</b><p translate="no" title={d.h} className={d.h.length > 140 ? 'clamp-3' : undefined}>{d.h}</p></div></div>
      <div className="flat"><b>{d.t}</b><p translate="no" title={d.h} className={d.h.length > 140 ? 'clamp-3' : undefined}>{d.h}</p></div>
      {(run || d.m === 'sleep') && <div className="pbody">
        {run && <div className="r"><Bar pct={run.percent} role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={run.percent ?? undefined} aria-label={tx('PROGRESS_OF', nameOf(run))} />
          <button type="button" className="btn sm bad" id="duty-cancel" onClick={() => cancel(run.id)}>{tx('CANCEL')}</button></div>}
        {waiting.length > 0 && <><h3>{tx('WAITING')} <span>{tx('QUEUE_N_IN_TURN', waiting.length)}</span></h3>
          <ol className="dq">{waiting.map((j, i) => <li key={j.id}><MidCut text={nameOf(j)} /><small>{tx('QUEUE_NTH', i + 1)}</small>
            <button type="button" className="btn sm quiet" onClick={() => cancel(j.id)}>{tx('UNQUEUE')}</button></li>)}</ol></>}
        {!run && <p>{tx('QUEUE_EMPTY')}</p>}
      </div>}
      {history && <div className="pfoot"><button type="button" className="btn sm quiet" onClick={() => { setOpen(false); go('history'); }}>{tx('OPEN_NAMED', history.name)}</button></div>}
    </section>}
  </div>;
}
