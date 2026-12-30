import { tx, named } from '../../../i18n/core.js';
import { needsFor } from '../../../lib/needs.js';
import { useEffect, useRef, useState } from 'react';
import { useApp } from '../../../state/AppContext.jsx';
import { api } from '../../../lib/api.js';
import { LANGS } from '../../../lib/langs.js';
import { Card, Field, Select, Text, Check, NameField, withCurrent } from '../../../components/ui.jsx';
import { useJob, JobResult } from '../../../components/job.jsx';
import { NeedNote } from '../../../components/NeedGate.jsx';
import { roleNames, EMOTIONS } from '../../../lib/script.js';

// same order as EMOTIONS: the chip shows the label; it inserts the label in Vietnamese and the English word elsewhere
const LABELS = [tx('HAPPY'), tx('SAD'), tx('ANGRY'), tx('WHISPER'), tx('FEAR'), tx('SURPRISE'), tx('CALM'), tx('SHOUT'), tx('TIRED'), tx('SERIOUS')];

export default function ScriptPage({ active }) {
  const { setup, common, voices, refreshVoices } = useApp();
  const [v, setV] = useState({ text: '', tgt: 'vi', gap: '0.4', emotions: true, strength: '1', expressive: true, outName: '' });
  const [picked, setPicked] = useState({}); // role ('' = default) -> voice chosen by hand
  const area = useRef(null);
  const job = useJob();
  const set = k => value => setV(old => ({ ...old, [k]: value }));
  useEffect(() => { if (active) refreshVoices(); }, [active, refreshVoices]);

  const options = [['sapi', 'Windows (SAPI)'], ...voices.piper.map(x => ['piper:' + x.name, 'Piper · ' + (x.label || x.name)]), ...voices.profiles.map(x => ['xtts:' + x.name, 'XTTS · ' + x.name]),
    ...voices.profiles.map(x => ['vieneu:' + x.name, tx('VIENEU_ONNX_ENGINE') + ' · ' + x.name]), ...voices.profiles.map(x => ['vieneu-rust:' + x.name, tx('VIENEU_RUST_ENGINE') + ' · ' + x.name])];
  const names = roleNames(v.text);
  const voiceOf = (role, i) => picked[role] ?? (role && voices.piper.length ? 'piper:' + voices.piper[i % voices.piper.length].name : 'sapi');

  const insert = emotion => {
    const t = area.current, at = t.selectionStart, tag = `(${emotion}) `;
    set('text')(v.text.slice(0, at) + tag + v.text.slice(t.selectionEnd));
    requestAnimationFrame(() => { t.focus(); t.selectionStart = t.selectionEnd = at + tag.length; });
  };
  const gap = parseFloat(v.gap.replace(',', '.')); // 0,5 as many languages write it
  const submit = e => {
    e.preventDefault();
    if (!v.text.trim()) return job.fail(tx('ENTER_SCRIPT'));
    const def = voiceOf('', 0), [tts, voice] = def.split(/:(.*)/s);
    const roles = names.map((n, i) => [n, voiceOf(n, i)]).filter(([, x]) => x !== def).map(([n, x]) => `${n}=${x}`).join(',');
    const c = common();
    job.run(() => api('/api/scripts', { body: { script: v.text, tgt: v.tgt, tts, voice: voice || null, roles, gap: Number.isFinite(gap) ? gap : 0.4,
      expressive: v.expressive, emotions: v.emotions, emotion_strength: parseFloat(v.strength), export_dir: c.export_dir, export_name: v.outName || c.export_name } }));
  };

  return <>
    <form id="fs" onSubmit={submit}>
      <Card title={tx('MULTI_ROLE_SCRIPT')}>
        <textarea id="sc-text" aria-label={tx('MULTI_ROLE_SCRIPT')} ref={area} rows="10" spellCheck="false" value={v.text} onChange={e => set('text')(e.target.value)}
          placeholder={tx('NARRATOR_TODAY_TWO_FRIENDS_MEET_AT')} />
        <p className="hint">{tx('ONE_TURN_PER_LINE_AS_LINES', <code>{tx('ROLE_NAME_LINE')}</code>, <code>{tx('ROLE_NAME_LINE_2')}</code>)}</p>
        <label className="f" htmlFor="sc-file" style={{ marginTop: 14 }}>{tx('OR_OPEN_A_TXT_FILE')}</label>
        <input type="file" id="sc-file" accept=".txt,text/plain" onChange={async e => { const f = e.target.files[0]; if (f) set('text')(await f.text()); }} />
      </Card>
      <Card title={tx('VOICE_FOR_EACH_ROLE')}>
        <div className="grid">
          <Field label={tx('READING_LANGUAGE')}><Select value={v.tgt} onChange={set('tgt')} options={LANGS} /></Field>
          <Field label={tx('PAUSE_BETWEEN_TURNS_SECONDS')}><Text value={v.gap} onChange={set('gap')} /></Field>
        </div>
        <table className="lt" style={{ marginTop: 12 }}><tbody><tr><th>{tx('ROLE')}</th><th>{tx('VOICE')}</th></tr>
          {['', ...names].map((n, row) => <tr key={n || '*'}><td>{n ? <b translate="no">{n}</b> : <i>{tx('DEFAULT_2')}</i>}</td>
            <td><Select aria-label={named(tx('VOICE'), n || tx('DEFAULT_2'))} value={voiceOf(n, row - 1)} onChange={x => needsFor(x, () => setPicked(p => ({ ...p, [n]: x })))} options={withCurrent(options, voiceOf(n, row - 1))} /></td></tr>)}
        </tbody></table>
        <NeedNote id="xtts" />
        <NeedNote id="vieneu" />
        <NeedNote id="vieneu-rust" />
        <h3 style={{ marginTop: 18 }}>{tx('EMOTION_INTONATION')}</h3>
        <div className="checks"><Check checked={v.emotions} onChange={set('emotions')}>{tx('USE_EMOTION_TAGS_SCRIPT')}</Check></div>
        <div className="grid" style={{ marginTop: 10 }}><Field label={tx('EMOTION_INTENSITY')}><Select value={v.strength} onChange={set('strength')} options={[['0.6', tx('LIGHT_2')], ['1', tx('MEDIUM')], ['1.5', tx('STRONG')], ['2', tx('VERY_STRONG')]]} /></Field></div>
        <label className="f" id="sc-tags" style={{ marginTop: 10 }}>{tx('INSERT_EMOTION_TAG_AT_CURSOR_SCRIPT')}</label>
        <div className="chips" role="group" aria-labelledby="sc-tags">{EMOTIONS.map((word, i) => <button type="button" className="pick" key={word} onClick={() => insert(document.documentElement.lang === 'vi' ? LABELS[i] : word)}>{LABELS[i]}</button>)}</div>
        <p className="hint">{tx('WRITE_EMOTION_CHANGES_SPEED_PITCH_VOLUME', <code>{tx('AN_ANGRY_STOP_IT')}</code>, <code>{tx('WHISPER_SOFTLY')}</code>)}</p>
        <div className="checks" style={{ marginTop: 10 }}><Check checked={v.expressive} onChange={set('expressive')}>{tx('WITH_INTONATION')}</Check></div>
        <p className="hint">{tx('ROLES_WITHOUT_SELECTION_USE_DEFAULT_LINE', <b>{tx('VOICE_LIBRARY')}</b>, <b>{tx('CREATE_VOICE')}</b>)}</p>
      </Card>
      <NameField id="s-name" value={v.outName} onChange={set('outName')} />
      <button className="go" id="go-s" disabled={!setup.ready || job.busy}>{tx('READ_SCRIPT')}</button>
    </form>
    <JobResult state={job.state} />
  </>;
}
