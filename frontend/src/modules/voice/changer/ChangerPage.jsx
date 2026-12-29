/* Live voice changer: microphone -> rust/voice -> an output device (a virtual cable lets other programs hear it). */
import { tx } from '../../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { api } from '../../../lib/api.js';
import { useEngine, loadChanger, saveChanger, NEUTRAL } from '../../../lib/changer.js';
import { Card, Field, Msg, PathInput, Select, withCurrent } from '../../../components/ui.jsx';

const SLIDERS = [['semitones', tx('PITCH_SEMITONES'), -12, 12, 1], ['formant', tx('TIMBRE'), 0.6, 1.6, 0.02], ['intonation', tx('INTONATION'), 0, 2, 0.05],
  ['autotune', tx('AUTO_TUNE'), 0, 1, 0.05], ['reverb', tx('REVERB'), 0, 1, 0.05], ['gain', tx('VOLUME'), 0, 2, 0.05]];
const NOTES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];

export default function ChangerPage({ active }) {
  const [info, reload] = useEngine(active);
  const [v, setV] = useState(loadChanger);
  const [state, setState] = useState({});
  const [msg, setMsg] = useState(null); // {at: the card it is about, ok, text}
  const [voiceFile, setVoiceFile] = useState('');
  const [driver, setDriver] = useState('');
  const presets = info?.presets || [];

  // the sound page keeps its own lists in the same place: read them again when this page is opened
  useEffect(() => { if (active) setV(loadChanger()); }, [active]);
  /* next: the fields to set, or the choices saved now -> those fields; applied to the copy the app has (another window's sound or
     shortcut stays), then shown as saved once no change of this page is on its way */
  const edits = useRef(0);
  const change = next => {
    const edit = o => ({ ...o, ...(typeof next === 'function' ? next(o) : next) });
    setV(edit); edits.current++;
    saveChanger(edit, presets).finally(() => { if (!--edits.current) setV(loadChanger()); }).catch(() => {});
  };
  const call = (what, body = {}, at = 'vm-devices') => api('/api/changer/' + what, { body }).then(r => { setMsg(null); return r; }, e => { setMsg({ at, text: e.message }); });
  const note = at => <Msg msg={msg?.at === at ? msg : null} />;

  const poll = () => api('/api/changer/status').then(setState).catch(() => {});
  const busy = state.running || state.downloadMb != null;
  useEffect(() => {
    if (!active || !info || info.missing) return;
    poll();
    const timer = setInterval(poll, busy ? 300 : 3000);
    return () => clearInterval(timer);
  }, [active, info, busy]);
  const had = useRef(state.content);
  useEffect(() => { if (state.content && had.current === false) reload(); had.current = state.content; }, [state.content, reload]);

  // shortcuts change the voice behind the page's back: follow what the engine reports while it runs
  const params = state.running && state.params ? state.params : v.params;
  const setParams = (next, preset = '') => { change({ params: next, preset }); setState(s => ({ ...s, params: next })); call('params', { params: next }); }; // shown at once: the next report is 300 ms away

  if (!info) return <Card title={tx('VOICE_CHANGER')}><p className="hint">{tx('DOWNLOADING')}</p></Card>;
  if (info.missing) return <Card title={tx('VOICE_CHANGER')}><p className="hint">{tx('VOICE_CHANGER_NOT_INSTALLED_SETTINGS_CHECK')}</p>{info.message && <Msg msg={{ text: info.message }} />}</Card>;

  const devices = (list, chosen, saved) => withCurrent([['', chosen ? tx('DEFAULT', chosen) : tx('DEFAULT_2')], ...list.map(d => [d, d])], saved);
  const start = (next, at) => { const c = { ...v, params, ...next }; return call('start', { input: c.input, output: c.output, params: c.params, ai: c.ai }, at).then(poll); };
  // the engine takes a device and an AI voice only when it starts: while it runs, start it again with the new choice
  const choose = (next, at) => { change(next); if (state.running) start(next, at); };
  return <>
    <Card title={tx('DEVICES')} id="vm-devices">
      <div className="grid">
        <Field label={tx('YOUR_MICROPHONE')}><Select value={v.input} onChange={input => choose({ input })} options={devices(info.inputs, info.input, v.input)} /></Field>
        <Field label={tx('OUTPUT')}><Select value={v.output} onChange={output => choose({ output })} options={devices(info.outputs, info.output, v.output)} /></Field>
      </div>
      {!state.running
        ? <button type="button" className="go" id="vm-start" style={{ marginTop: 14 }} onClick={() => start()}>{tx('START_CHANGING_VOICE')}</button>
        : <button type="button" className="btn" id="vm-stop" style={{ marginTop: 14 }} onClick={() => call('stop').then(poll)}>{tx('STOP')}</button>}
      {state.running && <meter aria-label={tx('VOLUME')} min="0" max="1" value={Math.min(1, state.level * 3 || 0)} style={{ width: '100%' }} />}
      {state.ai && <p className="hint" role="status">{state.ai}</p>}
      {state.error && <Msg msg={{ text: state.error }} />}
      {note('vm-devices')}
    </Card>

    <Card title={tx('VOICE_PRESETS')} id="vm-presets">
      <div className="checks">{presets.map(p => <button type="button" className={'btn' + (v.preset === p.name ? ' pri' : '')} aria-pressed={v.preset === p.name} key={p.name}
        onClick={() => setParams({ ...p.params, gain: params.gain }, p.name)}>{p.name}</button>)}</div>
      <div className="grid" style={{ marginTop: 14 }}>
        {SLIDERS.map(([key, label, min, max, step]) => <Field key={key} label={<span>{label}: {+(+params[key]).toFixed(2)}</span>}>
          <input type="range" min={min} max={max} step={step} value={params[key]} onChange={e => setParams({ ...params, [key]: +e.target.value })} /></Field>)}
        <Field label={tx('KEY_AUTO_TUNE')}><Select value={String(params.key)} onChange={key => setParams({ ...params, key: +key })} options={NOTES.map((n, i) => [String(i), n])} /></Field>
        <Field label={tx('SCALE')}><Select value={params.scale} onChange={scale => setParams({ ...params, scale })} options={[['major', tx('MAJOR')], ['minor', tx('MINOR')], ['chromatic', tx('ALL_NOTES')]]} /></Field>
      </div>
      <button type="button" className="btn" onClick={() => setParams({ ...NEUTRAL })}>{tx('BACK_TO_MY_OWN_VOICE')}</button>
    </Card>

    <Card title={tx('AI_VOICE_RVC_V2')} id="vm-ai">
      {!info.content && <><p className="hint">{tx('BASE_MODELS_NEEDED_ONCE_378_MB')}</p>
        <button type="button" className="btn" disabled={state.downloadMb != null} onClick={() => call('download', {}, 'vm-ai').then(poll)}>{tx('DOWNLOAD_BASE_MODELS')}</button>
        {state.downloadMb != null && <p className="hint" role="status">{tx('DOWNLOADED_MB', state.downloadMb)}</p>}
        {state.downloadError && <Msg msg={{ text: state.downloadError }} />}</>}
      <div style={{ marginTop: 14 }}><Field label={tx('USE_AN_AI_VOICE')}><Select value={v.ai} onChange={ai => choose({ ai }, 'vm-ai')} options={withCurrent([['', tx('NONE')], ...info.voices.map(n => [n, n])], v.ai)} /></Field></div>
      <label className="f" htmlFor="vm-voice-file" style={{ marginTop: 14 }}>{tx('IMPORT_ONNX_VOICE')}</label>
      <PathInput id="vm-voice-file" value={voiceFile} onChange={setVoiceFile} placeholder={tx('EXAMPLE_VOICE_FILE')} />
      <button type="button" className="btn" disabled={!voiceFile} onClick={() => call('import', { path: voiceFile.trim() }, 'vm-ai').then(r => { if (r) { setVoiceFile(''); reload(); setMsg({ at: 'vm-ai', ok: true, text: tx('IMPORTED_VOICE', r.name) }); } })}>{tx('IMPORT_VOICE')}</button>
      {note('vm-ai')}
      <p className="hint">{tx('LATENCY_ABOUT_1_SECOND_IMPORT_ONLY')}</p>
    </Card>

    <Card title={tx('VIRTUAL_MICROPHONE')} id="vm-cable">
      {info.virtualMic
        ? <p className="hint">{tx('VIRTUAL_MICROPHONE_INSTALLED_SET_OUTPUT_HERE')}</p>
        : <><p className="hint">{tx('OTHERS_HEAR_CHANGED_VOICE_INSTALL_VB')}</p>
          <label className="f" htmlFor="vm-driver" style={{ marginTop: 10 }}>{tx('FOLDER')}</label>
          <PathInput id="vm-driver" value={driver} onChange={setDriver} placeholder="C:\Downloads\VBCABLE_Driver_Pack" pick={[['folder', tx('CHOOSE')]]} />
          <button type="button" className="btn" disabled={!driver} onClick={() => call('installCable', { dir: driver.trim() }, 'vm-cable').then(r => { if (r) reload(); })}>{tx('INSTALL_VIRTUAL_MICROPHONE')}</button></>}
      {note('vm-cable')}
      <p><button type="button" className="btn" onClick={reload}>{tx('RESCAN_DEVICES')}</button></p>
    </Card>
  </>;
}
