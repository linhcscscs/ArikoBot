/* Voice change of a file, a soundboard, and system-wide shortcuts (they work while a game has the keyboard). */
import { tx } from '../../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { api } from '../../../lib/api.js';
import { useEngine, loadChanger, saveChanger, hotkeyList, voiceOptions } from '../../../lib/changer.js';
import Tabs from '../../../components/Tabs.jsx';
import { Card, Check, Field, Msg, PathInput, Select, Text } from '../../../components/ui.jsx';

export default function SoundPage({ active }) {
  const [info] = useEngine(active);
  const [v, setV] = useState(loadChanger);
  const [file, setFile] = useState('');
  const [voice, setVoice] = useState('');
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState(null);
  const [tab, setTab] = useState('file');
  const presets = info?.presets || [];

  useEffect(() => { if (active) setV(loadChanger()); }, [active]);
  /* next: the fields to set, or the choices saved now -> those fields; applied to the copy the app has (another window's sound or
     shortcut stays), then shown as saved once no change of this page is on its way */
  const edits = useRef(0);
  const change = next => {
    const edit = o => ({ ...o, ...(typeof next === 'function' ? next(o) : next) });
    setV(edit); edits.current++;
    saveChanger(edit, presets).finally(() => { if (!--edits.current) setV(loadChanger()); }).catch(() => {});
  };
  const call = (what, body) => api('/api/changer/' + what, { body }).then(r => { setMsg(null); return r ?? true; }, e => { setMsg({ text: e.message }); });
  const sound = (i, next) => change(o => ({ sounds: o.sounds.map((s, k) => k === i ? { ...s, ...next } : s) }));
  const register = () => call('hotkeys', { list: hotkeyList(v, presets) }).then(r => r && setMsg(r.failed?.length
    ? { text: tx('COULD_NOT_REGISTER_ANOTHER_PROGRAM_HOLDS', r.failed.join(', ')) } : { ok: true, text: tx('SHORTCUTS_SET') }));

  // not before the presets are known: a change saved without them would drop their shortcuts
  if (!info) return <Card title={tx('SOUNDS_AND_SHORTCUTS')}><p className="hint">{tx('DOWNLOADING')}</p></Card>;
  if (info.missing) return <Card title={tx('SOUNDS_AND_SHORTCUTS')}><p className="hint">{tx('VOICE_CHANGER_NOT_INSTALLED_RUN_INSTALLER')}</p></Card>;
  const chosen = voice || voiceOptions(info)[0]?.[0] || '';
  return <Tabs id="snd" label={tx('SOUND_TABS')} tabs={[['file', tx('CHANGE_FILE_VOICE')], ['board', tx('SOUNDBOARD')], ['keys', tx('SHORTCUTS')]]} on={tab} setOn={k => { setTab(k); setMsg(null); }}>
    <div hidden={tab !== 'file'}>
    <Card title={tx('CHANGE_VOICE_FILE')} id="vm-file">
      <Field label={tx('AUDIO_OR_VIDEO_FILE')}><PathInput id="vm-path" value={file} onChange={setFile} placeholder={tx('EXAMPLE_RECORDING_PATH')} /></Field>
      <Field label={tx('VOICE')}><Select value={chosen} onChange={setVoice} options={voiceOptions(info)} /></Field>
      <button type="button" className="go" id="vm-convert" style={{ marginTop: 14 }} disabled={busy || !file || !chosen} onClick={async () => {
        setBusy(true); setMsg(null);
        const r = await call('convert', { path: file.trim(), voice: JSON.parse(chosen) });
        setBusy(false);
        if (r) setMsg({ ok: true, text: tx('SAVED_3', r.path) });
      }}>{busy ? tx('CHANGING_VOICE') : tx('CHANGE_FILE_VOICE')}</button>
    </Card>
    </div>

    <div hidden={tab !== 'board'}>
    <Card title={tx('SOUNDBOARD')} id="vm-sounds">
      {v.sounds.map((s, i) => <div className="voice-item" key={i}>
        <div><label className="f" htmlFor={'vm-sound-' + i}>{tx('AUDIO_OR_VIDEO_FILE')} {i + 1}</label>
          <PathInput id={'vm-sound-' + i} value={s.path} onChange={path => sound(i, { path })} placeholder="C:\Sounds\vo-tay.mp3" />
          <div className="checks" style={{ marginTop: 10 }}><Text value={s.key} onChange={key => sound(i, { key })} placeholder="Ctrl+Alt+1" aria-label={tx('SHORTCUTS') + ' ' + (i + 1)} />
            <Check small checked={s.change} onChange={c => sound(i, { change: c })}>{tx('CHANGE_THIS_SOUNDS_VOICE_TOO')}</Check></div></div>
        <div className="checks">
          <button type="button" className="btn" disabled={!s.path} aria-label={tx('PLAY') + ' ' + (i + 1)} onClick={() => call('play', { path: s.path.trim(), output: v.output, change: s.change, volume: s.volume })}>{tx('PLAY')}</button>
          <button type="button" className="btn" aria-label={tx('DELETE') + ' ' + (i + 1)} onClick={() => change(o => ({ sounds: o.sounds.filter((_, k) => k !== i) }))}>{tx('DELETE')}</button>
        </div>
      </div>)}
      <div className="checks" style={{ marginTop: 14 }}><button type="button" className="btn" id="vm-add" onClick={() => change(o => ({ sounds: [...o.sounds, { path: '', key: '', change: false, volume: 1 }] }))}>{tx('ADD_SOUND')}</button>
      <button type="button" className="btn" onClick={() => call('stopPlay', {})}>{tx('STOP_PLAYBACK')}</button></div>
    </Card>
    </div>

    <div hidden={tab !== 'keys'}>
    <Card title={tx('SHORTCUTS')} id="vm-keys">
      <p className="hint">{tx('EXAMPLE_CTRL_ALT_1_F9_NUM3')}</p>
      <div className="grid">
        <Field label={tx('TURN_VOICE_CHANGING_OFF')}><Text value={v.toggleKey} onChange={toggleKey => change({ toggleKey })} placeholder="Ctrl+Alt+0" /></Field>
        {presets.map(p => <Field key={p.name} label={p.name}><Text value={v.presetKeys[p.name] || ''} onChange={key => change(o => ({ presetKeys: { ...o.presetKeys, [p.name]: key } }))} placeholder="—" /></Field>)}
      </div>
      <button type="button" className="go" id="vm-register" style={{ marginTop: 14 }} onClick={register}>{tx('SET_SHORTCUTS')}</button>
    </Card>
    </div>
    <Msg msg={msg} />
  </Tabs>;
}
