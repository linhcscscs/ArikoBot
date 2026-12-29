/* Live screen translation: share the screen, mark areas, and each follows with its own language and pace. The translation
   is drawn over the screen itself, so the page only exists in the desktop window (lib/features.js). */
import { tx } from '../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApp } from '../../context.jsx';
import { api } from '../../lib/api.js';
import { LANGS } from '../../lib/langs.js';
import { PROVIDERS } from '../../lib/providers.js';
import { store } from '../../lib/prefs.js';
import { Card, Check, Field, Select } from '../../components/ui.jsx';
import RegionPicker from './screen/Region.jsx';

const DELAYS = [['300', tx('N_0_3_SECONDS')], ['500', tx('N_0_5_SECONDS')], ['1000', tx('N_1_SECOND')], ['2000', tx('N_2_SECONDS')], ['5000', tx('N_5_SECONDS')], ['10000', tx('N_10_SECONDS')]];
const area = (over = {}) => ({ id: Math.random().toString(36).slice(2, 8), on: true, x: 0, y: 0, w: 1, h: 1, src: 'en', tgt: 'vi', delay: '1000', ...over });
const whole = r => r.x === 0 && r.y === 0 && r.w === 1 && r.h === 1;
const load = () => {
  let kept = {};
  try { kept = JSON.parse(localStorage.getItem('vt-screen')) || {}; } catch { /* damaged storage */ }
  return { ai: false, overlay: true, size: '0', opacity: '0.8', ...kept, regions: kept.regions?.length ? kept.regions : [area()] };
};

/* a tiny grey copy of the area: enough to notice that it changed */
function fingerprint(canvas) {
  const small = document.createElement('canvas');
  small.width = 48; small.height = 27;
  const g = small.getContext('2d');
  g.drawImage(canvas, 0, 0, 48, 27);
  const d = g.getImageData(0, 0, 48, 27).data;
  return Array.from({ length: 48 * 27 }, (_, i) => d[i * 4] + d[i * 4 + 1] + d[i * 4 + 2]);
}
const changed = (a, b) => !a || a.filter((v, i) => Math.abs(v - b[i]) > 45).length > 3;

function snap(video, r) {
  const canvas = document.createElement('canvas');
  const w = r.w * video.videoWidth, h = r.h * video.videoHeight, scale = Math.min(1, 1600 / w);
  canvas.width = Math.max(1, w * scale); canvas.height = Math.max(1, h * scale);
  canvas.getContext('2d').drawImage(video, r.x * video.videoWidth, r.y * video.videoHeight, w, h, 0, 0, canvas.width, canvas.height);
  return canvas;
}

export default function ScreenPage({ active }) {
  const { setup, s } = useApp();
  const [v, setV] = useState(load);
  const [stream, setStream] = useState(null);
  const [results, setResults] = useState({}); // region id -> lines, each {text, source, x, y, w, h} as fractions of the screen
  const [status, setStatus] = useState('');
  const [hidden, setHidden] = useState(false); // the layer was switched off with its hot key
  const video = useRef(null);
  const live = useRef({});
  live.current = { v, s };
  const set = k => value => setV(old => ({ ...old, [k]: value }));
  const change = (id, patch) => setV(old => ({ ...old, regions: old.regions.map(r => r.id === id ? { ...r, ...patch } : r) }));
  const add = drawn => setV(old => {
    const last = old.regions.at(-1), like = { src: last?.src, tgt: last?.tgt, delay: last?.delay };
    // the first area drawn replaces the untouched "whole screen" one
    const keep = old.regions.length === 1 && whole(old.regions[0]) ? [] : old.regions;
    return { ...old, regions: [...keep, area({ ...(last ? like : {}), ...drawn })].slice(0, 8) };
  });
  const remove = id => setV(old => ({ ...old, regions: old.regions.length > 1 ? old.regions.filter(r => r.id !== id) : [area()] }));
  useEffect(() => { store('vt-screen', JSON.stringify(v)); }, [v]);
  useEffect(() => window.vtOverlay?.onToggle(visible => setHidden(!visible)), []);

  const sharing = useRef(null), gone = useRef(false);
  const stop = useCallback(() => {
    sharing.current?.getTracks().forEach(t => t.stop()); // here, not in a state update: one queued on a page that is going away may never run
    sharing.current = null;
    setStream(null);
    setStatus(''); setResults({});
    window.vtOverlay?.hide();
    api('/api/screen', { method: 'DELETE' }).catch(() => {});
  }, []);
  const starting = useRef(false); // a second click while the browser is still asking would leave a stream open
  const start = async () => {
    if (starting.current) return;
    starting.current = true;
    try {
      const shared = await navigator.mediaDevices.getDisplayMedia({ video: { frameRate: 5 }, audio: false });
      if (gone.current) return shared.getTracks().forEach(t => t.stop()); // left while the browser was asking
      sharing.current = shared;
      shared.getVideoTracks()[0].addEventListener('ended', stop);
      setStream(shared); setResults({}); setStatus(''); setHidden(false);
    } catch (e) { setStatus((tx('COULD_NOT_SHARE_THE_SCREEN') + ' ') + e.message); }
    finally { starting.current = false; }
  };
  useEffect(() => { if (video.current) video.current.srcObject = stream; }, [stream]);
  useEffect(() => () => window.vtOverlay?.hide(), []);
  useEffect(() => { gone.current = false; return () => { gone.current = true; if (sharing.current) stop(); }; }, [stop]);
  // load the models while the areas are being chosen, so the first translation does not wait for them
  useEffect(() => {
    const r = live.current.v.regions[0];
    if (active && setup.ready) api('/api/screen', { body: { image: '', src: r.src, tgt: r.tgt } }).catch(() => { /* the first frame reports it */ });
  }, [active, setup.ready]);

  useEffect(() => {
    if (!stream) return;
    let alive = true, timer;
    const seen = {}; // region id -> {print, key, due}
    const tick = async () => {
      const { v, s } = live.current, el = video.current, now = Date.now();
      // one frame at a time: the area that has waited longest goes first
      const r = el?.videoWidth && v.regions.filter(x => x.on && (seen[x.id]?.due ?? 0) <= now).sort((a, b) => (seen[a.id]?.due ?? 0) - (seen[b.id]?.due ?? 0))[0];
      if (r) {
        const canvas = snap(el, r), print = fingerprint(canvas), key = JSON.stringify([r.x, r.y, r.w, r.h, r.src, r.tgt, v.ai && s.refine]);
        const was = seen[r.id] || {};
        seen[r.id] = { ...was, due: now + +r.delay };
        if (key !== was.key || changed(was.print, print)) {
          try {
            setStatus(t => t || tx('READING_TEXT_FIRST_TIME_MODELS_MUST'));
            const ai = v.ai && s.refine ? { refine: s.refine, model: s.rmodel, url: s.rurl, key: s.rkey } : {};
            const a = await api('/api/screen', { body: { image: canvas.toDataURL('image/jpeg', 0.9).split(',')[1], src: r.src, tgt: r.tgt, ...ai } });
            if (!alive) return;
            if (a.error) setStatus(a.error);
            else {
              seen[r.id] = { print, key, due: Date.now() + +r.delay };
              const lines = a.regions.map(({ bbox: [x0, y0, x1, y1], text, source }) => ({
                text, source, x: r.x + x0 / canvas.width * r.w, y: r.y + y0 / canvas.height * r.h, w: (x1 - x0) / canvas.width * r.w, h: (y1 - y0) / canvas.height * r.h,
              }));
              setResults(old => ({ ...old, [r.id]: lines }));
              setStatus('');
            }
          } catch (e) { if (alive && e.code !== 'STILL_WORKING_PREVIOUS_FRAME' && e.status !== 429) setStatus(e.message); } // busy: still loading
        }
      }
      if (alive) timer = setTimeout(tick, 100);
    };
    tick();
    return () => { alive = false; clearTimeout(timer); };
  }, [stream]);

  const on = v.regions.filter(r => r.on);
  const lines = on.flatMap(r => results[r.id] || []);
  useEffect(() => {
    if (!stream || !window.vtOverlay) return;
    if (!v.overlay) return window.vtOverlay.hide();
    // a joined paragraph is taller than one line: cap what the text size is taken from
    window.vtOverlay.show(lines.map(l => ({ ...l, line: Math.min(l.h, 0.03) })), { size: +v.size, opacity: +v.opacity });
  }, [stream, results, v]);

  const text = lines.length ? lines.map((l, i) => <p key={i} translate="no" title={l.source}>{l.text}</p>) : <p className="hint">{tx('NO_TEXT_FOUND_YET')}</p>;

  return <>
    <Card title={tx('SCREEN_TO_TRANSLATE')} id="screen">
      <Check id="sc-ai" checked={v.ai && !!s.refine} onChange={set('ai')}>{tx('USE_EXTERNAL_AI_BETTER_WORDING', s.refine ? ` (${PROVIDERS.find(p => p[0] === s.refine)?.[1] || s.refine})` : '')}</Check>
      <p className="hint">{tx('TRANSLATION_OFFLINE_BY_DEFAULT_EXTERNAL_AI')}</p>
      <Check id="sc-overlay" checked={v.overlay} onChange={set('overlay')}>{tx('OVERLAY_TRANSLATION_SCREEN_MOUSE_KEYBOARD_PASS')}</Check>
      <div className="grid">
        <Field label={tx('OVERLAY_TEXT_SIZE')}><Select value={v.size} onChange={set('size')} options={[['0', tx('MATCH_THE_ORIGINAL')], ['14', '14'], ['18', '18'], ['24', '24'], ['32', '32']]} /></Field>
        <Field label={tx('BACKGROUND_OPACITY')}><Select value={v.opacity} onChange={set('opacity')} options={[['0.4', '40%'], ['0.6', '60%'], ['0.8', '80%'], ['1', '100%']]} /></Field>
      </div>
      <p className="hint">{tx('CTRL_SHIFT_T_HIDES_SHOWS_OVERLAY', hidden && <b>{' '}{tx('THE_OVERLAY_IS_HIDDEN')}</b>)}</p>
      {!stream
        ? <button type="button" className="go" id="sc-start" disabled={!setup.ready} onClick={start}>{tx('START_TRANSLATING_THE_SCREEN')}</button>
        : <button type="button" className="btn" id="sc-stop" onClick={stop}>{tx('STOP')}</button>}
      {status && <p className="hint" role="status">{status}</p>}
    </Card>
    <Card title={tx('AREA_TO_TRANSLATE')} id="sc-regions">
      {stream && <>
        <p className="hint">{tx('DRAG_PICTURE_ADD_AREAS_UP_8')}</p>
        <RegionPicker regions={v.regions} onAdd={add}><video ref={video} autoPlay muted playsInline /></RegionPicker>
      </>}
      {v.regions.map((r, i) => <div className="screen-row" key={r.id}>
        <Check checked={r.on} onChange={x => change(r.id, { on: x })}>{tx('AREA', i + 1, whole(r) ? ' ' + tx('WHOLE_SCREEN') : '')}</Check>
        <Field label={tx('LANGUAGE_ON_SCREEN')}><Select value={r.src} onChange={x => change(r.id, { src: x })} options={LANGS} /></Field>
        <Field label={tx('TRANSLATE_TO')}><Select value={r.tgt} onChange={x => change(r.id, { tgt: x })} options={LANGS} /></Field>
        <Field label={tx('DELAY')}><Select value={r.delay} onChange={x => change(r.id, { delay: x })} options={DELAYS} /></Field>
        <button type="button" className="pick" onClick={() => remove(r.id)}>{tx('DELETE')}</button>
      </div>)}
      {!stream && <p className="hint">{tx('DRAW_MORE_AREAS_ONCE_SHARING_HAS')}</p>}
    </Card>
    {stream && <Card title={tx('TRANSLATION')} id="sc-out">{text}</Card>}
  </>;
}
