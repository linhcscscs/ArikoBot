/* Download videos: links or an app's share text in, a look at each link, one job per chosen video, kept on this machine. */
import { tx, fromServer } from '../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api } from '../../lib/api.js';
import { Card, Area, Check, PathInput, Msg } from '../../components/ui.jsx';
import { NeedNote } from '../../components/NeedGate.jsx';
import Progress from '../../components/Progress.jsx';
import { fileUrl, cancelJob, JOB_STARTED } from '../../components/job.jsx';

const MAX = 20; // DownloadLinks.Max on the server
let waiting = ''; // a link another page hands over (the Affiliate page), read when this page is shown
export const fillDownload = text => { waiting = text; };

const clock = s => s == null ? '' : `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, '0')}`;
const mb = n => n == null ? '' : (n / 1e6).toFixed(n < 1e7 ? 1 : 0) + ' MB';

export default function DownloadPage({ active }) {
  const { go, patchDraft, setVideoPatch, posting } = useApp();
  const [text, setText] = useState('');
  const [found, setFound] = useState(null); // probe items
  const [chosen, setChosen] = useState([]); // urls
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState(null);
  const [list, setList] = useState([]);
  const [cookies, setCookies] = useState('');
  const [cmsg, setCmsg] = useState(null);
  const asked = useRef(0); // the links checked: an answer for text changed since is dropped

  const load = useCallback(() => api('/api/downloads').then(setList).catch(e => setMsg({ text: e.message })), []);
  useEffect(() => {
    if (!active) return;
    if (waiting) { asked.current++; setText(waiting); setFound(null); waiting = ''; }
    api('/api/downloads/cookies').then(r => setCookies(r.path)).catch(() => {});
    load();
  }, [active, load]);
  const running = list.some(x => x.status === 'queued' || x.status === 'running');
  useEffect(() => { // follow the jobs while one is still going
    if (!active || !running) return;
    const timer = setInterval(load, 1500);
    return () => clearInterval(timer);
  }, [active, running, load]);

  const probe = async () => {
    setBusy(true); setMsg(null); setFound(null);
    const n = ++asked.current;
    try {
      const r = await api('/api/downloads/probe', { body: { text } });
      if (n !== asked.current) return setBusy(false);
      setFound(r.items); setChosen(r.items.filter(x => !x.errorCode && !x.error).map(x => x.url));
    } catch (e) { if (n === asked.current) setMsg({ text: e.message }); }
    setBusy(false);
  };
  const start = async () => {
    if (!chosen.length) return setMsg({ text: tx('NO_VIDEO_SELECTED') });
    setBusy(true); setMsg(null);
    try { await api('/api/downloads', { body: { urls: chosen } }); window.dispatchEvent(new Event(JOB_STARTED)); setFound(null); await load(); }
    catch (e) { setMsg({ text: e.message }); }
    setBusy(false);
  };
  const saveCookies = async () => {
    try { await api('/api/downloads/cookies', { method: 'PUT', body: { path: cookies.trim() } }); setCmsg({ ok: true, text: tx('COOKIES_PATH_SAVED') }); }
    catch (e) { setCmsg({ text: e.message }); }
  };
  const remove = async x => {
    if (x.status === 'queued' || x.status === 'running') return cancelJob(x.id).then(load);
    if (!confirm(tx('DELETE') + ' ' + (x.title || x.url) + '?')) return;
    await api('/api/jobs/' + x.id, { method: 'DELETE' }).catch(e => setMsg({ text: e.message }));
    load();
  };
  const translate = x => { setVideoPatch({ srcMode: 'local', local: x.path }); go('video'); };
  const post = x => { patchDraft({ jobId: x.id, title: (x.title || '').replace(/[<>]/g, '').slice(0, 100) }); go('post'); };

  return <>
    <Card title={tx('DOWNLOAD_VIDEOS')}>
      <label className="f" htmlFor="dl-text">{tx('DOWNLOAD_LINKS_LABEL')}</label>
      <Area id="dl-text" rows="5" value={text} onChange={v => { asked.current++; setText(v); setFound(null); }} placeholder={'https://www.bilibili.com/video/BV…\n7.94 复制打开抖音，看看【…】 https://v.douyin.com/…/'} />
      {/youtu\.?be/i.test(text) && <NeedNote id="youtube" />}
      <p className="hint">{tx('DOWNLOAD_LINKS_HINT', MAX)}</p>
      <button type="button" className="go" id="dl-probe" style={{ marginTop: 10 }} disabled={busy || !text.trim()} onClick={probe}>{busy && !found ? tx('CHECKING') : tx('CHECK')}</button>
      {found && <div id="dl-found" style={{ marginTop: 12 }}>
        {found.map((x, i) => { const err = fromServer(x.errorCode, x.errorArgs, x.error); return <div className="voice-item" key={i}>
          {err ? <div><b translate="no">{x.link}</b><br /><span className="warn">{err}</span></div>
            : <Check checked={chosen.includes(x.url)} onChange={on => setChosen(c => on ? [...c, x.url] : c.filter(u => u !== x.url))}>
              <b translate="no">{x.title || x.url}</b> <span className="hint">{[x.site, clock(x.duration), x.via === 'page' && tx('FOUND_ON_THE_PAGE')].filter(Boolean).join(' · ')}</span>
              {x.playlist && <><br /><span className="hint">{tx('PLAYLIST_ONLY_FIRST_VIDEO')}</span></>}</Check>}
        </div>; })}
        <button type="button" className="go" id="dl-go" style={{ marginTop: 10 }} disabled={busy || !chosen.length} onClick={start}>{tx('DOWNLOAD_SELECTED_VIDEOS', chosen.length)}</button>
      </div>}
      <Msg msg={msg} />
      <p className="hint">{tx('DOWNLOAD_RIGHTS_NOTE')}</p>
      <details style={{ marginTop: 10 }}><summary>{tx('COOKIES_FILE_LABEL')}</summary>
        <label className="f" htmlFor="dl-cookies" style={{ marginTop: 10 }}>cookies.txt</label>
        <div className="pathrow"><div style={{ flex: 1 }}><PathInput id="dl-cookies" value={cookies} onChange={setCookies} placeholder="C:\Users\…\cookies.txt" /></div>
          <button type="button" className="pick" id="dl-cookies-save" onClick={saveCookies}>{tx('SAVE')}</button></div>
        <p className="hint">{tx('COOKIES_FILE_HINT')}</p><Msg msg={cmsg} />
      </details>
    </Card>
    <Card title={tx('DOWNLOADED_VIDEOS')}>
      <div id="dl-list">{list.length ? <table className="lt"><tbody><tr><th>{tx('TITLE')}</th><th>{tx('SIZE')}</th><th>{tx('STATUS')}</th><th aria-label={tx('ACTIONS')} /></tr>
        {list.map(x => { const err = fromServer(x.errorCode, x.errorArgs, x.error), done = x.status === 'done'; return <tr key={x.id}>
          <td translate="no"><a translate="no" href={x.page || x.url} target="_blank" rel="noopener noreferrer" style={{ color: 'var(--accent)' }}>{x.title || x.url}</a>
            <br /><span className="hint">{[x.site, clock(x.duration)].filter(Boolean).join(' · ')}</span></td>
          <td>{mb(x.size)}</td>
          <td>{done ? tx('DONE_2') : err ? <span className="warn">{err}</span> : <Progress job={x} />}</td>
          <td className="act">
            {done && <><a className="pick" href={fileUrl(x.id, x.file)} download>{tx('DOWNLOAD')}</a>{' '}
              <button type="button" className="pick" onClick={() => translate(x)}>{tx('TRANSLATE_THIS_VIDEO')}</button>{' '}
              {posting && <><button type="button" className="pick" onClick={() => post(x)}>{tx('POST')}</button>{' '}</>}</>}
            <button type="button" className="pick" onClick={() => remove(x)}>{done || x.status === 'error' ? tx('DELETE') : tx('CANCEL')}</button>
          </td></tr>; })}
      </tbody></table> : <p className="hint">{tx('NONE_YET_2')}</p>}</div>
    </Card>
  </>;
}
