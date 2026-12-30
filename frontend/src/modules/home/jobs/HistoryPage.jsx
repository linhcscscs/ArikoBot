/* Công việc: every job, with filter tabs and the actions of a row. Moved here from modules/system (feature id 'history', address #history). */
import { tx, fromServer, named } from '../../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { api } from '../../../lib/api.js';
import { Empty, Wide } from '../../../components/ui.jsx';
import { LABELS, fileUrl, ReviewPanel } from '../../../components/job.jsx';
import NextSteps from '../../../components/NextSteps.jsx';
import { stepText } from '../../../components/Progress.jsx';
import { peekOpen, takeOpen } from '../handoff.js';
import { isLive, useJobList } from '../useJobList.js';
import { whenShort } from '../../../lib/format.js';
import '../home.css';

const STATUS = { queued: tx('WAITING'), running: tx('RUNNING'), done: tx('HM_DONE'), error: tx('ERROR_2') };
const FILTERS = [['all', tx('ALL'), () => true], ['run', tx('RUNNING'), isLive], ['done', tx('HM_DONE'), j => j.status === 'done'], ['error', tx('ERROR_2'), j => j.status === 'error']];

export default function HistoryPage({ active }) {
  const { jobs, error, reload } = useJobList(active);
  const [opened, setOpened] = useState(null); // the job whose draft / next steps are shown below
  const [filter, setFilter] = useState('all');
  const panel = useRef(null);
  // it opens under the list, below the fold once there are a few jobs: go there, the keyboard too
  useEffect(() => { panel.current?.scrollIntoView(); panel.current?.focus({ preventScroll: true }); }, [opened]);
  // the overview sends the job it wants opened
  useEffect(() => {
    if (!active || !jobs) return;
    const id = peekOpen(), job = id && jobs.find(j => j.id === id);
    if (!job || job.status !== 'done' || !(job.review || job.files?.video)) return; // a list older than the job: keep the request for the next answer
    takeOpen();
    setOpened(job);
    setFilter('all');
  }, [active, jobs]);
  const act = async (id, remove) => {
    if (remove && !confirm(tx('DELETE_JOB_FILES'))) return;
    // cancel=true: a job that ended since the list was read answers 409 and keeps its files
    const ok = await api('/api/jobs/' + id + (remove ? '' : '?cancel=true'), { method: 'DELETE' }).then(() => true, e => { if (e.status !== 409) alert(e.message); return e.status === 409; });
    if (remove && ok) localStorage.removeItem('vt-draft-' + id); // its unfinished edits have nothing to return to
    reload();
  };
  const test = FILTERS.find(f => f[0] === filter)[2], shown = (jobs || []).filter(test);

  return <><section className="hm-jobs" aria-label={tx('TASK')}>
    {error && <p className="err" role="alert">{tx('HM_LOAD_FAILED', error)} <button type="button" className="hm-link" onClick={reload}>{tx('RETRY')}</button></p>}
    <div className="hm-tabs" role="group" aria-label={tx('HM_FILTER')}>
      {FILTERS.map(([id, name, f]) => <button type="button" key={id} className="hm-tab" aria-pressed={filter === id} onClick={() => setFilter(id)}>
        {name}<small>{(jobs || []).filter(f).length}</small></button>)}
    </div>
    <Wide id="hist" className="hm-scroll" label={tx('PAST_JOBS')}>{!jobs && !error ? <p className="hint" role="status">{tx('HM_LOADING')}</p>
      : shown.length ? <table className="lt"><tbody><tr><th>{tx('AT_2')}</th><th>{tx('SOURCE')}</th><th>{tx('STATUS')}</th><th>{tx('RESULT')}</th><th aria-label={tx('ACTIONS')} /></tr>
      {shown.map(j => { const live = isLive(j), err = fromServer(j.errorCode, j.errorArgs, j.error), name = (j.stem || j.id) + (j.tgt ? ' → ' + j.tgt : ''); return <tr key={j.id}>
        <td>{whenShort(j.created)}</td><td translate="no">{name}</td>
        <td><span className={'hm-chip ' + j.status}>{STATUS[j.status] || j.status}{j.status === 'running' && ' · ' + stepText(j)}</span>{err && <small className="hm-why" title={err}>{err.length > 200 ? err.slice(0, 200) + '…' : err}</small>}</td>
        <td className="hm-files">{Object.entries(j.files || {}).map(([k, n]) => <a key={k} href={fileUrl(j.id, n)} download aria-label={named(LABELS[k] || k, name)}>{LABELS[k] || k}</a>)}</td>
        <td className="act">{j.status === 'done' && (j.review || j.files?.video) && <><button type="button" className="pick open-job" aria-label={named(j.review ? tx('KEEP_EDITING') : tx('CONTINUE'), name)} onClick={() => setOpened({ ...j })}>{j.review ? tx('KEEP_EDITING') : tx('CONTINUE')}</button>{' '}</>}
          <button type="button" className="pick" aria-label={named(live ? tx('CANCEL') : tx('DELETE'), name)} onClick={() => act(j.id, !live)}>{live ? tx('CANCEL') : tx('DELETE')}</button></td></tr>; })}
    </tbody></table> : jobs?.length ? <p className="hint">{tx('HM_NONE_IN_FILTER')}</p> : jobs && <Empty>{tx('NO_JOBS_YET')}</Empty>}</Wide>
    <p className="hint">{tx('JOBS_RUN_ONE_AT_TIME_LATER', <code>data/</code>)}</p>
  </section>
  {opened && jobs?.some(j => j.id === opened.id) && <div key={opened.id} id="opened" ref={panel} role="region" aria-label={opened.stem || opened.id} tabIndex={-1}>
    {opened.review ? <ReviewPanel job={opened} /> : <NextSteps job={opened} />}</div>}
  </>;
}
