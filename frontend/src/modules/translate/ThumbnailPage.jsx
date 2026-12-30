/* Cover picture: a frame of a video with text on it, drawn in the browser at exact output size (2-col studio layout). */
import { tx } from '../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api } from '../../lib/api.js';
import { useJobList } from '../home/useJobList.js';
import { Button, Card, ErrorBanner, Field, Select } from '../../components/ui.jsx';
import { SIZES, newBlock, PRESETS } from '../../lib/thumbnail.js';
import ThumbnailTextPanel from './thumbnail/ThumbnailTextPanel.jsx';
import ThumbnailCanvas from './thumbnail/ThumbnailCanvas.jsx';

const grab = video => { const c = document.createElement('canvas'); c.width = video.videoWidth; c.height = video.videoHeight; c.getContext('2d').drawImage(video, 0, 0); return c; };
const seek = (video, t) => new Promise(ok => { video.onseeked = () => ok(); video.currentTime = t; });

export default function ThumbnailPage({ active }) {
  const { draft, patchDraft } = useApp();
  const { jobs } = useJobList(active);
  const done = (jobs || []).filter(j => j.status === 'done' && j.files?.video);
  const [jobId, setJobId] = useState('');
  const [local, setLocal] = useState(null);
  const [error, setError] = useState('');
  const [frame, setFrame] = useState(null);
  const [ideas, setIdeas] = useState([]);
  const [sizeKey, setSizeKey] = useState('yt');
  const [pan, setPan] = useState({ x: 0.5, y: 0.5 });
  const [blocks, setBlocks] = useState(() => PRESETS.bottom().map(b => ({ ...b, text: tx('THUMB_SAMPLE') })));
  const [sel, setSel] = useState(0);
  const [logoOn, setLogoOn] = useState(false), [logoPos, setLogoPos] = useState('br'), [logo, setLogo] = useState(null);
  const [format, setFormat] = useState('png');
  const [saving, setSaving] = useState(false);
  const [msg, setMsg] = useState(null);
  const [saved, setSaved] = useState(null);
  const video = useRef(null), canvas = useRef(null);
  const [w, h] = SIZES[sizeKey];
  const src = local ? local.url : jobId ? `/api/jobs/${jobId}/files/${encodeURIComponent(done.find(j => j.id === jobId)?.files.video || '')}` : '';

  useEffect(() => {
    if (!active) return;
    const want = draft.thumbJob && done.find(j => j.id === draft.thumbJob);
    if (want) { setLocal(null); setSaved(null); setJobId(want.id); patchDraft({ thumbJob: '', jobId: want.id }); }
    else if (!jobId && !local && done[0] && !draft.thumbJob) setJobId(done[0].id);
  }, [active, jobs, draft.thumbJob]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => () => { if (local) URL.revokeObjectURL(local.url); }, [local]);
  useEffect(() => { if (!local) { const f = document.getElementById('th-file'); if (f) f.value = ''; } }, [local]);
  useEffect(() => { setFrame(null); setIdeas([]); setError(''); }, [src]);
  useEffect(() => {
    if (!logoOn) return setLogo(null);
    let url;
    fetch('/api/logo').then(r => r.status === 200 ? r.blob() : null).then(b => {
      if (!b) return setLogo(false);
      const img = new Image();
      img.onload = () => setLogo({ img }); img.src = url = URL.createObjectURL(b);
    }).catch(() => setLogo(false));
    return () => url && URL.revokeObjectURL(url);
  }, [logoOn]);

  const onLoaded = e => { setError(''); setIdeas([]); setFrame(null); e.target.currentTime = e.target.duration / 3; };
  const onSeeked = e => { if (e.target.videoWidth) setFrame(grab(e.target)); };
  const suggest = async () => {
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

  const mime = format === 'png' ? 'image/png' : 'image/jpeg';
  const blob = () => new Promise(ok => canvas.current.toBlob(ok, mime, 0.92));
  const download = async () => {
    const a = document.createElement('a');
    a.href = URL.createObjectURL(await blob()); a.download = 'anh-bia.' + (format === 'png' ? 'png' : 'jpg'); a.click();
    URL.revokeObjectURL(a.href);
  };
  const save = async () => {
    setSaving(true); setMsg(null); setSaved(null);
    try {
      const body = new FormData();
      body.set('file', await blob(), 'cover.' + format);
      const r = await api(`/api/jobs/${jobId}/thumbnail`, { body });
      setSaved(r); setMsg({ ok: true, text: tx('THUMB_SAVED', r.path) });
    } catch (e) { setMsg({ text: e.message }); }
    finally { setSaving(false); }
  };

  return <div className="studio">
    <div>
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
        <ErrorBanner error={error} />
        {src && <div style={{ marginTop: 10 }}>
          <label className="f" htmlFor="th-scrub">{tx('THUMB_SCRUB')}</label>
          <input type="range" id="th-scrub" min="0" max="1" step="0.001" defaultValue="0.333" key={src} style={{ width: '100%' }}
            onChange={e => { const v = video.current; if (v?.duration) v.currentTime = e.target.value * v.duration; }} />
          <Button id="th-suggest" onClick={suggest} disabled={!frame}>{tx('THUMB_SUGGEST')}</Button>
          <div className="actions" style={{ justifyContent: 'flex-start', marginTop: 8 }}>
            {ideas.map((x, i) => <button type="button" key={x.t} className="btn" aria-label={tx('THUMB_SUGGESTED_FRAME', i + 1)} style={{ padding: 3 }}
              onClick={() => { video.current.currentTime = x.t; }}><img src={x.img} alt="" style={{ display: 'block', borderRadius: 4 }} /></button>)}
          </div>
        </div>}
      </Card>
      <ThumbnailTextPanel blocks={blocks} sel={sel} setSel={setSel} w={w} h={h} onPreset={preset} onAdd={add} onRemove={remove} onPatch={patch} />
    </div>
    <div>
      <ThumbnailCanvas canvasRef={canvas} frame={frame} w={w} h={h} sizeKey={sizeKey} setSizeKey={setSizeKey}
        pan={pan} setPan={setPan} format={format} setFormat={setFormat} blocks={blocks} setBlocks={setBlocks}
        sel={sel} setSel={setSel} onPatch={patch} logoOn={logoOn} setLogoOn={setLogoOn} logo={logo}
        logoPos={logoPos} setLogoPos={setLogoPos} jobId={jobId} local={local} saving={saving} msg={msg}
        saved={saved} onSave={save} onDownload={download} />
    </div>
  </div>;
}
