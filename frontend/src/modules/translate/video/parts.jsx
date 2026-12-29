/* The two larger cards of the video tab. */
import { tx } from '../../../i18n/core.js';
import { useEngine, voiceOptions, voiceLabel } from '../../../lib/changer.js';
import { useCallback, useEffect, useState } from 'react';
import { needs, needsFor, missing, useModules, load, defaultCloneEngine, isCloneEngine } from '../../../lib/needs.js';
import { useApp } from '../../../context.jsx';
import { Card, Field, Select, Text, Check, Msg, colorStyle, withCurrent } from '../../../components/ui.jsx';
import { NeedNote } from '../../../components/NeedGate.jsx';
import { DEFAULT_STYLE } from '../../../lib/videoJob.js';
import { loadFonts, importFonts, deleteFont, openFontFolder, applyFontFaces } from '../../../lib/fonts.js';
import { AiSends } from './AiEngine.jsx';
import './substyle.css';

export function DubOptions({ v, set, setVoiceFiles }) {
  const { voices } = useApp();
  const [engine] = useEngine(v.dub);
  const noMusic = missing(['separate?'], useModules()).length > 0;
  useEffect(() => { if (noMusic && v.keep_bg) set('keep_bg')(false); }, [noMusic, v.keep_bg]); // the server refuses a dub that keeps music it cannot separate
  const n = +v.speakers, modules = useModules();
  // trained voices under every cloning engine, the default one (target vi + VieNeu installed -> VieNeu, else XTTS) first
  const first = defaultCloneEngine(v.tgt, modules), cloneKinds = [first, ...['xtts', 'vieneu', 'vieneu-rust'].filter(k => k !== first)];
  // one voice picker per speaker: default to the installed Piper voices in turn
  useEffect(() => {
    if (n < 2) return;
    const d = i => voices.piper.length ? 'piper:' + voices.piper[i % voices.piper.length].name : 'sapi';
    set('speakerVoices')(Array.from({ length: n }, (_, i) => v.speakerVoices[i] ?? d(i)));
  }, [n, voices.piper.length]); // eslint-disable-line react-hooks/exhaustive-deps
  return <Card title={tx('DUBBING')} id="dubopts">
    <div className="grid">
      <Field label={tx('ENGINE')}><Select value={v.tts} onChange={x => needsFor(x, () => set('tts')(x))} options={[['sapi', tx('WINDOWS_VOICE_SAPI')], ['piper', 'Piper (import model .onnx)'], ['xtts', tx('XTTS_VOICE_CLONING_NO_VIETNAMESE')], ['vieneu', tx('VIENEU_ONNX_ENGINE')], ['vieneu-rust', tx('VIENEU_RUST_ENGINE')], ['api', tx('AI_VOICE_API')]]} /></Field>
      <Field label={tx('PIPER_VOICE_NAME_AUTO_DOWNLOAD')}><Text value={v.voice} onChange={set('voice')} list="piper-list" placeholder="vi_VN-vais1000-medium" />
        <datalist id="piper-list">{voices.piper.map(x => <option key={x.name} value={x.name}>{x.label || ''}</option>)}</datalist></Field>
    </div>
    {v.tts === 'api' && <AiSends what={tx('AI_SENDS_DUB_TEXT')} />}
    <NeedNote id="xtts" />
    <NeedNote id="vieneu" />
    <NeedNote id="vieneu-rust" />
    <label className="f" htmlFor="v-voice-files" style={{ marginTop: 14 }}>{tx('IMPORT_VOICE_ONNX_ONNX_JSON_PIPER', <span className="hint">{tx('ONLY_USED_WHEN_UPLOADING_FILE')}</span>)}</label>
    <input type="file" id="v-voice-files" multiple accept=".onnx,.json,.wav" onChange={e => setVoiceFiles([...e.target.files])} />
    <label className="f" htmlFor="v-profile" style={{ marginTop: 14 }}>{tx('TRAINED_VOICE_VOICES_TAB_USES_XTTS')}</label>
    <Select id="v-profile" value={v.voice_profile} onChange={async x => {
      if (!x) return set('voice_profile')(x);
      // a trained voice clones on the engine picked above; none picked yet: the default for the target language
      const tts = isCloneEngine(v.tts) ? v.tts : defaultCloneEngine(v.tgt, await load());
      needs(tts, () => { set('tts')(tts); set('voice_profile')(x); });
    }} options={withCurrent([['', tx('NONE')], ...voices.profiles.map(p => [p.name, tx('MIN', p.name, p.minutes)])], v.voice_profile)} />
    {(!!voiceOptions(engine).length || v.voice_fx) && <><label className="f" htmlFor="voice-fx" style={{ marginTop: 14 }}>{tx('CHANGE_THE_VOICE_WHEN_SPEAKING')}</label>
      <Select id="voice-fx" value={v.voice_fx} onChange={set('voice_fx')} options={withCurrent([['', tx('NONE')], ...voiceOptions(engine)], v.voice_fx, voiceLabel(v.voice_fx))} /></>}
    <div className="checks" style={{ marginTop: 14 }}>
      <Check checked={v.expressive} onChange={set('expressive')}>{tx('READ_WITH_INTONATION')}</Check>
      <Check checked={v.keep_bg} onChange={set('keep_bg')}>{tx('KEEP_BACKGROUND_MUSIC_AMBIENCE')}</Check>
    </div>
    <NeedNote id="separate" />
    <div className="checks" style={{ marginTop: 10 }}><Check checked={v.fit} onChange={set('fit')}>{tx('SHORTEN_OVERLONG_SENTENCES_FIT_SPEECH_NEEDS')}</Check></div>
    <label className="f" htmlFor="v-speakers" style={{ marginTop: 14 }}>{tx('READ_BY_ROLE_NUMBER_SPEAKERS_VIDEO')}</label>
    <Select id="v-speakers" value={v.speakers} onChange={set('speakers')} options={[['1', tx('N_1_SINGLE_VOICE')], ...['2', '3', '4', '5', '6'].map(x => [x, x])]} />
    {n > 1 && <div className="grid" style={{ marginTop: 10 }}>{v.speakerVoices.slice(0, n).map((value, i) =>
      <Field key={i} label={tx('SPEAKER', i + 1)}><Select value={value} onChange={x => needsFor(x, () => set('speakerVoices')(old => old.map((o, k) => k === i ? x : o)))}
        options={withCurrent([['', tx('THE_SHARED_VOICE_ABOVE')], ['sapi', 'Windows (SAPI)'], ...voices.piper.map(p => ['piper:' + p.name, 'Piper · ' + (p.label || p.name)]), ...cloneKinds.flatMap(k => voices.profiles.map(p => [k + ':' + p.name, (k === 'xtts' ? 'XTTS' : k === 'vieneu' ? tx('VIENEU_ONNX_ENGINE') : tx('VIENEU_RUST_ENGINE')) + ' · ' + p.name]))], value)} /></Field>)}</div>}
    <p className="hint">{tx('APP_SEPARATES_SPEAKERS_LOCALLY_RUN_VOICE')}</p>
  </Card>;
}

/* the quick looks of the subtitle card: each chip lays its fields over the defaults */
const PRESETS = [
  ['default', 'SUB_PRESET_DEFAULT', {}],
  ['tiktok', 'SUB_PRESET_TIKTOK', { size: '18', bold: true, align: 2, marginV: '16', outline: '3', outlineColor: '#000000', shadow: '1', box: false, effect: 'highlight', hiColor: '#ffd23f' }],
  ['cinema', 'SUB_PRESET_CINEMA', { font: '', size: '15', color: '#f4eadc', align: 2, marginV: '6', bold: false, italic: false, outline: '1.5', shadow: '1.5', box: false, effect: 'fade' }],
  ['box', 'SUB_PRESET_BOX', { size: '16', color: '#ffffff', align: 2, marginV: '6', bold: false, outline: '1', shadow: '0', box: true, boxColor: '#000000', opacity: '65', effect: '' }],
];
/* the anchor grid is a numpad: 7 8 9 on top, 1 2 3 at the bottom; the arrows walk it */
const GRID = [7, 8, 9, 4, 5, 6, 1, 2, 3];
/* the cell names are nine literal codes: the i18n scanner reads what a page asks for, and a glued code is invisible to it */
const ALIGN_LABELS = () => [tx('SUB_ALIGN_1'), tx('SUB_ALIGN_2'), tx('SUB_ALIGN_3'), tx('SUB_ALIGN_4'), tx('SUB_ALIGN_5'), tx('SUB_ALIGN_6'), tx('SUB_ALIGN_7'), tx('SUB_ALIGN_8'), tx('SUB_ALIGN_9')];
const num = (x, d) => { const v = Number.parseFloat(x); return Number.isFinite(v) ? v : d; };

/* the sample lines of the live preview, word by word when the highlight effect colours them in turn —
   each word carries its own delay, so a language whose sample has more words than the css could count still lights in order */
function SampleLines({ style }) {
  const l1 = tx('SUB_PREVIEW_SAMPLE_1'), l2 = tx('SUB_PREVIEW_SAMPLE_2');
  if (style.effect !== 'highlight') return <>
    <span className="l1">{l1}</span>{'\n'}
    <span className="l2">{l2}</span></>;
  const w1 = l1.split(/\s+/).filter(Boolean), w2 = l2.split(/\s+/).filter(Boolean), total = w1.length + w2.length || 1;
  const line = (ws, cls, off) => <span className={cls}>{ws.map((w, i) => <b className="hw" key={i} style={{ animationDelay: ((off + i) * 2.8 / total).toFixed(2) + 's' }}>{w}{' '}</b>)}</span>;
  return <>{line(w1, 'l1', 0)}{'\n'}{line(w2, 'l2', w1.length)}</>;
}

export function SubtitleStyle({ vertical = '', tgt = 'vi' }) {
  const { style, setStyle } = useApp();
  const set = k => v => setStyle(old => ({ ...old, [k]: v }));   // a functional edit: a click landing after an upload never rolls the card back
  const [fonts, setFonts] = useState([]), [customDir, setCustomDir] = useState('');
  const [fmsg, setFmsg] = useState(null), [replay, setReplay] = useState(0);
  const refresh = useCallback(async hard => {
    try { const r = await loadFonts(hard); setFonts(r?.fonts || []); setCustomDir(r?.customDir || ''); setFmsg(null); }
    catch (e) { setFmsg({ text: e.message }); }   // the picker still works: the pipeline picks a safe font by itself
  }, []);
  useEffect(() => { refresh(false); }, [refresh]);
  useEffect(() => { applyFontFaces(fonts); }, [fonts]);   // the preview draws imported families with their real faces

  const vert = !!vertical;
  const alignLabels = ALIGN_LABELS();
  const recommended = fonts.filter(f => f.recommended && !f.custom);
  const system = fonts.filter(f => !f.custom && !f.recommended);
  const custom = fonts.filter(f => f.custom);
  const chosen = custom.find(f => f.name === style.font) || fonts.find(f => f.name === style.font);   // an imported face of the same family is the one libass draws
  const noVi = chosen && chosen.vi === false && (tgt || '').slice(0, 2) === 'vi';

  const doImport = async e => {
    const files = [...(e.target.files || [])]; e.target.value = '';
    if (!files.length) return;
    setFmsg(null);
    try {
      const r = await importFonts(files);
      setFonts(r?.fonts || []);
      if (r?.added?.length === 1) set('font')(r.added[0].name);   // one family imported: the card starts using it
      const skipped = r?.skipped?.length || 0;
      setFmsg({ ok: true, text: r?.added?.length ? tx('SUB_FONT_IMPORTED', r.added.length) + (skipped ? ' ' + tx('SUB_FONT_ALREADY_EXISTS') : '') : tx('SUB_FONT_ALREADY_EXISTS') });
    } catch (err) { setFmsg({ text: err.message }); }
  };
  const doDelete = async file => {
    setFmsg(null);
    try {
      await deleteFont(file);
      const r = await loadFonts(true);
      setFonts(r?.fonts || []);
      setStyle(old => old.font && !(r?.fonts || []).some(f => f.name === old.font) ? { ...old, font: '' } : old);   // the family just deleted was in use: back to auto
    } catch (e) { setFmsg({ text: e.message }); }
  };

  /* the live look, in fractions of the preview frame: the size rides the height, the outline/shadow/spacing ride the short side (like the .ass scale) */
  const su = vert ? 'cqw' : 'cqh';
  const size288 = num(style.size, 0) > 0 ? num(style.size, 0) : (vert ? 9 : 16);
  const outline = Math.max(0, num(style.outline, 2)), shadowD = Math.max(0, num(style.shadow, 1));
  const shadows = [];
  if (outline > 0) { const o = (outline / 540 * 100).toFixed(3) + su; for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1], [-0.7, -0.7], [0.7, 0.7], [-0.7, 0.7], [0.7, -0.7]]) shadows.push(`calc(${o} * ${dx}) calc(${o} * ${dy}) 0 ${style.outlineColor || '#000000'}`); }
  if (shadowD > 0) { const s = (shadowD / 540 * 100).toFixed(3) + su; shadows.push(`${s} ${s} ${s} rgba(0,0,0,0.9)`); }
  const textCss = {
    fontSize: (size288 / 288 * 100).toFixed(3) + 'cqh',
    color: style.color || '#ffffff',
    fontWeight: style.bold ? 700 : 400, fontStyle: style.italic ? 'italic' : 'normal',
    letterSpacing: (Math.max(0, num(style.spacing, 0)) / 540 * 100).toFixed(3) + su,
    textShadow: shadows.join(',') || 'none', whiteSpace: 'pre-wrap',
    ...(style.font ? { fontFamily: `"${style.font}"` } : {}),
  };
  if (style.box) {
    const alpha = Math.round(Math.min(100, Math.max(0, num(style.opacity, 60))) / 100 * 255).toString(16).padStart(2, '0');   // css alpha = the opacity itself
    textCss.background = (style.boxColor || '#000000') + alpha;
    textCss.padding = '0.4cqh 1.2cqh'; textCss.borderRadius = '4px';
  }
  const row = Math.ceil(style.align / 3), col = (style.align - 1) % 3;
  const marginPct = style.marginV === '' || style.marginV == null ? (vert ? 16 : 5.5) : Math.min(35, Math.max(0, num(style.marginV, 5.5)));
  const capCss = { textAlign: ['left', 'center', 'right'][col], ...(row === 3 ? { top: marginPct + '%' } : row === 2 ? { top: '50%', transform: 'translateY(-50%)' } : { bottom: marginPct + '%' }) };
  const midRow = row === 2;

  const onGridKey = e => {
    const step = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] }[e.key];
    if (!step) return;
    e.preventDefault();
    const i = Math.max(0, GRID.indexOf(style.align));
    const r = Math.min(2, Math.max(0, Math.floor(i / 3) + step[0])), c = Math.min(2, Math.max(0, (i % 3) + step[1]));
    const next = GRID[r * 3 + c];
    set('align')(next);
    document.getElementById('sub-align-' + next)?.focus();
  };

  return <Card title={tx('ON_VIDEO_SUBTITLE_STYLE')} id="substyle">
    <div className="chips sub-presets" role="group" aria-label={tx('SUB_PRESETS')}>
      {PRESETS.map(([id, key, p]) => <button type="button" className="btn" key={id} id={'sub-preset-' + id} onClick={() => setStyle({ ...DEFAULT_STYLE, ...p })}>{tx(key)}</button>)}
      <button type="button" className="btn" id="sub-reset" onClick={() => setStyle({ ...DEFAULT_STYLE })}>{tx('SUB_RESET')}</button>
    </div>

    <div id="sub-preview" className={'sub-preview' + (vert ? ' vert' : '')} style={{ '--sub-hi': style.hiColor || '#ffd23f' }}>
      <div className="sub-cap" style={capCss}>
        <span key={replay} id="sub-preview-text" className={style.effect ? 'sub-fx sub-fx-' + style.effect : 'sub-fx'} style={textCss}>
          <SampleLines style={style} />
        </span>
      </div>
    </div>
    <div className="wf-bar sub-preview-bar">
      <button type="button" className="btn" id="sub-preview-replay" onClick={() => setReplay(k => k + 1)}>{tx('SUB_PREVIEW_REPLAY')}</button>
      <p className="hint">{tx('SUB_PREVIEW_HINT')}</p>
    </div>

    <h4 className="sub-sec">{tx('SUB_SEC_FONT')}</h4>
    <Field label={tx('SUB_FONT')}>
      <select id="sub-font" value={style.font} onChange={e => set('font')(e.target.value)}>
        <optgroup label={tx('SUB_FONT_GROUP_RECOMMENDED')}>
          <option value="">{tx('SUB_FONT_AUTO')}</option>
          {recommended.map(f => <option key={f.name} value={f.name}>{f.name}</option>)}
        </optgroup>
        {system.length > 0 && <optgroup label={tx('SUB_FONT_GROUP_SYSTEM')}>{system.map(f => <option key={f.name} value={f.name}>{f.name}</option>)}</optgroup>}
        {custom.length > 0 && <optgroup label={tx('SUB_FONT_GROUP_CUSTOM')}>{custom.map(f => <option key={f.name} value={f.name}>{f.name}</option>)}</optgroup>}
        {/* a family saved on another machine stays visible even when this machine does not have it */}
        {style.font && !fonts.some(f => f.name === style.font) && <option value={style.font}>{style.font}</option>}
      </select>
    </Field>
    {noVi && <p className="hint warn" id="sub-font-warn">{tx('SUB_FONT_VI_WARN')}</p>}
    <div className="wf-bar sub-font-bar">
      <button type="button" className="btn" id="sub-font-import" onClick={() => document.getElementById('sub-font-file')?.click()}>{tx('SUB_FONT_IMPORT')}</button>
      <input type="file" id="sub-font-file" accept=".ttf,.otf,.ttc" multiple hidden aria-label={tx('SUB_FONT_IMPORT')} onChange={doImport} />
      {customDir && <button type="button" className="btn" id="sub-font-folder" onClick={() => openFontFolder().catch(e => setFmsg({ text: e.message }))}>{tx('SUB_FONT_OPEN_FOLDER')}</button>}
      <button type="button" className="btn" id="sub-font-refresh" onClick={() => refresh(true)}>{tx('SUB_FONT_REFRESH')}</button>
    </div>
    <Msg msg={fmsg} />
    <p className="hint">{tx('SUB_FONT_HINT')}</p>
    {custom.length > 0 && <details id="sub-font-custom-list" className="sub-custom">
      <summary>{tx('SUB_FONT_CUSTOM_LIST', custom.reduce((n, f) => n + (f.files?.length || 0), 0))}</summary>
      <ul>{custom.flatMap(f => (f.files || []).map(file => <li key={file}>
        <span className="sub-custom-file">{file}</span><span className="hint">{f.name}</span>
        {f.vi ? <b className="sub-vi">{tx('SUB_FONT_VI_OK')}</b> : <span className="hint warn">{tx('SUB_FONT_VI_WARN')}</span>}
        <button type="button" className="btn" onClick={() => doDelete(file)}>{tx('DELETE')}</button>
      </li>))}</ul>
    </details>}
    <div className="grid" style={{ marginTop: 10 }}>
      <Field label={tx('FONT_SIZE_EMPTY_DEFAULT')}><Text id="sub-size" value={style.size} onChange={set('size')} inputMode="numeric" placeholder={vert ? '9' : '16'} /></Field>
      <Field label={tx('SUB_SPACING', style.spacing)}><input id="sub-spacing" type="range" min="0" max="10" step="0.5" value={style.spacing} onChange={e => set('spacing')(e.target.value)} style={{ width: '100%' }} /></Field>
    </div>
    <div className="wf-bar sub-toggles" style={{ marginTop: 10 }}>
      <button type="button" className="btn sub-toggle" id="sub-bold" aria-pressed={!!style.bold} onClick={() => set('bold')(!style.bold)}>{tx('SUB_BOLD')}</button>
      <button type="button" className="btn sub-toggle" id="sub-italic" aria-pressed={!!style.italic} onClick={() => set('italic')(!style.italic)}>{tx('SUB_ITALIC')}</button>
    </div>

    <h4 className="sub-sec">{tx('SUB_SEC_POSITION')}</h4>
    <div id="sub-align" role="radiogroup" aria-label={tx('SUB_ALIGN')} className="sub-align" onKeyDown={onGridKey}>
      {GRID.map(a => <button type="button" key={a} id={'sub-align-' + a} role="radio" className="sub-anchor"
        aria-checked={style.align === a} aria-label={alignLabels[a - 1]} tabIndex={style.align === a ? 0 : -1}
        onClick={() => set('align')(a)}><i /></button>)}
    </div>
    <div className="grid sub-margin" style={{ marginTop: 10 }}>
      <Field label={tx('SUB_MARGIN_V', style.marginV === '' || style.marginV == null ? tx('SUB_MARGIN_AUTO') : style.marginV + '%')}>
        <input id="sub-margin-v" type="range" min="0" max="35" step="1" disabled={midRow}
          value={style.marginV === '' || style.marginV == null ? Math.round(marginPct) : Math.min(35, Math.max(0, num(style.marginV, 0)))}
          onChange={e => set('marginV')(e.target.value)} style={{ width: '100%' }} />
        <button type="button" className="btn sub-auto" id="sub-margin-auto" aria-pressed={style.marginV === '' || style.marginV == null}
          onClick={() => set('marginV')(style.marginV === '' || style.marginV == null ? String(Math.round(marginPct)) : '')}>{tx('SUB_MARGIN_AUTO')}</button>
      </Field>
    </div>
    {midRow && <p className="hint">{tx('SUB_MARGIN_MID_HINT')}</p>}

    <h4 className="sub-sec">{tx('SUB_SEC_COLORS')}</h4>
    <div className="grid">
      <Field label={tx('TEXT_COLOR')}><Text id="sub-color" type="color" value={style.color} onChange={set('color')} style={colorStyle} /></Field>
      <Field label={tx('SUB_OUTLINE', style.outline)}><input id="sub-outline" type="range" min="0" max="6" step="0.5" value={style.outline} onChange={e => set('outline')(e.target.value)} style={{ width: '100%' }} /></Field>
      <Field label={tx('SUB_OUTLINE_COLOR')}><Text id="sub-outline-color" type="color" value={style.outlineColor} onChange={set('outlineColor')} style={colorStyle} /></Field>
      <Field label={tx('SUB_SHADOW', style.shadow)}><input id="sub-shadow" type="range" min="0" max="6" step="0.5" value={style.shadow} onChange={e => set('shadow')(e.target.value)} style={{ width: '100%' }} /></Field>
    </div>
    <div className="checks" style={{ marginTop: 10 }}><Check id="sub-box" checked={style.box} onChange={set('box')}>{tx('DRAW_BACKGROUND_BEHIND_BURNED_SUBTITLES')}</Check></div>
    {style.box && <div className="grid" style={{ marginTop: 10 }}>
      <Field label={tx('BACKGROUND_COLOR')}><Text id="sub-box-color" type="color" value={style.boxColor} onChange={set('boxColor')} style={colorStyle} /></Field>
      <Field label={tx('OPACITY', <b>{style.opacity}%</b>)}><input id="sub-opacity" type="range" min="0" max="100" value={style.opacity} onChange={e => set('opacity')(e.target.value)} style={{ width: '100%' }} /></Field>
    </div>}

    <h4 className="sub-sec">{tx('SUB_SEC_EFFECT')}</h4>
    <div className="grid">
      <Field label={tx('SUB_EFFECT')}><Select id="sub-effect" value={style.effect} onChange={set('effect')}
        options={[['', tx('SUB_EFFECT_NONE')], ['fade', tx('SUB_EFFECT_FADE')], ['pop', tx('SUB_EFFECT_POP')], ['slide', tx('SUB_EFFECT_SLIDE')], ['glow', tx('SUB_EFFECT_GLOW')], ['typewriter', tx('SUB_EFFECT_TYPEWRITER')], ['highlight', tx('SUB_EFFECT_HIGHLIGHT')]]} /></Field>
      {style.effect === 'highlight' && <Field label={tx('SUB_HI_COLOR')}><Text id="sub-hi-color" type="color" value={style.hiColor} onChange={set('hiColor')} style={colorStyle} /></Field>}
    </div>
  </Card>;
}
