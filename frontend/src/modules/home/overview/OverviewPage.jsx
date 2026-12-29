/* Tổng quan: start (drop a file or paste a link), continue the latest jobs, other functions, and the facts of this machine. */
import { tx, fromServer, named, listed, along } from '../../../i18n/core.js';
import { useEffect, useId, useRef, useState } from 'react';
import { useApp } from '../../../context.jsx';
import { api } from '../../../lib/api.js';
import { useModules } from '../../../lib/needs.js';
import { available } from '../../../lib/features.js';
import { LABELS } from '../../../components/job.jsx';
import { Empty } from '../../../components/ui.jsx';
import MidCut from '../../../components/MidCut.jsx';
import { stepText } from '../../../components/Progress.jsx';
import { setOpen, setSource } from '../handoff.js';
import { isLive, useJobList, when } from '../useJobList.js';
import '../home.css';

const OTHER = [ // [id, name, about]: the main functions besides Video
  ['comic', tx('IMAGE_TRANSLATION'), tx('TRANSLATE_TEXT_IMAGES_PUT_BACK_PLACE')],
  ['script', tx('READ_SCRIPT'), tx('READ_SINGLE_MULTI_ROLE_SCRIPTS_INTO')],
  ['library', tx('VOICE_LIBRARY'), tx('DOWNLOAD_ADD_MANAGE_READING_VOICES')],
  ['workflow', tx('WORKFLOW'), tx('CONNECT_STEPS_INTO_PIPELINE_RUN_ONE')],
  ['post', tx('POSTING_SCHEDULE'), tx('SCHEDULE_VIDEO_POSTS_CONNECTED_CHANNELS')],
];
const STATUS = { queued: tx('WAITING'), running: tx('RUNNING'), done: tx('HM_DONE'), error: tx('ERROR_2') };

/* one action per row: where it leads and what it is called */
function action(j) {
  if (j.status === 'error') return { to: j.kind || 'video', text: tx('RETRY') }; // kind: the page of a comic, script or crawl job
  if (j.status === 'done' && j.review) return { to: 'history', text: tx('KEEP_EDITING'), open: true };
  if (j.status === 'done' && j.files?.video) return { to: 'history', text: tx('CONTINUE'), open: true };
  return { to: 'history', text: tx('OPEN') }; // nothing to open yet (running) or nothing to continue (images): the Jobs page only
}

function Row({ j, go, jobsPage }) {
  const a = action(j), live = isLive(j), err = fromServer(j.errorCode, j.errorArgs, j.error);
  const kind = j.files?.cbz ? tx('HM_KIND_IMAGES') : tx('HM_KIND_VIDEO');
  const outs = listed(Object.keys(j.files || {}).map(k => LABELS[k] || k));
  const name = (j.stem || j.id) + (j.tgt ? ' → ' + j.tgt : '');
  return <li className="hm-row">
    <div className="hm-main"><b className="hm-name" translate="no" title={name}><MidCut text={j.stem || j.id} />{j.tgt && <span className="hm-tgt"> → {j.tgt}</span>}</b>
      <small className="hm-cut" title={err || undefined}>{err ? err.slice(0, 120) : live ? stepText(j) : outs || kind}</small></div>
    <small className="hm-time">{when(j.created)}</small>
    <span className={'hm-chip ' + j.status}>{STATUS[j.status] || j.status}</span>
    {(jobsPage || a.to !== 'history') && <button type="button" className="btn sm" aria-label={named(a.text, name)} onClick={() => { if (a.open) setOpen(j.id); go(a.to); }}>{a.text}</button>}
  </li>;
}

/* what is installed and which version runs, from the endpoints of the settings pages; a fact that cannot be read says so */
function useFacts(active) {
  const [f, setF] = useState(null);
  useEffect(() => {
    if (!active) return;
    let dead = false;
    api('/api/update').then(u => u, () => undefined).then(update => { if (!dead) setF({ update }); });
    return () => { dead = true; };
  }, [active]);
  return f;
}

export default function OverviewPage({ active }) {
  const { go, setVideoPatch, hidden, s, posting } = useApp();
  const jobsPage = !hidden.includes('history');
  const { jobs, error, reload } = useJobList(active);
  const facts = useFacts(active), modules = useModules();
  const [over, setOver] = useState(false);
  const [link, setLink] = useState('');
  const [bad, setBad] = useState('');
  const pick = useRef(null);
  const linkId = useId();

  const send = list => {
    const files = [...list];
    if (!files.length) return;
    setSource({ files });
    setVideoPatch({ srcMode: 'file' });
    go('video');
  };
  const sendLink = e => {
    e.preventDefault();
    const url = link.trim();
    if (!/^https?:\/\/\S+$/i.test(url)) return setBad(tx('HM_LINK_BAD'));
    setBad('');
    setVideoPatch({ srcMode: 'link', url });
    go('video');
  };

  const recent = (jobs || []).slice(0, 5);
  const mod = id => modules?.find?.(m => m.id === id);
  const gpu = mod('gpu'), xtts = mod('xtts'), up = facts?.update;
  const dash = '—';
  const rows = [
    [tx('HM_F_PROC'), !modules ? dash : gpu?.installed ? tx('HM_F_GPU_ON') : tx('HM_F_CPU')],
    [tx('HM_F_XTTS'), !modules || !xtts ? dash : xtts.installed ? tx('HM_F_XTTS_ON') : <button type="button" className="hm-link" onClick={() => go('machine')}>{tx('HM_F_XTTS_OFF')}</button>],
    [tx('HM_F_AI'), s.refine ? s.refine : tx('HM_F_AI_OFF')],
    [tx('HM_F_VER'), !up ? dash : along(up.current || tx('RUNNING_FROM_SOURCE'), up.state === 'current' ? tx('HM_F_LATEST') : up.latest && ['available', 'ready', 'downloading'].includes(up.state) && tx('HM_F_NEW', up.latest))],
  ];

  return <div className="hm">
    <section className={'hm-drop' + (over ? ' over' : '')} aria-label={tx('HM_DROP_TITLE')}
      onDragOver={e => { e.preventDefault(); setOver(true); }} onDragLeave={e => { if (!e.currentTarget.contains(e.relatedTarget)) setOver(false); }}
      onDrop={e => { e.preventDefault(); setOver(false); send(e.dataTransfer.files); }}>
      <div>
        <h3>{tx('HM_DROP_TITLE')}</h3>
        <p className="hint">{tx('HM_DROP_HINT')}</p>
        <div className="hm-acts">
          <input type="file" ref={pick} id="hm-file" accept="video/*,audio/*" multiple hidden onChange={e => { send(e.target.files); e.target.value = ''; }} />
          <button type="button" className="go" id="hm-choose" onClick={() => pick.current.click()}>{tx('HM_CHOOSE_FILES')}</button>
          <form className="hm-link" onSubmit={sendLink} noValidate>
            <label className="hm-sr" htmlFor={linkId}>{tx('HM_LINK_LABEL')}</label>
            <input type="url" id={linkId} value={link} placeholder={tx('HM_LINK_PLACEHOLDER')} aria-invalid={!!bad} aria-describedby={bad ? linkId + '-e' : undefined}
              onChange={e => { setLink(e.target.value); setBad(''); }} />
            <button type="submit" className="btn" id="hm-go-link">{tx('HM_TRANSLATE_LINK')}</button>
          </form>
        </div>
        {bad && <p className="err" id={linkId + '-e'} role="alert">{bad}</p>}
      </div>
    </section>

    <div className="hm-cols">
      <section aria-labelledby="hm-cont"><h3 id="hm-cont">{tx('HM_CONTINUE_H')}</h3>
        {error && <p className="err" role="alert">{tx('HM_LOAD_FAILED', error)} <button type="button" className="hm-link" onClick={reload}>{tx('RETRY')}</button></p>}
        {!jobs && !error ? <p className="hint" role="status">{tx('HM_LOADING')}</p>
          : jobs?.length ? <><ul className="hm-list">{recent.map(j => <Row key={j.id} j={j} go={go} jobsPage={jobsPage} />)}</ul>
            {jobsPage && <button type="button" className="btn sm quiet" id="hm-all" onClick={() => go('history')}>{tx('HM_ALL_JOBS')}</button>}</>
          : jobs && <Empty>{tx('HM_EMPTY')}</Empty>}
      </section>
      <section aria-labelledby="hm-other"><h3 id="hm-other">{tx('HM_OTHER_H')}</h3>
        <ul className="hm-jumps">{OTHER.filter(([id]) => !hidden.includes(id) && available(id) && (posting || id !== 'post')).map(([id, name, about]) =>
          <li key={id}><button type="button" className="hm-jump" onClick={() => go(id)}><b>{name}</b><small>{about}</small></button></li>)}</ul>
      </section>
    </div>

    <section className="hm-facts" aria-labelledby="hm-facts"><h3 id="hm-facts">{tx('HM_FACTS_H')}</h3>
      <dl>{rows.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
      <p className="hint">{tx('HM_LOCAL')}</p>
    </section>
  </div>;
}
