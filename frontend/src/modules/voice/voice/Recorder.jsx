/* Record a voice sample with the microphone (browsers allow this on 127.0.0.1/localhost and https only). */
import { tx } from '../../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';

export default function Recorder({ onRecorded }) {
  const [state, setState] = useState({ on: false, seconds: 0, url: '', error: '' });
  const rec = useRef(null);
  const timer = useRef(0);
  const starting = useRef(false); // opening the mic can take seconds (permission prompt): ignore further clicks
  const set = patch => setState(old => ({ ...old, ...patch }));
  const gone = useRef(false);
  useEffect(() => {
    gone.current = false;
    return () => { gone.current = true; clearInterval(timer.current); rec.current?.stream.getTracks().forEach(t => t.stop()); };
  }, []);
  useEffect(() => () => { if (state.url) URL.revokeObjectURL(state.url); }, [state.url]);

  const start = async () => {
    if (starting.current) return;
    starting.current = true;
    let stream;
    try {
      // the raw microphone: the training step does its own noise reduction
      stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: false, noiseSuppression: false } });
      if (gone.current) return stream.getTracks().forEach(t => t.stop()); // left while the browser was asking
      const r = rec.current = new MediaRecorder(stream), chunks = [];
      r.ondataavailable = e => chunks.push(e.data);
      r.onstop = () => {
        clearInterval(timer.current); // it also stops by itself: the microphone was unplugged
        stream.getTracks().forEach(t => t.stop());
        if (gone.current) return;
        const file = new File(chunks, 'ghi-am.webm', { type: r.mimeType });
        set({ on: false, url: URL.createObjectURL(file) });
        onRecorded(file);
      };
      r.start();
      set({ on: true, seconds: 0, url: '', error: '' });
      timer.current = setInterval(() => setState(old => ({ ...old, seconds: old.seconds + 1 })), 1000);
    } catch (e) { stream?.getTracks().forEach(t => t.stop()); set({ on: false, error: (tx('CANNOT_USE_THE_MICROPHONE') + ' ') + e.message }); }
    finally { starting.current = false; }
  };
  const stop = () => { clearInterval(timer.current); rec.current.stop(); };
  const clock = `${Math.floor(state.seconds / 60)}:${String(state.seconds % 60).padStart(2, '0')}`;

  return <div style={{ marginTop: 14 }}>
    <label className="f">{tx('OR_RECORD_NOW')}</label>
    <button type="button" className="btn" id="rec" onClick={state.on ? stop : start}>{state.on ? tx('STOP_2', clock) : tx('RECORD')}</button>
    {state.url && <audio id="rec-play" aria-label={tx('RECORD')} controls src={state.url} style={{ width: '100%', marginTop: 8 }} />}
    {state.error && <p className="hint" role="alert" style={{ color: 'var(--err)' }}>{state.error}</p>}
    <p className="hint">{tx('READ_ANY_PASSAGE_NATURALLY_PREFERABLY_1')}</p>
  </div>;
}
