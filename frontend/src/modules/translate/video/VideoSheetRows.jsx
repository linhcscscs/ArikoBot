/* The 5 collapsible configuration rows of the Video translation sheet, with inline errors beside fields. */
import { tx, named, listed, along } from '../../../i18n/core.js';
import { LANGS, SRC_LANGS, MODELS } from '../../../lib/langs.js';
import { Field, Select, Text, Check, PathInput, SkillSelect, NameField } from '../../../components/ui.jsx';
import { NeedNote } from '../../../components/NeedGate.jsx';
import { needsEasyOcr } from '../../../lib/needs.js';
import LogoPicker, { LOGO_SPOTS } from './LogoPicker.jsx';
import RegionPicker from './RegionPicker.jsx';
import { DubOptions, SubtitleStyle } from './parts.jsx';
import { AiSends, AsrModel, TRANSLATE_ENGINES } from './AiEngine.jsx';
import MidCut from '../../../components/MidCut.jsx';

const label = (options, value) => options.find(o => o[0] === value)?.[1] ?? value;
const FRAMES = () => [['', tx('KEEP_THE_ORIGINAL_FRAME')], ['blur', tx('VERTICAL_9_16_FULL_PICTURE_BLURRED')], ['crop', tx('VERTICAL_9_16_CROP_CENTER')]];
const FEATURES = () => [['text', tx('TRANSLATE_TEXT_SRT')], ['sub', tx('BURN_TEXT_ONTO_VIDEO')], ['dub', tx('DUBBING')], ['ocr', tx('TRANSLATE_ON_VIDEO_TEXT')]];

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

export default function VideoSheetRows({ v, set, files, setFiles, setVoiceFiles, open, toggle, bad, source, clip, hidden }) {
  const sums = [
    <><MidCut text={source} /><span className="hm-tgt"> · {clip}</span></>,
    along(tx('SHEET_LANG_SUM', label(SRC_LANGS, v.src), label(LANGS, v.tgt), v.model), v.denoise && tx('SHEET_DENOISE'), v.song && tx('SHEET_SONG')),
    listed(FEATURES().filter(([k]) => v[k]).map(f => f[1])) || tx('CHOOSE_AT_LEAST_ONE_FEATURE'),
    along(label(FRAMES(), v.vertical), v.logo_pos && named('Logo', label(LOGO_SPOTS(), v.logo_pos)), v.outName.trim()),
    along(listed(v.formats.map(f => '.' + f)), v.bilingual && tx('SHEET_BILINGUAL'), tx(v.review ? 'SHEET_REVIEW_ON' : 'SHEET_REVIEW_OFF')),
  ];
  const row = n => ({ n, sum: sums[n - 1], open: open.has(n), toggle, error: bad?.row === n ? bad.text : '' });

  return <section className="card vt-sheet" hidden={hidden}>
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
        <Field label={tx('SOURCE_LANGUAGE')}><Select id="v-src" value={v.src} aria-invalid={bad?.at === '#v-src'} onChange={set('src')} options={SRC_LANGS} /></Field>
        <Field label={tx('SPEECH_RECOGNITION_MODEL')}><Select id="v-model" value={v.model} onChange={set('model')} options={MODELS} /></Field>
        <Field label={tx('SPEECH_RECOGNITION_ENGINE')}><Select id="v-asr" value={v.asr_engine} aria-invalid={bad?.at === '#v-asr'} onChange={set('asr_engine')} options={[['local', tx('ASR_ENGINE_LOCAL')], ['api', tx('ASR_ENGINE_API')]]} /></Field>
        <Field label={tx('TRANSLATE_ENGINE')}><Select id="v-mt" value={v.translate_engine} aria-invalid={bad?.at === '#v-mt'} onChange={set('translate_engine')} options={TRANSLATE_ENGINES()} /></Field>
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
  </section>;
}
