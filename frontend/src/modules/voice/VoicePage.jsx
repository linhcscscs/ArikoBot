import { fromServer, tx } from '../../i18n/core.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../state/AppContext.jsx';
import { api, toForm } from '../../lib/api.js';
import { SRC_LANGS, MODELS } from '../../lib/langs.js';
import { Card, Empty, Field, Select, Text, Check } from '../../components/ui.jsx';
import { useJob, JobStatus } from '../../components/job.jsx';
import Recorder from './voice/Recorder.jsx';
import { NeedNote } from '../../components/NeedGate.jsx';

export default function VoicePage() {
  const { setup, voices, refreshVoices } = useApp();
  const [v, setV] = useState({ name: '', lang: '', model: 'small', ranges: '', denoise: true, isolate: false });
  const [file, setFile] = useState(null);
  const picked = useRef(null);
  const job = useJob();
  const set = k => value => setV(old => ({ ...old, [k]: value }));
  // the sample and the files of a trained voice are given to the machine running the app only (403 with a sentence): another device
  // reads that sentence where they would be, instead of a player that plays nothing and links that save the refusal
  const [refused, setRefused] = useState(null); // null: not asked yet, false: given, else the refusal
  const first = voices.profiles[0]?.name;
  useEffect(() => {
    if (!first) return;
    let on = true;
    api('/api/voices/' + encodeURIComponent(first) + '/profile.json').then(() => false, e => e.status === 403 && e).then(r => on && setRefused(r));
    return () => { on = false; };
  }, [first]);

  const submit = async e => {
    e.preventDefault();
    if (!file) return job.fail(tx('CHOOSE_AUDIO_VIDEO_FILE_RECORD'));
    await job.run(() => api('/api/voices', { body: toForm({ ...v, file }) }));
    refreshVoices();
  };

  return <>
    <form id="ft" onSubmit={submit}>
      <Card title={tx('VOICE_SOURCE')}>
        <input type="file" id="tfile" ref={picked} aria-label={tx('VOICE_SOURCE')} accept="audio/*,video/*" onChange={e => setFile(e.target.files[0])} />
        <Recorder onRecorded={f => { setFile(f); picked.current.value = ''; }} />
        <p className="hint">{tx('RECORD_VOICE_READ_NATURALLY_FEW_MINUTES', <b>{tx('OR')}</b>, <b>{tx('ONE_SPEAKER')}</b>)}</p>
      </Card>
      <Card title={tx('SETTINGS')}>
        <div className="grid">
          <Field label={tx('VOICE_NAME')}><Text value={v.name} onChange={set('name')} placeholder={tx('EXAMPLE_VOICE_NAME')} pattern="[\w][\w.\-]{0,40}" required /></Field>
          <Field label={tx('SPOKEN_LANGUAGE')}><Select value={v.lang} onChange={set('lang')} options={SRC_LANGS} /></Field>
          <Field label={tx('RECOGNITION_MODEL')}><Select value={v.model} onChange={set('model')} options={MODELS} /></Field>
          <Field label={tx('TIME_RANGE_OPTIONAL')}><Text value={v.ranges} onChange={set('ranges')} placeholder="00:10-01:30, 03:00-04:10" /></Field>
        </div>
        <div className="checks" style={{ marginTop: 14 }}>
          <Check checked={v.denoise} onChange={set('denoise')}>{tx('REDUCE_NOISE_INTERFERENCE_BEFORE_TRAINING')}</Check>
          <Check checked={v.isolate} onChange={set('isolate')}>{tx('SEPARATE_VOICE_FROM_BACKGROUND_MUSIC_SLOW')}</Check>
        </div>
        {v.isolate && <NeedNote id="separate" />}
        <p className="hint">{tx('NOISE_REDUCTION_REDUCES_HISS_ROOM_FAN', <code>reference.wav</code>)}</p>
      </Card>
      <button className="go" id="go-t" disabled={!setup.ready || job.busy}>{tx('PROCESS_CREATE_VOICE')}</button>
    </form>
    <div className="result"><JobStatus state={job.state}>{() => <div className="res ok">{tx('VOICE_CREATED_SEE_TRAINED_VOICES_LIST')}</div>}</JobStatus></div>
    <Card title={tx('CREATED_VOICES')} style={{ marginTop: 16 }}>
      {voices.profiles.length ? voices.profiles.map(p => { const base = '/api/voices/' + encodeURIComponent(p.name); return <div className="voice-item" key={p.name}>
        <div><b translate="no">{p.name}</b> <span className="hint">{tx('SEGMENTS_MIN', p.clips, p.minutes, p.language, p.denoise ? tx('NOISE_REDUCED') : tx('NO_NOISE_REDUCTION'))}</span>
          {refused === false && <div className="files"><a href={base + '/metadata.csv'} download>{tx('DATASET_METADATA_CSV')}</a><a href={base + '/profile.json'} download>profile.json</a></div>}
          {refused && <div className="hint" role="note">{fromServer(refused.code, null, refused.message)}</div>}</div>
        {refused === false && <audio controls aria-label={p.name} src={base + '/reference.wav'} />}</div>; }) : <Empty>{tx('NO_VOICES_YET')}</Empty>}
      <p className="hint">{tx('USED_TAB_XTTS_ENGINE_CLONES_VOICE', <b>{tx('VIDEO_DUBBING_TRAINED_VOICE')}</b>)}</p>
      <NeedNote id="xtts" />
      <NeedNote id="vieneu" />
      <p className="hint">{tx('VIENEU_LICENSE_NOTE')}</p>
    </Card>
  </>;
}
