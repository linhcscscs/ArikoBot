import { tx, named, listed, along, sentence, sentences } from '../../i18n/core.js';
import { useEffect, useState } from 'react';
import { useApp } from '../../context.jsx';
import { api, toForm } from '../../lib/api.js';
import { LANGS, SRC_LANGS, MODELS } from '../../lib/langs.js';
import { jobFields, loadLast, saveLast } from '../../lib/videoJob.js';
import PresetBar from './video/PresetBar.jsx';
import LogoPicker, { LOGO_SPOTS } from './video/LogoPicker.jsx';
import { Field, Select, Text, Check, PathInput, SkillSelect, NameField, Msg } from '../../components/ui.jsx';
import { clipRange } from '../../lib/segments.js';
import { useJob, JobResult } from '../../components/job.jsx';
import { NeedNote } from '../../components/NeedGate.jsx';
import { needsEasyOcr } from '../../lib/needs.js';
import RegionPicker from './video/RegionPicker.jsx';
import { DubOptions, SubtitleStyle } from './video/parts.jsx';
import { AiSends, AsrModel, TRANSLATE_ENGINES } from './video/AiEngine.jsx';
import { takeSource } from '../home/handoff.js';
import MidCut from '../../components/MidCut.jsx';
import './video/ticket.css';

const label = (options, value) => options.find(o => o[0] === value)?.[1] ?? value;
const FRAMES = () => [['', tx('KEEP_THE_ORIGINAL_FRAME')], ['blur', tx('VERTICAL_9_16_FULL_PICTURE_BLURRED')], ['crop', tx('VERTICAL_9_16_CROP_CENTER')]];
const FEATURES = () => [['text', tx('TRANSLATE_TEXT_SRT')], ['sub', tx('BURN_TEXT_ONTO_VIDEO')], ['dub', tx('DUBBING')], ['ocr', tx('TRANSLATE_ON_VIDEO_TEXT')]];

/* one line of the job sheet: a header button with the summary of its values, the controls below it */
function Row({ n, title, sum, sumTitle, open, toggle, error, children }) {
  return <div className={'vt-sect' + (open ? ' open' : '') + (error ? ' bad' : '')}>
    <h3><button type="button" className="vt-row" id={'vrow-' + n} aria-expanded={open} aria-controls={'vbody-' + n} onClick={() => toggle(n)}>
      <span className="no" aria-hidden="true">{n}</span><span className="t">{title}</span><span className="sum" title={error || sumTitle || (typeof sum === 'string' ? sum : undefined)}>{error || sum}</span>
      <svg className="chev" viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg></button></h3>
    <div className="vt-in" id={'vbody-' + n} role="region" aria-labelledby={'vrow-' + n} hidden={!open}>
      {error && <p className="vt-err" role="alert">{error}</p>}
      {children}
    </div>
  </div>;
}

export default function VideoPage() {
  const app = useApp();
  const { setup, style, go, videoPatch, setVideoPatch } = app;
  const [v, setV] = useState(loadLast);
  const [files, setFiles] = useState([]);
  const [voiceFiles, setVoiceFiles] = useState([]);
  const [batch, setBatch] = useState(null);
  const [open, setOpen] = useState(() => new Set([1])); // no source is chosen yet when the page mounts
  const [bad, setBad] = useState(null); // {row, at: selector, text}: the field that stops the job
  const job = useJob();
  const set = k => value => setV(old => ({ ...old, [k]: typeof value === 'function' ? value(old[k]) : value }));
  const toggle = n => setOpen(old => { const s = new Set(old); s.has(n) ? s.delete(n) : s.add(n); return s; });

  useEffect(() => saveLast(v), [v]);
  useEffect(() => {
    if (!videoPatch) return;
    if (!job.busy) job.clear(); // an old result would cover the new source
    setV(old => ({ ...old, ...videoPatch }));
    setVideoPatch(null);
  }, [videoPatch, setVideoPatch]);
  useEffect(() => { // files dropped on the overview; the file input cannot show them, the row summary does
    const s = app.tab === 'video' && takeSource();
    if (s?.files?.length) { if (!job.busy) job.clear(); setFiles(s.files); set('srcMode')('file'); }
  }, [app.tab]);
  useEffect(() => setBad(null), [v, files]);
  const [est, setEst] = useState(null); // {minutes} while the file length is unknown, {seconds: number|null} once the server answered
  const f0 = v.srcMode === 'file' && files.length === 1 && !v.from.trim() && !v.to.trim() ? files[0] : null;
  useEffect(() => { // this machine's own past runs; only a whole single uploaded file, the browser knows its length
    setEst(null);
    if (!f0) return;
    let live = true;
    const el = document.createElement('video'), url = URL.createObjectURL(f0);
    el.preload = 'metadata';
    el.onloadedmetadata = () => {
      const minutes = el.duration / 60;
      if (!(minutes > 0) || !isFinite(minutes)) return;
      api(`/api/estimate?minutes=${minutes}&model=${encodeURIComponent(v.model)}&dub=${!!v.dub}&tts=${encodeURIComponent(v.tts)}&ocr=${!!v.ocr}`)
        .then(r => live && setEst({ seconds: r.seconds })).catch(() => {});
    };
    el.src = url;
    return () => { live = false; URL.revokeObjectURL(url); };
  }, [f0, v.model, v.dub, v.tts, v.ocr]);
  useEffect(() => { if (bad) document.querySelector(bad.at)?.focus(); }, [bad]);

  /* a validation error opens the row that holds the bad field; the effect above focuses it */
  const invalid = (row, at, text) => { setOpen(old => new Set(old).add(row)); setBad({ row, at, text }); };

  const submit = async (e, trial = false) => {
    e.preventDefault();
    setBatch(null);
    setBad(null);
    if (!v.text && !v.sub && !v.dub && !v.ocr && !v.vertical) return invalid(3, '#v-text', tx('CHOOSE_AT_LEAST_ONE_FEATURE'));
    // the server refuses these too (JobsController), but only after the upload
    if (!app.s.refine && (v.asr_engine === 'api' || v.translate_engine === 'ai')) return invalid(2, v.asr_engine === 'api' ? '#v-asr' : '#v-mt', tx('AI_ENGINE_NEEDS_PROVIDER'));
    if (!app.s.refine && v.dub && v.tts === 'api') return invalid(3, '#v-text', tx('AI_ENGINE_NEEDS_PROVIDER'));
    if (v.asr_engine === 'api' && !v.src) return invalid(2, '#v-src', tx('AI_STT_NEEDS_SOURCE_LANGUAGE'));
    const body = { ...jobFields(v, style, app), clip: clipRange(v.from, v.to, trial) };
    if (v.srcMode === 'link') {
      if (!v.url.trim()) return invalid(1, '#vurl', tx('PASTE_VIDEO_LINK'));
      return job.run(() => api('/api/jobs/url', { body: { ...body, url: v.url.trim(), src: body.src || null, voice: body.voice || null } }));
    }
    if (v.srcMode === 'local' ? !v.local.trim() : !files.length) return invalid(1, v.srcMode === 'local' ? '#vlocal' : '#vfile', tx('CHOOSE_A_VIDEO_FILE'));
    const form = file => {
      const fd = toForm(body);
      if (v.srcMode === 'local') fd.set('local_path', v.local.trim()); else fd.set('file', file);
      voiceFiles.forEach(f => fd.append('voice_files', f));
      return fd;
    };
    if (v.srcMode === 'local' || files.length === 1) return job.run(() => api('/api/jobs', { body: form(files[0]) }));
    if (v.review) return invalid(5, '#review', tx('EDIT_BEFORE_EXPORT_WORKS_ONLY_ONE'));
    job.clear(); // several files, same settings: queue one job each
    const fails = [];
    for (const [i, f] of files.entries()) {
      setBatch({ sending: tx('SENDING_2', i + 1, files.length, f.name) });
      try { await api('/api/jobs', { body: form(f) }); } catch (er) { fails.push(named(f.name, er.message)); }
    }
    setBatch({ ok: !fails.length, text: tx('QUEUED_FILES', files.length - fails.length, files.length, fails.join(' | ')) });
    if (!fails.length && !app.hidden.includes('history')) go('history');
  };

  // the one-line summaries of the rows, from the values themselves
  const source = { file: files.length > 1 ? tx('SHEET_N_FILES', files.length) : files[0]?.name || tx('SHEET_NO_FILE_YET'), link: v.url.trim() || tx('SHEET_NO_LINK_YET'), local: v.local.trim() || tx('SHEET_NO_PATH_YET') }[v.srcMode];
  const clip = v.from.trim() || v.to.trim() ? tx('SHEET_CLIP', v.from.trim() || '0:00', v.to.trim() || tx('SHEET_TO_END')) : tx('SHEET_WHOLE_VIDEO');
  const sums = [
    <><MidCut text={source} /><span className="hm-tgt"> · {clip}</span></>,
    along(tx('SHEET_LANG_SUM', label(SRC_LANGS, v.src), label(LANGS, v.tgt), v.model), v.denoise && tx('SHEET_DENOISE'), v.song && tx('SHEET_SONG')),
    listed(FEATURES().filter(([k]) => v[k]).map(f => f[1])) || tx('CHOOSE_AT_LEAST_ONE_FEATURE'),
    along(label(FRAMES(), v.vertical), v.logo_pos && named('Logo', label(LOGO_SPOTS(), v.logo_pos)), v.outName.trim()),
    along(listed(v.formats.map(f => '.' + f)), v.bilingual && tx('SHEET_BILINGUAL'), tx(v.review ? 'SHEET_REVIEW_ON' : 'SHEET_REVIEW_OFF')),
  ];
  const row = n => ({ n, sum: sums[n - 1], open: open.has(n), toggle, error: bad?.row === n ? bad.text : '' });
  const shown = !!job.state && !job.state.plain; // running, failed or done: the job takes the sheet's place
  const waiting = !setup.ready || job.busy || !!batch?.sending;

  return <div className="vt-ticket">
    <PresetBar v={v} setV={setV} />
    {shown && <div className="vt-job">
      <JobResult state={job.state} />
      {!job.busy && <div className="actions"><button type="button" className="btn" onClick={job.clear}>{tx(job.state.error ? 'SHEET_EDIT_SETTINGS' : 'SHEET_ANOTHER_VIDEO')}</button></div>}
    </div>}
    <form id="fv" onSubmit={submit}>
      <section className="card vt-sheet" hidden={shown}>
        <Row {...row(1)} sumTitle={along(source, clip)} title={tx('SHEET_ROW_SOURCE')}>
          <div className="seg">{[['file', tx('UPLOAD_FILE')], ['link', tx('PASTE_LINK')], ['local', tx('FILE_ON_THIS_MACHINE')]].map(([k, t]) =>
            <button type="button" key={k} data-src={k} className={v.srcMode === k ? 'on' : ''} aria-pressed={v.srcMode === k} onClick={() => set('srcMode')(k)}>{t}</button>)}</div>
          <div hidden={v.srcMode !== 'file'}><input type="file" id="vfile" accept="video/*" multiple aria-label={tx('CHOOSE_A_VIDEO_FILE')} aria-invalid={bad?.at === '#vfile'} onChange={e => setFiles([...e.target.files])} />
            <p className="hint">{tx('CHOOSE_SEVERAL_FILES_BATCH_PROCESS_SAME', tx('TASK'))}</p></div>
          <div hidden={v.srcMode !== 'local'}><PathInput id="vlocal" value={v.local} onChange={set('local')} placeholder={tx('EXAMPLE_VIDEO_PATH')} />
            <p className="hint">{tx('USE_FILE_MACHINE_DIRECTLY_NO_RE')}</p></div>
          <div hidden={v.srcMode !== 'link'}><Text type="url" id="vurl" value={v.url} onChange={set('url')} aria-label={tx('PASTE_LINK')} aria-invalid={bad?.at === '#vurl'} placeholder={tx('HTTPS_LINK_VIDEO_FILE_VIDEO_PAGE')} />
            {/youtu\.?be/i.test(v.url) && <NeedNote id="youtube" />}
            <p className="hint">{tx('SERVER_DOWNLOADS_THEN_TRANSLATES_DIRECT_FILES')}</p></div>
          <div className="grid vt-gap">
            <Field label={tx('FROM_EMPTY_START_OF_VIDEO')}><Text id="v-from" value={v.from} onChange={set('from')} placeholder="0:00" /></Field>
            <Field label={tx('TO_EMPTY_END_OF_VIDEO')}><Text id="v-to" value={v.to} onChange={set('to')} placeholder="2:30" /></Field>
          </div>
          <p className="hint">{tx('SECONDS_MINUTES_SECONDS_PREVIEW_30_SECONDS', <code>.trich</code>)}</p>
        </Row>
        <Row {...row(2)} title={tx('SHEET_ROW_LANG')}>
          <div className="grid">
            <Field label={tx('TRANSLATE_TO')}><Select value={v.tgt} onChange={set('tgt')} options={LANGS} /></Field>
            <Field label={tx('SOURCE_LANGUAGE')}><Select id="v-src" value={v.src} onChange={set('src')} options={SRC_LANGS} /></Field>
            <Field label={tx('SPEECH_RECOGNITION_MODEL')}><Select id="v-model" value={v.model} onChange={set('model')} options={MODELS} /></Field>
            <Field label={tx('SPEECH_RECOGNITION_ENGINE')}><Select id="v-asr" value={v.asr_engine} onChange={set('asr_engine')} options={[['local', tx('ASR_ENGINE_LOCAL')], ['api', tx('ASR_ENGINE_API')]]} /></Field>
            <Field label={tx('TRANSLATE_ENGINE')}><Select id="v-mt" value={v.translate_engine} onChange={set('translate_engine')} options={TRANSLATE_ENGINES()} /></Field>
          </div>
          {v.asr_engine === 'api' && <><AsrModel value={v.asr_model} onChange={set('asr_model')} /><AiSends what={tx('AI_SENDS_AUDIO')} /></>}
          {v.translate_engine === 'ai' && <><AiSends what={tx('AI_SENDS_SUBTITLE_TEXT')} /><p className="hint">{tx('AI_TRANSLATE_REPLACES_REFINE')}</p></>}
          <NeedNote id="gpu" />
          <div className="checks vt-gap">
            <Check checked={v.denoise} onChange={set('denoise')}>{tx('REDUCE_NOISE_BEFORE_RECOGNITION')}</Check>
            <Check checked={v.song} onChange={set('song')} id="v-song">{tx('SONG_SKIP_SPEECH_FILTER')}</Check>
          </div>
        </Row>
        <Row {...row(3)} title={tx('SHEET_ROW_FEATURES')}>
          <div className="checks">
            <Check checked={v.text} onChange={set('text')} id="v-text">{tx('TRANSLATE_TEXT_SRT')}</Check>
            <Check checked={v.sub} onChange={set('sub')}>{tx('BURN_TEXT_ONTO_VIDEO')}</Check>
            <Check checked={v.dub} onChange={set('dub')} id="c-dub">{tx('DUBBING')}</Check>
            <Check checked={v.ocr} onChange={set('ocr')}>{tx('TRANSLATE_ON_VIDEO_TEXT')}</Check>
          </div>
          {v.ocr && needsEasyOcr(v.src) && <NeedNote id="ocr" />}
          <label className="f vt-gap" htmlFor="v-skill">{tx('SKILL_AI_SUBTITLE_POLISHING_NEEDS_EXTERNAL')}</label>
          <SkillSelect role="subtitle" value={v.skill} onChange={set('skill')} id="v-skill" />
          {v.ocr && <div className="vt-gap"><label className="f" htmlFor="v-ocr-mode">{tx('ON_VIDEO_TEXT_REPLACEMENT_STYLE')}</label>
            <Select id="v-ocr-mode" value={v.ocr_mode} onChange={set('ocr_mode')} options={[['erase', tx('REMOVE_OLD_TEXT_AND_REWRITE')], ['box', tx('COVER_ORIGINAL_TEXT_OVERLAY_BOX')]]} />
            <RegionPicker file={v.srcMode === 'file' ? files[0] : null} value={v.ocr_region} onChange={set('ocr_region')} /></div>}
          {v.dub && <DubOptions v={v} set={set} setVoiceFiles={setVoiceFiles} />}
        </Row>
        <Row {...row(4)} title={tx('SHEET_ROW_OUTPUT')}>
          <label className="f" htmlFor="v-vertical">{tx('FRAME')}</label>
          <Select id="v-vertical" value={v.vertical} onChange={set('vertical')} options={FRAMES()} />
          <p className="hint">{tx('N_1080_1920_VERTICAL_FRAME_SHORTS_REELS')}</p>
          <LogoPicker v={v} set={set} />
          <div className="vt-gap"><NameField id="v-name" value={v.outName} onChange={set('outName')} /></div>
        </Row>
        <Row {...row(5)} title={tx('SHEET_ROW_SUBS')}>
          <div className="checks">
            {['srt', 'vtt', 'ass', 'txt'].map(f => <Check key={f} checked={v.formats.includes(f)}
              onChange={on => set('formats')(on ? [...v.formats, f] : v.formats.filter(x => x !== f))}>.{f}{f === 'txt' ? ' ' + tx('SPEECH_ONLY') : ''}</Check>)}
            <Check checked={v.review} onChange={set('review')} id="review">{tx('REVIEW_EDIT_SUBTITLES_BEFORE_EXPORT')}</Check>
            <Check checked={v.bilingual} onChange={set('bilingual')}>{tx('BILINGUAL_ORIGINAL_BELOW_THE_TRANSLATION')}</Check>
          </div>
          <SubtitleStyle vertical={v.vertical} tgt={v.tgt} />
        </Row>
      </section>
      {batch && !batch.sending && <div className="result"><Msg msg={batch} /></div>}
      <div className="vt-runbar" hidden={shown}>
        <p aria-live="polite" title={typeof (batch?.sending) === 'string' ? batch.sending : undefined}>{batch?.sending || sentences(sentence(along(<b>{tx('SHEET_RUNS_HERE')}</b>, clip, files.length > 1 && v.srcMode === 'file' && tx('SHEET_N_FILES', files.length))),
          !setup.ready && setup.message, est && sentence(est.seconds == null ? tx('ESTIMATE_NONE') : tx('ESTIMATE_ABOUT', Math.max(1, Math.round(est.seconds / 60)))))}</p>
        <button type="button" className="btn" id="trial" disabled={waiting} onClick={e => submit(e, true)}>{tx('PREVIEW_30_SECONDS')}</button>
        <button className="go" id="go-v" disabled={waiting}>{tx('START_TRANSLATING')}</button>
      </div>
    </form>
  </div>;
}
