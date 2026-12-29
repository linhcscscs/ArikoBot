/* Cover picture: a frame of a video with text on it, drawn in the browser at the exact output size. */
import { tx } from '../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../context.jsx';
import { api } from '../../lib/api.js';
import { useJobList } from '../home/useJobList.js';
import { Card, Field, Select, Area, Check, Msg, colorStyle } from '../../components/ui.jsx';
import { LOGO_SPOTS } from './video/LogoPicker.jsx';
import { SIZES, coverRect, layoutBlock, newBlock, PRESETS, moveBlock } from '../../lib/thumbnail.js';

const FONT = '"Segoe UI", "Segoe UI Variable Text", "Microsoft YaHei", "Yu Gothic", "Noto Sans CJK SC", system-ui, sans-serif'; // the app's own face, then faces that hold CJK
const measureCtx = document.createElement('canvas').getContext('2d');
const measure = (t, size) => { measureCtx.font = `bold ${size}px ${FONT}`; return measureCtx.measureText(t).width; };
const rgba = (hex, a) => { const n = parseInt(hex.slice(1), 16); return `rgba(${n >> 16},${(n >> 8) & 255},${n & 255},${a})`; };
const grab = video => { const c = document.createElement('canvas'); c.width = video.videoWidth; c.height = video.videoHeight; c.getContext('2d').drawImage(video, 0, 0); return c; };
const seek = (video, t) => new Promise(ok => { video.onseeked = () => ok(); video.currentTime = t; });
const sizeLabel = k => ({ yt: tx('THUMB_SIZE_YT'), vertical: tx('THUMB_SIZE_VERTICAL'), square: tx('THUMB_SIZE_SQUARE') })[k];
const slider = (id, label, value, min, max, step, onChange, shown) =>
  <div><label className="f" htmlFor={id}>{label}{shown !== undefined && <b> {shown}</b>}</label>
    <input type="range" id={id} min={min} max={max} step={step} value={value} onChange={e => onChange(Number(e.target.value))} style={{ width: '100%' }} /></div>;

/* draws the whole picture; returns where each text block went (for dragging) */
function paint(canvas, frame, w, h, pan, blocks, logo) {
  canvas.width = w; canvas.height = h;
  const g = canvas.getContext('2d');
  g.fillStyle = '#000'; g.fillRect(0, 0, w, h);
  if (frame) { const r = coverRect(frame.width, frame.height, w, h, pan.x, pan.y); g.drawImage(frame, r.dx, r.dy, r.dw, r.dh); }
  if (logo) {
    const lw = w * 0.18, lh = lw * logo.img.naturalHeight / logo.img.naturalWidth, m = Math.round(Math.min(w, h) * 0.05);
    g.drawImage(logo.img, logo.pos.endsWith('l') ? m : w - m - lw, logo.pos.startsWith('t') ? m : h - m - lh, lw, lh);
  }
  return blocks.map(b => {
    if (!b.text.trim()) return null;
    const L = layoutBlock(b, w, h, measure);
    if (b.band) { const pad = L.size * 0.3; g.fillStyle = rgba(b.bandColor, b.bandOpacity); g.fillRect(0, L.y0 - pad, w, L.bh + 2 * pad); }
    g.font = `bold ${L.size}px ${FONT}`; g.textAlign = b.align; g.textBaseline = 'middle';
    g.lineJoin = 'round'; g.miterLimit = 2; g.lineWidth = L.size * b.outline; g.strokeStyle = b.outlineColor; g.fillStyle = b.color;
    L.lines.forEach((line, i) => { const y = L.y0 + L.lh * (i + 0.5); if (b.outline > 0) g.strokeText(line, b.x * w, y); g.fillText(line, b.x * w, y); });
    return L;
  });
}

export default function ThumbnailPage({ active }) {
  const { draft, patchDraft } = useApp();
  const { jobs } = useJobList(active);
  const done = (jobs || []).filter(j => j.status === 'done' && j.files?.video);
  const [jobId, setJobId] = useState('');
  const [local, setLocal] = useState(null); // { url, name } of a video file chosen on this machine
  const [error, setError] = useState('');
  const [frame, setFrame] = useState(null); // the grabbed video frame, a canvas
  const [ideas, setIdeas] = useState([]);
  const [sizeKey, setSizeKey] = useState('yt');
  const [pan, setPan] = useState({ x: 0.5, y: 0.5 });
  const [blocks, setBlocks] = useState(() => PRESETS.bottom().map(b => ({ ...b, text: tx('THUMB_SAMPLE') })));
  const [sel, setSel] = useState(0);
  const [logoOn, setLogoOn] = useState(false), [logoPos, setLogoPos] = useState('br'), [logo, setLogo] = useState(null);
  const [format, setFormat] = useState('png');
  const [msg, setMsg] = useState(null);
  const [saved, setSaved] = useState(null);
  const video = useRef(null), canvas = useRef(null), layouts = useRef([]), drag = useRef(null);
  const [w, h] = SIZES[sizeKey];
  const src = local ? local.url : jobId ? `/api/jobs/${jobId}/files/${encodeURIComponent(done.find(j => j.id === jobId)?.files.video || '')}` : '';

  useEffect(() => { // a job handed over by "Cover image" in the next steps, else the newest finished one
    if (!active) return;
    const want = draft.thumbJob && done.find(j => j.id === draft.thumbJob);
    if (want) { setLocal(null); setSaved(null); setJobId(want.id); patchDraft({ thumbJob: '', jobId: want.id }); } // a new hand-over wins over an earlier pick
    else if (!jobId && !local && done[0] && !draft.thumbJob) setJobId(done[0].id);
  }, [active, jobs, draft.thumbJob]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => () => { if (local) URL.revokeObjectURL(local.url); }, [local]);
  useEffect(() => { if (!local) { const f = document.getElementById('th-file'); if (f) f.value = ''; } }, [local]); // a job was picked: the file box must not still show the old file
  useEffect(() => { setFrame(null); setIdeas([]); setError(''); }, [src]); // another video: the old frame must not be saved onto the new job
  useEffect(() => { // the app's logo, if one is kept: same origin, so the canvas stays clean
    if (!logoOn) return setLogo(null);
    let url;
    fetch('/api/logo').then(r => r.status === 200 ? r.blob() : null).then(b => {
      if (!b) return setLogo(false);
      const img = new Image();
      img.onload = () => setLogo({ img }); img.src = url = URL.createObjectURL(b);
    }).catch(() => setLogo(false));
    return () => url && URL.revokeObjectURL(url);
  }, [logoOn]);
  useEffect(() => { // the picture itself, exactly as it is saved
    if (canvas.current) layouts.current = paint(canvas.current, frame, w, h, pan, blocks, logoOn && logo ? { img: logo.img, pos: logoPos } : null);
  }, [frame, w, h, pan, blocks, logoOn, logo, logoPos]);

  const onLoaded = e => { setError(''); setIdeas([]); setFrame(null); e.target.currentTime = e.target.duration / 3; };
  const onSeeked = e => { if (e.target.videoWidth) setFrame(grab(e.target)); };
  const suggest = async () => { // six frames spread over the video, from a second player so the chosen frame stays
    const v = document.createElement('video'), dur = video.current.duration;
    v.muted = true; v.preload = 'auto'; v.src = src;
    await new Promise(ok => { v.onloadeddata = ok; v.onerror = ok; });
    const list = [];
    for (let i = 0; i < 6 && v.videoWidth; i++) {
      const t = dur * (i + 0.5) / 6;
      await seek(v, t);
      const c = document.createElement('canvas'); c.width = 192; c.height = Math.round(192 * v.videoHeight / v.videoWidth);
      c.getContext('2d').drawImage(v, 0, 0, c.width, c.height);
      list.push({ t, img: c.toDataURL('image/jpeg', 0.7) });
    }
    setIdeas(list);
  };

  const patch = o => setBlocks(bs => bs.map((b, i) => i === sel ? { ...b, ...o } : b));
  const preset = k => { setBlocks(old => PRESETS[k]().map((b, i) => ({ ...b, text: old[i]?.text ?? tx('THUMB_SAMPLE') }))); setSel(0); };
  const add = () => { setBlocks(bs => [...bs, newBlock({ size: 0.09, y: 0.3 + 0.15 * bs.length, text: tx('THUMB_SAMPLE') })]); setSel(blocks.length); };
  const remove = () => { setBlocks(bs => bs.filter((_, i) => i !== sel)); setSel(0); };
  const b = blocks[sel] || blocks[0];

  const at = e => { const r = canvas.current.getBoundingClientRect(); return [(e.clientX - r.left) * w / r.width, (e.clientY - r.top) * h / r.height]; };
  const onDown = e => {
    const [x, y] = at(e);
    const hit = layouts.current.findLastIndex(L => L && x >= L.x0 - 10 && x <= L.x0 + L.bw + 10 && y >= L.y0 - 10 && y <= L.y0 + L.bh + 10);
    if (hit >= 0) setSel(hit);
    drag.current = { x, y, hit, pan, b: blocks[hit] };
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const onMove = e => {
    const d = drag.current;
    if (!d) return;
    const [x, y] = at(e);
    if (d.hit >= 0) setBlocks(bs => bs.map((o, i) => i === d.hit ? moveBlock(o, d.b.x + (x - d.x) / w, d.b.y + (y - d.y) / h, w, h) : o));
    else if (frame) { // empty area: slide the crop
      const r = coverRect(frame.width, frame.height, w, h);
      setPan({ x: r.dw > w ? Math.min(1, Math.max(0, d.pan.x + (x - d.x) / (w - r.dw))) : d.pan.x, y: r.dh > h ? Math.min(1, Math.max(0, d.pan.y + (y - d.y) / (h - r.dh))) : d.pan.y });
    }
  };
  const onKey = e => {
    const step = e.shiftKey ? 0.05 : 0.01, dir = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    if (!dir || !b) return;
    e.preventDefault();
    patch(moveBlock(b, b.x + dir[0] * step, b.y + dir[1] * step, w, h));
  };

  const mime = format === 'png' ? 'image/png' : 'image/jpeg';
  const blob = () => new Promise(ok => canvas.current.toBlob(ok, mime, 0.92));
  const download = async () => {
    const a = document.createElement('a');
    a.href = URL.createObjectURL(await blob()); a.download = 'anh-bia.' + (format === 'png' ? 'png' : 'jpg'); a.click();
    URL.revokeObjectURL(a.href);
  };
  const save = async () => {
    setMsg(null); setSaved(null);
    try {
      const body = new FormData();
      body.set('file', await blob(), 'cover.' + format);
      const r = await api(`/api/jobs/${jobId}/thumbnail`, { body });
      setSaved(r); setMsg({ ok: true, text: tx('THUMB_SAVED', r.path) });
    } catch (e) { setMsg({ text: e.message }); }
  };

  return <>
    <Card title={tx('THUMB_PICTURE')}>
      <div className="grid">
        <Field label={tx('THUMB_PICK_JOB')}><Select id="th-job" value={local ? '' : jobId} onChange={id => { setLocal(null); setJobId(id); setSaved(null); patchDraft({ jobId: id }); }}
          options={[['', tx('THUMB_NO_JOB')], ...done.map(j => [j.id, j.stem || j.id])]} /></Field>
        <Field label={tx('THUMB_PICK_FILE')}><input type="file" id="th-file" accept="video/*" onChange={e => {
          const f = e.target.files[0];
          if (f) { setJobId(''); setSaved(null); setLocal({ url: URL.createObjectURL(f), name: f.name }); }
        }} /></Field>
      </div>
      {!src && <p className="hint">{tx('THUMB_NO_VIDEO')}</p>}
      {src && <video ref={video} key={src} src={src} muted preload="auto" controls style={{ display: 'block', maxWidth: '100%', maxHeight: 180, marginTop: 12, borderRadius: 8 }}
        onLoadedData={onLoaded} onSeeked={onSeeked} onError={() => setError(tx('THUMB_VIDEO_ERROR'))} />}
      {error && <p className="hint" role="alert" style={{ color: 'var(--err)' }}>{error}</p>}
      {src && <div style={{ marginTop: 10 }}>
        <label className="f" htmlFor="th-scrub">{tx('THUMB_SCRUB')}</label>
        <input type="range" id="th-scrub" min="0" max="1" step="0.001" defaultValue="0.333" key={src} style={{ width: '100%' }}
          onChange={e => { const v = video.current; if (v?.duration) v.currentTime = e.target.value * v.duration; }} />
        <button type="button" className="btn" id="th-suggest" onClick={suggest} disabled={!frame}>{tx('THUMB_SUGGEST')}</button>
        <div className="actions" style={{ display: 'flex', flexWrap: 'wrap', gap: 8, marginTop: 8 }}>
          {ideas.map((x, i) => <button type="button" key={x.t} className="btn" aria-label={tx('THUMB_SUGGESTED_FRAME', i + 1)} style={{ padding: 3 }}
            onClick={() => { video.current.currentTime = x.t; }}><img src={x.img} alt="" style={{ display: 'block', borderRadius: 4 }} /></button>)}
        </div>
      </div>}
    </Card>

    <Card title={tx('TEXT_ON_IMAGE')}>
      <div className="seg" role="group" aria-label={tx('THUMB_PRESETS')}>
        {[['bottom', tx('THUMB_PRESET_BOTTOM')], ['topBottom', tx('THUMB_PRESET_TOP_BOTTOM')], ['middle', tx('THUMB_PRESET_MIDDLE')]].map(([k, t]) =>
          <button type="button" key={k} id={'th-preset-' + k} onClick={() => preset(k)}>{t}</button>)}
      </div>
      <div className="actions" style={{ display: 'flex', flexWrap: 'wrap', gap: 8, marginBottom: 12 }}>
        {blocks.map((_, i) => <button type="button" key={i} className={'btn' + (i === sel ? ' pri' : '')} aria-pressed={i === sel} id={'th-block-' + i} onClick={() => setSel(i)}>{tx('THUMB_TEXT_N', i + 1)}</button>)}
        {blocks.length < 3 && <button type="button" className="btn" id="th-add" onClick={add}>{tx('THUMB_ADD_TEXT')}</button>}
        {blocks.length > 1 && <button type="button" className="btn" id="th-remove" onClick={remove}>{tx('THUMB_REMOVE_TEXT')}</button>}
      </div>
      {b && <>
        <Field label={tx('THUMB_CONTENT')}><Area id="th-text" rows={2} maxLength={200} value={b.text} onChange={text => patch({ text })} /></Field>
        <div className="grid" style={{ marginTop: 10 }}>
          {slider('th-size', tx('THUMB_FONT_SIZE'), b.size, 0.04, 0.3, 0.005, size => patch({ size }), Math.round(b.size * 100) + '%')}
          <Field label={tx('THUMB_COLOR')}><input type="color" id="th-color" value={b.color} onChange={e => patch({ color: e.target.value })} style={colorStyle} /></Field>
          {slider('th-outline', tx('THUMB_OUTLINE'), b.outline, 0, 0.3, 0.01, outline => patch({ outline }), Math.round(b.outline * 100) + '%')}
          <Field label={tx('THUMB_OUTLINE_COLOR')}><input type="color" id="th-outline-color" value={b.outlineColor} onChange={e => patch({ outlineColor: e.target.value })} style={colorStyle} /></Field>
          <Field label={tx('THUMB_ALIGN')}><Select id="th-align" value={b.align} onChange={align => patch({ align })}
            options={[['left', tx('THUMB_LEFT')], ['center', tx('THUMB_CENTER')], ['right', tx('THUMB_RIGHT')]]} /></Field>
          {slider('th-x', tx('THUMB_POS_X'), b.x, 0, 1, 0.005, x => patch(moveBlock(b, x, b.y, w, h)), Math.round(b.x * 100) + '%')}
          {slider('th-y', tx('THUMB_POS_Y'), b.y, 0, 1, 0.005, y => patch(moveBlock(b, b.x, y, w, h)), Math.round(b.y * 100) + '%')}
        </div>
        <Check checked={b.band} onChange={band => patch({ band })} id="th-band">{tx('THUMB_BAND')}</Check>
        {b.band && <div className="grid">
          <Field label={tx('THUMB_BAND_COLOR')}><input type="color" id="th-band-color" value={b.bandColor} onChange={e => patch({ bandColor: e.target.value })} style={colorStyle} /></Field>
          {slider('th-band-opacity', tx('THUMB_BAND_OPACITY'), b.bandOpacity, 0.1, 1, 0.05, bandOpacity => patch({ bandOpacity }), Math.round(b.bandOpacity * 100) + '%')}
        </div>}
      </>}
    </Card>

    <Card title={tx('THUMB_OUTPUT')}>
      <div className="grid">
        <Field label={tx('THUMB_SIZE')}><Select id="th-pic-size" value={sizeKey} onChange={setSizeKey} options={Object.keys(SIZES).map(k => [k, sizeLabel(k)])} /></Field>
        {slider('th-pan-x', tx('THUMB_CROP_X'), pan.x, 0, 1, 0.01, x => setPan(p => ({ ...p, x })))}
        {slider('th-pan-y', tx('THUMB_CROP_Y'), pan.y, 0, 1, 0.01, y => setPan(p => ({ ...p, y })))}
        <Field label={tx('THUMB_FORMAT')}><Select id="th-format" value={format} onChange={setFormat} options={[['png', 'PNG'], ['jpeg', 'JPEG']]} /></Field>
      </div>
      <Check checked={logoOn} onChange={setLogoOn} id="th-logo">{tx('THUMB_LOGO')}</Check>
      {logoOn && logo === false && <p className="hint">{tx('THUMB_LOGO_NONE')}</p>}
      {logoOn && logo && <Field label={tx('THUMB_LOGO_SPOT')}><Select id="th-logo-pos" value={logoPos} onChange={setLogoPos} options={LOGO_SPOTS().slice(1)} /></Field>}
      <canvas ref={canvas} id="th-canvas" tabIndex={0} role="application" aria-label={tx('THUMB_PREVIEW')} onKeyDown={onKey} onPointerDown={onDown} onPointerMove={onMove}
        onPointerUp={() => { drag.current = null; }} onPointerCancel={() => { drag.current = null; }}
        style={{ display: 'block', maxWidth: '100%', maxHeight: 460, margin: '12px 0', borderRadius: 8, border: '1px solid var(--line)', touchAction: 'none', cursor: 'move' }} />
      <p className="hint">{tx('THUMB_HELP', w, h)}</p>
      <div className="actions" style={{ display: 'flex', flexWrap: 'wrap', gap: 8, marginTop: 10 }}>
        <button type="button" className="btn pri" id="th-save" disabled={!jobId || !frame || !!local} onClick={save}>{tx('THUMB_SAVE')}</button>
        <button type="button" className="btn" id="th-download" disabled={!frame} onClick={download}>{tx('THUMB_DOWNLOAD')}</button>
      </div>
      {local && <p className="hint">{tx('THUMB_LOCAL_ONLY_DOWNLOAD')}</p>}
      <Msg msg={msg} />
      {saved && <p className="hint"><a id="th-saved" href={saved.url} download>{tx('THUMB_SAVED_LINK')}</a></p>}
    </Card>
  </>;
}
