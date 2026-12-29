/* Channel watch: channels and playlists checked on a schedule, their new videos listed, an action for each new one if chosen. */
import { tx, fromServer, named } from '../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApp } from '../../context.jsx';
import { api } from '../../lib/api.js';
import { Card, Field, Select, Text, Check, Msg, Wide, withCurrent } from '../../components/ui.jsx';
import Progress from '../../components/Progress.jsx';
import { JOB_STARTED } from '../../components/job.jsx';
import ExcelBar from '../../components/ExcelBar.jsx';

const when = t => t ? new Date(t).toLocaleString(document.documentElement.lang || 'vi') : ''; // as the page's language writes it, not the browser's
const RUN = { queued: 'WAITING', running: 'RUNNING', ok: 'DONE_2', error: 'ERROR_2' };
const wrap = { overflowWrap: 'anywhere' }; // a link without a name must not push the buttons out of the card
// a select cannot wrap its text: the action list is as wide as its choice ("Run workflow: <name>"), under the minutes in one column, and the two buttons go one under the other when the row is short of room
const ACTION = { display: 'block', width: 'auto', fieldSizing: 'content', minWidth: 130, maxWidth: 280, marginTop: 6 };

export default function ChannelsPage({ active }) {
  const { go, setVideoPatch } = useApp();
  const [data, setData] = useState({ channels: [], videos: [], flows: [], perCheck: 3, minMinutes: 30 });
  const [url, setUrl] = useState('');
  const [every, setEvery] = useState(60);
  const [action, setAction] = useState('');
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState(null);
  const asked = useRef(0); // a poll that left before a change and answers after it must not undo it on screen
  const load = useCallback(() => {
    const n = ++asked.current;
    return api('/api/channels').then(x => { if (n === asked.current) { setData(x); setMsg(m => m?.load ? null : m); } }).catch(e => { if (n === asked.current) setMsg({ text: e.message, load: true }); });
  }, []);

  useEffect(() => {
    if (!active) return;
    load();
    const timer = setInterval(load, 5000);
    return () => clearInterval(timer);
  }, [active, load]);

  const actions = [['', tx('ONLY_LIST_NEW_VIDEOS')], ['download', tx('DOWNLOAD_AUTOMATICALLY')], ...data.flows.map(f => ['workflow:' + f.id, tx('RUN_WORKFLOW_NAMED', f.name || f.id)])];
  const names = Object.fromEntries(data.channels.map(c => [c.id, c.name || c.url]));
  const run = async (fn, ok) => {
    setBusy(true); setMsg(null);
    try { const r = await fn(); if (ok) setMsg({ ok: true, text: ok(r) }); await load(); }
    catch (e) { setMsg({ text: e.message }); }
    setBusy(false);
  };
  const add = () => run(async () => { await api('/api/channels', { body: { url, everyMinutes: Number(every) || 60, action, enabled: true } }); setUrl(''); });
  const edit = (c, patch) => run(() => api('/api/channels/' + c.id, { method: 'PUT', body: patch }));
  const remove = c => confirm(tx('DELETE') + ' ' + (c.name || c.url) + '?') && run(() => api('/api/channels/' + c.id, { method: 'DELETE' }));
  const check = c => run(() => api('/api/channels/' + c.id + '/check', { body: {} }), r => tx('FOUND_NEW_VIDEOS', r.found));
  const download = v => run(async () => { await api('/api/channels/videos/' + v.id + '/download', { body: {} }); window.dispatchEvent(new Event(JOB_STARTED)); });
  const translate = v => { setVideoPatch(v.job?.status === 'done' && v.job.path ? { srcMode: 'local', local: v.job.path } : { srcMode: 'link', url: v.url }); go('video'); };

  const state = v => {
    const err = fromServer(v.errorCode, v.errorArgs, v.error), j = v.job;
    if (j) { // a download by hand after a failed action: the download is what counts now
      const jerr = fromServer(j.errorCode, j.errorArgs, j.error); return j.status === 'done' ? tx('DONE_2') : jerr ? <span className="warn">{jerr}</span> : <Progress job={j} />; }
    if (err) return <span className="warn">{err}</span>;
    if (v.run) return tx('WORKFLOW_STARTED') + (RUN[v.runStatus] ? ' · ' + tx(RUN[v.runStatus]) : '');
    return <b className="ok">{tx('NEW_VIDEO_BADGE')}</b>;
  };

  return <>
    <Card title={tx('CHANNEL_WATCH')}>
      <label className="f" htmlFor="ch-url">{tx('CHANNEL_LINK_LABEL')}</label>
      <Text id="ch-url" value={url} onChange={setUrl} placeholder="https://www.youtube.com/@…/videos · https://space.bilibili.com/…/video" />
      <div className="grid">
        <Field label={tx('CHECK_EVERY_MINUTES')}><Text id="ch-every" type="number" min={data.minMinutes} value={every} onChange={setEvery} /></Field>
        <Field label={tx('WITH_NEW_VIDEOS')}><Select id="ch-action" value={action} onChange={setAction} options={actions} /></Field>
      </div>
      <button type="button" className="go" id="ch-add" disabled={busy || !url.trim()} onClick={add}>{tx('ADD_CHANNEL')}</button>
      <Msg msg={msg} />
      <p className="hint">{tx('CHANNEL_WATCH_HINT', data.perCheck)}</p>
      {data.channels.length > 0 && <p className="hint" id="ch-hash-hint">{tx('CHANNEL_HASH_VIDEOS_HINT')}</p>}
      <p className="hint">{tx('DOWNLOAD_RIGHTS_NOTE')}</p>
      <ExcelBar list="channels" onDone={load} />
      <Wide id="ch-list" label={tx('CHANNEL_WATCH')}>{data.channels.length ? <table className="lt"><tbody><tr><th>{tx('CHANNEL')}</th><th>{tx('CHECK_EVERY_MINUTES')}<br />{tx('WITH_NEW_VIDEOS')}</th><th>{tx('STATUS')}</th><th aria-label={tx('ACTIONS')} /></tr>
        {data.channels.map(c => { const err = fromServer(c.errorCode, c.errorArgs, c.error), of = label => named(label, c.name || c.url); return <tr key={c.id}>
          <td translate="no" style={wrap}><a translate="no" href={c.url} target="_blank" rel="noopener noreferrer" style={{ color: 'var(--accent)' }}>{c.name || c.url}</a></td>
          <td><input type="number" min={data.minMinutes} defaultValue={c.everyMinutes} key={c.everyMinutes} style={{ width: 80 }} aria-label={of(tx('CHECK_EVERY_MINUTES'))}
            onBlur={e => { // the server keeps 30 minutes to a week: show what is kept
              const n = Math.min(10080, Math.max(data.minMinutes, Math.round(Number(e.target.value)) || c.everyMinutes)); e.target.value = n;
              if (n !== c.everyMinutes) edit(c, { everyMinutes: n }); }} />
            <Select value={c.action} onChange={a => edit(c, { action: a })} options={withCurrent(actions, c.action, tx('RUN_WORKFLOW_NAMED', c.action.slice(9)))} aria-label={of(tx('WITH_NEW_VIDEOS'))} style={ACTION} /></td>
          <td style={{ minWidth: 135 }}><Check checked={c.enabled} onChange={on => edit(c, { enabled: on })} aria-label={of(tx('ON'))}>{tx('ON')}</Check>
            <span className="hint">{c.checking ? tx('CHECKING') : c.lastChecked ? tx('LAST_CHECKED_AT', when(c.lastChecked)) : tx('NOT_CHECKED_YET')}</span>
            {err && <><br /><span className="warn">{err}</span></>}
            <br /><Check small checked={!!c.fragmentVideos} onChange={on => edit(c, { fragmentVideos: on })} aria-label={of(tx('CHANNEL_HASH_VIDEOS'))} title={tx('CHANNEL_HASH_VIDEOS_HINT')}>{tx('CHANNEL_HASH_VIDEOS')}</Check></td>
          <td className="act" style={{ whiteSpace: 'normal' }}><button type="button" className="pick" disabled={busy || c.checking} aria-label={of(tx('CHECK_NOW'))} onClick={() => check(c)}>{tx('CHECK_NOW')}</button>{' '}
            <button type="button" className="pick" aria-label={of(tx('DELETE'))} onClick={() => remove(c)}>{tx('DELETE')}</button></td>
        </tr>; })}
      </tbody></table> : <p className="hint">{tx('NO_CHANNELS_YET')}</p>}</Wide>
    </Card>
    <Card title={tx('NEW_CHANNEL_VIDEOS')}>
      <Wide id="ch-videos" label={tx('NEW_CHANNEL_VIDEOS')}>{data.videos.length ? <table className="lt"><tbody><tr><th>{tx('TITLE')}</th><th>{tx('CHANNEL')}</th><th>{tx('STATUS')}</th><th aria-label={tx('ACTIONS')} /></tr>
        {data.videos.map(v => <tr key={v.id}>
          <td translate="no" style={wrap}><a translate="no" href={v.url} target="_blank" rel="noopener noreferrer" style={{ color: 'var(--accent)' }}>{v.title || v.url}</a><br /><span className="hint">{when(v.found)}</span></td>
          <td translate="no" style={wrap}>{names[v.channel] || ''}</td>
          <td>{state(v)}</td>
          <td className="act">{(!v.job || v.job.status === 'error') && <><button type="button" className="pick" disabled={busy} aria-label={named(tx('DOWNLOAD'), v.title || v.url)} onClick={() => download(v)}>{tx('DOWNLOAD')}</button>{' '}</>}
            <button type="button" className="pick" aria-label={named(tx('TRANSLATE_THIS_VIDEO'), v.title || v.url)} onClick={() => translate(v)}>{tx('TRANSLATE_THIS_VIDEO')}</button></td>
        </tr>)}
      </tbody></table> : <p className="hint">{tx('NONE_YET_2')}</p>}</Wide>
    </Card>
  </>;
}
