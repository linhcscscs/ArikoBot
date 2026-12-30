/* Live voice translation: the microphone or the computer's sound is cut into sentences at the pauses; each is recognised
   and translated on this machine (videotranslator/voice.py), shown, and if wanted read aloud or laid over the screen. */
import { tx } from '../../i18n/core.js';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api, sleep } from '../../lib/api.js';
import { LANGS } from '../../lib/langs.js';
import { PROVIDERS } from '../../lib/providers.js';
import { RATE, segmenter, pcm } from '../../lib/utterance.js';
import { useEngine, voiceOptions, loadChanger } from '../../lib/changer.js';
import { usePrefsField } from '../../hooks/usePrefsField.js';
import { Button, Card, Check, ErrorBanner, Field, Select, StatusBadge } from '../../components/ui.jsx';
import { I } from '../../shell/Icon.jsx';
import { NeedNote } from '../../components/NeedGate.jsx';

const DEFAULT_LIVE = { from: 'mic', src: 'en', tgt: 'vi', model: 'base', level: '0.015', ai: false, speak: false, caption: true, mic: false, micVoice: '' };
const parseLive = raw => ({ ...DEFAULT_LIVE, ...JSON.parse(raw) });
const voiceFor = lang => window.speechSynthesis?.getVoices().find(v => v.localService && v.lang.toLowerCase().startsWith(lang));

export default function LiveVoicePage({ active }) {
  const { setup, s } = useApp();
  const [engine] = useEngine(active);
  const [v, setV] = usePrefsField('vt-live', DEFAULT_LIVE, { parse: parseLive });
  const [running, setRunning] = useState(false);
  const [lines, setLines] = useState([]);
  const [error, setError] = useState('');
  const set = k => value => setV(old => ({ ...old, [k]: value }));
  const live = useRef({}), session = useRef(null), gone = useRef(false), starting = useRef(false);
  live.current = { v, s };

  const stop = useCallback(() => {
    const now = session.current;
    if (!now) return;
    session.current = null;
    now.stream.getTracks().forEach(t => t.stop());
    now.context.close();
    window.speechSynthesis?.cancel();
    window.vtOverlay?.hide();
    setRunning(false); setError('');
    api('/api/live', { method: 'DELETE' }).catch(() => {});
  }, []);
  useEffect(() => stop, [stop]);
  useEffect(() => { gone.current = false; return () => { gone.current = true; }; }, []);
  const [, look] = useState(0);
  useEffect(() => {
    const speech = window.speechSynthesis, again = () => look(n => n + 1);
    speech?.addEventListener?.('voiceschanged', again);
    return () => speech?.removeEventListener?.('voiceschanged', again);
  }, []);

  const ask = audio => {
    const { v, s } = live.current;
    const ai = v.ai && s.refine ? { refine: s.refine, model: s.rmodel, url: s.rurl, key: s.rkey } : {};
    return api('/api/live', { body: { audio, src: v.src, tgt: v.tgt, size: v.model, ...ai } });
  };
  const show = answer => {
    const { v } = live.current;
    setLines(old => [...old, { id: Date.now(), source: answer.source, text: answer.text }].slice(-100));
    if (v.caption) window.vtOverlay?.show([{ text: answer.text, x: 0.1, y: 0.84, w: 0.8, h: 0.06, line: 0.03 }], { size: 24, opacity: 0.8 });
    if (v.mic) api('/api/changer/say', { body: { text: answer.text.slice(0, 2000), language: v.tgt, voice: v.micVoice ? JSON.parse(v.micVoice) : {}, output: loadChanger().output } })
      .catch(e => setError(e.message));
    const voice = v.speak && voiceFor(v.tgt);
    if (voice) {
      const say = new SpeechSynthesisUtterance(answer.text);
      say.voice = voice; say.lang = voice.lang;
      window.speechSynthesis.speak(say);
    }
  };
  const drain = async now => {
    if (now.busy) return;
    now.busy = true;
    while (now.alive() && now.queue.length) {
      const audio = now.queue.shift();
      try {
        const answer = await ask(audio);
        if (!now.alive()) return;
        if (answer.error) setError(answer.error);
        else { setError(''); if (answer.source) show(answer); }
      } catch (e) {
        if (!now.alive()) return;
        if (e.status === 429) { now.queue.unshift(audio); await sleep(500); } else setError(e.message);
      }
    }
    now.busy = false;
  };

  const start = async () => {
    if (starting.current) return;
    starting.current = true;
    let stream;
    try {
      if (v.from === 'mic') stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } });
      else {
        stream = await navigator.mediaDevices.getDisplayMedia({ video: true, audio: true });
        stream.getVideoTracks().forEach(t => t.stop());
        if (!stream.getAudioTracks().length) return setError(tx('CHOSEN_SOURCE_HAS_NO_SOUND_BROWSER'));
      }
      if (gone.current) return stream.getTracks().forEach(t => t.stop());
      const context = new AudioContext({ sampleRate: RATE });
      const now = { stream, context, queue: [], busy: false, alive: () => session.current === now };
      session.current = now;
      let cut = segmenter({ threshold: +v.level }), level = v.level;
      const node = context.createScriptProcessor(4096, 1, 1);
      node.onaudioprocess = e => {
        if (window.speechSynthesis?.speaking) return;
        if (level !== live.current.v.level) { level = live.current.v.level; cut = segmenter({ threshold: +level }); }
        const sentence = cut(e.inputBuffer.getChannelData(0));
        if (!sentence) return;
        now.queue.push(pcm(sentence));
        if (now.queue.length > 3) now.queue.shift();
        drain(now);
      };
      context.createMediaStreamSource(stream).connect(node);
      node.connect(context.destination);
      stream.getAudioTracks()[0].addEventListener('ended', stop);
      setRunning(true); setError('');
    } catch (e) {
      stop(); stream?.getTracks().forEach(t => t.stop());
      setError((tx('COULD_NOT_GET_THE_SOUND') + ' ') + e.message);
    }
    finally { starting.current = false; }
  };

  useEffect(() => { if (active && setup.ready) ask('').catch(() => {}); }, [active, setup.ready, v.src, v.tgt, v.model]);

  return <>
    <Card title={tx('LISTEN_AND_TRANSLATE')} id="live">
      <div className="grid">
        <Field label={tx('SOUND_SOURCE')}><Select id="lv-from" value={v.from} onChange={set('from')} options={[['mic', tx('MICROPHONE')], ['computer', tx('COMPUTER_SOUND')]]} /></Field>
        <Field label={tx('LANGUAGE_SPOKEN')}><Select value={v.src} onChange={set('src')} options={[['', tx('DETECT')], ...LANGS]} /></Field>
        <Field label={tx('TRANSLATE_TO')}><Select value={v.tgt} onChange={set('tgt')} options={LANGS} /></Field>
        <Field label={tx('SPEECH_MODEL')}><Select value={v.model} onChange={set('model')} options={[['tiny', tx('TINY_FASTEST')], ['base', 'base'], ['small', tx('SMALL_MORE_ACCURATE_SLOWER')]]} /></Field>
        <Field label={tx('SENSITIVITY')}><Select value={v.level} onChange={set('level')} options={[['0.006', tx('HIGH_QUIET_ROOM')], ['0.015', tx('MEDIUM')], ['0.04', tx('LOW_NOISY')]]} /></Field>
      </div>
      <NeedNote id="gpu" />
      <Check checked={v.speak} onChange={set('speak')}>{tx('READ_THE_TRANSLATION_ALOUD')}</Check>
      {v.speak && !voiceFor(v.tgt) && <p className="hint">{tx('COMPUTER_HAS_NO_OFFLINE_VOICE_LANGUAGE')}</p>}
      {engine && !engine.missing && <><Check checked={v.mic} onChange={set('mic')}>{tx('SPEAK_TRANSLATION_INTO_VIRTUAL_MICROPHONE_PEOPLE')}</Check>
        {v.mic && <><Field label={tx('SPOKEN_TO_THE_VIRTUAL_MICROPHONE')}><Select value={v.micVoice} onChange={set('micVoice')} options={[['', tx('WINDOWS_VOICE')], ...voiceOptions(engine)]} /></Field>
          <p className="hint">{tx('PLAYS_DEVICE_CHOSEN_LIVE_VOICE_CHANGER')}</p></>}</>}
      {window.vtOverlay && <Check checked={v.caption} onChange={set('caption')}>{tx('SHOW_SUBTITLES_OVER_THE_SCREEN')}</Check>}
      <Check checked={v.ai && !!s.refine} onChange={set('ai')}><span>{tx('USE_EXTERNAL_AI_BETTER_WORDING', s.refine ? ` (${PROVIDERS.find(p => p[0] === s.refine)?.[1] || s.refine})` : '')}</span></Check>
      <p className="hint">{tx('SPEECH_RECOGNITION_TRANSLATION_RUN_COMPUTER_SENTENCE')}</p>
      <div className="pathrow" style={{ alignItems: 'center', marginTop: 10 }}>
        {!running
          ? <Button variant="primary" id="lv-start" icon={I.play} disabled={!setup.ready} onClick={start}>{tx('START_LISTENING')}</Button>
          : <Button variant="danger" id="lv-stop" icon={I.stop} onClick={stop}>{tx('STOP')}</Button>}
        <StatusBadge tone={running ? 'run' : 'neutral'}>{running ? tx('LISTENING') : tx('READY')}</StatusBadge>
      </div>
      <ErrorBanner error={error} />
    </Card>
    <Card title={tx('TRANSLATION')} id="lv-out">
      {lines.length ? lines.slice().reverse().map(l => <p key={l.id} translate="no"><b>{l.text}</b><br /><span className="hint">{l.source}</span></p>)
        : <p className="hint">{running ? tx('LISTENING') : tx('NOTHING_YET')}</p>}
    </Card>
  </>;
}
