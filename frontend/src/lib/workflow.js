/* Workflow graph logic, free of any UI: node types, cleaning of stored/imported JSON, and compiling the video part of a
   graph into one job. A graph of video blocks only runs from the page; any other block makes it run on the server (Flows.cs). */
import { tx } from '../i18n/core.js';
import { LANGS, SRC_LANGS, MODELS } from './langs.js';
import { skillText } from './skills.js';
import { clipRange } from './segments.js';
import { subFields } from './videoJob.js';

export const T = {
  source_file: { title: tx('SOURCE_FILE'), icon: '📁', color: '#3ecf8e', ins: 0, outs: 1, def: {}, fields: [{ k: 'file', kind: 'file', label: tx('VIDEO_AUDIO_FILE') }] },
  source_local: { title: tx('SOURCE_FILE_ON_THIS_MACHINE'), icon: '🖥️', color: '#3ecf8e', ins: 1, outs: 1, def: { path: '' }, fields: [{ k: 'path', kind: 'text', label: tx('FULL_PATH'), ph: tx('EXAMPLE_VIDEO_PATH') }] },
  source_link: { title: tx('SOURCE_LINK'), icon: '🔗', color: '#3ecf8e', ins: 1, outs: 1, def: { url: '' }, fields: [{ k: 'url', kind: 'text', label: tx('LINK'), ph: 'https://…' }] },
  translate: { title: tx('TRANSLATE'), icon: '🌐', color: '#4f8cff', ins: 1, outs: 1, def: { tgt: 'vi', src: '', model: 'small', denoise: false, song: false, from: '', to: '', asr_engine: 'local', asr_model: '', translate_engine: 'local' },
    fields: [{ k: 'tgt', kind: 'select', label: tx('TRANSLATE_TO'), opts: LANGS }, { k: 'src', kind: 'select', label: tx('SOURCE_LANGUAGE'), opts: SRC_LANGS },
      { k: 'asr_engine', kind: 'select', label: tx('SPEECH_RECOGNITION_ENGINE'), opts: [['local', tx('ASR_ENGINE_LOCAL')], ['api', tx('ASR_ENGINE_API')]] },
      { k: 'asr_model', kind: 'text', label: tx('ASR_API_MODEL'), ph: 'whisper-1', when: c => c.asr_engine === 'api' },
      { k: 'translate_engine', kind: 'select', label: tx('TRANSLATE_ENGINE'), opts: [['local', tx('TRANSLATE_ENGINE_LOCAL')], ['ai', tx('TRANSLATE_ENGINE_AI')]] },
      { k: 'model', kind: 'select', label: tx('SPEECH_MODEL'), opts: MODELS }, { k: 'denoise', kind: 'bool', label: tx('REDUCE_NOISE_BEFORE_RECOGNITION') }, { k: 'song', kind: 'bool', label: tx('SONG_SKIP_SPEECH_FILTER') },
      { k: 'from', kind: 'text', label: tx('TRANSLATE_ONLY_WORDS_EMPTY_TOP'), ph: '0:00' }, { k: 'to', kind: 'text', label: tx('TO_EMPTY_END'), ph: '2:30' }] },
  subs: { title: tx('EXPORT_SUBTITLES'), icon: '📝', color: '#a78bfa', ins: 1, outs: 1, def: { formats: ['srt'], bilingual: false }, needs: 'translate',
    fields: [{ k: 'formats', kind: 'checks', label: tx('FORMAT'), opts: ['srt', 'vtt', 'ass', 'txt'] }, { k: 'bilingual', kind: 'bool', label: tx('BILINGUAL') }] },
  burn: { title: tx('BURN_TEXT_ONTO_VIDEO'), icon: '🎞️', color: '#a78bfa', ins: 1, outs: 1, def: { sub_share_style: false, box: false, box_color: '#000000', box_opacity: '60' }, needs: 'translate',
    fields: [{ k: 'sub_share_style', kind: 'bool', label: tx('WF_BURN_USE_SHARED_STYLE') },
      { k: 'box', kind: 'bool', label: tx('BACKGROUND_BEHIND_SUBTITLES'), when: c => !c.sub_share_style },
      { k: 'box_color', kind: 'color', label: tx('BACKGROUND_COLOR'), when: c => !c.sub_share_style },
      { k: 'box_opacity', kind: 'text', label: tx('OPACITY_0_100'), when: c => !c.sub_share_style }] },
  ocr: { title: tx('TRANSLATE_ON_VIDEO_TEXT'), icon: '🔤', color: '#a78bfa', ins: 1, outs: 1, def: { ocr_mode: 'erase', region: '' }, needs: 'translate',
    fields: [{ k: 'ocr_mode', kind: 'select', label: tx('STYLE'), opts: [['erase', tx('REMOVE_OLD_TEXT_AND_REWRITE')], ['box', tx('COVER_WITH_AN_OVERLAY_BOX')]] },
      { k: 'region', kind: 'select', label: tx('TEXT_AREA'), opts: [['', tx('WHOLE_FRAME')], ['0,0.667,1,0.333', tx('LOWER_THIRD')], ['0,0,1,0.333', tx('UPPER_THIRD')]] }] },
  frame: { title: tx('FRAME_LOGO'), icon: '📐', color: '#a78bfa', ins: 1, outs: 1, def: { vertical: '', logo_pos: '' }, needs: 'translate',
    fields: [{ k: 'vertical', kind: 'select', label: tx('VERTICAL_9_16_FRAME'), opts: [['', tx('KEEP_ORIGINAL_FRAME')], ['blur', tx('BLURRED_BACKGROUND')], ['crop', tx('CENTER_CROP')]] },
      { k: 'logo_pos', kind: 'select', label: tx('LOGO_IMAGE_UPLOADED_VIDEO_TAB'), opts: [['', tx('NO')], ['tl', tx('TOP_LEFT')], ['tr', tx('TOP_RIGHT')], ['bl', tx('BOTTOM_LEFT')], ['br', tx('BOTTOM_RIGHT')]] }] },
  dub: { title: tx('DUBBING'), icon: '🎙️', color: '#f59e0b', ins: 1, outs: 1, def: { tts: 'sapi', voice: '', voice_profile: '', expressive: true, keep_bg: true, speakers: '1', speaker_voices: '', voice_fx: '' }, needs: 'translate',
    fields: [{ k: 'tts', kind: 'select', label: tx('ENGINE'), opts: [['sapi', 'Windows (SAPI)'], ['piper', 'Piper'], ['xtts', 'XTTS'], ['vieneu', tx('VIENEU_ONNX_ENGINE')], ['vieneu-rust', tx('VIENEU_RUST_ENGINE')], ['api', tx('AI_VOICE_API')]] },
      { k: 'voice', kind: 'text', label: tx('PIPER_VOICE'), ph: 'vi_VN-vais1000-medium' },
      { k: 'voice_profile', kind: 'voices', label: tx('TRAINED_VOICE_XTTS') },
      { k: 'expressive', kind: 'bool', label: tx('WITH_INTONATION') }, { k: 'keep_bg', kind: 'bool', label: tx('KEEP_BACKGROUND_MUSIC') },
      { k: 'speakers', kind: 'select', label: tx('READ_BY_ROLE_NUMBER_SPEAKERS'), opts: ['1', '2', '3', '4', '5', '6'].map(x => [x, x]) }, { k: 'speaker_voices', kind: 'text', label: tx('VOICE_PER_SPEAKER'), ph: tx('N_1_SAPI_2_PIPER_VOICE_NAME') }, { k: 'voice_fx', kind: 'voicefx', label: tx('CHANGE_THE_VOICE_WHEN_SPEAKING') }] },
  agent: { title: tx('AI_AGENT_EXTERNAL'), icon: '🤖', color: '#e879f9', ins: 1, outs: 1, def: { instruction: '', skill: '*' }, needs: 'translate',
    fields: [{ k: 'skill', kind: 'skill', label: tx('SKILL_FOR_THIS_AI') }, { k: 'instruction', kind: 'area', label: tx('COMMAND_FOR_THE_AGENT'), ph: tx('E_G_REWRITE_DIALOGUE_FRIENDLIER_USING') }] },
  export: { title: tx('EXPORT_TO_COMPUTER'), icon: '💾', color: '#ef6b8a', ins: 1, outs: 1, def: { dir: '', name: '' }, fields: [{ k: 'dir', kind: 'text', label: tx('EXPORT_FOLDER_SUBFOLDER_NAME_FULL_PATH'), ph: tx('MOVIE_1_OR_D_TRANSLATE') }, { k: 'name', kind: 'text', label: tx('NAMING_PATTERN_EMPTY_GENERAL_SETTINGS'), ph: '{name}.{lang}' }] },
  voice: { title: tx('TRAIN_VOICE'), icon: '🧬', color: '#14b8a6', ins: 1, outs: 1, def: { name: '', lang: '', ranges: '', denoise: true, isolate: false },
    fields: [{ k: 'name', kind: 'text', label: tx('VOICE_NAME'), ph: tx('EXAMPLE_VOICE_NAME') }, { k: 'lang', kind: 'select', label: tx('SPOKEN_LANGUAGE'), opts: SRC_LANGS },
      { k: 'ranges', kind: 'text', label: tx('TIME_RANGE_OPTIONAL'), ph: '00:10-01:30' },
      { k: 'denoise', kind: 'bool', label: tx('NOISE_REDUCTION') }, { k: 'isolate', kind: 'bool', label: tx('SEPARATE_FROM_BACKGROUND_MUSIC') }] },

  t_manual: { title: tx('TRIGGER_MANUAL'), icon: '▶️', color: '#22c55e', ins: 0, outs: 1, def: { data: '' }, fields: [{ k: 'data', kind: 'area', label: tx('INPUT_DATA_JSON_OPTIONAL'), ph: '{"url": "https://…"}' }] },
  t_schedule: { title: tx('TRIGGER_SCHEDULE'), icon: '⏰', color: '#22c55e', ins: 0, outs: 1, def: { every: '60', at: '' },
    fields: [{ k: 'every', kind: 'text', label: tx('RUN_EVERY_MINUTES') }, { k: 'at', kind: 'text', label: tx('EVERY_DAY_AT_HOUR_MINUTE'), ph: '08:30' }] },
  t_webhook: { title: tx('TRIGGER_WEBHOOK'), icon: '🪝', color: '#22c55e', ins: 0, outs: 1, def: { token: '' }, fields: [{ k: 'token', kind: 'hook', label: tx('CALL_ADDRESS_THIS_COMPUTER_ONLY') }] },
  t_folder: { title: tx('TRIGGER_NEW_FILE'), icon: '📂', color: '#22c55e', ins: 0, outs: 1, def: { folder: '', ext: 'mp4,mkv,mov' },
    fields: [{ k: 'folder', kind: 'text', label: tx('WATCHED_FOLDER'), ph: 'C:\\Videos\\moi' }, { k: 'ext', kind: 'text', label: tx('FILE_EXTENSIONS_EMPTY_ANY') }] },
  if: { title: tx('CONDITION_IF'), icon: '🔀', color: '#eab308', ins: 1, outs: 2, def: { left: '', op: 'contains', right: '' },
    fields: [{ k: 'left', kind: 'text', label: tx('VALUE'), ph: '{{title}}' },
      { k: 'op', kind: 'select', label: tx('COMPARISON'), opts: [['contains', tx('CONTAINS')], ['eq', tx('EQUALS')], ['ne', tx('DIFFERS_FROM')], ['gt', tx('GREATER_THAN_NUMBER')], ['lt', tx('LESS_THAN_NUMBER')], ['empty', tx('IS_EMPTY')], ['notempty', tx('IS_NOT_EMPTY')]] },
      { k: 'right', kind: 'text', label: tx('COMPARE_WITH') }] },
  set: { title: tx('SET_VALUES'), icon: '✏️', color: '#eab308', ins: 1, outs: 1, def: { fields: '', only: false },
    fields: [{ k: 'fields', kind: 'area', label: tx('ONE_NAME_VALUE_PER_LINE'), ph: 'caption=Xem ngay: {{title}}' }, { k: 'only', kind: 'bool', label: tx('KEEP_ONLY_THESE_VALUES') }] },
  wait: { title: tx('WAIT'), icon: '⏳', color: '#eab308', ins: 1, outs: 1, def: { seconds: '10' }, fields: [{ k: 'seconds', kind: 'text', label: tx('SECONDS') }] },
  http: { title: tx('HTTP_REQUEST'), icon: '🌍', color: '#38bdf8', ins: 1, outs: 1, def: { method: 'GET', url: '', headers: '', body: '', local: false, retries: '0', keep_going: false },
    fields: [{ k: 'method', kind: 'select', label: tx('METHOD'), opts: ['GET', 'POST', 'PUT', 'PATCH', 'DELETE'].map(x => [x, x]) }, { k: 'url', kind: 'text', label: tx('ADDRESS'), ph: 'https://api…/{{id}}' },
      { k: 'headers', kind: 'area', label: tx('HEADERS_ONE_NAME_VALUE_PER_LINE') }, { k: 'body', kind: 'area', label: tx('REQUEST_BODY'), ph: '{"text": "{{caption}}"}' },
      { k: 'local', kind: 'bool', label: tx('ALLOW_LOCAL_NETWORK_ADDRESSES') }] },
  page: { title: tx('READ_WEB_PAGE'), icon: '🕸️', color: '#38bdf8', ins: 1, outs: 1, def: { url: '{{url}}', retries: '0', keep_going: false }, fields: [{ k: 'url', kind: 'text', label: tx('PAGE_ADDRESS') }] },
  ai: { title: tx('ASK_AI'), icon: '🧠', color: '#c084fc', ins: 1, outs: 1, def: { prompt: '', out: 'ai', retries: '0', keep_going: false },
    fields: [{ k: 'prompt', kind: 'area', label: tx('INSTRUCTION'), ph: tx('WRITE_SHORT_CAPTION_TITLE') }, { k: 'out', kind: 'text', label: tx('SAVE_THE_ANSWER_AS') }] },
  voicefx: { title: tx('CHANGE_FILE_VOICE'), icon: '🎭', color: '#f97316', ins: 1, outs: 1, def: { file: '{{path}}', voice: '', retries: '0', keep_going: false },
    fields: [{ k: 'file', kind: 'text', label: tx('AUDIO_OR_VIDEO_FILE') }, { k: 'voice', kind: 'voicefx', label: tx('VOICE') }] },
  /* ffmpeg on the server (Flows.cs Reframe); the new file becomes {{video}} for the next block */
  reframe: { title: tx('REFRAME'), icon: '🔳', color: '#f97316', ins: 1, outs: 1, def: { file: '{{video}}', size: '9:16', mode: 'crop', color: '#000000', retries: '0', keep_going: false },
    fields: [{ k: 'file', kind: 'text', label: 'File video' },
      { k: 'size', kind: 'select', label: tx('TARGET_FRAME'), opts: [['9:16', '9:16 (1080×1920)'], ['1:1', '1:1 (1080×1080)'], ['16:9', '16:9 (1920×1080)'], ['4:5', '4:5 (1080×1350)']] },
      { k: 'mode', kind: 'select', label: tx('STYLE'), opts: [['crop', tx('CENTER_CROP')], ['blur', tx('BLURRED_BACKGROUND')], ['pad', tx('ADD_BORDER')]] }, { k: 'color', kind: 'color', label: tx('BACKGROUND_COLOR') }] },
  /* the browser renders an HTML template into an MP4 on the server (Flows.cs ComposeNode): a shipped template or pasted
     HTML, filled with {{key}} from the item plus this optional JSON; only audio expands {{…}}. Out: {{video}} for the next block */
  compose: { title: tx('COMPOSE'), icon: '🎬', color: '#f97316', ins: 1, outs: 1,
    def: { template: '', html: '', data: '', size: '1280x720', fps: '30', seconds: '', audio: '', retries: '0', keep_going: false },
    fields: [{ k: 'template', kind: 'compose_template', label: tx('COMPOSE_TEMPLATE') },
      { k: 'html', kind: 'area', label: tx('COMPOSE_HTML_LABEL'), ph: '<!doctype html>… window.__seek = t => {}', rows: '6', when: c => !c.template || !!c.html },
      { k: 'data', kind: 'area', label: tx('COMPOSE_DATA'), ph: '{"title": "…"}', hint: tx('COMPOSE_DATA_NODE_HINT'), check: 'json' },
      { k: 'size', kind: 'compose_size', label: tx('COMPOSE_RESOLUTION') },
      { k: 'fps', kind: 'compose_fps', label: tx('COMPOSE_FPS') },
      { k: 'seconds', kind: 'text', label: tx('COMPOSE_DURATION'), ph: '5' },
      { k: 'audio', kind: 'text', label: tx('COMPOSE_AUDIO'), ph: '{{audio}}', hint: tx('COMPOSE_AUDIO_NODE_HINT') }] },
  /* F4: ffmpeg cuts the video into scenes and grabs one frame each (Flows.cs AnalyzeNode); with useAi the vision model
     also names and plans every scene. Out: {{scenes}} = list of {index, framePng, startSec, endSec, type, description,
     remakePlan}, {{sceneCount}} = number; frames stay in .analyze-* folders of the export folder */
  analyze: { title: tx('ANALYZE'), icon: '🔍', color: '#f97316', ins: 1, outs: 1,
    def: { file: '{{video}}', useAi: false, exportRoot: '', retries: '0', keep_going: false },
    fields: [{ k: 'file', kind: 'text', label: tx('ANALYZE_FILE_LABEL'), ph: tx('ANALYZE_FILE_PH') },
      { k: 'useAi', kind: 'bool', label: tx('ANALYZE_USE_AI'), hint: tx('ANALYZE_USE_AI_HINT') },
      { k: 'exportRoot', kind: 'text', label: tx('EXPORT_FOLDER_SUBFOLDER_NAME_FULL_PATH'), ph: '' }] },
  social: { title: tx('SOCIAL_POSTING'), icon: '📣', color: '#fb7185', ins: 1, outs: 1,
    def: { platforms: [], video: '{{video}}', title: '{{name}}', description: '', comment: '', video_url: '', privacy: 'public', delay: '0', kids: false, synthetic: false, retries: '0', keep_going: false },
    fields: [{ k: 'platforms', kind: 'checks', label: tx('POSTING_DESTINATION'), opts: ['youtube', 'facebook', 'instagram', 'threads'], prefix: '' }, { k: 'video', kind: 'text', label: 'File video' },
      { k: 'title', kind: 'text', label: tx('TITLE') }, { k: 'description', kind: 'area', label: tx('DESCRIPTION') }, { k: 'comment', kind: 'area', label: tx('FIRST_COMMENT_AFFILIATE_LINK') },
      { k: 'video_url', kind: 'text', label: tx('PUBLIC_VIDEO_LINK_THREADS') },
      { k: 'privacy', kind: 'select', label: tx('VISIBILITY_YOUTUBE'), opts: [['public', tx('PUBLIC')], ['unlisted', tx('UNLISTED')], ['private', tx('PRIVATE')]] },
      { k: 'delay', kind: 'text', label: tx('POST_AFTER_MINUTES') }, { k: 'kids', kind: 'bool', label: tx('MADE_FOR_KIDS') }, { k: 'synthetic', kind: 'bool', label: tx('CONTAINS_AI_MADE_ALTERED_CONTENT') }] },
  notify: { title: tx('SEND_BOT_MESSAGE'), icon: '💬', color: '#fb7185', ins: 1, outs: 1, def: { platform: 'telegram', bot: '', to: '', text: '', retries: '0', keep_going: false },
    fields: [{ k: 'platform', kind: 'select', label: tx('CHANNEL'), opts: [['telegram', 'Telegram'], ['discord', 'Discord']] }, { k: 'bot', kind: 'text', label: tx('BOT_NAME_EMPTY_FIRST_ENABLED_BOT') }, { k: 'to', kind: 'text', label: tx('RECIPIENT_ID_EMPTY_ADMIN_BOT_CHANNEL') },
      { k: 'text', kind: 'area', label: tx('CONTENT'), ph: tx('BOT_EVENT_JOB_DONE', '{{name}}') }] },
  write: { title: tx('WF_WRITE_FILE'), icon: '🗒️', color: '#fb7185', ins: 1, outs: 1, def: { file: 'ghi-chu.txt', text: '', append: true },
    fields: [{ k: 'file', kind: 'text', label: tx('FILE_NAME_INSIDE_EXPORT_FOLDER') }, { k: 'text', kind: 'area', label: tx('CONTENT'), ph: '{{date}} {{title}}' }, { k: 'append', kind: 'bool', label: tx('APPEND') }] },
};

/* retry / go-on-after-error, offered by every block that talks to something */
for (const t of Object.values(T)) if ('keep_going' in t.def)
  t.fields.push({ k: 'retries', kind: 'select', label: tx('RETRIES_ON_ERROR'), opts: ['0', '1', '2', '3'].map(x => [x, x]) }, { k: 'keep_going', kind: 'bool', label: tx('CONTINUE_AFTER_AN_ERROR') });

export const GROUPS = [[tx('TRIGGER'), ['t_manual', 't_schedule', 't_webhook', 't_folder']], [tx('HM_KIND_VIDEO'), ['source_file', 'source_local', 'source_link', 'translate', 'subs', 'burn', 'ocr', 'frame', 'dub', 'agent', 'export', 'voice']],
  [tx('DATA'), ['if', 'set', 'wait', 'http', 'page', 'ai', 'voicefx', 'reframe', 'compose', 'analyze']], [tx('SEND_OUT'), ['social', 'notify', 'write']]];
const MEDIA = new Set(GROUPS[1][1]);
export const onServer = g => g.nodes.some(n => !MEDIA.has(n.type));

export const uid = (prefix, bytes = 6) => prefix + Array.from(crypto.getRandomValues(new Uint8Array(bytes)), b => b.toString(16).padStart(2, '0')).join('');
export const newNode = (type, id, x, y) => {
  const config = structuredClone(T[type].def);
  if (type === 't_webhook') config.token = uid('', 16);
  return { id, type, x: Math.max(0, Math.round(x)), y: Math.max(0, Math.round(y)), config };
};

export const W = 236, HEAD = 36, MAX_NODES = 60; // the server runs the first 60 blocks only (Flows.cs)
/* longest text one field keeps: what its box lets a person type, so an imported file cannot hold more. The compose block
   carries a whole HTML page in one box, so its html field gets a roomier cap (prefs allow 4 MB; the S6 decision) */
export const maxText = (type, kind, key) => kind !== 'area' || type === 'agent' ? 2000 : type === 'compose' && key === 'html' ? 50000 : 8000;

export const sample = () => ({ nodes: [
  { id: 'n1', type: 'source_link', x: 20, y: 60, config: { url: '' } },
  { id: 'n2', type: 'translate', x: 300, y: 40, config: { ...T.translate.def } },
  { id: 'n3', type: 'subs', x: 580, y: 20, config: { formats: ['srt', 'vtt'], bilingual: false } },
  { id: 'n4', type: 'burn', x: 580, y: 330, config: { ...T.burn.def } },
  { id: 'n5', type: 'export', x: 860, y: 100, config: { ...T.export.def } }],
  edges: [['n1', 'n2'], ['n2', 'n3'], ['n2', 'n4'], ['n3', 'n5'], ['n4', 'n5']] });

/* link → translate + dub → export → 9:16 → post with the first comment. Runs only on "Run" (no trigger), and the post
   block starts with no platform ticked and YouTube private: nothing is published until the user chooses. Export sits
   before the reframe: an export block is part of the video job, which ends before any server block runs; the 9:16 copy
   is written to Export/reframe by the reframe block itself. */
export const linkToPost = () => ({ nodes: [
  { id: 'n1', type: 'source_link', x: 20, y: 60, config: { url: '' } },
  { id: 'n2', type: 'translate', x: 300, y: 40, config: { ...T.translate.def } },
  { id: 'n3', type: 'dub', x: 580, y: 40, config: { ...T.dub.def } },
  { id: 'n4', type: 'export', x: 860, y: 40, config: { ...T.export.def } },
  { id: 'n5', type: 'reframe', x: 1140, y: 40, config: { ...T.reframe.def, mode: 'blur' } },
  { id: 'n6', type: 'social', x: 1420, y: 40, config: { ...structuredClone(T.social.def), privacy: 'private' } }],
  edges: [['n1', 'n2'], ['n2', 'n3'], ['n3', 'n4'], ['n4', 'n5'], ['n5', 'n6']] });

export const TEMPLATES = [['TEMPLATE_TRANSLATE_SUBTITLES', sample], ['TEMPLATE_LINK_TO_POST', linkToPost]];

/* only known node types, known config keys, one block per id, on the canvas, edges between existing nodes (once, into a
   block that takes one): also guards imported JSON */
export function clean(g) {
  const ids = new Set(), seen = new Set(), once = (set, key) => !set.has(key) && !!set.add(key);
  const nodes = (g.nodes || []).filter(n => Object.hasOwn(T, n?.type)).map((n, i) => {
    const def = structuredClone(T[n.type].def), field = k => T[n.type].fields.find(f => f.k === k), opts = k => field(k)?.opts || [];
    const config = { ...def, ...Object.fromEntries(Object.entries(n.config || {}).filter(([k, v]) => Object.hasOwn(def, k) && typeof v === typeof def[k] && Array.isArray(v) === Array.isArray(def[k]))
      .map(([k, v]) => [k, Array.isArray(v) ? v.filter(x => opts(k).includes(x)) : typeof v === 'string' ? v.slice(0, maxText(n.type, field(k)?.kind, k)) : v])) };
    if (n.type === 't_webhook' && !/^\w{24,64}$/.test(config.token)) config.token = uid('', 16);
    return { id: String(n.id).replace(/[^\w-]/g, '').slice(0, 20) || 'i' + i, type: n.type, x: Math.min(2600 - W, Math.max(0, +n.x || 0)), y: Math.min(1800 - HEAD, Math.max(0, +n.y || 0)), config };
  }).filter(n => once(ids, n.id)).slice(0, MAX_NODES);
  const type = new Map(nodes.map(n => [n.id, T[n.type]]));
  const edges = (g.edges || []).filter(e => Array.isArray(e) && e[0] !== e[1] && type.get(e[0])?.outs && type.get(e[1])?.ins)
    .map(e => e[2] === 1 && type.get(e[0]).outs > 1 ? [e[0], e[1], 1] : [e[0], e[1]])
    .filter(e => once(seen, e.join('>')));
  return { nodes, edges };
}

/* the file handed to someone else: without the webhook address and without request headers, which usually hold a token */
export const forExport = g => ({ version: 2, name: g.name, edges: g.edges,
  nodes: g.nodes.map(n => n.type === 't_webhook' ? { ...n, config: { token: '' } } : n.type === 'http' ? { ...n, config: { ...n.config, headers: '' } } : n) });

/* the stored form: many named workflows. A single graph saved by an older version becomes the first of them. */
export function cleanStore(data) {
  const list = (Array.isArray(data?.flows) ? data.flows : data?.nodes ? [data] : [{ ...sample() }]).slice(0, 50)
    .map((f, i) => ({ id: typeof f?.id === 'string' && /^\w{1,40}$/.test(f.id) ? f.id : uid('f'), name: String(f?.name || tx('WORKFLOW') + ' ' + (i + 1)).slice(0, 80), enabled: f?.enabled === true, ...clean(f || {}) }));
  if (!list.length) list.push({ id: uid('f'), name: tx('WORKFLOW') + ' 1', enabled: false, ...sample() });
  return { current: list.some(f => f.id === data?.current) ? data.current : list[0].id, flows: list };
}

/* The video part of a server workflow, ready for the engine: job settings plus where the video comes from ({{…}} allowed). */
export function serverJob(g, skills, common, sharedStyle = null) {
  const nodes = g.nodes.filter(n => MEDIA.has(n.type));
  if (!nodes.length) return undefined;
  const ids = new Set(nodes.map(n => n.id));
  const p = compile({ nodes, edges: g.edges.filter(e => ids.has(e[0]) && ids.has(e[1])) }, skills, !!common.refine, sharedStyle);
  if (p.error) return { error: p.error };
  if (p.src.type === 'source_file') return { error: tx('SERVER_WORKFLOW_TAKES_NO_UPLOADED_FILE') };
  const link = p.src.type === 'source_link';
  const source = (link ? p.src.config.url : p.src.config.path || '').trim() || (link ? '{{url}}' : '{{path}}');
  if (p.kind === 'voice') return { kind: 'voice', source, settings: p.cfg };
  const { refine_key, ...settings } = { ...p.cfg, ...common, ...p.override };   // the key stays in the settings, never in a workflow
  return { kind: 'video', source, settings: { ...settings, src: settings.src || null, voice: settings.voice || null } };
}

export function reach(edges, from, forward = true) {
  const seen = new Set(), q = [from];
  while (q.length) {
    const x = q.pop();
    for (const [a, b] of edges) {
      const [here, next] = forward ? [a, b] : [b, a];
      if (here === x && !seen.has(next)) { seen.add(next); q.push(next); }
    }
  }
  return seen;
}

export const agentText = (node, skills) =>
  [skillText(skills, node.config.skill === '*' ? skills.def.agent : node.config.skill), (node.config.instruction || '').trim()].filter(Boolean).join('\n\n');

/* agents run in order of their distance from the source along the graph (chained agents: output -> next input) */
function agentOrder(edges, srcId, agents) {
  const depth = new Map([[srcId, 0]]), q = [srcId];
  while (q.length) {
    const x = q.shift();
    for (const [a, y] of edges) if (a === x && (!depth.has(y) || depth.get(y) < depth.get(x) + 1) && depth.get(x) < edges.length /* a loop in imported JSON ends */) { depth.set(y, depth.get(x) + 1); q.push(y); }
  }
  return agents.slice().sort((a, b) => (depth.get(a.id) || 0) - (depth.get(b.id) || 0));
}

/* graph -> one job. Returns {error} or {kind:'video'|'voice', ...} */
export function compile(g, skills, hasAi, sharedStyle = null) {
  const srcs = g.nodes.filter(n => n.type.startsWith('source_'));
  if (srcs.length !== 1) return { error: tx('EXACTLY_ONE_SOURCE_NODE_FILE_LINK') };
  const src = srcs[0], r = reach(g.edges, src.id), used = g.nodes.filter(n => r.has(n.id));
  const of = t => used.filter(n => n.type === t);
  const agents = of('agent');
  const actions = used.filter(n => ['translate', 'subs', 'burn', 'ocr', 'frame', 'dub', 'voice'].includes(n.type));
  if (!actions.length) return { error: tx('CONNECT_SOURCE_AT_LEAST_ONE_PROCESSING') };
  for (const n of used) {
    const need = T[n.type].needs;
    if (need && !used.some(m => m.type === need && reach(g.edges, n.id, false).has(m.id))) return { error: tx('NEEDS_TRANSLATE_NODE_CONNECTED_BEFORE', T[n.type].title) };
  }
  for (const a of agents) { const t = agentText(a, skills); if (!t || t.length > MAX_AGENT) return { error: tx('AI_AGENT_NODE_NEEDS_SKILL_COMMAND') }; }
  if (agents.length && !hasAi) return { error: tx('AI_AGENT_NEEDS_PROVIDER_ANTHROPIC_OPENAI') };
  const voice = of('voice')[0];
  if (voice && actions.length > 1) return { error: tx('VOICE_TRAINING_RUNS_OWN_REMOVE_OTHER') };
  if (voice) return voice.config.name ? { kind: 'voice', src, cfg: voice.config } : { error: tx('NAME_THE_VOICE_TO_TRAIN') };
  const tr = of('translate')[0].config, dub = of('dub')[0]?.config, ex = of('export')[0]?.config, burn = of('burn')[0]?.config, frame = of('frame')[0]?.config;
  const cfg = {
    tgt: tr.tgt, src: tr.src, model: tr.model, denoise: !!tr.denoise, song: !!tr.song, clip: clipRange(tr.from || '', tr.to || '', false),
    translate_engine: tr.translate_engine || 'local', asr_engine: tr.asr_engine || 'local', asr_model: tr.asr_engine === 'api' ? (tr.asr_model || '').trim() : '', // graphs saved before these fields have none
    ocr_region: of('ocr')[0]?.config.region || '', vertical: frame?.vertical || '', logo_pos: frame?.logo_pos || '', logo_opacity: 1,
    // the burn node may opt into the Video tab's shared style: every sub_* field rides along and the server re-reads the newest
    // look at run time (Flows.cs); with the box off, the pre-2.1 fields alone keep old graphs byte-identical
    ...(burn?.sub_share_style && sharedStyle
      ? { sub: true, sub_share_style: true, ...subFields(sharedStyle) }
      : { sub: !!burn, sub_share_style: false, sub_bg: burn?.box ? burn.box_color : '', sub_bg_opacity: Math.min(100, Math.max(0, +(burn?.box_opacity ?? 60) || 0)) / 100 }),
    dub: !!dub, ocr: !!of('ocr').length, ocr_mode: of('ocr')[0]?.config.ocr_mode || 'erase',
    formats: [...new Set(of('subs').flatMap(n => n.config.formats))].join(',') || 'srt', bilingual: of('subs').some(n => n.config.bilingual),
    tts: 'sapi', voice: '', expressive: true, keep_bg: true, speakers: 1, speaker_voices: '',
  };
  if (dub) {
    cfg.tts = dub.voice_profile && !['xtts', 'vieneu', 'vieneu-rust'].includes(dub.tts) ? 'xtts' : dub.tts; // a trained voice needs a cloning engine
    cfg.voice = dub.voice_profile || (['piper', 'api'].includes(dub.tts) ? dub.voice : ''); // api: the AI account's voice name, empty = its default
    cfg.expressive = dub.expressive; cfg.keep_bg = dub.keep_bg;
    if (dub.voice_fx) cfg.voice_fx = dub.voice_fx;
    cfg.speakers = +dub.speakers || 1; cfg.speaker_voices = cfg.speakers > 1 ? dub.speaker_voices.trim() : '';
  }
  if ((cfg.translate_engine === 'ai' || cfg.asr_engine === 'api' || cfg.dub && cfg.tts === 'api') && !hasAi) return { error: tx('AI_ENGINE_NEEDS_PROVIDER') };
  if (cfg.asr_engine === 'api' && !cfg.src) return { error: tx('AI_STT_NEEDS_SOURCE_LANGUAGE') };
  if (agents.length) cfg.agents = JSON.stringify(agentOrder(g.edges, src.id, agents).map(a => agentText(a, skills)));
  /* applied after the common settings: a node's own folder / name pattern wins */
  const override = { ...(ex?.dir ? { export_dir: ex.dir } : {}), ...(ex?.name ? { export_name: ex.name } : {}) };
  return { kind: 'video', src, cfg, override };
}
const MAX_AGENT = 8000;
