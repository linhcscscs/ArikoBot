/* The settings of one video job: the video tab edits them, presets save them, the watch folder runs them. */
import { skillText } from './skills.js';
import { store } from './prefs.js';
import { isCloneEngine } from './needs.js';

export const START = {
  srcMode: 'file', local: '', url: '', from: '', to: '',
  tgt: 'vi', src: '', model: 'small', text: true, sub: true, dub: false, ocr: false, ocr_mode: 'erase', ocr_region: '', vertical: '',
  logo_pos: '', logo_opacity: '100', skill: undefined,
  tts: 'sapi', voice: '', voice_profile: '', expressive: true, keep_bg: true, fit: false, speakers: '1', speakerVoices: [],
  voice_fx: '', formats: ['srt'], review: false, denoise: false, song: false, bilingual: false, outName: '',
  translate_engine: 'local', asr_engine: 'local', asr_model: '', // 'ai' / 'api': the AI account of General settings does the step (ai_engines.py)
};

/* what belongs to one particular video is not part of a preset */
export const settingsOf = v => { const { srcMode, local, url, from, to, outName, ...keep } = v; return keep; };

/* The one shape of the subtitle style: the video tab edits it, presets and the watch folder save it, the review
   preview draws it, subFields() sends it. Sizes stay strings ('' = the automatic value), like the inputs hold them. */
export const DEFAULT_STYLE = {
  font: '', size: '', color: '#ffffff', align: 2, marginV: '',
  bold: false, italic: false, outline: '2', outlineColor: '#000000',
  shadow: '1', spacing: '0', box: false, boxColor: '#000000', opacity: '60',
  effect: '', hiColor: '#ffd23f',
};

/* anything saved before the .ass upgrade (six fields + pos) lands on the same shape. Align 0 means "not set"
   exactly like the server and Python take it (§1.2): pos decides; a broken align falls back to bottom-center. */
export function migrateStyle(raw) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return { ...DEFAULT_STYLE };
  const { pos, ...rest } = raw;
  const s = { ...DEFAULT_STYLE, ...rest };
  const has = typeof rest.align === 'number' || typeof rest.align === 'string' && rest.align !== '';
  const a = has ? Number(rest.align) : NaN;
  // only "not set" (missing, '', 0) lets pos decide; a value that is there but not a whole anchor is broken and lands on 2 (§1.3)
  s.align = !has || a === 0 ? (pos === 'top' ? 8 : 2) : (Number.isInteger(a) && a >= 1 && a <= 9 ? a : 2);
  // a margin that is not a number means auto, never the 0% edge — the same reading subFields() and subPreviewStyle() give it
  if (s.marginV !== '' && s.marginV != null && !Number.isFinite(Number.parseFloat(s.marginV))) s.marginV = '';
  return s;
}

const num = (x, d) => { const v = Number.parseFloat(x); return Number.isFinite(v) ? v : d; };
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

/* the style as the server takes it: every new sub_* field, and sub_top beside sub_align so an older reader still sees top/bottom */
export const subFields = style => {
  const s = migrateStyle(style);
  return {
    sub_font: s.font || '',
    sub_size: Number.parseInt(s.size, 10) || 0,
    sub_color: s.color === '#ffffff' ? '' : s.color,
    sub_top: s.align >= 7,
    sub_align: s.align,
    sub_margin_v: s.marginV === '' || s.marginV == null ? null : clamp(Math.round(num(s.marginV, 0)), 0, 35),
    sub_bold: !!s.bold,
    sub_italic: !!s.italic,
    sub_outline: clamp(num(s.outline, 2), 0, 6),
    sub_outline_color: s.outlineColor || '',
    sub_shadow: clamp(num(s.shadow, 1), 0, 6),
    sub_spacing: clamp(num(s.spacing, 0), 0, 10),
    sub_bg: s.box ? s.boxColor : '',
    sub_bg_opacity: clamp(num(s.opacity, 60), 0, 100) / 100,
    sub_effect: s.effect || '',
    sub_highlight_color: s.hiColor || '',
  };
};

/* how the review screen draws the caption over the player: the wrapper sits at the anchor point, the span carries
   the look. frame is the drawn video box in css pixels (the .pv player is 640 wide at most). */
export function subPreviewStyle(style, frame = { width: 640, height: 360 }) {
  const s = migrateStyle(style);
  const w = frame.width > 0 ? frame.width : 640, h = frame.height > 0 ? frame.height : 360;
  const scale = Math.min(w, h) / 540, round1 = x => Math.round(x * 10) / 10;
  const size288 = Number.parseInt(s.size, 10) > 0 ? Number.parseInt(s.size, 10) : (h > w ? 9 : 16);   // the .ass default: 16 landscape, 9 vertical
  const fontsize = Math.max(12, Math.round(size288 * h / 288));
  const marginPct = s.marginV === '' || s.marginV == null ? (h > w ? 16 : 5.5) : clamp(num(s.marginV, 5.5), 0, 35);
  const margin = Math.round(h * marginPct / 100);
  const row = Math.ceil(s.align / 3), col = (s.align - 1) % 3;   // numpad: 7..9 top, 1..3 bottom
  const cap = { position: 'absolute', left: 0, right: 0, pointerEvents: 'none', textAlign: ['left', 'center', 'right'][col], padding: `0 ${Math.max(8, Math.round(w * 0.04))}px` };
  if (row === 3) { cap.top = margin + 'px'; cap.bottom = 'auto'; }
  else if (row === 2) { cap.top = '50%'; cap.bottom = 'auto'; cap.transform = 'translateY(-50%)'; }
  else cap.bottom = margin + 'px';
  const shadow = [];
  const o = round1(num(s.outline, 2) * scale);
  if (o > 0) for (const [dx, dy] of [[-1, 0], [1, 0], [0, -1], [0, 1], [-0.7, -0.7], [0.7, 0.7], [-0.7, 0.7], [0.7, -0.7]]) shadow.push(`${dx * o}px ${dy * o}px 0 ${s.outlineColor || '#000000'}`);
  const sh = round1(num(s.shadow, 1) * scale);
  if (sh > 0) shadow.push(`${sh}px ${sh}px ${sh}px rgba(0,0,0,0.9)`);
  const span = {
    color: s.color || '#ffffff', fontSize: fontsize + 'px',
    fontWeight: s.bold ? 700 : 400, fontStyle: s.italic ? 'italic' : 'normal',
    letterSpacing: round1(num(s.spacing, 0) * scale) + 'px',
    textShadow: shadow.join(',') || 'none', whiteSpace: 'pre-wrap',
  };
  if (s.font) span.fontFamily = `"${s.font}"`;
  if (s.box) {
    const alpha = Math.round(clamp(num(s.opacity, 60), 0, 100) / 100 * 255).toString(16).padStart(2, '0');   // css alpha = the opacity itself (the .ass alpha byte is its mirror)
    span.background = (s.boxColor || '#000000') + alpha;
    span.padding = '2px 6px'; span.borderRadius = '4px';
  }
  return { cap, span };
}

/* everything the server needs apart from the source itself */
export function jobFields(v, style, { skills, s, common }) {
  const skill = skillText(skills, v.skill ?? skills.def.subtitle);
  return {
    tgt: v.tgt, src: v.src, model: v.model, ocr_mode: v.ocr_mode, ocr_region: v.ocr ? v.ocr_region : '', vertical: v.vertical,
    logo_pos: v.logo_pos, logo_opacity: v.logo_opacity / 100, sub: v.sub, dub: v.dub, ocr: v.ocr, keep_bg: v.keep_bg, expressive: v.expressive,
    tts: v.voice_profile && !isCloneEngine(v.tts) ? 'xtts' : v.tts, voice: v.voice_profile || v.voice, formats: v.formats.join(',') || 'srt', bilingual: v.bilingual,
    denoise: v.denoise, song: v.song, review: v.review, speakers: +v.speakers, voice_fx: v.dub ? v.voice_fx : '',
    translate_engine: v.translate_engine, asr_engine: v.asr_engine, asr_model: v.asr_engine === 'api' ? (v.asr_model || '').trim() : '', // empty: the provider's own default
    speaker_voices: v.speakerVoices.slice(0, +v.speakers).map((x, i) => +v.speakers > 1 && x && `${i + 1}=${x}`).filter(Boolean).join(','),
    ...subFields(style), fit_dub: v.fit, ...common(), ...(v.outName ? { export_name: v.outName } : {}), ...(skill && s.refine ? { agents: JSON.stringify([skill]) } : {}),
  };
}

const read = (key, fallback) => { try { return JSON.parse(localStorage.getItem(key)) || fallback; } catch { return fallback; } };
export const loadPresets = () => read('vt-presets', {});
export const savePresets = p => store('vt-presets', JSON.stringify(p));
export const loadLast = () => ({ ...START, ...settingsOf({ ...START, ...read('vt-video', {}) }), srcMode: 'file', local: '', url: '', from: '', to: '', outName: '' });
export const saveLast = v => store('vt-video', JSON.stringify(settingsOf(v)));
