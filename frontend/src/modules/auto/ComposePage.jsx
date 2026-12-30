/* 2.1 F3 "compose": make an MP4 from an HTML template and JSON data, rendered on this machine (ComposeController.cs). */
import { tx, fromServer } from '../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { responseError } from '../../lib/api.js';
import { useComposeMeta, templateLabel, sizeLabel, parseJsonObject } from '../../lib/compose.js';
import { Button, Card, ErrorBanner, Field, PathInput, Select, Text, Area } from '../../components/ui.jsx';
import { I } from '../../shell/Icon.jsx';
import ComposeResultCard from './compose/ComposeResultCard.jsx';
import './compose.css';

const MAX_HTML = 2_000_000;
const asNumber = s => parseFloat(String(s).replace(',', '.'));

export default function ComposePage({ active }) {
  const { setup } = useApp();
  const [meta, retryMeta] = useComposeMeta(active);
  const [mode, setMode] = useState('template');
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
  const [preview, setPreview] = useState(null);
  const [previewing, setPreviewing] = useState(false);
  const [previewErr, setPreviewErr] = useState('');
  const [rendering, setRendering] = useState(false);
  const [elapsed, setElapsed] = useState(0);
  const [renderMsg, setRenderMsg] = useState(null);
  const [history, setHistory] = useState([]);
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

  const payload = extra => ({ ...(mode === 'template' ? { template } : { html }), data: json.value, resolution: size, ...extra });

  const doPreview = async () => {
    if (busy.current.preview || !canSend) return;
    busy.current.preview = true; setPreviewing(true); setPreviewErr('');
    const ac = new AbortController(); abort.current.preview = ac;
    try {
      const r = await fetch('/api/compose/preview', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(payload({ at })), signal: ac.signal });
      if (!r.ok) throw responseError(r, await r.text());
      const url = URL.createObjectURL(await r.blob());
      URL.revokeObjectURL(lastUrl.current); lastUrl.current = url;
      setPreview({ url, at, size });
    } catch (e) { if (e.name !== 'AbortError') setPreviewErr(e.message); }
    finally { if (abort.current.preview === ac) abort.current.preview = null; setPreviewing(false); busy.current.preview = false; }
  };

  const doRender = async () => {
    if (busy.current.render || !canSend) return;
    busy.current.render = true; setRendering(true); setElapsed(0); setRenderMsg(null); setCopyMsg(null);
    const ac = new AbortController(); abort.current.render = ac;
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
      {meta.error && !meta.meta && <ErrorBanner error={tx('COMPOSE_LOAD_FAILED', meta.error)} onRetry={retryMeta} retryLabel={tx('COMPOSE_RETRY')} />}
    </Card>

    <Card title={tx('COMPOSE_DATA')}>
      <Field label={tx('COMPOSE_DATA')}>
        <Area id="cp-data" className="cp-code" rows="10" value={dataText} aria-invalid={!json.ok} onChange={v => { setDataTouched(true); setDataText(v); }} placeholder='{"title": "…"}' />
        {!json.ok && <p className="hint err" role="alert">{json.error}</p>}
      </Field>
      <div className="pathrow" style={{ marginTop: 8 }}>
        <Button id="cp-fill-keys" disabled={mode !== 'template' || !tpl?.placeholders.length} onClick={fillKeys}>{tx('COMPOSE_FILL_KEYS')}</Button>
        <Button id="cp-format-json" disabled={!json.ok} onClick={() => setDataText(JSON.stringify(json.value, null, 2))}>{tx('COMPOSE_FORMAT_JSON')}</Button>
      </div>
      <p className="hint">{tx('COMPOSE_DATA_HINT')}</p>
    </Card>

    <Card title={tx('COMPOSE_SETTINGS')}>
      <div className="grid">
        <Field label={tx('COMPOSE_RESOLUTION')}><Select id="cp-size" value={size} onChange={setSize} options={(meta.meta?.sizes || [size]).map(s => [s, sizeLabel(s)])} /></Field>
        <Field label={tx('COMPOSE_FPS')}><Select id="cp-fps" value={fps} onChange={setFps} options={(meta.meta?.fps || [+fps]).map(f => [String(f), String(f)])} /></Field>
        <Field label={tx('COMPOSE_DURATION')}>
          <Text id="cp-seconds" type="number" value={seconds} aria-invalid={!durOk && seconds.trim() !== ''} onChange={setSeconds} min="0.1" max={maxSeconds} step="0.1" placeholder={String(tpl?.seconds ?? 5)} />
          {!durOk && seconds.trim() !== '' && <p className="hint err" role="alert">{fromServer('COMPOSE_BAD_DURATION')}</p>}
        </Field>
        <Field label={tx('COMPOSE_FILE_NAME')}><Text id="cp-name" value={name} onChange={setName} maxLength={80} placeholder={tx('COMPOSE_FILE_NAME_PH')} /></Field>
      </div>
      <p className="hint">{tx('COMPOSE_DURATION_HINT', tpl?.seconds ?? 5, maxSeconds, Math.round(eff * (+fps || 30)))}</p>
      <Field label={tx('COMPOSE_AUDIO')}><PathInput id="cp-audio" value={audio} onChange={setAudio} placeholder="C:\\Music\\song.mp3" /></Field>
      <p className="hint">{tx('COMPOSE_AUDIO_HINT')}</p>
      <div className="cp-preview-bar">
        <label className="f" htmlFor="cp-at-range">{tx('COMPOSE_PREVIEW_AT')}</label>
        <input type="range" id="cp-at-range" min="0" max={eff} step="0.1" value={Math.min(at, eff)} onChange={e => setAt(+e.target.value)} aria-label={tx('COMPOSE_PREVIEW_AT')} />
        <Text id="cp-at" type="number" value={String(at)} onChange={v => setAt(Math.min(eff, Math.max(0, asNumber(v) || 0)))} min="0" max={eff} step="0.1" aria-label={tx('COMPOSE_PREVIEW_AT')} />
        <Button variant="accent" id="cp-preview-btn" disabled={!canSend} busy={previewing} onClick={doPreview}>{previewing ? tx('COMPOSE_PREVIEWING') : tx('COMPOSE_PREVIEW_BTN')}</Button>
        {previewing && <Button variant="danger" size="sm" id="cp-preview-cancel" icon={I.stop} onClick={() => abort.current.preview?.abort()}>{tx('CANCEL')}</Button>}
      </div>
      {previewing && <div className="bar"><i /></div>}
      <ErrorBanner error={previewErr} />
      <div className={'cp-frame' + (preview ? ' has-img' : '')}>
        {preview ? <>
          <img id="cp-preview-img" src={preview.url} alt={tx('COMPOSE_PREVIEW_ALT', preview.at, sizeLabel(preview.size))} />
          <p className="hint">{tx('COMPOSE_PREVIEW_CAPTION', preview.at, sizeLabel(preview.size))}</p>
        </> : <p className="hint">{tx('COMPOSE_PREVIEW_EMPTY')}</p>}
      </div>
    </Card>

    <ComposeResultCard setupReady={setup.ready} canSend={canSend} rendering={rendering} size={size} fps={fps} dur={dur} elapsed={elapsed}
      renderMsg={renderMsg} copyMsg={copyMsg} activeVideo={activeVideo} history={history}
      onRender={doRender} onCancel={() => abort.current.render?.abort()} onCopyPath={copyPath} onPlay={play}
      onVideoError={text => setRenderMsg({ text })} />
  </div>;
}
