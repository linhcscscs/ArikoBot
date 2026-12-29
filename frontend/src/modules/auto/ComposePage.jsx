/* 2.1 F3 "compose": make an MP4 from an HTML template and JSON data, rendered on this machine (ComposeController.cs).
   Pick a shipped template or paste HTML, edit the {{key}} data, preview one frame, render (synchronous, cancellable),
   play and keep the files of this session. Design: docs/design/agy-2.1-s6-compose-ui.md. */
import { tx, fromServer, named } from '../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../context.jsx';
import { responseError } from '../../lib/api.js';
import { useComposeMeta, templateLabel, sizeLabel, parseJsonObject, formatBytes } from '../../lib/compose.js';
import { Card, Field, Msg, Empty, Wide, PathInput, Select, Text, Area } from '../../components/ui.jsx';
import Mascot from '../../components/Mascot.jsx';
import './compose.css';

const MAX_HTML = 2_000_000; // Compose.MaxHtmlChars
const vidUrl = name => '/api/compose/video/' + encodeURIComponent(name);
const dirOf = p => p.slice(0, Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\')));
const asNumber = s => parseFloat(String(s).replace(',', '.'));

export default function ComposePage({ active }) {
  const { setup } = useApp();
  const [meta, retryMeta] = useComposeMeta(active);
  const [mode, setMode] = useState('template'); // 'template' | 'html'; both values are kept when switching
  const [template, setTemplate] = useState('');
  const [html, setHtml] = useState('');
  const [dataText, setDataText] = useState('');
  const [dataTouched, setDataTouched] = useState(false);
  const [size, setSize] = useState('1280x720');
  const [fps, setFps] = useState('30');
  const [seconds, setSeconds] = useState('');
  const [name, setName] = useState('');
  const [audio, setAudio] = useState('');
  const [at, setAt] = useState(0);
  const [preview, setPreview] = useState(null); // {url, at, size} — a real PNG frame, never a mock
  const [previewing, setPreviewing] = useState(false);
  const [previewMsg, setPreviewMsg] = useState(null);
  const [rendering, setRendering] = useState(false);
  const [elapsed, setElapsed] = useState(0);
  const [renderMsg, setRenderMsg] = useState(null);
  const [history, setHistory] = useState([]); // renders of this session only: the server lists no folder (S6 has no backend)
  const [activeVideo, setActiveVideo] = useState(null);
  const [copyMsg, setCopyMsg] = useState(null);
  const busy = useRef({ preview: false, render: false }), abort = useRef({}), lastUrl = useRef('');

  const tpl = (meta.meta?.templates || []).find(t => t.id === template);
  const maxSeconds = meta.meta?.maxSeconds || 60;
  const json = parseJsonObject(dataText);
  const sourceOk = mode === 'template' ? !!template : !!html.trim();
  const dur = seconds.trim() === '' ? tpl?.seconds ?? 5 : asNumber(seconds);
  const durOk = Number.isFinite(dur) && dur >= 0.1 && dur <= maxSeconds;
  const eff = durOk ? dur : 5;
  const canSend = setup.ready && sourceOk && json.ok && durOk;

  /* first load: defaults come from the API, and an untouched data box follows the template's {{keys}} (never a made-up sample) */
  useEffect(() => {
    const m = meta.meta;
    if (!m) return;
    setTemplate(old => old || (m.templates[0]?.id || ''));
    setFps(old => (!old || !m.fps.includes(+old)) ? String(m.fps.includes(30) ? 30 : m.fps[0]) : old);
    setSize(old => (m.sizes.includes(old) ? old : m.sizes[0]) || old);
  }, [meta.meta]);
  useEffect(() => {
    if (dataTouched) return;
    setDataText(tpl?.placeholders.length ? JSON.stringify(Object.fromEntries(tpl.placeholders.map(k => [k, ''])), null, 2) : '');
  }, [template, meta.meta]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { setAt(old => Math.min(old, eff)); }, [eff]);
  useEffect(() => () => { abort.current.preview?.abort(); abort.current.render?.abort(); URL.revokeObjectURL(lastUrl.current); }, []);

  /* the payload sends exactly one source, as the controller reads it */
  const payload = extra => ({ ...(mode === 'template' ? { template } : { html }), data: json.value, resolution: size, ...extra });

  const doPreview = async () => {
    if (busy.current.preview || !canSend) return;
    busy.current.preview = true; setPreviewing(true); setPreviewMsg(null);
    const ac = new AbortController(); abort.current.preview = ac;
    try {
      const r = await fetch('/api/compose/preview', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(payload({ at })), signal: ac.signal });
      if (!r.ok) throw responseError(r, await r.text());
      const url = URL.createObjectURL(await r.blob());
      URL.revokeObjectURL(lastUrl.current); lastUrl.current = url;
      setPreview({ url, at, size });
    } catch (e) { if (e.name !== 'AbortError') setPreviewMsg({ text: e.message }); } // a cancel just returns to the older frame
    finally { if (abort.current.preview === ac) abort.current.preview = null; setPreviewing(false); busy.current.preview = false; }
  };

  const doRender = async () => {
    if (busy.current.render || !canSend) return;
    busy.current.render = true; setRendering(true); setElapsed(0); setRenderMsg(null); setCopyMsg(null);
    const ac = new AbortController(); abort.current.render = ac; // aborting reaches the server, which stops Edge and ffmpeg
    const timer = setInterval(() => setElapsed(x => x + 1), 1000);
    try {
      const r = await fetch('/api/compose/render', { method: 'POST', headers: { 'content-type': 'application/json' },
        body: JSON.stringify(payload({ fps: +fps, seconds: seconds.trim() === '' ? null : dur, audio: audio.trim() || null, name: name.trim() || null })), signal: ac.signal });
      if (!r.ok) throw responseError(r, await r.text());
      const d = await r.json();
      const rec = { name: d.name, video: d.video, bytes: d.bytes, ms: d.ms, resolution: size, fps, seconds: dur, at: Date.now() };
      setActiveVideo(rec);
      setHistory(old => [rec, ...old.filter(x => x.name !== rec.name)]);
    } catch (e) { setRenderMsg(e.name === 'AbortError' ? { ok: true, text: tx('COMPOSE_CANCELLED') } : { text: e.message }); }
    finally { clearInterval(timer); setRendering(false); if (abort.current.render === ac) abort.current.render = null; busy.current.render = false; }
  };

  const fillKeys = () => { setDataTouched(true); setDataText(JSON.stringify({ ...Object.fromEntries((tpl?.placeholders || []).map(k => [k, ''])), ...(json.ok ? json.value : {}) }, null, 2)); };
  const copyPath = v => navigator.clipboard.writeText(v.video).then(() => setCopyMsg({ ok: true, text: tx('COPIED_TO_CLIPBOARD') }), () => setCopyMsg({ text: tx('COULD_NOT_OPEN_THE_PICKER') }));
  const play = v => { setActiveVideo(v); setRenderMsg(null); document.getElementById('cp-result')?.scrollIntoView({ block: 'nearest' }); };

  return <div>
    <Card title={tx('COMPOSE_SOURCE')}>
      <div className="seg" role="group" aria-label={tx('COMPOSE_SOURCE')}>
        {[['template', tx('COMPOSE_MODE_TEMPLATE')], ['html', tx('COMPOSE_MODE_HTML')]].map(([k, t]) =>
          <button type="button" key={k} id={'cp-mode-' + k} className={k === mode ? 'on' : ''} aria-pressed={k === mode} onClick={() => setMode(k)}>{t}</button>)}
      </div>
      {mode === 'template' ? <>
        <Field label={tx('COMPOSE_TEMPLATE')}><Select id="cp-template" value={template} onChange={setTemplate} options={(meta.meta?.templates || []).map(t => [t.id, templateLabel(t.id)])} /></Field>
        {tpl && <p className="hint">{tpl.placeholders.length ? tx('COMPOSE_TPL_META', tpl.placeholders.map(p => '{{' + p + '}}').join(', '), tpl.seconds) : tx('COMPOSE_TPL_NO_FIELDS', tpl.seconds)}</p>}
        {!meta.meta && !meta.error && <p className="hint">{tx('COMPOSE_LOADING_TEMPLATES')}</p>}
        {meta.meta && !meta.meta.templates.length && <p className="hint">{fromServer('COMPOSE_NEED_TEMPLATE_OR_HTML')}</p>}
      </> : <>
        <Field label={tx('COMPOSE_HTML_LABEL')}><Area id="cp-html" className="cp-code" rows="10" value={html} onChange={setHtml} placeholder="<!doctype html>… window.__seek = t => {}" maxLength={MAX_HTML} /></Field>
        <p className="hint">{tx('COMPOSE_HTML_HINT')}</p>
        {html.length > 1e5 && <p className="hint">{tx('COMPOSE_HTML_CHARS', html.length, MAX_HTML)}</p>}
      </>}
      {meta.error && !meta.meta && <div className="res err" role="alert">{tx('COMPOSE_LOAD_FAILED', meta.error)}{' '}
        <button type="button" className="pick" id="cp-retry-meta" onClick={retryMeta}>{tx('COMPOSE_RETRY')}</button></div>}
    </Card>

    <Card title={tx('COMPOSE_DATA')}>
      <Field label={tx('COMPOSE_DATA')}><Area id="cp-data" className="cp-code" rows="10" value={dataText} onChange={v => { setDataTouched(true); setDataText(v); }} placeholder='{"title": "…"}' /></Field>
      {!json.ok && <p className="hint err" role="alert">{json.error}</p>}
      <button type="button" className="btn" id="cp-fill-keys" style={{ marginTop: 8 }} disabled={mode !== 'template' || !tpl?.placeholders.length} onClick={fillKeys}>{tx('COMPOSE_FILL_KEYS')}</button>{' '}
      <button type="button" className="btn" id="cp-format-json" style={{ marginTop: 8 }} disabled={!json.ok} onClick={() => setDataText(JSON.stringify(json.value, null, 2))}>{tx('COMPOSE_FORMAT_JSON')}</button>
      <p className="hint">{tx('COMPOSE_DATA_HINT')}</p>
    </Card>

    <Card title={tx('COMPOSE_SETTINGS')}>
      <div className="grid">
        <Field label={tx('COMPOSE_RESOLUTION')}><Select id="cp-size" value={size} onChange={setSize} options={(meta.meta?.sizes || [size]).map(s => [s, sizeLabel(s)])} /></Field>
        <Field label={tx('COMPOSE_FPS')}><Select id="cp-fps" value={fps} onChange={setFps} options={(meta.meta?.fps || [+fps]).map(f => [String(f), String(f)])} /></Field>
        <Field label={tx('COMPOSE_DURATION')}><Text id="cp-seconds" type="number" value={seconds} onChange={setSeconds} min="0.1" max={maxSeconds} step="0.1" placeholder={String(tpl?.seconds ?? 5)} /></Field>
        <Field label={tx('COMPOSE_FILE_NAME')}><Text id="cp-name" value={name} onChange={setName} maxLength={80} placeholder={tx('COMPOSE_FILE_NAME_PH')} /></Field>
      </div>
      <p className="hint">{tx('COMPOSE_DURATION_HINT', tpl?.seconds ?? 5, maxSeconds, Math.round(eff * (+fps || 30)))}</p>
      {!durOk && seconds.trim() !== '' && <p className="hint err" role="alert">{fromServer('COMPOSE_BAD_DURATION')}</p>}
      <Field label={tx('COMPOSE_AUDIO')}><PathInput id="cp-audio" value={audio} onChange={setAudio} placeholder="C:\\Music\\song.mp3" /></Field>
      <p className="hint">{tx('COMPOSE_AUDIO_HINT')}</p>
      <div className="cp-preview-bar">
        <label className="f" htmlFor="cp-at-range">{tx('COMPOSE_PREVIEW_AT')}</label>
        <input type="range" id="cp-at-range" min="0" max={eff} step="0.1" value={Math.min(at, eff)} onChange={e => setAt(+e.target.value)} aria-label={tx('COMPOSE_PREVIEW_AT')} />
        <Text id="cp-at" type="number" value={String(at)} onChange={v => setAt(Math.min(eff, Math.max(0, asNumber(v) || 0)))} min="0" max={eff} step="0.1" aria-label={tx('COMPOSE_PREVIEW_AT')} />
        <button type="button" className="btn pri" id="cp-preview-btn" disabled={!canSend || previewing} onClick={doPreview}>{previewing ? tx('COMPOSE_PREVIEWING') : tx('COMPOSE_PREVIEW_BTN')}</button>
        {previewing && <button type="button" className="pick" id="cp-preview-cancel" onClick={() => abort.current.preview?.abort()}>{tx('CANCEL')}</button>}
      </div>
      {previewing && <div className="bar"><i /></div>}
      <Msg msg={previewMsg} />
      <div className={'cp-frame' + (preview ? ' has-img' : '')}>
        {preview ? <>
          <img id="cp-preview-img" src={preview.url} alt={tx('COMPOSE_PREVIEW_ALT', preview.at, sizeLabel(preview.size))} />
          <p className="hint">{tx('COMPOSE_PREVIEW_CAPTION', preview.at, sizeLabel(preview.size))}</p>
        </> : <p className="hint">{tx('COMPOSE_PREVIEW_EMPTY')}</p>}
      </div>
    </Card>

    <Card title={tx('COMPOSE_RENDER_CARD')}>
      <button type="button" className="go" id="cp-render" disabled={!canSend || rendering} onClick={doRender}>{tx('COMPOSE_RENDER_BTN')}</button>
      {!setup.ready && <p className="hint">{tx('COMPOSE_SETUP_WAIT')}</p>}
      <p className="hint">{tx('COMPOSE_RENDER_HINT')}</p>
      {rendering && <div className="res job-run" role="status"><Mascot motion="working" size={44} />
        <div><p style={{ margin: 0 }}>{tx('COMPOSE_RENDERING', sizeLabel(size), fps, dur, elapsed)}</p><div className="bar"><i /></div></div>
        <button type="button" className="pick" id="cp-cancel" onClick={() => abort.current.render?.abort()}>{tx('CANCEL')}</button></div>}
      <Msg msg={renderMsg} />
      {activeVideo && <div className="res ok" id="cp-result"><Mascot className="aside" motion="success" size={40} />
        <b>{tx('COMPOSE_DONE_META', activeVideo.name, formatBytes(activeVideo.bytes), (activeVideo.ms / 1000).toFixed(1))}</b>
        <video id="cp-video" controls preload="metadata" key={activeVideo.name} style={{ display: 'block', width: '100%', maxHeight: 360, marginTop: 10, borderRadius: 8 }}
          src={vidUrl(activeVideo.name)} onError={() => setRenderMsg({ text: fromServer('NO_VIDEO_FILE_OR_LINK', activeVideo.name) })} />
        <div className="files">
          <a id="cp-download" href={vidUrl(activeVideo.name)} download={activeVideo.name}>{tx('COMPOSE_DOWNLOAD_MP4')}</a>
          <button type="button" className="pick" id="cp-copy-path" onClick={() => copyPath(activeVideo)}>{tx('COMPOSE_COPY_PATH')}</button>
        </div>
        <Msg msg={copyMsg} />
        <p className="hint" translate="no"><code>{activeVideo.video}</code></p>
      </div>}
    </Card>

    <Card title={tx('COMPOSE_FILES_CARD')}>
      {!history.length ? <Empty>{tx('COMPOSE_FILES_EMPTY')}</Empty> :
        <Wide label={tx('COMPOSE_FILES_CARD')}><table className="lt" id="cp-files"><tbody>
          <tr><th>{tx('COMPOSE_COL_FILE')}</th><th>{tx('COMPOSE_PARAMS')}</th><th>{tx('COMPOSE_SIZE_TIME')}</th><th aria-label={tx('ACTIONS')} /></tr>
          {history.map(v => <tr key={v.name} className={activeVideo?.name === v.name ? 'cp-row-on' : undefined}>
            <td translate="no">{v.name}</td>
            <td>{sizeLabel(v.resolution)} · {v.fps} fps · {v.seconds} s</td>
            <td>{formatBytes(v.bytes)} · {(v.ms / 1000).toFixed(1)} s</td>
            <td className="act">
              <button type="button" className="pick" aria-label={named(tx('COMPOSE_PLAY'), v.name)} onClick={() => play(v)}>{tx('COMPOSE_PLAY')}</button>{' '}
              <a className="pick" href={vidUrl(v.name)} download={v.name}>{tx('DOWNLOAD')}</a>{' '}
              <button type="button" className="pick" aria-label={named(tx('COMPOSE_COPY_PATH'), v.name)} onClick={() => copyPath(v)}>{tx('COMPOSE_COPY_PATH')}</button>
            </td></tr>)}
        </tbody></table></Wide>}
      <p className="hint">{tx('COMPOSE_FILES_FOLDER_HINT', activeVideo ? ' (' + dirOf(activeVideo.video) + ')' : '')}</p>
    </Card>
  </div>;
}
