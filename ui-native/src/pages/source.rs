//! Video translation page (mirroring frontend/src/modules/translate/VideoPage.jsx):
//! source (upload/link/local), clip range, languages & Whisper model, features & OCR region picker,
//! dubbing options (engine, Piper voice, voice files, XTTS profile, voice changer, multi-speaker),
//! frame & watermark logo, subtitle style, subtitle formats & review/edit-before-export, presets,
//! export folder & name, 30s preview, progress & cancel.
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    canvas, div, img, prelude::*, px, relative, rgb, AnyElement, AnyView, App, Bounds, ClickEvent, Context, Entity,
    Image, ImageFormat, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathPromptOptions, Pixels,
    SharedString, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    progress::Progress,
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Map, Value};

use crate::kit::{
    self, encode, file_label, from_server, request, request_bytes, request_post_bytes, text, tx, tx_with, Method,
};
use crate::media::{self, Sound, Tracker};
use crate::need;
use crate::pages::settings::PROVIDERS;

#[derive(Clone, Copy)]
pub(crate) enum Label {
    Code(&'static str),
    Fixed(&'static str),
}

impl Label {
    pub(crate) fn show(self, cx: &App) -> SharedString {
        match self {
            Self::Code(code) => tx(cx, code),
            Self::Fixed(name) => name.into(),
        }
    }
}

const AUTO: (&str, Label) = ("", Label::Code("AUTO_DETECT"));

pub(crate) const LANGS: &[(&str, Label)] = &[
    ("vi", Label::Code("VIETNAMESE")),
    ("en", Label::Fixed("English")),
    ("ja", Label::Fixed("日本語")),
    ("zh", Label::Fixed("中文")),
    ("ko", Label::Fixed("한국어")),
    ("fr", Label::Fixed("Français")),
    ("de", Label::Fixed("Deutsch")),
    ("es", Label::Fixed("Español")),
    ("pt", Label::Code("PORTUGUES")),
    ("it", Label::Fixed("Italiano")),
    ("ru", Label::Fixed("Русский")),
    ("uk", Label::Fixed("Українська")),
    ("pl", Label::Fixed("Polski")),
    ("cs", Label::Fixed("Čeština")),
    ("nl", Label::Fixed("Nederlands")),
    ("sv", Label::Fixed("Svenska")),
    ("tr", Label::Fixed("Türkçe")),
    ("ar", Label::Fixed("العربية")),
    ("he", Label::Fixed("עברית")),
    ("hi", Label::Fixed("हिन्दी")),
    ("th", Label::Fixed("ไทย")),
    ("id", Label::Fixed("Bahasa Indonesia")),
    ("ms", Label::Fixed("Bahasa Melayu")),
    ("fa", Label::Fixed("فارسی")),
    ("el", Label::Fixed("Ελληνικά")),
    ("hu", Label::Fixed("Magyar")),
    ("ro", Label::Code("ROMANA")),
    ("fi", Label::Fixed("Suomi")),
    ("da", Label::Fixed("Dansk")),
    ("no", Label::Fixed("Norsk")),
];

pub(crate) const MODELS: &[&str] = &["tiny", "base", "small", "medium", "large-v3", "turbo"];
const SUB_FORMATS: &[&str] = &["srt", "vtt", "ass", "txt"];
const TEXT_SWATCHES: &[&str] = &["#ffffff", "#ffd23f", "#00e5ff", "#7cff6b", "#ff6b6b", "#000000"];
const BG_SWATCHES: &[&str] = &["#000000", "#14213d", "#222222", "#333333", "#ffffff"];

pub(crate) const BUILTIN_SKILLS: &[(&str, &str, &str, &str)] = &[
    ("b-sub-natural", "subtitle", "NATURAL_SUBTITLES", "EDIT_TRANSLATION_SOUND_AS_NATURAL_AS"),
    ("b-sub-tutorial", "subtitle", "TUTORIAL_TECHNICAL_VIDEO", "KEEP_TECHNICAL_TERMS_COMMAND_NAMES_BUTTON"),
    ("b-sub-film", "subtitle", "MOVIES_DIALOGUE", "CHOOSE_PRONOUNS_FIT_CHARACTERS_RELATIONSHIPS_KEEP"),
    ("b-crawl-caption", "crawl", "SALES_CAPTION_WRITER", "WRITE_3_4_SENTENCE_VIETNAMESE_CAPTION"),
    ("b-crawl-summary", "crawl", "DATA_ANALYSIS", "SUMMARIZE_PAGE_INTO_POINTS_MAIN_CONTENT"),
    ("b-crawl-seo", "crawl", "SEO_SPECIALIST", "SUGGEST_TITLE_UNDER_60_CHARACTERS_DESCRIPTION"),
    ("b-agent-editor", "agent", "EDITOR", "FIX_SPELLING_PUNCTUATION_AWKWARD_PHRASING_DO"),
    ("b-agent-friendly", "agent", "FRIENDLY_VOICE", "REWRITE_FRIENDLY_WARM_TONE_REFERRING_YOURSELF"),
];

pub(crate) const ROLE_ORDER: &[(&str, &str)] = &[
    ("subtitle", "SUBTITLE_TRANSLATION"),
    ("crawl", "PROCESS_COLLECTED_DATA"),
    ("agent", "AGENT_STEP_IN_A_WORKFLOW"),
];

/// Polling gives up after this many failed answers in a row.
const POLL_FAILS: u32 = 5;
const HIDDEN_PREVIEW: Duration = Duration::from_secs(1);
const REGION_W: f32 = 420.0;
const REGION_H: f32 = 236.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SrcMode {
    File,
    Link,
    Local,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenMenu {
    Preset,
    SourceLang,
    TargetLang,
    Skill,
    PiperVoice,
    VoiceProfile,
    VoiceFx,
    Speaker(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VideoSettings {
    tgt: String,
    src: String,
    model: String,
    text: bool,
    sub: bool,
    dub: bool,
    ocr: bool,
    ocr_mode: String,
    ocr_region: String,
    vertical: String,
    logo_pos: String,
    logo_opacity: u32,
    skill: Option<String>,
    tts: String,
    voice: String,
    voice_profile: String,
    expressive: bool,
    keep_bg: bool,
    fit: bool,
    speakers: u32,
    speaker_voices: Vec<String>,
    voice_fx: String,
    formats: Vec<String>,
    review: bool,
    denoise: bool,
    song: bool,
    bilingual: bool,
    /// "local" (Whisper here) or "api" (the AI account of General settings, ai_engines.py)
    asr_engine: String,
    /// the provider's speech model with the API engine; empty = the provider's default
    asr_model: String,
    /// "local" or "ai" (the AI account translates, ai_engines.py)
    translate_engine: String,
    /// the stored object as read: keys this window does not know are written back untouched
    extra: Map<String, Value>,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            tgt: "vi".into(),
            src: String::new(),
            model: "small".into(),
            text: true,
            sub: true,
            dub: false,
            ocr: false,
            ocr_mode: "erase".into(),
            ocr_region: String::new(),
            vertical: String::new(),
            logo_pos: String::new(),
            logo_opacity: 100,
            skill: None,
            tts: "sapi".into(),
            voice: String::new(),
            voice_profile: String::new(),
            expressive: true,
            keep_bg: true,
            fit: false,
            speakers: 1,
            speaker_voices: Vec::new(),
            voice_fx: String::new(),
            formats: vec!["srt".into()],
            review: false,
            denoise: false,
            song: false,
            bilingual: false,
            asr_engine: "local".into(),
            asr_model: String::new(),
            translate_engine: "local".into(),
            extra: Map::new(),
        }
    }
}

impl VideoSettings {
    pub(crate) fn to_json(&self) -> Value {
        let mut map = self.extra.clone();
        map.insert("tgt".into(), json!(self.tgt));
        map.insert("src".into(), json!(self.src));
        map.insert("model".into(), json!(self.model));
        map.insert("text".into(), json!(self.text));
        map.insert("sub".into(), json!(self.sub));
        map.insert("dub".into(), json!(self.dub));
        map.insert("ocr".into(), json!(self.ocr));
        map.insert("ocr_mode".into(), json!(self.ocr_mode));
        map.insert("ocr_region".into(), json!(self.ocr_region));
        map.insert("vertical".into(), json!(self.vertical));
        map.insert("logo_pos".into(), json!(self.logo_pos));
        map.insert("logo_opacity".into(), json!(self.logo_opacity.to_string()));
        if let Some(sk) = &self.skill {
            map.insert("skill".into(), json!(sk));
        }
        map.insert("tts".into(), json!(self.tts));
        map.insert("voice".into(), json!(self.voice));
        map.insert("voice_profile".into(), json!(self.voice_profile));
        map.insert("expressive".into(), json!(self.expressive));
        map.insert("keep_bg".into(), json!(self.keep_bg));
        map.insert("fit".into(), json!(self.fit));
        map.insert("speakers".into(), json!(self.speakers.to_string()));
        map.insert("speakerVoices".into(), json!(self.speaker_voices));
        map.insert("voice_fx".into(), json!(self.voice_fx));
        map.insert("formats".into(), json!(self.formats));
        map.insert("review".into(), json!(self.review));
        map.insert("denoise".into(), json!(self.denoise));
        map.insert("song".into(), json!(self.song));
        map.insert("bilingual".into(), json!(self.bilingual));
        map.insert("asr_engine".into(), json!(self.asr_engine));
        map.insert("asr_model".into(), json!(self.asr_model));
        map.insert("translate_engine".into(), json!(self.translate_engine));
        Value::Object(map)
    }

    pub(crate) fn from_json(v: &Value) -> Self {
        let mut s = Self::default();
        let Some(obj) = v.as_object() else {
            return s;
        };
        // only the keys this window does not know, so a read-then-written copy compares equal
        let known = Self::default().to_json();
        s.extra = obj.iter().filter(|(k, _)| *k != "skill" && known.get(k.as_str()).is_none()).map(|(k, v)| (k.clone(), v.clone())).collect();
        if let Some(x) = obj.get("tgt").and_then(Value::as_str) {
            if !x.is_empty() {
                s.tgt = x.into();
            }
        }
        if let Some(x) = obj.get("src").and_then(Value::as_str) {
            s.src = x.into();
        }
        if let Some(x) = obj.get("model").and_then(Value::as_str) {
            if MODELS.contains(&x) {
                s.model = x.into();
            }
        }
        if let Some(x) = obj.get("text").and_then(Value::as_bool) {
            s.text = x;
        }
        if let Some(x) = obj.get("sub").and_then(Value::as_bool) {
            s.sub = x;
        }
        if let Some(x) = obj.get("dub").and_then(Value::as_bool) {
            s.dub = x;
        }
        if let Some(x) = obj.get("ocr").and_then(Value::as_bool) {
            s.ocr = x;
        }
        if let Some(x) = obj.get("ocr_mode").and_then(Value::as_str) {
            s.ocr_mode = if x == "box" { "box".into() } else { "erase".into() };
        }
        if let Some(x) = obj.get("ocr_region").and_then(Value::as_str) {
            s.ocr_region = x.into();
        }
        if let Some(x) = obj.get("vertical").and_then(Value::as_str) {
            s.vertical = match x {
                "blur" | "crop" => x.into(),
                _ => String::new(),
            };
        }
        if let Some(x) = obj.get("logo_pos").and_then(Value::as_str) {
            s.logo_pos = match x {
                "tl" | "tr" | "bl" | "br" => x.into(),
                _ => String::new(),
            };
        }
        if let Some(n) = parse_u32_val(obj.get("logo_opacity")) {
            s.logo_opacity = n.clamp(10, 100);
        }
        if let Some(val) = obj.get("skill") {
            if let Some(x) = val.as_str() {
                s.skill = Some(x.into());
            }
        }
        if let Some(x) = obj.get("tts").and_then(Value::as_str) {
            if matches!(x, "sapi" | "piper" | "xtts" | "vieneu" | "vieneu-rust" | "api") {
                s.tts = x.into();
            }
        }
        if let Some(x) = obj.get("voice").and_then(Value::as_str) {
            s.voice = x.into();
        }
        if let Some(x) = obj.get("voice_profile").and_then(Value::as_str) {
            s.voice_profile = x.into();
        }
        if let Some(x) = obj.get("expressive").and_then(Value::as_bool) {
            s.expressive = x;
        }
        if let Some(x) = obj.get("keep_bg").and_then(Value::as_bool) {
            s.keep_bg = x;
        }
        if let Some(x) = obj.get("fit").and_then(Value::as_bool) {
            s.fit = x;
        }
        if let Some(n) = parse_u32_val(obj.get("speakers")) {
            s.speakers = n.clamp(1, 6);
        }
        if let Some(arr) = obj.get("speakerVoices").and_then(Value::as_array) {
            s.speaker_voices = arr.iter().map(|x| x.as_str().unwrap_or_default().to_string()).collect();
        }
        if let Some(x) = obj.get("voice_fx").and_then(Value::as_str) {
            s.voice_fx = x.into();
        }
        if let Some(arr) = obj.get("formats").and_then(Value::as_array) {
            s.formats = arr
                .iter()
                .filter_map(Value::as_str)
                .filter(|f| SUB_FORMATS.contains(f))
                .map(str::to_string)
                .collect();
        }
        if let Some(x) = obj.get("review").and_then(Value::as_bool) {
            s.review = x;
        }
        if let Some(x) = obj.get("denoise").and_then(Value::as_bool) {
            s.denoise = x;
        }
        if let Some(x) = obj.get("song").and_then(Value::as_bool) {
            s.song = x;
        }
        if let Some(x) = obj.get("bilingual").and_then(Value::as_bool) {
            s.bilingual = x;
        }
        if let Some(x) = obj.get("asr_engine").and_then(Value::as_str) {
            if matches!(x, "local" | "api") {
                s.asr_engine = x.into();
            }
        }
        if let Some(x) = obj.get("asr_model").and_then(Value::as_str) {
            s.asr_model = x.into();
        }
        if let Some(x) = obj.get("translate_engine").and_then(Value::as_str) {
            if matches!(x, "local" | "ai") {
                s.translate_engine = x.into();
            }
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SubStyle {
    size: String,
    color: String,
    pos: String,
    box_on: bool,
    box_color: String,
    opacity: u32,
    /// the stored object as read: 2.1 `.ass` keys this window does not edit are written back untouched
    extra: Map<String, Value>,
}

impl Default for SubStyle {
    fn default() -> Self {
        Self {
            size: String::new(),
            color: "#ffffff".into(),
            pos: String::new(),
            box_on: false,
            box_color: "#000000".into(),
            opacity: 60,
            extra: Map::new(),
        }
    }
}

impl SubStyle {
    pub(crate) fn to_json(&self) -> Value {
        let mut map = self.extra.clone();
        map.insert("size".into(), json!(self.size));
        map.insert("color".into(), json!(self.color));
        map.insert("pos".into(), json!(self.pos));
        map.insert("box".into(), json!(self.box_on));
        map.insert("boxColor".into(), json!(self.box_color));
        map.insert("opacity".into(), json!(self.opacity.to_string()));
        Value::Object(map)
    }

    pub(crate) fn from_json(v: &Value) -> Self {
        let mut s = Self::default();
        let Some(obj) = v.as_object() else {
            return s;
        };
        let known = Self::default().to_json();
        s.extra = obj.iter().filter(|(k, _)| known.get(k.as_str()).is_none()).map(|(k, v)| (k.clone(), v.clone())).collect();
        if let Some(x) = obj.get("size") {
            if let Some(st) = x.as_str() {
                s.size = st.into();
            } else if let Some(n) = x.as_u64() {
                s.size = n.to_string();
            }
        }
        if let Some(x) = obj.get("color").and_then(Value::as_str) {
            if !x.is_empty() {
                s.color = x.into();
            }
        }
        if let Some(x) = obj.get("pos").and_then(Value::as_str) {
            s.pos = if x == "top" { "top".into() } else { String::new() };
        }
        if let Some(x) = obj.get("box").and_then(Value::as_bool) {
            s.box_on = x;
        }
        if let Some(x) = obj.get("boxColor").and_then(Value::as_str) {
            if !x.is_empty() {
                s.box_color = x.into();
            }
        }
        if let Some(n) = parse_u32_val(obj.get("opacity")) {
            s.opacity = n.min(100);
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PresetEntry {
    pub(crate) v: VideoSettings,
    pub(crate) style: SubStyle,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CommonSettings {
    pub(crate) accents: bool,
    pub(crate) refine: String,
    pub(crate) rmodel: String,
    pub(crate) rurl: String,
    pub(crate) rkey: String,
    pub(crate) exp: String,
    pub(crate) name: String,
    pub(crate) imp: String,
    pub(crate) gloss: String,
    raw_settings: Map<String, Value>,
}

impl Default for CommonSettings {
    fn default() -> Self {
        Self {
            accents: true,
            refine: String::new(),
            rmodel: String::new(),
            rurl: String::new(),
            rkey: String::new(),
            exp: String::new(),
            name: String::new(),
            imp: String::new(),
            gloss: String::new(),
            raw_settings: Map::new(),
        }
    }
}

/// Characters an instruction may hold — the same limit as `MAX` in lib/skills.js and the server's agent steps.
pub(crate) const SKILL_MAX: usize = 8000;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UserSkill {
    pub(crate) id: String,
    pub(crate) role: String,
    pub(crate) name: String,
    pub(crate) text: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SkillsData {
    pub(crate) mine: Vec<UserSkill>,
    pub(crate) def_subtitle: String,
    /// the default picked for workflow `agent` nodes when their skill is `*` (skills.js: `def.agent`)
    pub(crate) def_agent: String,
}

#[derive(Clone, Debug)]
struct PiperVoice {
    name: String,
    label: String,
}

#[derive(Clone, Debug)]
struct VoiceProfile {
    name: String,
    minutes: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct VoiceFxOption {
    value: String,
    label: String,
    ai_prefix: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BatchStatus {
    sending: Option<String>,
    ok: bool,
    text: String,
}

struct ReviewRowInputs {
    start: Entity<InputState>,
    end: Entity<InputState>,
    text: Entity<InputState>,
    _subs: Vec<Subscription>,
}

struct ReviewRow {
    start: String,
    end: String,
    source: String,
    text: String,
    inputs: Option<ReviewRowInputs>,
}

struct ReviewState {
    job_id: String,
    dub: bool,
    rows: Vec<ReviewRow>,
    loading: bool,
    load_error: Option<String>,
    heard: HashMap<usize, String>,
    render_sending: bool,
    render_job: Option<Value>,
    render_error: Option<String>,
    render_poll_token: u64,
    render_poll_fails: u32,
}

struct Source {
    // Source & form settings
    src_mode: SrcMode,
    upload_files: Vec<PathBuf>,
    local_path: String,
    url: String,
    from: String,
    to: String,
    out_name: String,
    export_dir: String,
    voice_files: Vec<PathBuf>,
    v: VideoSettings,
    style: SubStyle,

    // Inputs
    preset_name_input: Entity<InputState>,
    local_input: Entity<InputState>,
    url_input: Entity<InputState>,
    from_input: Entity<InputState>,
    to_input: Entity<InputState>,
    piper_voice_input: Entity<InputState>,
    asr_model_input: Entity<InputState>,
    sub_size_input: Entity<InputState>,
    sub_color_input: Entity<InputState>,
    sub_bg_color_input: Entity<InputState>,
    export_dir_input: Entity<InputState>,
    out_name_input: Entity<InputState>,
    _subs: Vec<Subscription>,
    inputs_dirty: bool,

    // Run-time estimate (`/api/estimate`): the one whole local file, its length, the query last asked, the answer
    est_file: Option<PathBuf>,
    est_len: Option<f64>,
    est_key: String,
    est_seconds: Option<Option<f64>>,

    // Presets & shared prefs
    presets: BTreeMap<String, PresetEntry>,
    preset_name: String,
    common: CommonSettings,
    skills: SkillsData,
    export_root: String,
    prefs_loaded: bool,
    user_touched_video: bool,
    user_touched_style: bool,
    user_touched_export_dir: bool,

    // Remote metadata
    setup_ready: bool,
    setup_message: String,
    setup_polling: bool,
    piper_voices: Vec<PiperVoice>,
    voice_profiles: Vec<VoiceProfile>,
    voice_fx_options: Vec<VoiceFxOption>,
    changer_loaded: bool,
    has_logo: bool,
    logo_image: Option<Arc<Image>>,
    logo_error: Option<String>,
    logo_uploading: bool,

    // UI transient state
    open: Option<OpenMenu>,
    /// which of the five sheet rows are unfolded (row 1 at start: no source is chosen yet)
    rows_open: [bool; 5],
    /// the row whose field stopped the job; `error` holds the sentence
    bad_row: Option<usize>,
    region_bounds: Rc<Cell<Bounds<Pixels>>>,
    region_drag: Option<(f32, f32)>,
    logo_bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    sub_bg_bar_bounds: Rc<Cell<Bounds<Pixels>>>,

    // Active job & batch
    sending: bool,
    batch: Option<BatchStatus>,
    job: Option<Value>,
    poll_token: u64,
    poll_fails: u32,
    error: Option<String>,

    // Review panel & audio preview
    review: Option<ReviewState>,
    say_sound: Option<Sound>,
    say_token: u64,
    say_cancel: Arc<AtomicBool>,
    say_row: Option<usize>,
    media_ops: Tracker,
    seen: Option<Instant>,
    init_started: bool,
    /// the visit (kit::shown_again) the preferences were read for
    visit: u64,
}

fn parse_u32_val(v: Option<&Value>) -> Option<u32> {
    let v = v?;
    v.as_u64()
        .map(|n| n as u32)
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u32>().ok()))
}

fn format_number(n: f64) -> String {
    if !n.is_finite() {
        return "0".into();
    }
    if (n - n.round()).abs() < 1e-9 {
        format!("{}", n.round() as i64)
    } else {
        let s = format!("{n:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Exact port of `toSec` in `frontend/src/lib/segments.js`.
fn to_sec(t: &str) -> f64 {
    t.trim()
        .split(':')
        .fold(0.0, |sum, part| sum * 60.0 + part.trim().parse::<f64>().unwrap_or(0.0))
}

/// The one whole local file the run-time estimate is about (`f0` in `VideoPage.jsx`, plus the typed path); none when a link, several files or a clip range is set.
fn estimate_target(mode: SrcMode, files: &[PathBuf], local: &str, from: &str, to: &str) -> Option<PathBuf> {
    if !from.trim().is_empty() || !to.trim().is_empty() {
        return None;
    }
    match mode {
        SrcMode::File if files.len() == 1 => Some(files[0].clone()),
        SrcMode::Local if !local.trim().is_empty() => Some(PathBuf::from(local.trim())),
        _ => None,
    }
}

/// `GET /api/estimate?...` from the same fields the job sends (model, dub, tts only when dubbing, ocr).
fn estimate_path(fields: &Map<String, Value>, minutes: f64) -> String {
    let dub = fields.get("dub").and_then(Value::as_bool).unwrap_or(false);
    let ocr = fields.get("ocr").and_then(Value::as_bool).unwrap_or(false);
    let model = fields.get("model").and_then(Value::as_str).unwrap_or("small");
    let tts = if dub { fields.get("tts").and_then(Value::as_str).unwrap_or("") } else { "" };
    format!("/api/estimate?minutes={minutes}&model={}&dub={dub}&tts={}&ocr={ocr}", encode(model), encode(tts))
}

/// Minutes shown in `ESTIMATE_ABOUT`: rounded like the web (`Math.round`), at least 1.
fn estimate_minutes(seconds: f64) -> u64 {
    ((seconds / 60.0).round() as u64).max(1)
}

/// Exact port of `clipRange` in `frontend/src/lib/segments.js`.
fn clip_range(from: &str, to: &str, trial: bool) -> String {
    let f = from.trim();
    let t = to.trim();
    if !trial {
        return if !f.is_empty() || !t.is_empty() { format!("{f}-{t}") } else { String::new() };
    }
    let start = to_sec(f);
    let end = if !t.is_empty() { (start + 30.0).min(to_sec(t)) } else { start + 30.0 };
    format!("{}-{}", format_number(start), format_number(end))
}

/// Splits text near `fraction`, preferring whitespace boundary (or character boundary for CJK),
/// matching `cut` in `frontend/src/lib/segments.js`.
fn cut_text(text: &str, fraction: f64) -> (String, String) {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    if chars.is_empty() {
        return (String::new(), String::new());
    }
    let target_char = ((chars.len() as f64) * fraction.clamp(0.0, 1.0)).round() as usize;
    let target_byte = chars.get(target_char).map(|(i, _)| *i).unwrap_or(text.len());

    let mut spaces = Vec::new();
    let mut in_space = false;
    for &(byte_idx, ch) in &chars {
        if ch.is_whitespace() {
            if !in_space {
                spaces.push(byte_idx);
                in_space = true;
            }
        } else {
            in_space = false;
        }
    }
    let split_at = if let Some(&best) = spaces.iter().min_by_key(|&&pos| pos.abs_diff(target_byte)) {
        best
    } else {
        target_byte
    };
    (text[..split_at].trim().to_string(), text[split_at..].trim().to_string())
}

/// Exact port of `splitRow` in `frontend/src/lib/segments.js`.
fn split_row(rows: &mut Vec<ReviewRow>, idx: usize) {
    if idx >= rows.len() {
        return;
    }
    let start: f64 = rows[idx].start.trim().parse().unwrap_or(0.0);
    let end: f64 = rows[idx].end.trim().parse().unwrap_or(0.0);
    if !(end - start >= 0.4) {
        return;
    }
    let mid = (start + end) / 2.0;
    let frac = (mid - start) / (end - start);
    let (text_a, text_b) = cut_text(&rows[idx].text, frac);
    let (src_a, src_b) = cut_text(&rows[idx].source, frac);
    let orig_start = rows[idx].start.clone();
    let orig_end = rows[idx].end.clone();
    let mid_s = format!("{mid:.2}");
    rows[idx] = ReviewRow { start: orig_start, end: mid_s.clone(), source: src_a, text: text_a, inputs: None };
    rows.insert(idx + 1, ReviewRow { start: mid_s, end: orig_end, source: src_b, text: text_b, inputs: None });
    for row in rows.iter_mut().skip(idx) {
        row.inputs = None;
    }
}

/// Exact port of `mergeRows` in `frontend/src/lib/segments.js`.
fn merge_rows(rows: &mut Vec<ReviewRow>, idx: usize) {
    if idx + 1 >= rows.len() {
        return;
    }
    let next = rows.remove(idx + 1);
    let join = |a: &str, b: &str| match (a.trim().is_empty(), b.trim().is_empty()) {
        (true, true) => String::new(),
        (false, true) => a.to_string(),
        (true, false) => b.to_string(),
        (false, false) => format!("{a} {b}"),
    };
    let cur = &mut rows[idx];
    cur.end = next.end;
    cur.source = join(&cur.source, &next.source);
    cur.text = join(&cur.text, &next.text);
    for row in rows.iter_mut().skip(idx) {
        row.inputs = None;
    }
}

/// Exact port of `wavSeconds` in `frontend/src/lib/segments.js`.
fn wav_seconds(bytes: &[u8]) -> Option<f64> {
    if bytes.len() < 44 {
        return None;
    }
    let byte_rate = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);
    if byte_rate == 0 {
        return None;
    }
    Some((bytes.len().saturating_sub(44)) as f64 / byte_rate as f64)
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

/// Exact port of `namePreview` in `frontend/src/lib/names.js`.
pub(crate) fn name_preview(pattern: &str) -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = sod / 3600;
    let min = (sod % 3600) / 60;
    let sec = sod % 60;
    let date = format!("{year:04}{month:02}{day:02}");
    let time = format!("{hour:02}{min:02}{sec:02}");
    let base = if pattern.is_empty() { "{name}.{lang}" } else { pattern };
    format!(
        "{}.srt",
        base.replace("{name}", "phim")
            .replace("{lang}", "vi")
            .replace("{type}", "srt")
            .replace("{date}", &date)
            .replace("{time}", &time)
            .replace("{job}", "a1b2c3d4e5f6")
    )
}

fn parse_hex_color(hex: &str) -> Option<u32> {
    let h = hex.trim().strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

fn parse_region(s: &str) -> Option<[f32; 4]> {
    let parts: Vec<f32> = s.split(',').filter_map(|p| p.trim().parse::<f32>().ok()).collect();
    if parts.len() == 4 && parts.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0) {
        Some([parts[0], parts[1], parts[2], parts[3]])
    } else {
        None
    }
}

fn detect_logo_image(bytes: Vec<u8>) -> Option<Arc<Image>> {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
    }
    if bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)));
    }
    None
}

pub(crate) fn lang_label(code: &str, cx: &App) -> SharedString {
    if code.is_empty() {
        return AUTO.1.show(cx);
    }
    LANGS.iter().find(|(c, _)| *c == code).map(|(_, name)| name.show(cx)).unwrap_or_else(|| code.to_string().into())
}

/// `cleanSkills` from lib/skills.js: kept are well-formed entries only (one of the three roles, name and text
/// are strings, text not blank), at most 100; id becomes `u-` + its `[\w-]` characters without a leading `u-`,
/// name is cut to 60 and text to `SKILL_MAX` characters. Accepts a plain list or an object holding `mine`.
pub(crate) fn clean_skills(list: &Value) -> Vec<UserSkill> {
    let items: &[Value] = list.as_array().or_else(|| list["mine"].as_array()).map(Vec::as_slice).unwrap_or(&[]);
    items
        .iter()
        .filter_map(|x| {
            let role = x["role"].as_str()?;
            if !matches!(role, "subtitle" | "crawl" | "agent") {
                return None;
            }
            let name = x["name"].as_str()?.to_string();
            let text = x["text"].as_str()?;
            if text.trim().is_empty() {
                return None;
            }
            // `String(x.id || '')` on the web: a number counts, null/0/object does not
            let raw_id = match &x["id"] {
                Value::String(s) => s.clone(),
                Value::Number(n) if n.to_string() != "0" => n.to_string(),
                _ => String::new(),
            };
            let clean: String = raw_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
            let id = format!("u-{}", clean.strip_prefix("u-").unwrap_or(&clean));
            Some(UserSkill { id, role: role.to_string(), name: name.chars().take(60).collect(), text: text.chars().take(SKILL_MAX).collect() })
        })
        .take(100)
        .collect()
}

/// `Date.now().toString(36)` from the web page; `clean_skills` adds the `u-` prefix.
pub(crate) fn now_id() -> String {
    let mut n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    if n == 0 {
        return "0".into();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

pub(crate) fn parse_skills(raw: &str) -> SkillsData {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return SkillsData::default();
    };
    let def_subtitle = val["def"]["subtitle"].as_str().unwrap_or_default().to_string();
    let def_agent = val["def"]["agent"].as_str().unwrap_or_default().to_string();
    SkillsData { mine: clean_skills(&val["mine"]), def_subtitle, def_agent }
}

fn resolve_skill_id<'a>(v: &'a VideoSettings, skills: &'a SkillsData) -> &'a str {
    match v.skill.as_deref() {
        Some(id) => id,
        None => skills.def_subtitle.as_str(),
    }
}

pub(crate) fn resolve_skill_text(v: &VideoSettings, skills: &SkillsData, cx: &App) -> String {
    let id = resolve_skill_id(v, skills);
    if id.is_empty() {
        return String::new();
    }
    if let Some(&(_, _, _, text_code)) = BUILTIN_SKILLS.iter().find(|&&(bid, _, _, _)| bid == id) {
        return tx(cx, text_code).to_string();
    }
    skills.mine.iter().find(|s| s.id == id).map(|s| s.text.clone()).unwrap_or_default()
}

fn skill_label(id: &str, skills: &SkillsData, cx: &App) -> SharedString {
    if id.is_empty() {
        return tx(cx, "NO_SKILL");
    }
    if let Some(&(_, _, name_code, _)) = BUILTIN_SKILLS.iter().find(|&&(bid, _, _, _)| bid == id) {
        return tx(cx, name_code);
    }
    skills
        .mine
        .iter()
        .find(|s| s.id == id)
        .map(|s| SharedString::from(s.name.clone()))
        .unwrap_or_else(|| tx(cx, "NO_SKILL"))
}

fn parse_changer_options(info: &Value) -> Vec<VoiceFxOption> {
    let mut out = Vec::new();
    if let Some(presets) = info["presets"].as_array() {
        for p in presets.iter().skip(1) {
            let Some(name) = p["name"].as_str() else { continue };
            let params = p.get("params").cloned().unwrap_or_else(|| json!({}));
            out.push(VoiceFxOption {
                value: json!({ "params": params }).to_string(),
                label: name.to_string(),
                ai_prefix: false,
            });
        }
    }
    if let Some(voices) = info["voices"].as_array() {
        for name in voices.iter().filter_map(Value::as_str) {
            out.push(VoiceFxOption {
                value: json!({ "ai": name, "params": {} }).to_string(),
                label: name.to_string(),
                ai_prefix: true,
            });
        }
    }
    out
}

pub(crate) fn parse_presets(raw: &str) -> BTreeMap<String, PresetEntry> {
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw) else {
        return BTreeMap::new();
    };
    obj.into_iter()
        .map(|(k, val)| {
            let v = VideoSettings::from_json(&val["v"]);
            let style = SubStyle::from_json(&val["style"]);
            (k, PresetEntry { v, style })
        })
        .collect()
}

fn serialize_presets(presets: &BTreeMap<String, PresetEntry>) -> String {
    let mut obj = Map::new();
    for (k, p) in presets {
        obj.insert(k.clone(), json!({ "v": p.v.to_json(), "style": p.style.to_json() }));
    }
    Value::Object(obj).to_string()
}

pub(crate) fn parse_common_settings(prefs: &Value) -> CommonSettings {
    let mut c = CommonSettings::default();
    if let Some(raw) = prefs["values"]["vt-settings"].as_str() {
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw) {
            if let Some(x) = obj.get("accents").and_then(Value::as_bool) {
                c.accents = x;
            }
            c.refine = obj.get("refine").and_then(Value::as_str).unwrap_or_default().into();
            c.rmodel = obj.get("rmodel").and_then(Value::as_str).unwrap_or_default().into();
            c.rurl = obj.get("rurl").and_then(Value::as_str).unwrap_or_default().into();
            c.exp = obj.get("exp").and_then(Value::as_str).unwrap_or_default().into();
            c.name = obj.get("name").and_then(Value::as_str).unwrap_or_default().into();
            c.imp = obj.get("imp").and_then(Value::as_str).unwrap_or_default().into();
            c.gloss = obj.get("gloss").and_then(Value::as_str).unwrap_or_default().into();
            c.raw_settings = obj;
        }
    }
    if !c.refine.is_empty() {
        let slot = format!("{}|{}", c.refine, c.rurl);
        c.rkey = prefs["keys"][&slot].as_str().unwrap_or_default().into();
    }
    c
}

/// Builds the full field map matching `jobFields(v, style, app)` + `clip` in `VideoPage.jsx` / `videoJob.js`.
/// The AI-engine checks of VideoPage.jsx:90-92 (the server refuses these too, but only after the upload):
/// the row to open and the sentence, or None.
fn ai_check(v: &VideoSettings, refine: &str) -> Option<(usize, &'static str)> {
    if refine.is_empty() && (v.asr_engine == "api" || v.translate_engine == "ai") {
        return Some((2, "AI_ENGINE_NEEDS_PROVIDER"));
    }
    if refine.is_empty() && v.dub && v.tts == "api" {
        return Some((3, "AI_ENGINE_NEEDS_PROVIDER"));
    }
    (v.asr_engine == "api" && v.src.is_empty()).then_some((2, "AI_STT_NEEDS_SOURCE_LANGUAGE"))
}

/// The saved `vt-settings` (this page's old copy when unreadable) with only `exp` set, never the key.
fn with_export_dir(fresh: Option<&str>, old: &Map<String, Value>, dir: &str) -> Map<String, Value> {
    let mut obj = match fresh.and_then(|raw| serde_json::from_str::<Value>(raw).ok()) {
        Some(Value::Object(obj)) => obj,
        _ => old.clone(),
    };
    obj.insert("exp".into(), json!(dir));
    obj.remove("rkey");
    obj
}

/// A cloning engine reads a trained voice (lib/needs.js `isCloneEngine`).
fn is_clone_engine(tts: &str) -> bool {
    matches!(tts, "xtts" | "vieneu" | "vieneu-rust")
}

/// The cloning engine used when none was picked: VieNeu reads Vietnamese once installed, otherwise XTTS (`defaultCloneEngine`).
fn default_clone_engine(tgt: &str, vieneu_installed: bool) -> &'static str {
    if tgt == "vi" && vieneu_installed { "vieneu" } else { "xtts" }
}

fn clone_label(kind: &str, cx: &App) -> SharedString {
    match kind {
        "xtts" => "XTTS".into(),
        "vieneu-rust" => tx(cx, "VIENEU_RUST_ENGINE"),
        _ => tx(cx, "VIENEU_ONNX_ENGINE"),
    }
}

fn vieneu_installed(cx: &mut App) -> bool {
    matches!(need::known(cx), need::Known::List(list) if list.iter().any(|m| m["id"] == "vieneu" && m["installed"].as_bool().unwrap_or(false)))
}

pub(crate) fn build_job_fields(
    v: &VideoSettings,
    style: &SubStyle,
    common: &CommonSettings,
    export_dir: &str,
    out_name: &str,
    skill_text: &str,
    clip: &str,
) -> Map<String, Value> {
    let sub_size = style.size.trim().parse::<i64>().unwrap_or(0);
    let sub_color = if style.color.eq_ignore_ascii_case("#ffffff") { String::new() } else { style.color.trim().to_string() };
    let sub_bg = if style.box_on { style.box_color.trim().to_string() } else { String::new() };
    let sub_bg_opacity = (style.opacity as f64) / 100.0;
    // the rest of the .ass style (videoJob.js `subFields` / `migrateStyle`): kept in `extra` by the web editor
    let ex = &style.extra;
    let ex_str = |k: &str| ex.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let ex_bool = |k: &str| ex.get(k).and_then(Value::as_bool).unwrap_or(false);
    let ex_num = |k: &str, d: f64| match ex.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(d),
        Some(Value::String(t)) => t.trim().parse::<f64>().unwrap_or(d),
        _ => d,
    };
    let aligned = match ex.get("align") {
        Some(Value::Number(n)) => Some(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(t)) if !t.trim().is_empty() => Some(t.trim().parse::<f64>().unwrap_or(f64::NAN)),
        _ => None,
    };
    let sub_align = match aligned {
        Some(a) if a != 0.0 => {
            if a.fract() == 0.0 && (1.0..=9.0).contains(&a) { a as i64 } else { 2 }
        }
        _ => if style.pos == "top" { 8 } else { 2 },
    };
    let sub_top = sub_align >= 7;
    let clamp = |x: f64, lo: f64, hi: f64| x.max(lo).min(hi);
    let num_val = |x: f64| if x.fract() == 0.0 { json!(x as i64) } else { json!(x) };
    let margin_v = match ex.get("marginV") {
        None | Some(Value::Null) => Value::Null,
        Some(v) => {
            let raw = match v {
                Value::Number(n) => n.as_f64(),
                Value::String(t) if t.trim().is_empty() => None,
                Value::String(t) => t.trim().parse::<f64>().ok(),
                _ => None,
            };
            match raw.filter(|x| x.is_finite()) {
                Some(x) => num_val(clamp(x.round(), 0.0, 35.0)),
                None => Value::Null,
            }
        }
    };

    let tts = if !v.voice_profile.is_empty() && !is_clone_engine(&v.tts) { "xtts" } else { v.tts.as_str() };
    let voice = if !v.voice_profile.is_empty() { v.voice_profile.as_str() } else { v.voice.as_str() };
    let formats = if v.formats.is_empty() { "srt".to_string() } else { v.formats.join(",") };
    let speakers = v.speakers.clamp(1, 6);
    let speaker_voices = if speakers > 1 {
        v.speaker_voices
            .iter()
            .take(speakers as usize)
            .enumerate()
            .filter_map(|(i, val)| (!val.is_empty()).then(|| format!("{}={val}", i + 1)))
            .collect::<Vec<_>>()
            .join(",")
    } else {
        String::new()
    };

    let final_export_name = if !out_name.trim().is_empty() { out_name.trim() } else { common.name.as_str() };

    let mut m = Map::new();
    m.insert("tgt".into(), json!(v.tgt));
    m.insert("src".into(), json!(v.src));
    m.insert("model".into(), json!(v.model));
    m.insert("ocr_mode".into(), json!(v.ocr_mode));
    m.insert("ocr_region".into(), json!(if v.ocr { v.ocr_region.as_str() } else { "" }));
    m.insert("vertical".into(), json!(v.vertical));
    m.insert("logo_pos".into(), json!(v.logo_pos));
    m.insert("logo_opacity".into(), json!((v.logo_opacity as f64) / 100.0));
    m.insert("sub".into(), json!(v.sub));
    m.insert("dub".into(), json!(v.dub));
    m.insert("ocr".into(), json!(v.ocr));
    m.insert("keep_bg".into(), json!(v.keep_bg));
    m.insert("expressive".into(), json!(v.expressive));
    m.insert("tts".into(), json!(tts));
    m.insert("voice".into(), json!(voice));
    m.insert("formats".into(), json!(formats));
    m.insert("bilingual".into(), json!(v.bilingual));
    m.insert("denoise".into(), json!(v.denoise));
    m.insert("song".into(), json!(v.song));
    m.insert("translate_engine".into(), json!(v.translate_engine));
    m.insert("asr_engine".into(), json!(v.asr_engine));
    // empty: the provider's own default (videoJob.js:29)
    m.insert("asr_model".into(), json!(if v.asr_engine == "api" { v.asr_model.trim() } else { "" }));
    m.insert("review".into(), json!(v.review));
    m.insert("speakers".into(), json!(speakers));
    m.insert("voice_fx".into(), json!(if v.dub { v.voice_fx.as_str() } else { "" }));
    m.insert("speaker_voices".into(), json!(speaker_voices));
    m.insert("sub_size".into(), json!(sub_size));
    m.insert("sub_color".into(), json!(sub_color));
    m.insert("sub_top".into(), json!(sub_top));
    m.insert("sub_align".into(), json!(sub_align));
    m.insert("sub_font".into(), json!(ex_str("font")));
    m.insert("sub_margin_v".into(), margin_v);
    m.insert("sub_bold".into(), json!(ex_bool("bold")));
    m.insert("sub_italic".into(), json!(ex_bool("italic")));
    m.insert("sub_outline".into(), num_val(clamp(ex_num("outline", 2.0), 0.0, 6.0)));
    m.insert("sub_outline_color".into(), json!(ex_str("outlineColor")));
    m.insert("sub_shadow".into(), num_val(clamp(ex_num("shadow", 1.0), 0.0, 6.0)));
    m.insert("sub_spacing".into(), num_val(clamp(ex_num("spacing", 0.0), 0.0, 10.0)));
    m.insert("sub_effect".into(), json!(ex_str("effect")));
    m.insert("sub_highlight_color".into(), json!(ex_str("hiColor")));
    m.insert("sub_bg".into(), json!(sub_bg));
    m.insert("sub_bg_opacity".into(), json!(sub_bg_opacity));
    m.insert("fit_dub".into(), json!(v.fit));
    m.insert("accents".into(), json!(common.accents));
    m.insert("refine".into(), json!(common.refine));
    m.insert("refine_model".into(), json!(common.rmodel));
    m.insert("refine_url".into(), json!(common.rurl));
    m.insert("refine_key".into(), json!(common.rkey));
    m.insert("export_dir".into(), json!(export_dir.trim()));
    m.insert("export_name".into(), json!(final_export_name));
    m.insert("glossary".into(), json!(common.gloss));
    m.insert("clip".into(), json!(clip));
    if !skill_text.is_empty() && !common.refine.is_empty() {
        m.insert("agents".into(), json!(serde_json::to_string(&[skill_text]).unwrap_or_default()));
    }
    m
}

fn fields_to_form(map: &Map<String, Value>) -> Vec<(String, String)> {
    map.iter()
        .filter_map(|(k, v)| match v {
            Value::Null => None,
            Value::Bool(b) => Some((k.clone(), b.to_string())),
            Value::Number(n) => Some((k.clone(), n.to_string())),
            Value::String(s) => Some((k.clone(), s.clone())),
            other => Some((k.clone(), other.to_string())),
        })
        .collect()
}

fn build_url_body(mut map: Map<String, Value>, url: &str) -> Value {
    map.insert("url".into(), json!(url.trim()));
    if map.get("src").and_then(Value::as_str).is_some_and(str::is_empty) {
        map.insert("src".into(), Value::Null);
    }
    if map.get("voice").and_then(Value::as_str).is_some_and(str::is_empty) {
        map.insert("voice".into(), Value::Null);
    }
    Value::Object(map)
}

fn job_step_summary(job: &Value, cx: &App) -> String {
    let step = from_server(
        cx,
        job["stepCode"].as_str(),
        job["stepArgs"].as_array().map(Vec::as_slice),
        job["step"].as_str().unwrap_or_default(),
    );
    let pct = job["percent"].as_f64();
    let step_secs = job["stepSeconds"].as_f64().unwrap_or(0.0);
    let mut parts = Vec::new();
    if !step.is_empty() {
        parts.push(step.to_string());
    }
    if let Some(p) = pct {
        parts.push(format!("{}%", p.round() as i64));
        if p >= 5.0 && p < 100.0 && step_secs > 0.0 {
            let left = step_secs * (100.0 - p) / p;
            let eta = if left < 60.0 {
                let s = left.round().max(1.0) as u64;
                tx_with(cx, "ABOUT_SECONDS_LEFT", &[&s.to_string()])
            } else {
                let m = (left / 60.0).round().max(1.0) as u64;
                tx_with(cx, "ABOUT_MINUTES_LEFT", &[&m.to_string()])
            };
            parts.push(eta.to_string());
        }
    }
    if parts.is_empty() {
        match text(job, "status").as_ref() {
            "queued" => tx(cx, "WAITING").to_string(),
            "running" => tx(cx, "RUNNING").to_string(),
            "done" => tx(cx, "DONE_2").to_string(),
            "error" => tx(cx, "ERROR_2").to_string(),
            other => other.to_string(),
        }
    } else {
        parts.join(" · ")
    }
}

fn job_error_text(job: &Value, cx: &App) -> Option<String> {
    let msg = from_server(
        cx,
        job["errorCode"].as_str(),
        job["errorArgs"].as_array().map(Vec::as_slice),
        job["error"].as_str().unwrap_or_default(),
    );
    (!msg.is_empty()).then(|| msg.to_string())
}

/// Fills an i18n code with its arguments; `tx_with` in the page, a stand-in in tests.
type Words<'a> = &'a dyn Fn(&str, &[&str]) -> String;

/// The one-line summaries of the five sheet rows, from the values themselves (the `sums` of VideoPage.jsx).
fn sum_clip(from: &str, to: &str, t: Words) -> String {
    let (f, e) = (from.trim(), to.trim());
    if f.is_empty() && e.is_empty() {
        return t("SHEET_WHOLE_VIDEO", &[]);
    }
    let end = if e.is_empty() { t("SHEET_TO_END", &[]) } else { e.to_string() };
    t("SHEET_CLIP", &[if f.is_empty() { "0:00" } else { f }, &end])
}

fn sum_source(mode: SrcMode, files: &[PathBuf], url: &str, local: &str, t: Words) -> String {
    match mode {
        SrcMode::File if files.len() > 1 => t("SHEET_N_FILES", &[&files.len().to_string()]),
        SrcMode::File => files
            .first()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| t("SHEET_NO_FILE_YET", &[])),
        SrcMode::Link if url.trim().is_empty() => t("SHEET_NO_LINK_YET", &[]),
        SrcMode::Link => url.trim().to_string(),
        SrcMode::Local if local.trim().is_empty() => t("SHEET_NO_PATH_YET", &[]),
        SrcMode::Local => local.trim().to_string(),
    }
}

fn sum_lang(src_label: &str, tgt_label: &str, v: &VideoSettings, t: Words) -> String {
    let mut out = t("SHEET_LANG_SUM", &[src_label, tgt_label, &v.model]);
    if v.denoise {
        out = format!("{out}, {}", t("SHEET_DENOISE", &[]));
    }
    if v.song {
        out = format!("{out}, {}", t("SHEET_SONG", &[]));
    }
    out
}

fn sum_features(v: &VideoSettings, t: Words) -> String {
    let on: Vec<String> = [(v.text, "TRANSLATE_TEXT_SRT"), (v.sub, "BURN_TEXT_ONTO_VIDEO"), (v.dub, "DUBBING"), (v.ocr, "TRANSLATE_ON_VIDEO_TEXT")]
        .into_iter()
        .filter(|(picked, _)| *picked)
        .map(|(_, code)| t(code, &[]))
        .collect();
    if on.is_empty() { t("CHOOSE_AT_LEAST_ONE_FEATURE", &[]) } else { on.join(", ") }
}

fn sum_output(v: &VideoSettings, out_name: &str, t: Words) -> String {
    let frame = match v.vertical.as_str() {
        "blur" => "VERTICAL_9_16_FULL_PICTURE_BLURRED",
        "crop" => "VERTICAL_9_16_CROP_CENTER",
        _ => "KEEP_THE_ORIGINAL_FRAME",
    };
    let spot = match v.logo_pos.as_str() {
        "tl" => Some("TOP_LEFT_CORNER"),
        "tr" => Some("TOP_RIGHT_CORNER"),
        "bl" => Some("BOTTOM_LEFT_CORNER"),
        "br" => Some("BOTTOM_RIGHT_CORNER"),
        _ => None,
    };
    let mut parts = vec![t(frame, &[])];
    parts.extend(spot.map(|code| format!("Logo: {}", t(code, &[]))));
    if !out_name.trim().is_empty() {
        parts.push(out_name.trim().to_string());
    }
    parts.join(", ")
}

fn sum_subs(v: &VideoSettings, t: Words) -> String {
    let mut parts = Vec::new();
    if !v.formats.is_empty() {
        parts.push(v.formats.iter().map(|f| format!(".{f}")).collect::<Vec<_>>().join(", "));
    }
    if v.bilingual {
        parts.push(t("SHEET_BILINGUAL", &[]));
    }
    parts.push(t(if v.review { "SHEET_REVIEW_ON" } else { "SHEET_REVIEW_OFF" }, &[]));
    parts.join(", ")
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Source>| {
        cx.on_app_quit(|page: &mut Source, cx| {
            page.stop_say(cx);
            let ops = page.media_ops.clone();
            cx.background_spawn(async move {
                ops.wait(Duration::from_secs(2));
            })
        })
        .detach();

        let preset_name_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "PRESET_NAME")));
        let local_input = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Videos\phim.mp4"));
        let url_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "HTTPS_LINK_VIDEO_FILE_VIDEO_PAGE")));
        let from_input = cx.new(|cx| InputState::new(window, cx).placeholder("0:00"));
        let to_input = cx.new(|cx| InputState::new(window, cx).placeholder("2:30"));
        let piper_voice_input = cx.new(|cx| InputState::new(window, cx).placeholder("vi_VN-vais1000-medium"));
        let asr_model_input = cx.new(|cx| InputState::new(window, cx).placeholder("whisper-1"));
        let sub_size_input = cx.new(|cx| InputState::new(window, cx).placeholder("16"));
        let sub_color_input = cx.new(|cx| InputState::new(window, cx).default_value("#ffffff"));
        let sub_bg_color_input = cx.new(|cx| InputState::new(window, cx).default_value("#000000"));
        let export_dir_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "E_G_MOVIE_1_D_TRANSLATE")));
        let out_name_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "FROM_THE_ORIGINAL_FILE_NAME")));

        let subs = vec![
            cx.subscribe(&preset_name_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 40);
                    page.preset_name = kept;
                    page.inputs_dirty |= was_cut;
                    cx.notify();
                }
            }),
            cx.subscribe(&local_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.local_path = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&url_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.url = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&from_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.from = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&to_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.to = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&piper_voice_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.v.voice = input.read(cx).value().to_string();
                    page.save_last(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&asr_model_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 80);
                    page.v.asr_model = kept;
                    page.inputs_dirty |= was_cut;
                    page.save_last(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&sub_size_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.style.size = input.read(cx).value().to_string();
                    page.save_style(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&sub_color_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.style.color = input.read(cx).value().to_string();
                    page.save_style(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&sub_bg_color_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.style.box_color = input.read(cx).value().to_string();
                    page.save_style(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&export_dir_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.export_dir = input.read(cx).value().to_string();
                    page.user_touched_export_dir = true;
                    page.save_export_dir(cx);
                    cx.notify();
                }
            }),
            cx.subscribe(&out_name_input, |page: &mut Source, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 150);
                    page.out_name = kept;
                    page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                    cx.notify();
                }
            }),
        ];

        Source {
            est_file: None,
            est_len: None,
            est_key: String::new(),
            est_seconds: None,
            src_mode: SrcMode::Local,
            upload_files: Vec::new(),
            local_path: String::new(),
            url: String::new(),
            from: String::new(),
            to: String::new(),
            out_name: String::new(),
            export_dir: String::new(),
            voice_files: Vec::new(),
            v: VideoSettings::default(),
            style: SubStyle::default(),

            preset_name_input,
            local_input,
            url_input,
            from_input,
            to_input,
            piper_voice_input,
            asr_model_input,
            sub_size_input,
            sub_color_input,
            sub_bg_color_input,
            export_dir_input,
            out_name_input,
            _subs: subs,
            inputs_dirty: false,

            presets: BTreeMap::new(),
            preset_name: String::new(),
            common: CommonSettings::default(),
            skills: SkillsData::default(),
            export_root: String::new(),
            prefs_loaded: false,
            user_touched_video: false,
            user_touched_style: false,
            user_touched_export_dir: false,

            setup_ready: true,
            setup_message: String::new(),
            setup_polling: false,
            piper_voices: Vec::new(),
            voice_profiles: Vec::new(),
            voice_fx_options: Vec::new(),
            changer_loaded: false,
            has_logo: false,
            logo_image: None,
            logo_error: None,
            logo_uploading: false,

            open: None,
            rows_open: match kit::shot("rows") {
                Some(open) => std::array::from_fn(|i| open.contains(char::from(b'1' + i as u8))), // screenshots only
                None => [true, false, false, false, false],
            },
            bad_row: None,
            region_bounds: Rc::new(Cell::new(Bounds::default())),
            region_drag: None,
            logo_bar_bounds: Rc::new(Cell::new(Bounds::default())),
            sub_bg_bar_bounds: Rc::new(Cell::new(Bounds::default())),

            sending: false,
            batch: None,
            job: None,
            poll_token: 0,
            poll_fails: 0,
            error: None,

            review: None,
            say_sound: None,
            say_token: 0,
            say_cancel: Arc::new(AtomicBool::new(false)),
            say_row: None,
            media_ops: Tracker::default(),
            seen: None,
            init_started: false,
            visit: 0,
        }
    })
    .into()
}

impl Source {
    fn start_init(&mut self, cx: &mut Context<Self>) {
        if self.init_started {
            return;
        }
        self.init_started = true;
        self.load_prefs(cx);
        self.load_config(cx);
        self.load_voices(cx);
        self.load_logo(cx);
        self.start_setup_poll(cx);
    }

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            let Ok(prefs) = answer else { return };
            page.prefs_loaded = true;
            page.common = parse_common_settings(&prefs);
            if !page.user_touched_export_dir {
                page.export_dir = page.common.exp.clone();
            }
            if let Some(raw) = prefs["values"]["vt-presets"].as_str() {
                page.presets = parse_presets(raw);
            }
            if let Some(raw) = prefs["values"]["vt-skills"].as_str() {
                page.skills = parse_skills(raw);
            }
            if !page.user_touched_video {
                if let Some(raw) = prefs["values"]["vt-video"].as_str() {
                    if let Ok(val) = serde_json::from_str::<Value>(raw) {
                        page.v = VideoSettings::from_json(&val);
                    }
                }
            }
            if !page.user_touched_style {
                if let Some(raw) = prefs["values"]["vt-style"].as_str() {
                    if let Ok(val) = serde_json::from_str::<Value>(raw) {
                        page.style = SubStyle::from_json(&val);
                    }
                }
            }
            page.ensure_speaker_voices();
            page.inputs_dirty = true;
            if page.v.dub {
                page.load_changer_info(cx);
            }
        });
    }

    /// Called from render: probes the file's length once per file and asks the server once per distinct query.
    fn sync_estimate(&mut self, cx: &mut Context<Self>) {
        let target = estimate_target(self.src_mode, &self.upload_files, &self.local_path, &self.from, &self.to);
        if target != self.est_file {
            self.est_file = target.clone();
            self.est_len = None;
            self.est_key.clear();
            self.est_seconds = None;
            if let Some(file) = target {
                cx.spawn(async move |this, cx| {
                    let probe = file.clone();
                    let len = cx
                        .background_spawn(async move {
                            let exe = media::ffmpeg_path().ok()?;
                            probe.is_file().then(|| media::probe_duration(&exe, &probe)).flatten()
                        })
                        .await;
                    this.update(cx, |page, cx| {
                        if page.est_file.as_ref() == Some(&file) {
                            page.est_len = len;
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
        let Some(len) = self.est_len else { return };
        let skill_text = resolve_skill_text(&self.v, &self.skills, cx);
        let fields = build_job_fields(&self.v, &self.style, &self.common, &self.export_dir, &self.out_name, &skill_text, "");
        let key = estimate_path(&fields, len / 60.0);
        if key != self.est_key {
            self.est_key = key.clone();
            self.est_seconds = None;
            request(cx, Method::Get, key.clone(), move |page, answer, _| {
                if let (true, Ok(a)) = (page.est_key == key, answer) {
                    page.est_seconds = Some(a["seconds"].as_f64());
                }
            });
        }
    }

    fn load_config(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/config", |page, answer, _| {
            if let Ok(cfg) = answer {
                page.export_root = cfg["exportRoot"].as_str().unwrap_or_default().to_string();
            }
        });
    }

    fn load_voices(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/library/installed", |page, answer, _| {
            if let Ok(val) = answer {
                page.piper_voices = val
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| {
                        let name = v["name"].as_str().filter(|s| !s.is_empty())?.to_string();
                        let label = v["label"].as_str().unwrap_or_default().to_string();
                        Some(PiperVoice { name, label })
                    })
                    .collect();
                page.ensure_speaker_voices();
            }
        });
        request(cx, Method::Get, "/api/voices", |page, answer, _| {
            if let Ok(val) = answer {
                page.voice_profiles = val
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| {
                        let name = p["name"].as_str().filter(|s| !s.is_empty())?.to_string();
                        let minutes = match &p["minutes"] {
                            Value::Number(n) => n.to_string(),
                            Value::String(s) => s.clone(),
                            _ => "0".into(),
                        };
                        Some(VoiceProfile { name, minutes })
                    })
                    .collect();
            }
        });
    }

    fn load_changer_info(&mut self, cx: &mut Context<Self>) {
        if self.changer_loaded {
            return;
        }
        self.changer_loaded = true;
        request(cx, Method::Get, "/api/changer/info", |page, answer, _| {
            if let Ok(info) = answer {
                if !info["missing"].as_bool().unwrap_or(false) {
                    page.voice_fx_options = parse_changer_options(&info);
                }
            } else {
                page.changer_loaded = false;
            }
        });
    }

    fn load_logo(&mut self, cx: &mut Context<Self>) {
        request_bytes(cx, "/api/logo", |page, answer, _| match answer {
            Ok(bytes) if !bytes.is_empty() => {
                page.has_logo = true;
                page.logo_image = detect_logo_image(bytes);
            }
            Ok(_) => {
                page.has_logo = false;
                page.logo_image = None;
            }
            Err(_) => {}
        });
    }

    fn start_setup_poll(&mut self, cx: &mut Context<Self>) {
        if self.setup_polling {
            return;
        }
        self.setup_polling = true;
        self.check_setup(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let keep = this.update(cx, |page, cx| {
                if !page.setup_polling {
                    return false;
                }
                page.check_setup(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn check_setup(&mut self, cx: &mut Context<Self>) {
        kit::poll(cx, "/api/setup", |page, answer, cx| {
            let Ok(s) = answer else { return };
            let state = s["state"].as_str().unwrap_or_default();
            let ready = state == "ready";
            let msg = from_server(
                cx,
                s["messageCode"].as_str(),
                s["messageArgs"].as_array().map(Vec::as_slice),
                s["message"].as_str().unwrap_or_default(),
            );
            page.setup_ready = ready;
            page.setup_message = if ready {
                String::new()
            } else if state == "error" {
                format!("{} {msg}", tx(cx, "INSTALLATION_ERROR"))
            } else {
                msg.to_string()
            };
            if ready || state != "installing" {
                page.setup_polling = false;
            }
        });
    }

    fn save_pref(&self, key: &str, value: String, cx: &mut Context<Self>) {
        if !self.prefs_loaded {
            return;
        }
        request(cx, Method::Put(json!({ "values": { key: value } })), "/api/prefs", |_, _, _| {});
    }

    fn save_last(&mut self, cx: &mut Context<Self>) {
        self.user_touched_video = true;
        self.save_pref("vt-video", self.v.to_json().to_string(), cx);
    }

    fn save_style(&mut self, cx: &mut Context<Self>) {
        self.user_touched_style = true;
        self.save_pref("vt-style", self.style.to_json().to_string(), cx);
    }

    fn save_presets(&self, cx: &mut Context<Self>) {
        self.save_pref("vt-presets", serialize_presets(&self.presets), cx);
    }

    fn save_export_dir(&mut self, cx: &mut Context<Self>) {
        if !self.prefs_loaded {
            return;
        }
        self.common.exp = self.export_dir.trim().to_string();
        // only the export folder changes: the rest of `vt-settings` is read fresh, as Settings or the web saved it
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            let Ok(prefs) = answer else { return };
            let obj = with_export_dir(prefs["values"]["vt-settings"].as_str(), &page.common.raw_settings, page.export_dir.trim());
            page.common.raw_settings = obj.clone();
            page.save_pref("vt-settings", Value::Object(obj).to_string(), cx);
        });
    }

    fn ensure_speaker_voices(&mut self) {
        let n = self.v.speakers.clamp(1, 6) as usize;
        if n < 2 {
            return;
        }
        while self.v.speaker_voices.len() < n {
            let i = self.v.speaker_voices.len();
            let default_voice = if !self.piper_voices.is_empty() {
                format!("piper:{}", self.piper_voices[i % self.piper_voices.len()].name)
            } else {
                "sapi".into()
            };
            self.v.speaker_voices.push(default_voice);
        }
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.inputs_dirty {
            return;
        }
        self.inputs_dirty = false;
        let sync = |entity: &Entity<InputState>, desired: &str, window: &mut Window, cx: &mut Context<Self>| {
            if entity.read(cx).value().as_ref() != desired {
                entity.update(cx, |s, cx| s.set_value(desired.to_string(), window, cx));
            }
        };
        sync(&self.preset_name_input, &self.preset_name, window, cx);
        sync(&self.local_input, &self.local_path, window, cx);
        sync(&self.url_input, &self.url, window, cx);
        sync(&self.from_input, &self.from, window, cx);
        sync(&self.to_input, &self.to, window, cx);
        sync(&self.piper_voice_input, &self.v.voice, window, cx);
        sync(&self.asr_model_input, &self.v.asr_model, window, cx);
        sync(&self.sub_size_input, &self.style.size, window, cx);
        sync(&self.sub_color_input, &self.style.color, window, cx);
        sync(&self.sub_bg_color_input, &self.style.box_color, window, cx);
        sync(&self.export_dir_input, &self.export_dir, window, cx);
        sync(&self.out_name_input, &self.out_name, window, cx);
    }

    fn sync_review_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row_count) = self.review.as_ref().map(|r| r.rows.len()) else {
            return;
        };
        for idx in 0..row_count {
            if self.review.as_ref().is_some_and(|r| r.rows[idx].inputs.is_some()) {
                continue;
            }
            let (start_val, end_val, text_val) = {
                let r = &self.review.as_ref().unwrap().rows[idx];
                (r.start.clone(), r.end.clone(), r.text.clone())
            };
            let start_in = cx.new(|cx| InputState::new(window, cx).default_value(start_val));
            let end_in = cx.new(|cx| InputState::new(window, cx).default_value(end_val));
            let text_in = cx.new(|cx| InputState::new(window, cx).default_value(text_val));
            let subs = vec![
                cx.subscribe(&start_in, move |page: &mut Source, input, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        if let Some(row) = page.review.as_mut().and_then(|r| r.rows.get_mut(idx)) {
                            row.start = input.read(cx).value().to_string();
                        }
                    }
                }),
                cx.subscribe(&end_in, move |page: &mut Source, input, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        if let Some(row) = page.review.as_mut().and_then(|r| r.rows.get_mut(idx)) {
                            row.end = input.read(cx).value().to_string();
                        }
                    }
                }),
                cx.subscribe(&text_in, move |page: &mut Source, input, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        if let Some(row) = page.review.as_mut().and_then(|r| r.rows.get_mut(idx)) {
                            row.text = input.read(cx).value().to_string();
                            cx.notify();
                        }
                    }
                }),
            ];
            if let Some(row) = self.review.as_mut().and_then(|r| r.rows.get_mut(idx)) {
                row.inputs = Some(ReviewRowInputs { start: start_in, end: end_in, text: text_in, _subs: subs });
            }
        }
    }

    fn job_live(&self) -> bool {
        self.job
            .as_ref()
            .map(|j| matches!(text(j, "status").as_ref(), "queued" | "running"))
            .unwrap_or(false)
    }

    fn busy(&self) -> bool {
        self.sending || self.job_live() || self.batch.as_ref().is_some_and(|b| b.sending.is_some())
    }

    fn render_busy(&self) -> bool {
        self.review.as_ref().is_some_and(|r| {
            r.render_sending
                || r.render_job
                    .as_ref()
                    .is_some_and(|j| matches!(text(j, "status").as_ref(), "queued" | "running"))
        })
    }

    fn apply_job(&mut self, job: Value, cx: &mut Context<Self>) {
        let status = text(&job, "status");
        if status == "error" {
            self.error = job_error_text(&job, cx).or_else(|| Some(tx(cx, "ERROR_2").to_string()));
        } else {
            self.error = None;
        }
        let load_review = status == "done"
            && job["files"]["json"].as_str().is_some_and(|n| n.ends_with(".segments.json"))
            && self.review.as_ref().is_none_or(|r| r.job_id != text(&job, "id").as_ref());
        let job_id = text(&job, "id").to_string();
        let json_name = job["files"]["json"].as_str().unwrap_or_default().to_string();
        let dub = job["dub"].as_bool().unwrap_or(false);
        self.job = Some(job);
        if load_review && !job_id.is_empty() && !json_name.is_empty() {
            self.open_review(job_id, json_name, dub, cx);
        }
    }

    fn open_review(&mut self, job_id: String, json_name: String, dub: bool, cx: &mut Context<Self>) {
        self.stop_say(cx);
        self.review = Some(ReviewState {
            job_id: job_id.clone(),
            dub,
            rows: Vec::new(),
            loading: true,
            load_error: None,
            heard: HashMap::new(),
            render_sending: false,
            render_job: None,
            render_error: None,
            render_poll_token: 0,
            render_poll_fails: 0,
        });
        let path = format!("/api/jobs/{}/files/{}", encode(&job_id), encode(&json_name));
        let expected_id = job_id;
        request(cx, Method::Get, path, move |page, answer, _| {
            let Some(review) = page.review.as_mut().filter(|r| r.job_id == expected_id) else {
                return;
            };
            review.loading = false;
            match answer {
                Ok(data) => {
                    review.rows = data["segments"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|seg| ReviewRow {
                            start: format!("{:.2}", seg["start"].as_f64().unwrap_or(0.0)),
                            end: format!("{:.2}", seg["end"].as_f64().unwrap_or(0.0)),
                            source: seg["source"].as_str().unwrap_or_default().to_string(),
                            text: seg["text"].as_str().unwrap_or_default().to_string(),
                            inputs: None,
                        })
                        .collect();
                    review.load_error = None;
                }
                Err(e) => review.load_error = Some(e),
            }
        });
    }

    fn pick_local_video(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.local_path = path.to_string_lossy().into_owned();
                        page.inputs_dirty = true;
                        page.error = None;
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    fn pick_upload_files(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if !paths.is_empty() {
                    this.update(cx, |page, cx| {
                        page.upload_files = paths;
                        page.error = None;
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    fn pick_voice_files(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if !paths.is_empty() {
                    this.update(cx, |page, cx| {
                        page.voice_files = paths;
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    fn pick_logo_file(&mut self, cx: &mut Context<Self>) {
        if self.logo_uploading {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.logo_uploading = true;
                        page.logo_error = None;
                        cx.notify();
                        request(cx, Method::Multipart(Vec::new(), vec![("file".into(), path)]), "/api/logo", |page, answer, cx| {
                            page.logo_uploading = false;
                            match answer {
                                Ok(_) => {
                                    page.logo_error = None;
                                    page.load_logo(cx);
                                }
                                Err(e) => page.logo_error = Some(e),
                            }
                        });
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.logo_error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    fn pick_export_folder(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.export_dir = path.to_string_lossy().into_owned();
                        page.user_touched_export_dir = true;
                        page.inputs_dirty = true;
                        page.save_export_dir(cx);
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    fn submit(&mut self, trial: bool, cx: &mut Context<Self>) {
        if !self.setup_ready || self.busy() {
            return;
        }
        self.batch = None;
        self.open = None;
        self.bad_row = None;

        if !self.v.text && !self.v.sub && !self.v.dub && !self.v.ocr && self.v.vertical.is_empty() {
            return self.invalid(3, "CHOOSE_AT_LEAST_ONE_FEATURE", cx);
        }
        // the server refuses these too (JobsController), but only after the upload (VideoPage.jsx:90-92)
        if let Some((row, code)) = ai_check(&self.v, &self.common.refine) {
            return self.invalid(row, code, cx);
        }

        let clip = clip_range(&self.from, &self.to, trial);
        let skill_text = resolve_skill_text(&self.v, &self.skills, cx);
        let base_map = build_job_fields(&self.v, &self.style, &self.common, &self.export_dir, &self.out_name, &skill_text, &clip);

        match self.src_mode {
            SrcMode::Link => {
                if self.url.trim().is_empty() {
                    return self.invalid(1, "PASTE_VIDEO_LINK", cx);
                }
                let body = build_url_body(base_map, &self.url);
                self.begin_job_request(Method::Post(body), "/api/jobs/url", cx);
            }
            SrcMode::Local => {
                let local = self.local_path.trim().to_string();
                if local.is_empty() {
                    return self.invalid(1, "CHOOSE_A_VIDEO_FILE", cx);
                }
                let mut fields = fields_to_form(&base_map);
                fields.push(("local_path".into(), local));
                let method = if self.voice_files.is_empty() {
                    Method::Form(fields)
                } else {
                    let files: Vec<_> = self.voice_files.iter().map(|p| ("voice_files".into(), p.clone())).collect();
                    Method::Multipart(fields, files)
                };
                self.begin_job_request(method, "/api/jobs", cx);
            }
            SrcMode::File => {
                if self.upload_files.is_empty() {
                    return self.invalid(1, "CHOOSE_A_VIDEO_FILE", cx);
                }
                let fields = fields_to_form(&base_map);
                if self.upload_files.len() == 1 {
                    let mut files = vec![("file".into(), self.upload_files[0].clone())];
                    files.extend(self.voice_files.iter().map(|p| ("voice_files".into(), p.clone())));
                    self.begin_job_request(Method::Multipart(fields, files), "/api/jobs", cx);
                    return;
                }
                if self.v.review {
                    return self.invalid(5, "EDIT_BEFORE_EXPORT_WORKS_ONLY_ONE", cx);
                }
                self.error = None;
                self.job = None;
                self.review = None;
                self.stop_say(cx);
                self.poll_token += 1;
                let queue = self.upload_files.clone();
                let voice_files = self.voice_files.clone();
                self.send_batch_item(0, queue, fields, voice_files, Vec::new(), cx);
            }
        }
    }

    /// A validation error unfolds the row (1-5) that holds the bad field and shows the sentence there.
    fn invalid(&mut self, row: usize, code: &str, cx: &mut Context<Self>) {
        self.error = Some(tx(cx, code).to_string());
        self.bad_row = Some(row);
        self.rows_open[row - 1] = true;
        cx.notify();
    }

    fn send_batch_item(
        &mut self,
        idx: usize,
        queue: Vec<PathBuf>,
        fields: Vec<(String, String)>,
        voice_files: Vec<PathBuf>,
        mut bad: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let total = queue.len();
        if idx >= total {
            let ok_count = total.saturating_sub(bad.len());
            let joined = bad.join(" | ");
            let msg = tx_with(cx, "QUEUED_FILES", &[&ok_count.to_string(), &total.to_string(), &joined]).to_string();
            self.batch = Some(BatchStatus { sending: None, ok: bad.is_empty(), text: msg });
            cx.notify();
            return;
        }
        let path = queue[idx].clone();
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.batch = Some(BatchStatus {
            sending: Some(tx_with(cx, "SENDING_2", &[&(idx + 1).to_string(), &total.to_string(), &file_name]).to_string()),
            ok: false,
            text: String::new(),
        });
        cx.notify();

        let mut files = vec![("file".into(), path)];
        files.extend(voice_files.iter().map(|p| ("voice_files".into(), p.clone())));
        let next_fields = fields.clone();
        request(cx, Method::Multipart(fields, files), "/api/jobs", move |page, answer, cx| {
            if let Err(e) = answer {
                bad.push(format!("{file_name}: {e}"));
            }
            page.send_batch_item(idx + 1, queue, next_fields, voice_files, bad, cx);
        });
    }

    fn begin_job_request(&mut self, method: Method, path: &'static str, cx: &mut Context<Self>) {
        self.sending = true;
        self.error = None;
        self.job = None;
        self.review = None;
        self.stop_say(cx);
        self.poll_token += 1;
        self.poll_fails = 0;
        cx.notify();

        request(cx, method, path, |page, answer, cx| {
            page.sending = false;
            match answer {
                Ok(job) => {
                    let id = text(&job, "id").to_string();
                    page.apply_job(job, cx);
                    if !id.is_empty() && page.job_live() {
                        page.watch_job(id, cx);
                    }
                }
                Err(e) => page.error = Some(e),
            }
        });
    }

    fn watch_job(&mut self, id: String, cx: &mut Context<Self>) {
        self.poll_token += 1;
        let token = self.poll_token;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                if page.poll_token != token || !page.job_live() {
                    return false;
                }
                let job_path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, job_path, move |page, answer, cx| {
                    if page.poll_token != token {
                        return;
                    }
                    match answer {
                        Ok(job) => {
                            page.poll_fails = 0;
                            page.apply_job(job, cx);
                        }
                        Err(e) => {
                            page.error = Some(e);
                            page.poll_fails += 1;
                            if page.poll_fails >= POLL_FAILS {
                                page.poll_token += 1;
                                page.job = None; // no one updates it any more: the buttons must not lock forever
                            }
                        }
                    }
                });
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn cancel_job(&mut self, id: String, cx: &mut Context<Self>) {
        let token = self.poll_token;
        let path = format!("/api/jobs/{}", encode(&id));
        request(cx, Method::Delete, format!("{path}?cancel=true"), move |page, answer, cx| {
            if let Err(e) = answer {
                page.error = Some(e);
                return;
            }
            request(cx, Method::Get, path, move |page, answer, cx| {
                if page.poll_token != token {
                    return;
                }
                match answer {
                    Ok(job) => page.apply_job(job, cx),
                    Err(e) => page.error = Some(e),
                }
            });
        });
    }

    fn submit_review_render(&mut self, cx: &mut Context<Self>) {
        if self.render_busy() {
            return;
        }
        let Some(review) = self.review.as_mut() else {
            return;
        };
        let job_id = review.job_id.clone();
        let segments: Vec<Value> = review
            .rows
            .iter()
            .map(|r| {
                let start: f64 = r.start.trim().parse().unwrap_or(0.0);
                let end: f64 = r.end.trim().parse().unwrap_or(0.0);
                json!({ "start": start, "end": end, "source": r.source, "text": r.text })
            })
            .collect();
        review.render_sending = true;
        review.render_error = None;
        review.render_job = None;
        review.render_poll_token += 1;
        review.render_poll_fails = 0;
        let expected_id = job_id.clone();
        cx.notify();

        let path = format!("/api/jobs/{}/render", encode(&job_id));
        request(cx, Method::Post(json!({ "segments": segments })), path, move |page, answer, cx| {
            let Some(review) = page.review.as_mut().filter(|r| r.job_id == expected_id) else {
                return;
            };
            review.render_sending = false;
            match answer {
                Ok(job) => {
                    let render_id = text(&job, "id").to_string();
                    let status = text(&job, "status");
                    if status == "error" {
                        review.render_error = job_error_text(&job, cx).or_else(|| Some(tx(cx, "ERROR_2").to_string()));
                    }
                    let live = status == "queued" || status == "running";
                    review.render_job = Some(job);
                    if live && !render_id.is_empty() {
                        page.watch_render_job(expected_id, render_id, cx);
                    }
                }
                Err(e) => review.render_error = Some(e),
            }
        });
    }

    fn watch_render_job(&mut self, review_job_id: String, render_id: String, cx: &mut Context<Self>) {
        let Some(review) = self.review.as_mut().filter(|r| r.job_id == review_job_id) else {
            return;
        };
        review.render_poll_token += 1;
        let token = review.render_poll_token;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                let Some(review) = page.review.as_ref().filter(|r| r.job_id == review_job_id) else {
                    return false;
                };
                let live = review
                    .render_job
                    .as_ref()
                    .is_some_and(|j| matches!(text(j, "status").as_ref(), "queued" | "running"));
                if review.render_poll_token != token || !live {
                    return false;
                }
                let path = format!("/api/jobs/{}", encode(&render_id));
                let rj = review_job_id.clone();
                kit::poll(cx, path, move |page, answer, cx| {
                    let Some(review) = page.review.as_mut().filter(|r| r.job_id == rj) else {
                        return;
                    };
                    if review.render_poll_token != token {
                        return;
                    }
                    match answer {
                        Ok(job) => {
                            review.render_poll_fails = 0;
                            if text(&job, "status") == "error" {
                                review.render_error = job_error_text(&job, cx).or_else(|| Some(tx(cx, "ERROR_2").to_string()));
                            } else {
                                review.render_error = None;
                            }
                            review.render_job = Some(job);
                        }
                        Err(e) => {
                            review.render_error = Some(e);
                            review.render_poll_fails += 1;
                            if review.render_poll_fails >= POLL_FAILS {
                                review.render_poll_token += 1;
                                review.render_job = None; // same: Render must not stay locked
                            }
                        }
                    }
                });
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn cancel_render_job(&mut self, review_job_id: String, render_id: String, cx: &mut Context<Self>) {
        let Some(token) = self.review.as_ref().filter(|r| r.job_id == review_job_id).map(|r| r.render_poll_token) else {
            return;
        };
        let path = format!("/api/jobs/{}", encode(&render_id));
        request(cx, Method::Delete, format!("{path}?cancel=true"), move |page, answer, cx| {
            if let Err(e) = answer {
                if let Some(r) = page.review.as_mut().filter(|r| r.job_id == review_job_id) {
                    r.render_error = Some(e);
                }
                return;
            }
            request(cx, Method::Get, path, move |page, answer, cx| {
                let Some(review) = page.review.as_mut().filter(|r| r.job_id == review_job_id) else {
                    return;
                };
                if review.render_poll_token != token {
                    return;
                }
                match answer {
                    Ok(job) => {
                        if text(&job, "status") == "error" {
                            review.render_error = job_error_text(&job, cx);
                        }
                        review.render_job = Some(job);
                    }
                    Err(e) => review.render_error = Some(e),
                }
            });
        });
    }

    fn drop_sound_in_background(&self, sound: Sound, cx: &mut Context<Self>) {
        let guard = self.media_ops.start();
        cx.background_spawn(async move {
            let _guard = guard;
            drop(sound);
        })
        .detach();
    }

    fn stop_say(&mut self, cx: &mut Context<Self>) {
        self.say_token = self.say_token.wrapping_add(1);
        self.say_cancel.store(true, Relaxed);
        self.say_row = None;
        if let Some(sound) = self.say_sound.take() {
            self.drop_sound_in_background(sound, cx);
        }
    }

    fn say_review_line(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.say_row == Some(idx) {
            self.stop_say(cx);
            cx.notify();
            return;
        }
        let Some((job_id, line_text, slot)) = self.review.as_ref().and_then(|r| {
            let row = r.rows.get(idx)?;
            let start: f64 = row.start.trim().parse().unwrap_or(0.0);
            let end: f64 = row.end.trim().parse().unwrap_or(0.0);
            Some((r.job_id.clone(), row.text.clone(), (end - start).max(0.0)))
        }) else {
            return;
        };
        if line_text.trim().is_empty() {
            return;
        }
        self.stop_say(cx);
        self.seen = Some(Instant::now());
        self.say_row = Some(idx);
        let token = self.say_token;
        let cancel = Arc::new(AtomicBool::new(false));
        self.say_cancel = cancel.clone();
        if let Some(review) = self.review.as_mut() {
            review.heard.insert(idx, tx(cx, "READING").to_string());
        }
        self.watch_say(token, cx);
        cx.notify();

        let path = format!("/api/jobs/{}/say", encode(&job_id));
        let expected_id = job_id;
        request_post_bytes(cx, json!({ "text": line_text }), path, move |page, answer, cx| {
            if page.say_token != token {
                return;
            }
            let bytes = match answer {
                Ok(b) => b,
                Err((_, msg)) => {
                    page.say_token = page.say_token.wrapping_add(1);
                    page.say_row = None;
                    if let Some(r) = page.review.as_mut().filter(|r| r.job_id == expected_id) {
                        r.heard.insert(idx, msg);
                    }
                    return;
                }
            };
            if let Some(secs) = wav_seconds(&bytes) {
                let fast = if slot > 0.0 && secs > slot * 1.3 {
                    format!(" {}", tx(cx, "LONG_WILL_BE_READ_FAST"))
                } else {
                    String::new()
                };
                if let Some(r) = page.review.as_mut().filter(|r| r.job_id == expected_id) {
                    r.heard.insert(idx, format!("{secs:.1}s / {slot:.1}s{fast}"));
                }
            }
            let guard = page.media_ops.start();
            let cancel_bg = cancel.clone();
            cx.spawn(async move |this, cx| {
                let opened: Result<Option<Sound>, String> = cx
                    .background_spawn(async move {
                        let _guard = guard;
                        if cancel_bg.load(Relaxed) {
                            return Ok(None);
                        }
                        let exe = media::ffmpeg_path()?;
                        let sound = Sound::play_bytes_cancelable(&exe, bytes, &cancel_bg)?;
                        if cancel_bg.load(Relaxed) {
                            drop(sound);
                            return Ok(None);
                        }
                        Ok(Some(sound))
                    })
                    .await;
                let mut opened = Some(opened);
                let updated = this.update(cx, |page, cx| {
                    let Some(opened) = opened.take() else { return };
                    if page.say_token != token {
                        if let Ok(Some(sound)) = opened {
                            page.drop_sound_in_background(sound, cx);
                        }
                        return;
                    }
                    match opened {
                        Ok(Some(sound)) => page.say_sound = Some(sound),
                        Ok(None) => page.say_row = None,
                        Err(e) => {
                            page.say_token = page.say_token.wrapping_add(1);
                            page.say_row = None;
                            if !e.is_empty() {
                                if let Some(r) = page.review.as_mut().filter(|r| r.job_id == expected_id) {
                                    r.heard.insert(idx, tx(cx, &e).to_string());
                                }
                            }
                        }
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    if let Some(Ok(Some(sound))) = opened.take() {
                        let _ = cx.background_spawn(async move { drop(sound) }).await;
                    }
                }
            })
            .detach();
        });
    }

    fn watch_say(&mut self, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let keep = this.update(cx, |page, cx| {
                if page.say_token != token {
                    return false;
                }
                let hidden = page.seen.is_none_or(|t| t.elapsed() > HIDDEN_PREVIEW);
                let done = page.say_sound.as_ref().is_some_and(Sound::finished);
                if done || hidden {
                    page.stop_say(cx);
                    cx.notify();
                    return false;
                }
                cx.notify();
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn apply_region_drag(&mut self, pos: gpui::Point<Pixels>) {
        let Some((x0, y0)) = self.region_drag else {
            return;
        };
        let bounds = self.region_bounds.get();
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return;
        }
        let x1 = ((pos.x - bounds.origin.x) / bounds.size.width).clamp(0.0, 1.0);
        let y1 = ((pos.y - bounds.origin.y) / bounds.size.height).clamp(0.0, 1.0);
        let w = (x1 - x0).abs();
        let h = (y1 - y0).abs();
        if w > 0.02 && h > 0.02 {
            self.v.ocr_region = format!("{:.3},{:.3},{:.3},{:.3}", x0.min(x1), y0.min(y1), w, h);
        }
    }

    fn card(&self, cx: &App, title: Option<SharedString>) -> gpui::Div {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .when_some(title, |d, t| d.child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(t)))
    }

    /// The inside of a sheet row: the controls only, the row draws the frame and the title.
    fn body() -> gpui::Div {
        div().flex().flex_col().gap_2()
    }

    /// One row of the job sheet: a header with number, title and the summary (or the error), the controls below when unfolded.
    fn sheet_row(&self, n: usize, title: &str, sum: String, body: Option<AnyElement>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted_bg, muted, danger, panel) = (theme.muted, theme.muted_foreground, theme.danger, theme.secondary);
        let open = self.rows_open[n - 1];
        let error = self.error.clone().filter(|_| self.bad_row == Some(n));
        let line = if error.is_some() { danger } else { theme.border };
        let title = tx(cx, title);
        let header = div()
            .id(SharedString::from(format!("vrow-{n}")))
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .cursor_pointer()
            .child(
                div()
                    .size(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(muted_bg)
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(n.to_string()),
            )
            .child(div().flex_none().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(if error.is_some() { danger } else { muted })
                    .child(error.clone().unwrap_or(sum)),
            )
            .child(div().flex_none().text_color(muted).child(if open { "\u{25be}" } else { "\u{25b8}" }))
            .on_click(cx.listener(move |page, _, _, cx| {
                page.rows_open[n - 1] = !page.rows_open[n - 1];
                cx.notify();
            }));
        div()
            .flex()
            .flex_col()
            .rounded_md()
            .bg(panel)
            .border_1()
            .border_color(line)
            .child(header)
            .children(body.filter(|_| open).map(|b| {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_3()
                    .pb_3()
                    .children(error.map(|e| div().text_sm().text_color(danger).child(e)))
                    .child(b)
            }))
    }

    fn chip(id: SharedString, label: SharedString, on: bool, cx: &App) -> gpui::Stateful<gpui::Div> {
        let theme = cx.theme();
        div()
            .id(id)
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(if on { theme.primary } else { theme.border })
            .cursor_pointer()
            .text_sm()
            .when(on, |d| d.bg(theme.muted).text_color(theme.primary))
            .child(label)
    }

    fn preset_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent) = (theme.border, theme.muted, theme.primary);
        let active_key = self.presets.contains_key(&self.preset_name).then(|| self.preset_name.clone());
        let trigger_label: SharedString = active_key.clone().map(Into::into).unwrap_or_else(|| "— preset —".into());
        let can_save = !self.preset_name.trim().is_empty();
        let can_delete = active_key.is_some();
        let open = self.open == Some(OpenMenu::Preset);

        let dropdown = open.then(|| {
            let mut items = Vec::new();
            items.push(
                div()
                    .id("preset-item-none")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(active_key.is_none(), |d| d.bg(picked).text_color(accent))
                    .child("— preset —")
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.preset_name.clear();
                        page.inputs_dirty = true;
                        page.open = None;
                        cx.notify();
                    })),
            );
            for key in self.presets.keys() {
                let k = key.clone();
                let on = active_key.as_deref() == Some(k.as_str());
                items.push(
                    div()
                        .id(SharedString::from(format!("preset-item-{k}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(SharedString::from(k.clone()))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            if let Some(p) = page.presets.get(&k).cloned() {
                                page.preset_name = k.clone();
                                page.v = p.v;
                                page.style = p.style;
                                page.ensure_speaker_voices();
                                page.inputs_dirty = true;
                                page.open = None;
                                page.save_last(cx);
                                page.save_style(cx);
                                if page.v.dub {
                                    page.load_changer_info(cx);
                                }
                                cx.notify();
                            }
                        })),
                );
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(items)
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(Self::chip("preset-pick".into(), trigger_label, open, cx).on_click(cx.listener(|page, _, _, cx| {
                        page.open = if page.open == Some(OpenMenu::Preset) { None } else { Some(OpenMenu::Preset) };
                        cx.notify();
                    })))
                    .child(div().w(px(200.)).child(Input::new(&self.preset_name_input).small()))
                    .child(
                        Button::new("preset-save")
                            .label(tx(cx, "SAVE"))
                            .disabled(!can_save)
                            .on_click(cx.listener(|page, _, _, cx| {
                                let key = page.preset_name.trim().to_string();
                                if key.is_empty() {
                                    return;
                                }
                                page.presets.insert(key.clone(), PresetEntry { v: page.v.clone(), style: page.style.clone() });
                                page.preset_name = key;
                                page.inputs_dirty = true;
                                page.save_presets(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("preset-delete")
                            .label(tx(cx, "DELETE"))
                            .disabled(!can_delete)
                            .on_click(cx.listener(|page, _, _, cx| {
                                if page.presets.remove(&page.preset_name).is_some() {
                                    page.preset_name.clear();
                                    page.inputs_dirty = true;
                                    page.save_presets(cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("preset-default")
                            .label(tx(cx, "DEFAULT_2"))
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.v = VideoSettings::default();
                                page.preset_name.clear();
                                page.inputs_dirty = true;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    ),
            )
            .children(dropdown)
    }

    fn source_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let seg_btns: Vec<_> = [
            (SrcMode::File, "src-mode-file", "UPLOAD_FILE"),
            (SrcMode::Link, "src-mode-link", "PASTE_LINK"),
            (SrcMode::Local, "src-mode-local", "FILE_ON_THIS_MACHINE"),
        ]
        .into_iter()
        .map(|(mode, id, code)| {
            Self::chip(id.into(), tx(cx, code), self.src_mode == mode, cx).on_click(cx.listener(move |page, _, _, cx| {
                page.src_mode = mode;
                page.error = None;
                cx.notify();
            }))
        })
        .collect();

        let mode_body = match self.src_mode {
            SrcMode::File => {
                let summary: SharedString = if self.upload_files.is_empty() {
                    tx(cx, "CHOOSE_A_VIDEO_FILE")
                } else {
                    self.upload_files
                        .iter()
                        .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()))
                        .collect::<Vec<_>>()
                        .join(", ")
                        .into()
                };
                let empty = self.upload_files.is_empty();
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("src-pick-upload")
                                    .label(tx(cx, "CHOOSE"))
                                    .on_click(cx.listener(|page, _, _, cx| page.pick_upload_files(cx))),
                            )
                            .when(!empty, |d| {
                                d.child(
                                    Button::new("src-clear-upload")
                                        .label(tx(cx, "CLOSE"))
                                        .on_click(cx.listener(|page, _, _, cx| {
                                            page.upload_files.clear();
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(div().flex_1().min_w_0().text_sm().when(empty, |d| d.text_color(muted)).child(summary)),
                    )
                    .child(div().text_xs().text_color(muted).child(tx(cx, "CHOOSE_SEVERAL_FILES_BATCH_PROCESS_SAME")))
                    .into_any_element()
            }
            SrcMode::Link => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(Input::new(&self.url_input).small().w_full())
                .child(div().text_xs().text_color(muted).child(tx(cx, "SERVER_DOWNLOADS_THEN_TRANSLATES_DIRECT_FILES")))
                .into_any_element(),
            SrcMode::Local => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(Input::new(&self.local_input).small().w_full()))
                        .child(
                            Button::new("src-pick-local")
                                .label(tx(cx, "CHOOSE"))
                                .on_click(cx.listener(|page, _, _, cx| page.pick_local_video(cx))),
                        ),
                )
                .child(div().text_xs().text_color(muted).child(tx(cx, "USE_FILE_MACHINE_DIRECTLY_NO_RE")))
                .into_any_element(),
        };

        Self::body()
            .child(div().flex().flex_wrap().gap_2().children(seg_btns))
            .child(mode_body)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .pt_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(160.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, "FROM_EMPTY_START_OF_VIDEO")))
                            .child(Input::new(&self.from_input).small().w_full()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(160.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, "TO_EMPTY_END_OF_VIDEO")))
                            .child(Input::new(&self.to_input).small().w_full()),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(tx_with(cx, "SECONDS_MINUTES_SECONDS_PREVIEW_30_SECONDS", &[".trich"])))
    }

    fn language_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.muted, theme.primary, theme.muted_foreground);

        let tgt_open = self.open == Some(OpenMenu::TargetLang);
        let src_open = self.open == Some(OpenMenu::SourceLang);

        let lang_panel = match self.open {
            Some(OpenMenu::TargetLang) | Some(OpenMenu::SourceLang) => {
                let is_src = src_open;
                let current = if is_src { self.v.src.as_str() } else { self.v.tgt.as_str() };
                let prefix = if is_src { "src" } else { "tgt" };
                let items: Vec<_> = if is_src {
                    std::iter::once(&AUTO).chain(LANGS.iter()).collect()
                } else {
                    LANGS.iter().collect()
                };
                let btns: Vec<_> = items
                    .into_iter()
                    .map(|&(code, label)| {
                        let on = code == current;
                        div()
                            .id(SharedString::from(format!("lang-{prefix}-{code}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_sm()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(label.show(cx))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                if is_src {
                                    page.v.src = code.into();
                                } else {
                                    page.v.tgt = code.into();
                                }
                                page.open = None;
                                page.save_last(cx);
                                cx.notify();
                            }))
                    })
                    .collect();
                Some(div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(btns))
            }
            _ => None,
        };

        let models: Vec<_> = MODELS
            .iter()
            .map(|&m| {
                Self::chip(SharedString::from(format!("model-{m}")), m.into(), self.v.model == m, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.model = m.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let engines: Vec<_> = [("local", "ASR_ENGINE_LOCAL"), ("api", "ASR_ENGINE_API")]
            .into_iter()
            .map(|(k, code)| {
                Self::chip(SharedString::from(format!("asr-{k}")), tx(cx, code), self.v.asr_engine == k, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.asr_engine = k.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();
        let mt_engines: Vec<_> = [("local", "TRANSLATE_ENGINE_LOCAL"), ("ai", "TRANSLATE_ENGINE_AI")]
            .into_iter()
            .map(|(k, code)| {
                Self::chip(SharedString::from(format!("mt-{k}")), tx(cx, code), self.v.translate_engine == k, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.translate_engine = k.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();
        // what leaves the machine and where (AiEngine.jsx AiSends)
        let ai_sends = |what: &str, cx: &App| match self.common.refine.as_str() {
            "" => tx_with(cx, "AI_ENGINE_PICK_PROVIDER", &[&tx(cx, "SY_TRANSLATION")]),
            refine => {
                let name = PROVIDERS.iter().find(|(p, _)| *p == refine).map(|(_, l)| tx(cx, l).to_string()).unwrap_or_else(|| refine.to_string());
                let to = if self.common.rurl.is_empty() { name } else { format!("{name} · {}", self.common.rurl) };
                tx_with(cx, "AI_ENGINE_SENDS", &[&tx(cx, what), &to])
            }
        };
        let (asr_sends, mt_sends) = (ai_sends("AI_SENDS_AUDIO", cx), ai_sends("AI_SENDS_SUBTITLE_TEXT", cx));

        Self::body()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().text_color(muted).child(tx(cx, "TRANSLATE_TO")))
                            .child(
                                Self::chip("pick-tgt-lang".into(), lang_label(&self.v.tgt, cx), tgt_open, cx).on_click(cx.listener(
                                    |page, _, _, cx| {
                                        page.open = if page.open == Some(OpenMenu::TargetLang) { None } else { Some(OpenMenu::TargetLang) };
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().text_color(muted).child(tx(cx, "SOURCE_LANGUAGE")))
                            .child(
                                Self::chip("pick-src-lang".into(), lang_label(&self.v.src, cx), src_open, cx).on_click(cx.listener(
                                    |page, _, _, cx| {
                                        page.open = if page.open == Some(OpenMenu::SourceLang) { None } else { Some(OpenMenu::SourceLang) };
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .children(lang_panel)
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(div().text_sm().text_color(muted).child(tx(cx, "SPEECH_RECOGNITION_MODEL")))
                    .children(models),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(div().text_sm().text_color(muted).child(tx(cx, "SPEECH_RECOGNITION_ENGINE")))
                    .children(engines),
            )
            .when(self.v.asr_engine == "api", |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(tx(cx, "ASR_API_MODEL")))
                        .child(div().w(px(220.)).child(Input::new(&self.asr_model_input).small().w_full())),
                )
                .child(div().text_xs().text_color(muted).child(asr_sends))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(div().text_sm().text_color(muted).child(tx(cx, "TRANSLATE_ENGINE")))
                    .children(mt_engines),
            )
            .when(self.v.translate_engine == "ai", |d| {
                d.child(div().text_xs().text_color(muted).child(mt_sends)).child(div().text_xs().text_color(muted).child(tx(cx, "AI_TRANSLATE_REPLACES_REFINE")))
            })
            .child(
                Checkbox::new("opt-denoise")
                    .checked(self.v.denoise)
                    .label(tx(cx, "REDUCE_NOISE_BEFORE_RECOGNITION"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.v.denoise = *on;
                        page.save_last(cx);
                        cx.notify();
                    })),
            )
            .child(
                Checkbox::new("opt-song")
                    .checked(self.v.song)
                    .label(tx(cx, "SONG_SKIP_SPEECH_FILTER"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.v.song = *on;
                        page.save_last(cx);
                        cx.notify();
                    })),
            )
    }

    fn features_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, bg) = (theme.border, theme.muted, theme.primary, theme.muted_foreground, theme.background);

        let cur_skill_id = resolve_skill_id(&self.v, &self.skills).to_string();
        let skill_open = self.open == Some(OpenMenu::Skill);

        let skill_panel = skill_open.then(|| {
            let mut rows: Vec<AnyElement> = Vec::new();
            rows.push(
                div()
                    .id("skill-opt-none")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(cur_skill_id.is_empty(), |d| d.bg(picked).text_color(accent))
                    .child(tx(cx, "NO_SKILL"))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.v.skill = Some(String::new());
                        page.open = None;
                        page.save_last(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            for &(role_key, role_code) in ROLE_ORDER {
                let mut group_items = Vec::new();
                for &(bid, brole, name_code, _) in BUILTIN_SKILLS {
                    if brole == role_key {
                        let on = cur_skill_id == bid;
                        group_items.push(
                            div()
                                .id(SharedString::from(format!("skill-opt-{bid}")))
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .text_sm()
                                .when(on, |d| d.bg(picked).text_color(accent))
                                .child(tx(cx, name_code))
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    page.v.skill = Some(bid.into());
                                    page.open = None;
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        );
                    }
                }
                for u in self.skills.mine.iter().filter(|u| u.role == role_key) {
                    let uid = u.id.clone();
                    let on = cur_skill_id == uid;
                    group_items.push(
                        div()
                            .id(SharedString::from(format!("skill-opt-{uid}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_sm()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(SharedString::from(u.name.clone()))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.v.skill = Some(uid.clone());
                                page.open = None;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    );
                }
                if !group_items.is_empty() {
                    rows.push(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, role_code)))
                            .child(div().flex().flex_wrap().gap_1().children(group_items))
                            .into_any_element(),
                    );
                }
            }
            div().flex().flex_col().gap_2().p_2().rounded_md().border_1().border_color(line).children(rows)
        });

        let ocr_section = self.v.ocr.then(|| {
            let region_bounds = self.region_bounds.clone();
            let rect = parse_region(&self.v.ocr_region);
            let region_canvas = div()
                .id("ocr-region-box")
                .relative()
                .w(px(REGION_W))
                .h(px(REGION_H))
                .rounded_md()
                .bg(bg)
                .border_1()
                .border_color(line)
                .overflow_hidden()
                .cursor_pointer()
                .child(canvas(move |b, _, _| region_bounds.set(b), |_, _, _, _| {}).absolute().inset_0().size_full())
                .when_some(rect, |d, [x, y, w, h]| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(x * REGION_W))
                            .top(px(y * REGION_H))
                            .w(px(w * REGION_W))
                            .h(px(h * REGION_H))
                            .border_2()
                            .border_color(accent)
                            .bg(accent.opacity(0.2)),
                    )
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|page, ev: &MouseDownEvent, _, cx| {
                        let b = page.region_bounds.get();
                        if b.size.width > px(0.) && b.size.height > px(0.) {
                            let x = ((ev.position.x - b.origin.x) / b.size.width).clamp(0.0, 1.0);
                            let y = ((ev.position.y - b.origin.y) / b.size.height).clamp(0.0, 1.0);
                            page.region_drag = Some((x, y));
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_move(cx.listener(|page, ev: &MouseMoveEvent, _, cx| {
                    if ev.dragging() && page.region_drag.is_some() {
                        page.apply_region_drag(ev.position);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|page, ev: &MouseUpEvent, _, cx| {
                        if page.region_drag.is_some() {
                            page.apply_region_drag(ev.position);
                            page.region_drag = None;
                            page.save_last(cx);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|page, ev: &MouseUpEvent, _, cx| {
                        if page.region_drag.is_some() {
                            page.apply_region_drag(ev.position);
                            page.region_drag = None;
                            page.save_last(cx);
                            cx.notify();
                        }
                    }),
                );

            div()
                .flex()
                .flex_col()
                .gap_2()
                .pt_2()
                .child(div().text_xs().text_color(muted).child(tx(cx, "ON_VIDEO_TEXT_REPLACEMENT_STYLE")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            Self::chip("ocr-mode-erase".into(), tx(cx, "REMOVE_OLD_TEXT_AND_REWRITE"), self.v.ocr_mode == "erase", cx)
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.v.ocr_mode = "erase".into();
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Self::chip("ocr-mode-box".into(), tx(cx, "COVER_ORIGINAL_TEXT_OVERLAY_BOX"), self.v.ocr_mode == "box", cx)
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.v.ocr_mode = "box".into();
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        ),
                )
                .child(div().text_xs().text_color(muted).child(tx(cx, "TEXT_AREA_TRANSLATE_DRAG_FRAME_NONE")))
                .child(region_canvas)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("ocr-region-bottom")
                                .label(tx(cx, "LOWER_THIRD_SUBTITLES"))
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.v.ocr_region = "0,0.667,1,0.333".into();
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("ocr-region-whole")
                                .label(tx(cx, "WHOLE_FRAME"))
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.v.ocr_region.clear();
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        )
                        .when(!self.v.ocr_region.is_empty(), |d| {
                            d.child(div().text_xs().text_color(muted).child(self.v.ocr_region.clone()))
                        }),
                )
        });

        Self::body()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        Checkbox::new("feat-text")
                            .checked(self.v.text)
                            .label(tx(cx, "TRANSLATE_TEXT_SRT"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.text = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("feat-sub")
                            .checked(self.v.sub)
                            .label(tx(cx, "BURN_TEXT_ONTO_VIDEO"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.sub = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("feat-dub")
                            .checked(self.v.dub)
                            .label(tx(cx, "DUBBING"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.dub = *on;
                                if page.v.dub {
                                    page.load_changer_info(cx);
                                }
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("feat-ocr")
                            .checked(self.v.ocr)
                            .label(tx(cx, "TRANSLATE_ON_VIDEO_TEXT"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.ocr = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pt_2()
                    .child(div().text_xs().text_color(muted).child(tx(cx, "SKILL_AI_SUBTITLE_POLISHING_NEEDS_EXTERNAL")))
                    .child(
                        div().flex().child(
                            Self::chip("pick-skill".into(), skill_label(&cur_skill_id, &self.skills, cx), skill_open, cx).on_click(
                                cx.listener(|page, _, _, cx| {
                                    page.open = if page.open == Some(OpenMenu::Skill) { None } else { Some(OpenMenu::Skill) };
                                    cx.notify();
                                }),
                            ),
                        ),
                    )
                    .children(skill_panel),
            )
            .children(self.v.ocr.then(|| need::note("ocr", cx)).flatten())
            .children(ocr_section)
    }

    fn dub_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let no_music = need::missing("separate", cx);
        let music_note = need::note("separate", cx);
        let (xtts_note, vieneu_note, vieneu_rust_note) = (need::note("xtts", cx), need::note("vieneu", cx), need::note("vieneu-rust", cx));
        let first_clone = default_clone_engine(&self.v.tgt, vieneu_installed(cx));
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.muted, theme.primary, theme.muted_foreground);

        let engines: [(&str, SharedString); 5] = [
            ("sapi", tx(cx, "WINDOWS_VOICE_SAPI")),
            ("piper", "Piper (import model .onnx)".into()),
            ("xtts", tx(cx, "XTTS_VOICE_CLONING_NO_VIETNAMESE")),
            ("vieneu", tx(cx, "VIENEU_ONNX_ENGINE")),
            ("vieneu-rust", tx(cx, "VIENEU_RUST_ENGINE")),
        ];
        let engine_chips: Vec<_> = engines
            .into_iter()
            .map(|(code, label)| {
                Self::chip(SharedString::from(format!("dub-tts-{code}")), label, self.v.tts == code, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.tts = code.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let piper_open = self.open == Some(OpenMenu::PiperVoice);
        let piper_panel = (piper_open && !self.piper_voices.is_empty()).then(|| {
            let items: Vec<_> = self
                .piper_voices
                .iter()
                .map(|pv| {
                    let name = pv.name.clone();
                    let text_label: SharedString = if pv.label.is_empty() || pv.label == pv.name {
                        pv.name.clone().into()
                    } else {
                        format!("{} ({})", pv.name, pv.label).into()
                    };
                    let on = self.v.voice == name;
                    div()
                        .id(SharedString::from(format!("dub-piper-opt-{name}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(text_label)
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.v.voice = name.clone();
                            page.inputs_dirty = true;
                            page.open = None;
                            page.save_last(cx);
                            cx.notify();
                        }))
                })
                .collect();
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(items)
        });

        let voice_files_summary: SharedString = if self.voice_files.is_empty() {
            tx(cx, "NONE")
        } else {
            self.voice_files
                .iter()
                .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()))
                .collect::<Vec<_>>()
                .join(", ")
                .into()
        };

        let profile_open = self.open == Some(OpenMenu::VoiceProfile);
        let profile_label: SharedString = if self.v.voice_profile.is_empty() {
            tx(cx, "NONE")
        } else {
            self.voice_profiles
                .iter()
                .find(|p| p.name == self.v.voice_profile)
                .map(|p| tx_with(cx, "MIN", &[&p.name, &p.minutes]))
                .unwrap_or_else(|| SharedString::from(self.v.voice_profile.clone()))
        };
        let profile_panel = profile_open.then(|| {
            let mut items = Vec::new();
            items.push(
                div()
                    .id("dub-prof-none")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(self.v.voice_profile.is_empty(), |d| d.bg(picked).text_color(accent))
                    .child(tx(cx, "NONE"))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.v.voice_profile.clear();
                        page.open = None;
                        page.save_last(cx);
                        cx.notify();
                    })),
            );
            for p in &self.voice_profiles {
                let pname = p.name.clone();
                let on = self.v.voice_profile == pname;
                items.push(
                    div()
                        .id(SharedString::from(format!("dub-prof-{pname}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(tx_with(cx, "MIN", &[&p.name, &p.minutes]))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            // a trained voice clones on the engine picked above; none picked yet: the default for the target
                            if !is_clone_engine(&page.v.tts) {
                                page.v.tts = default_clone_engine(&page.v.tgt, vieneu_installed(cx)).into();
                            }
                            page.v.voice_profile = pname.clone();
                            page.open = None;
                            page.save_last(cx);
                            cx.notify();
                        })),
                );
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(items)
        });

        let voice_fx_section = (!self.voice_fx_options.is_empty()).then(|| {
            let fx_open = self.open == Some(OpenMenu::VoiceFx);
            let fx_label: SharedString = if self.v.voice_fx.is_empty() {
                tx(cx, "NONE")
            } else {
                self.voice_fx_options
                    .iter()
                    .find(|o| o.value == self.v.voice_fx)
                    .map(|o| {
                        if o.ai_prefix {
                            format!("{} {}", tx(cx, "AI_VOICE"), o.label).into()
                        } else {
                            SharedString::from(o.label.clone())
                        }
                    })
                    .unwrap_or_else(|| tx(cx, "NONE"))
            };
            let fx_panel = fx_open.then(|| {
                let mut items = Vec::new();
                items.push(
                    div()
                        .id("dub-fx-none")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(self.v.voice_fx.is_empty(), |d| d.bg(picked).text_color(accent))
                        .child(tx(cx, "NONE"))
                        .on_click(cx.listener(|page, _, _, cx| {
                            page.v.voice_fx.clear();
                            page.open = None;
                            page.save_last(cx);
                            cx.notify();
                        })),
                );
                for (i, opt) in self.voice_fx_options.iter().enumerate() {
                    let val = opt.value.clone();
                    let lbl: SharedString = if opt.ai_prefix {
                        format!("{} {}", tx(cx, "AI_VOICE"), opt.label).into()
                    } else {
                        SharedString::from(opt.label.clone())
                    };
                    let on = self.v.voice_fx == val;
                    items.push(
                        div()
                            .id(SharedString::from(format!("dub-fx-{i}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_sm()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(lbl)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.v.voice_fx = val.clone();
                                page.open = None;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    );
                }
                div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(items)
            });
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_xs().text_color(muted).child(tx(cx, "CHANGE_THE_VOICE_WHEN_SPEAKING")))
                .child(
                    div().flex().child(
                        Self::chip("dub-fx-pick".into(), fx_label, fx_open, cx).on_click(cx.listener(|page, _, _, cx| {
                            page.open = if page.open == Some(OpenMenu::VoiceFx) { None } else { Some(OpenMenu::VoiceFx) };
                            cx.notify();
                        })),
                    ),
                )
                .children(fx_panel)
        });

        let speaker_chips: Vec<_> = (1..=6u32)
            .map(|n| {
                let lbl: SharedString = if n == 1 { tx(cx, "N_1_SINGLE_VOICE") } else { n.to_string().into() };
                Self::chip(SharedString::from(format!("dub-spk-{n}")), lbl, self.v.speakers == n, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.speakers = n;
                        page.ensure_speaker_voices();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let speaker_pickers = (self.v.speakers > 1).then(|| {
            let n = self.v.speakers.clamp(1, 6) as usize;
            let mut rows = Vec::new();
            for i in 0..n {
                let cur = self.v.speaker_voices.get(i).cloned().unwrap_or_default();
                let is_open = self.open == Some(OpenMenu::Speaker(i));
                let cur_label = self.speaker_voice_label(&cur, cx);
                let panel = is_open.then(|| {
                    let mut opts: Vec<(String, SharedString)> = vec![
                        (String::new(), tx(cx, "THE_SHARED_VOICE_ABOVE")),
                        ("sapi".into(), "Windows (SAPI)".into()),
                    ];
                    for p in &self.piper_voices {
                        let shown = if p.label.is_empty() { &p.name } else { &p.label };
                        opts.push((format!("piper:{}", p.name), format!("Piper · {shown}").into()));
                    }
                    // trained voices under every cloning engine, the default one first (VideoPage parts.jsx cloneKinds)
                    let mut clone_kinds: Vec<&str> = vec![first_clone];
                    clone_kinds.extend(["xtts", "vieneu", "vieneu-rust"].into_iter().filter(|k| *k != first_clone));
                    for kind in clone_kinds {
                        for p in &self.voice_profiles {
                            opts.push((format!("{kind}:{}", p.name), format!("{} · {}", clone_label(kind, cx), p.name).into()));
                        }
                    }
                    let btns: Vec<_> = opts
                        .into_iter()
                        .enumerate()
                        .map(|(k, (val, lbl))| {
                            let on = cur == val;
                            div()
                                .id(SharedString::from(format!("spk-{i}-opt-{k}")))
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .text_sm()
                                .when(on, |d| d.bg(picked).text_color(accent))
                                .child(lbl)
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    page.ensure_speaker_voices();
                                    if let Some(slot) = page.v.speaker_voices.get_mut(i) {
                                        *slot = val.clone();
                                    }
                                    page.open = None;
                                    page.save_last(cx);
                                    cx.notify();
                                }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(btns)
                });
                rows.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().text_xs().text_color(muted).child(tx_with(cx, "SPEAKER", &[&(i + 1).to_string()])))
                                .child(
                                    Self::chip(SharedString::from(format!("spk-btn-{i}")), cur_label, is_open, cx).on_click(cx.listener(
                                        move |page, _, _, cx| {
                                            page.open = if page.open == Some(OpenMenu::Speaker(i)) { None } else { Some(OpenMenu::Speaker(i)) };
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        .children(panel),
                );
            }
            div().flex().flex_col().gap_2().pt_1().children(rows)
        });

        let import_label = tx_with(cx, "IMPORT_VOICE_ONNX_ONNX_JSON_PIPER", &[tx(cx, "ONLY_USED_WHEN_UPLOADING_FILE").as_ref()]);

        self.card(cx, Some(tx(cx, "DUBBING")))
            .child(div().text_xs().text_color(muted).child("Engine"))
            .child(div().flex().flex_wrap().gap_2().children(engine_chips))
            .children(xtts_note)
            .children(vieneu_note)
            .children(vieneu_rust_note)
            .child(div().text_xs().text_color(muted).child(tx(cx, "PIPER_VOICE_NAME_AUTO_DOWNLOAD")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.piper_voice_input).small().w_full()))
                    .when(!self.piper_voices.is_empty(), |d| {
                        d.child(
                            Self::chip("dub-piper-list-btn".into(), tx(cx, "CHOOSE"), piper_open, cx).on_click(cx.listener(
                                |page, _, _, cx| {
                                    page.open = if page.open == Some(OpenMenu::PiperVoice) { None } else { Some(OpenMenu::PiperVoice) };
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .children(piper_panel)
            .child(div().text_xs().text_color(muted).child(import_label))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("dub-pick-voice-files")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_voice_files(cx))),
                    )
                    .when(!self.voice_files.is_empty(), |d| {
                        d.child(
                            Button::new("dub-clear-voice-files")
                                .label(tx(cx, "CLOSE"))
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.voice_files.clear();
                                    cx.notify();
                                })),
                        )
                    })
                    .child(div().flex_1().min_w_0().text_sm().text_color(muted).child(voice_files_summary)),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "TRAINED_VOICE_VOICES_TAB_USES_XTTS")))
            .child(
                div().flex().child(
                    Self::chip("dub-prof-btn".into(), profile_label, profile_open, cx).on_click(cx.listener(|page, _, _, cx| {
                        page.open = if page.open == Some(OpenMenu::VoiceProfile) { None } else { Some(OpenMenu::VoiceProfile) };
                        cx.notify();
                    })),
                ),
            )
            .children(profile_panel)
            .children(voice_fx_section)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .pt_1()
                    .child(
                        Checkbox::new("dub-expressive")
                            .checked(self.v.expressive)
                            .label(tx(cx, "READ_WITH_INTONATION"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.expressive = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("dub-keep-bg")
                            .checked(self.v.keep_bg)
                            // the server refuses a dub that keeps music it cannot separate (MISSING_PART)
                            .disabled(no_music)
                            .label(tx(cx, "KEEP_BACKGROUND_MUSIC_AMBIENCE"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.keep_bg = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("dub-fit")
                            .checked(self.v.fit)
                            .label(tx(cx, "SHORTEN_OVERLONG_SENTENCES_FIT_SPEECH_NEEDS"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.fit = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    ),
            )
            .children(music_note)
            .child(div().text_xs().text_color(muted).child(tx(cx, "READ_BY_ROLE_NUMBER_SPEAKERS_VIDEO")))
            .child(div().flex().flex_wrap().gap_2().children(speaker_chips))
            .children(speaker_pickers)
            .child(div().text_xs().text_color(muted).child(tx(cx, "APP_SEPARATES_SPEAKERS_LOCALLY_RUN_VOICE")))
    }

    fn speaker_voice_label(&self, value: &str, cx: &App) -> SharedString {
        if value.is_empty() {
            return tx(cx, "THE_SHARED_VOICE_ABOVE");
        }
        if value == "sapi" {
            return "Windows (SAPI)".into();
        }
        if let Some(name) = value.strip_prefix("piper:") {
            let shown = self.piper_voices.iter().find(|p| p.name == name).filter(|p| !p.label.is_empty()).map(|p| p.label.as_str()).unwrap_or(name);
            return format!("Piper · {shown}").into();
        }
        for kind in ["xtts", "vieneu", "vieneu-rust"] {
            if let Some(name) = value.strip_prefix(&format!("{kind}:")) {
                return format!("{} · {name}", clone_label(kind, cx)).into();
            }
        }
        value.to_string().into()
    }

    fn opacity_bar(
        &self,
        id: &'static str,
        value: u32,
        min: u32,
        max: u32,
        bounds_cell: Rc<Cell<Bounds<Pixels>>>,
        on_set: impl Fn(&mut Source, u32, &mut Context<Source>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = cx.theme();
        let (track, accent) = (theme.muted, theme.primary);
        let frac = ((value.saturating_sub(min)) as f32 / (max.saturating_sub(min)).max(1) as f32).clamp(0.0, 1.0);
        let bounds_for_click = bounds_cell.clone();

        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new(SharedString::from(format!("{id}-minus")))
                    .label("-10")
                    .on_click(cx.listener(move |page, _, _, cx| {
                        on_set(page, value.saturating_sub(10).clamp(min, max), cx);
                    })),
            )
            .child(
                div()
                    .id(id)
                    .relative()
                    .flex_1()
                    .min_w(px(120.))
                    .h(px(12.))
                    .rounded_md()
                    .bg(track)
                    .cursor_pointer()
                    .overflow_hidden()
                    .child(div().h_full().w(relative(frac)).bg(accent))
                    .child(canvas(move |b, _, _| bounds_cell.set(b), |_, _, _, _| {}).absolute().inset_0().size_full())
                    .on_click(cx.listener(move |page, ev: &ClickEvent, _, cx| {
                        let b = bounds_for_click.get();
                        if b.size.width > px(0.) {
                            let ratio = ((ev.position().x - b.origin.x) / b.size.width).clamp(0.0, 1.0);
                            let picked = (min as f32 + ratio * (max - min) as f32).round() as u32;
                            on_set(page, picked.clamp(min, max), cx);
                        }
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("{id}-plus")))
                    .label("+10")
                    .on_click(cx.listener(move |page, _, _, cx| {
                        on_set(page, value.saturating_add(10).clamp(min, max), cx);
                    })),
            )
    }

    fn output_image_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);

        let frames = [
            ("", tx(cx, "KEEP_THE_ORIGINAL_FRAME")),
            ("blur", tx(cx, "VERTICAL_9_16_FULL_PICTURE_BLURRED")),
            ("crop", tx(cx, "VERTICAL_9_16_CROP_CENTER")),
        ];
        let frame_chips: Vec<_> = frames
            .into_iter()
            .map(|(code, lbl)| {
                Self::chip(SharedString::from(format!("vert-{code}")), lbl, self.v.vertical == code, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.vertical = code.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let logo_positions = [
            ("", tx(cx, "DO_NOT_INSERT")),
            ("tl", tx(cx, "TOP_LEFT_CORNER")),
            ("tr", tx(cx, "TOP_RIGHT_CORNER")),
            ("bl", tx(cx, "BOTTOM_LEFT_CORNER")),
            ("br", tx(cx, "BOTTOM_RIGHT_CORNER")),
        ];
        let logo_chips: Vec<_> = logo_positions
            .into_iter()
            .map(|(code, lbl)| {
                Self::chip(SharedString::from(format!("logo-pos-{code}")), lbl, self.v.logo_pos == code, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.logo_pos = code.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let logo_details = (!self.v.logo_pos.is_empty()).then(|| {
            let status_suffix = format!(
                " {}",
                tx(cx, if self.has_logo { "ALREADY_SET_CHOOSE_ANOTHER_IMAGE_REPLACE" } else { "NONE_YET_3" })
            );
            let logo_label = tx_with(cx, "LOGO_IMAGE_TRANSPARENT_PNG_LOOKS_BEST", &[&status_suffix]);
            let clarity_label = tx_with(cx, "CLARITY", &[&format!("{}%", self.v.logo_opacity)]);
            let opacity_ctrl = self.opacity_bar(
                "logo-opacity-bar",
                self.v.logo_opacity,
                10,
                100,
                self.logo_bar_bounds.clone(),
                |page, val, cx| {
                    page.v.logo_opacity = val;
                    page.save_last(cx);
                    cx.notify();
                },
                cx,
            );
            div()
                .flex()
                .flex_col()
                .gap_2()
                .pt_1()
                .child(div().text_xs().text_color(muted).child(clarity_label))
                .child(opacity_ctrl)
                .child(div().text_xs().text_color(muted).child(logo_label))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            Button::new("logo-upload")
                                .label(tx(cx, if self.logo_uploading { "SENDING" } else { "CHOOSE" }))
                                .disabled(self.logo_uploading)
                                .on_click(cx.listener(|page, _, _, cx| page.pick_logo_file(cx))),
                        )
                        .children(self.logo_image.clone().map(|logo| img(logo).h(px(40.)).max_w(px(140.)))),
                )
                .children(self.logo_error.clone().map(|e| div().text_xs().text_color(danger).child(e)))
        });

        Self::body()
            .child(div().text_xs().text_color(muted).child(tx(cx, "FRAME")))
            .child(div().flex().flex_wrap().gap_2().children(frame_chips))
            .child(div().text_xs().text_color(muted).child(tx(cx, "N_1080_1920_VERTICAL_FRAME_SHORTS_REELS")))
            .child(div().pt_1().text_xs().text_color(muted).child("Logo / watermark"))
            .child(div().flex().flex_wrap().gap_2().children(logo_chips))
            .children(logo_details)
    }

    fn color_picker_row(
        &self,
        id_prefix: &'static str,
        current: &str,
        input: &Entity<InputState>,
        swatches: &'static [&'static str],
        on_pick: impl Fn(&mut Source, &'static str, &mut Context<Source>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = cx.theme();
        let (line, accent) = (theme.border, theme.primary);
        let parsed = parse_hex_color(current);

        let swatch_btns: Vec<_> = swatches
            .iter()
            .enumerate()
            .map(|(i, &hex)| {
                let color_u32 = parse_hex_color(hex).unwrap_or(0xffffff);
                let on = current.eq_ignore_ascii_case(hex);
                div()
                    .id(SharedString::from(format!("{id_prefix}-sw-{i}")))
                    .size(px(22.))
                    .rounded_md()
                    .bg(rgb(color_u32))
                    .border_2()
                    .border_color(if on { accent } else { line })
                    .cursor_pointer()
                    .on_click(cx.listener(move |page, _, _, cx| on_pick(page, hex, cx)))
            })
            .collect();

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .size(px(24.))
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .when_some(parsed, |d, c| d.bg(rgb(c))),
            )
            .child(div().w(px(110.)).child(Input::new(input).small()))
            .children(swatch_btns)
    }

    fn subtitle_style_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;

        let text_color_row = self.color_picker_row(
            "sub-text-color",
            &self.style.color,
            &self.sub_color_input,
            TEXT_SWATCHES,
            |page, hex, cx| {
                page.style.color = hex.into();
                page.inputs_dirty = true;
                page.save_style(cx);
                cx.notify();
            },
            cx,
        );

        let bg_color_row = self.color_picker_row(
            "sub-bg-color",
            &self.style.box_color,
            &self.sub_bg_color_input,
            BG_SWATCHES,
            |page, hex, cx| {
                page.style.box_color = hex.into();
                page.inputs_dirty = true;
                page.save_style(cx);
                cx.notify();
            },
            cx,
        );

        let opacity_label = tx_with(cx, "OPACITY", &[&format!("{}%", self.style.opacity)]);
        let opacity_ctrl = self.opacity_bar(
            "sub-bg-opacity-bar",
            self.style.opacity,
            0,
            100,
            self.sub_bg_bar_bounds.clone(),
            |page, val, cx| {
                page.style.opacity = val;
                page.save_style(cx);
                cx.notify();
            },
            cx,
        );

        self.card(cx, Some(tx(cx, "ON_VIDEO_SUBTITLE_STYLE")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        div()
                            .w(px(170.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, "FONT_SIZE_EMPTY_DEFAULT")))
                            .child(Input::new(&self.sub_size_input).small().w_full()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, "POSITION")))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        Self::chip("sub-pos-bottom".into(), tx(cx, "BOTTOM"), self.style.pos != "top", cx).on_click(
                                            cx.listener(|page, _, _, cx| {
                                                page.style.pos.clear();
                                                page.style.extra.insert("align".into(), json!(2));
                                                page.save_style(cx);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        Self::chip("sub-pos-top".into(), tx(cx, "TOP"), self.style.pos == "top", cx).on_click(cx.listener(
                                            |page, _, _, cx| {
                                                page.style.pos = "top".into();
                                                page.style.extra.insert("align".into(), json!(8));
                                                page.save_style(cx);
                                                cx.notify();
                                            },
                                        )),
                                    ),
                            ),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "TEXT_COLOR")))
            .child(text_color_row)
            .child(
                div().pt_1().child(
                    Checkbox::new("sub-box")
                        .checked(self.style.box_on)
                        .label(tx(cx, "DRAW_BACKGROUND_BEHIND_BURNED_SUBTITLES"))
                        .on_click(cx.listener(|page, on: &bool, _, cx| {
                            page.style.box_on = *on;
                            page.save_style(cx);
                            cx.notify();
                        })),
                ),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "BACKGROUND_COLOR")))
            .child(bg_color_row)
            .child(div().text_xs().text_color(muted).child(opacity_label))
            .child(opacity_ctrl)
    }

    fn formats_review_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let fmt_checks: Vec<_> = SUB_FORMATS
            .iter()
            .map(|&f| {
                let checked = self.v.formats.iter().any(|x| x == f);
                let label: SharedString = if f == "txt" {
                    format!(".txt {}", tx(cx, "SPEECH_ONLY")).into()
                } else {
                    format!(".{f}").into()
                };
                Checkbox::new(SharedString::from(format!("fmt-{f}")))
                    .checked(checked)
                    .label(label)
                    .on_click(cx.listener(move |page, on: &bool, _, cx| {
                        if *on {
                            if !page.v.formats.iter().any(|x| x == f) {
                                page.v.formats.push(f.into());
                            }
                        } else {
                            page.v.formats.retain(|x| x != f);
                        }
                        page.save_last(cx);
                        cx.notify();
                    }))
            })
            .collect();

        Self::body()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .children(fmt_checks)
                    .child(
                        Checkbox::new("opt-review")
                            .checked(self.v.review)
                            .label(tx(cx, "REVIEW_EDIT_SUBTITLES_BEFORE_EXPORT"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.review = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("opt-bilingual")
                            .checked(self.v.bilingual)
                            .label(tx(cx, "BILINGUAL_ORIGINAL_BELOW_THE_TRANSLATION"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.bilingual = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    ),
            )
    }

    fn export_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let dir_hint = if self.export_root.is_empty() {
            tx(cx, "SUBFOLDER_CUSTOM_PATH_JOBS_RUN_FROM")
        } else {
            tx_with(cx, "NAME_SUBFOLDER_CREATED", &[&self.export_root])
        };

        let pattern = if !self.out_name.trim().is_empty() {
            self.out_name.trim()
        } else {
            self.common.name.as_str()
        };
        let example_suffix = if pattern.is_empty() {
            String::new()
        } else {
            format!(" {}", tx_with(cx, "EXAMPLE", &[&name_preview(pattern)]))
        };
        let name_hint = tx_with(
            cx,
            "TYPE_PROPER_NAMES_E_G_USE",
            &[tx(cx, "EPISODE_01").as_ref(), "{name} {lang} {date} {time}", &example_suffix],
        );

        Self::body()
            .child(div().text_xs().text_color(muted).child(tx(cx, "OUTPUT_FOLDER")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.export_dir_input).small().w_full()))
                    .child(
                        Button::new("src-pick-export-dir")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_export_folder(cx))),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(dir_hint))
            .child(div().pt_1().text_xs().text_color(muted).child(tx(cx, "OUTPUT_FILE_NAME")))
            .child(Input::new(&self.out_name_input).small().w_full())
            .child(div().text_xs().text_color(muted).child(name_hint))
    }

    fn render_job_card(
        &self,
        job: &Value,
        id_prefix: &'static str,
        on_cancel: impl Fn(&mut Source, String, &mut Context<Source>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = cx.theme();
        let (line, muted, accent) = (theme.border, theme.muted_foreground, theme.primary);
        let id = text(job, "id").to_string();
        let status = text(job, "status");
        let live = status == "queued" || status == "running";
        let summary = job_step_summary(job, cx);
        let pct = job["percent"].as_f64().map(|p| p.clamp(0.0, 100.0) as f32);

        let files: Vec<_> = job["files"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(kind, name)| {
                let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&id), encode(name.as_str()?)));
                Some(
                    Button::new(SharedString::from(format!("{id_prefix}-file-{id}-{kind}")))
                        .link()
                        .label(file_label(cx, kind))
                        .on_click(move |_, _, cx| cx.open_url(&link)),
                )
            })
            .collect();

        let exported: Vec<String> = job["exported"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let exported_note = (!exported.is_empty()).then(|| {
            let joined = format!("\n{}", exported.join("\n"));
            tx_with(cx, "EXPORTED_TO_COMPUTER", &[&joined])
        });

        let cancel_id = id.clone();
        let progress_bar = live.then(|| {
            let bar = Progress::new(SharedString::from(format!("{id_prefix}-prog-{id}")));
            match pct {
                Some(v) => bar.value(v),
                None => bar.loading(true),
            }
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(theme.secondary)
            .border_1()
            .border_color(line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_sm().when(status == "done", |d| d.text_color(accent)).child(summary))
                            .children(progress_bar),
                    )
                    .when(live && !id.is_empty(), |d| {
                        d.child(
                            Button::new(SharedString::from(format!("{id_prefix}-cancel")))
                                .label(tx(cx, "CANCEL"))
                                .on_click(cx.listener(move |page, _, _, cx| on_cancel(page, cancel_id.clone(), cx))),
                        )
                    }),
            )
            .when(!files.is_empty(), |d| d.child(div().flex().flex_wrap().gap_2().children(files)))
            .children(exported_note.map(|n| div().text_xs().text_color(muted).child(n)))
    }

    fn review_panel(&self, review: &ReviewState, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, danger) = (theme.border, theme.muted_foreground, theme.danger);
        let row_count = review.rows.len();
        let has_dub = review.dub;
        let render_busy = self.render_busy();
        let review_job_id = review.job_id.clone();

        let table_rows: Vec<_> = review
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let inputs = row.inputs.as_ref()?;
                let can_merge = i + 1 < row_count;
                let can_say = !row.text.trim().is_empty();
                let playing_this = self.say_row == Some(i);
                let heard = review.heard.get(&i).cloned();

                Some(
                    div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .py_1()
                        .border_b_1()
                        .border_color(line)
                        .child(div().w(px(74.)).flex_shrink_0().child(Input::new(&inputs.start).small()))
                        .child(div().w(px(74.)).flex_shrink_0().child(Input::new(&inputs.end).small()))
                        .child(div().flex_1().min_w(px(120.)).text_xs().text_color(muted).child(row.source.clone()))
                        .child(div().flex_1().min_w(px(160.)).child(Input::new(&inputs.text).small().w_full()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .flex()
                                        .gap_1()
                                        .child(
                                            Button::new(SharedString::from(format!("rev-split-{i}")))
                                                .label(tx(cx, "SPLIT"))
                                                .on_click(cx.listener(move |page, _, _, cx| {
                                                    page.stop_say(cx); // the rows move: the playing mark would land on another line
                                                    if let Some(r) = page.review.as_mut() {
                                                        r.heard.clear();
                                                        split_row(&mut r.rows, i);
                                                        cx.notify();
                                                    }
                                                })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!("rev-merge-{i}")))
                                                .label(tx(cx, "MERGE"))
                                                .disabled(!can_merge)
                                                .on_click(cx.listener(move |page, _, _, cx| {
                                                    page.stop_say(cx);
                                                    if let Some(r) = page.review.as_mut() {
                                                        r.heard.clear();
                                                        merge_rows(&mut r.rows, i);
                                                        cx.notify();
                                                    }
                                                })),
                                        ),
                                )
                                .when(has_dub, |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                Button::new(SharedString::from(format!("rev-say-{i}")))
                                                    .when(playing_this, |b| b.primary())
                                                    .label(tx(cx, if playing_this { "STOP" } else { "LISTEN" }))
                                                    .disabled(!can_say)
                                                    .on_click(cx.listener(move |page, _, _, cx| page.say_review_line(i, cx))),
                                            )
                                            .children(heard.map(|h| div().text_xs().text_color(muted).child(h))),
                                    )
                                }),
                        ),
                )
            })
            .collect();

        let render_job_view = review.render_job.as_ref().map(|j| {
            let rj = review_job_id.clone();
            self.render_job_card(j, "rev-render", move |page, id, cx| page.cancel_render_job(rj.clone(), id, cx), cx)
        });

        self.card(cx, Some(tx(cx, "EDIT_SUBTITLES_THEN_EXPORT_VIDEO")))
            .child(div().text_xs().text_color(muted).child(tx(cx, "EDIT_TRANSLATION_TIMESTAMPS_SECONDS_LEAVE_TRANSLATION")))
            .when(review.loading, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "DOWNLOADING"))))
            .children(review.load_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .when(!table_rows.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .pb_1()
                        .border_b_1()
                        .border_color(line)
                        .text_xs()
                        .text_color(muted)
                        .child(div().w(px(74.)).flex_shrink_0().child(tx(cx, "START")))
                        .child(div().w(px(74.)).flex_shrink_0().child(tx(cx, "END")))
                        .child(div().flex_1().min_w(px(120.)).child(tx(cx, "ORIGINAL_TEXT")))
                        .child(div().flex_1().min_w(px(160.)).child(tx(cx, "TRANSLATION")))
                        .child(div().w(px(140.)).flex_shrink_0()),
                )
                .children(table_rows)
                .child(
                    div().pt_2().flex().child(
                        Button::new("rev-render-go")
                            .primary()
                            .label(tx(cx, if review.render_sending { "SENDING" } else { "EXPORT_VIDEO_FROM_EDITED_VERSION" }))
                            .disabled(render_busy)
                            .on_click(cx.listener(|page, _, _, cx| page.submit_review_render(cx))),
                    ),
                )
            })
            .children(review.render_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(render_job_view)
    }
}

impl Render for Source {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        // opened again: Settings (or the web) may have changed the AI provider, key, glossary or folder meanwhile
        let back = kit::shown_again(&mut self.visit, cx);
        // the overview chose files or a link (setSource / setVideoPatch in the web)
        match kit::take_handoff(cx) {
            Some(kit::Handoff::Files(files)) => {
                self.src_mode = SrcMode::File;
                self.upload_files = files;
            }
            Some(kit::Handoff::Link(url)) => {
                self.src_mode = SrcMode::Link;
                self.url = url;
                self.inputs_dirty = true;
            }
            None => {}
        }
        self.sync_estimate(cx);
        if !self.init_started {
            self.start_init(cx);
        } else if back {
            self.load_prefs(cx);
        }
        self.sync_inputs(window, cx);
        self.sync_review_inputs(window, cx);
        // without the `separate` part the server refuses a dub that keeps the music: the option goes off (parts.jsx)
        if self.v.keep_bg && need::missing("separate", cx) {
            self.v.keep_bg = false;
            self.save_last(cx);
        }

        let theme = cx.theme();
        let (accent, muted, danger) = (theme.primary, theme.muted_foreground, theme.danger);
        let can_submit = self.setup_ready && !self.busy();

        let setup_banner = (!self.setup_ready && !self.setup_message.is_empty()).then(|| {
            div()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_sm()
                .text_color(muted)
                .child(self.setup_message.clone())
        });

        // while a batch is being sent its line takes the run bar's place; the outcome shows below the bar
        let sending_line = self.batch.as_ref().and_then(|b| b.sending.clone());
        let batch_banner = self.batch.as_ref().filter(|b| b.sending.is_none()).map(|b| {
            let color = if b.ok { accent } else { danger };
            div().p_2().rounded_md().border_1().border_color(theme.border).text_sm().text_color(color).child(b.text.clone())
        });
        let line = theme.border;

        let t = |code: &str, args: &[&str]| tx_with(cx, code, args).to_string();
        let clip = sum_clip(&self.from, &self.to, &t);
        let sums = [
            format!("{}, {clip}", sum_source(self.src_mode, &self.upload_files, &self.url, &self.local_path, &t)),
            sum_lang(&lang_label(&self.v.src, cx), &lang_label(&self.v.tgt, cx), &self.v, &t),
            sum_features(&self.v, &t),
            sum_output(&self.v, &self.out_name, &t),
            sum_subs(&self.v, &t),
        ];
        let run_line = sending_line.unwrap_or_else(|| {
            let mut s = format!("{}, {clip}", t("SHEET_RUNS_HERE", &[]));
            if self.src_mode == SrcMode::File && self.upload_files.len() > 1 {
                s = format!("{s}, {}", t("SHEET_N_FILES", &[&self.upload_files.len().to_string()]));
            }
            s += ".";
            match self.est_seconds.filter(|_| self.est_len.is_some()) {
                Some(Some(sec)) => s = format!("{s} {}.", t("ESTIMATE_ABOUT", &[&estimate_minutes(sec).to_string()])),
                Some(None) => s = format!("{s} {}.", t("ESTIMATE_NONE", &[])),
                None => {}
            }
            s
        });
        let [s1, s2, s3, s4, s5] = sums;
        let open = self.rows_open;

        // a folded row builds no controls
        let b1 = open[0].then(|| self.source_card(cx).into_any_element());
        let b2 = open[1].then(|| self.language_card(cx).into_any_element());
        let b3 = open[2].then(|| {
            let dub = self.v.dub.then(|| self.dub_card(cx));
            Self::body().child(self.features_card(cx)).children(dub).into_any_element()
        });
        let b4 = open[3].then(|| Self::body().child(self.output_image_card(cx)).child(self.export_card(cx)).into_any_element());
        let b5 = open[4].then(|| Self::body().child(self.formats_review_card(cx)).child(self.subtitle_style_card(cx)).into_any_element());
        let rows = [
            self.sheet_row(1, "SHEET_ROW_SOURCE", s1, b1, cx).into_any_element(),
            self.sheet_row(2, "SHEET_ROW_LANG", s2, b2, cx).into_any_element(),
            self.sheet_row(3, "SHEET_ROW_FEATURES", s3, b3, cx).into_any_element(),
            self.sheet_row(4, "SHEET_ROW_OUTPUT", s4, b4, cx).into_any_element(),
            self.sheet_row(5, "SHEET_ROW_SUBS", s5, b5, cx).into_any_element(),
        ];

        let job_view = self
            .job
            .as_ref()
            .map(|j| self.render_job_card(j, "src-job", |page, id, cx| page.cancel_job(id, cx), cx));
        let review_view = self.review.as_ref().map(|r| self.review_panel(r, cx));
        let page_error = self.error.clone().filter(|_| self.bad_row.is_none());

        // the sheet scrolls; the run bar stays pinned at the foot of the window (main.rs gives this page no scroll area)
        let sheet = div()
            .id("video-sheet")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .pb_4()
            .pr_1()
            .children(setup_banner)
            .child(self.preset_bar(cx))
            .child(div().flex().flex_col().gap_2().children(rows))
            .children(batch_banner)
            .children(job_view)
            .children(review_view);
        let sheet = match kit::shot_scroll(cx) {
            Some(handle) => sheet.track_scroll(&handle),
            None => sheet,
        };
        let run_bar = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .py_3()
            .border_t_1()
            .border_color(line)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().min_w(px(200.)).text_sm().text_color(muted).child(run_line))
                    .child(
                        Button::new("trial-job")
                            .label(tx(cx, "PREVIEW_30_SECONDS"))
                            .disabled(!can_submit)
                            .on_click(cx.listener(|page, _, _, cx| page.submit(true, cx))),
                    )
                    .child(
                        Button::new("start-job")
                            .primary()
                            .label(tx(cx, if self.sending { "SENDING" } else { "START_TRANSLATING" }))
                            .disabled(!can_submit)
                            .on_click(cx.listener(|page, _, _, cx| page.submit(false, cx))),
                    ),
            )
            .children(page_error.map(|e| div().text_sm().text_color(danger).child(e)));
        div().flex_1().min_h_0().flex().flex_col().child(sheet).child(run_bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn clip_range_matches_web_segments() {
        assert_eq!(clip_range("", "", false), "");
        assert_eq!(clip_range("0:10", "1:30", false), "0:10-1:30");
        assert_eq!(clip_range("", "30", false), "-30");
        assert_eq!(clip_range("", "", true), "0-30");
        assert_eq!(clip_range("1:05", "", true), "65-95");
        assert_eq!(clip_range("1:05", "1:20", true), "65-80");
        assert_eq!(clip_range("1:05", "2:30", true), "65-95");
    }

    #[test]
    fn split_and_merge_rows_preserve_content() {
        let mut rows = vec![ReviewRow {
            start: "0.00".into(),
            end: "4.00".into(),
            source: "Hello world from here".into(),
            text: "Xin chao the gioi".into(),
            inputs: None,
        }];
        split_row(&mut rows, 0);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].start, "0.00");
        assert_eq!(rows[0].end, "2.00");
        assert_eq!(rows[1].start, "2.00");
        assert_eq!(rows[1].end, "4.00");

        merge_rows(&mut rows, 0);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].start, "0.00");
        assert_eq!(rows[0].end, "4.00");
        assert_eq!(rows[0].text, "Xin chao the gioi");
    }

    #[test]
    fn wav_seconds_reads_byte_rate() {
        let mut buf = vec![0u8; 44 + 32_000];
        buf[28..32].copy_from_slice(&16_000u32.to_le_bytes());
        assert!((wav_seconds(&buf).unwrap() - 2.0).abs() < 1e-6);
        assert_eq!(wav_seconds(&[0u8; 10]), None);
    }

    #[test]
    fn job_fields_and_url_body_match_video_api() {
        let mut v = VideoSettings::default();
        v.tgt = "en".into();
        v.src = "ja".into();
        v.dub = true;
        v.ocr = true;
        v.ocr_mode = "box".into();
        v.ocr_region = "0,0.667,1,0.333".into();
        v.vertical = "blur".into();
        v.logo_pos = "tr".into();
        v.logo_opacity = 80;
        v.tts = "piper".into();
        v.voice = "vi_VN-vais1000-medium".into();
        v.voice_profile = "myvoice".into();
        v.speakers = 2;
        v.speaker_voices = vec!["sapi".into(), "piper:v1".into()];
        v.formats = vec!["srt".into(), "ass".into()];
        v.review = true;
        v.denoise = true;
        v.bilingual = true;
        v.fit = true;
        v.voice_fx = r#"{"params":{"semitones":4}}"#.into();

        let style = SubStyle {
            size: "24".into(),
            color: "#ffd23f".into(),
            pos: "top".into(),
            box_on: true,
            box_color: "#112233".into(),
            opacity: 75,
            extra: Map::new(),
        };
        let mut common = CommonSettings::default();
        common.refine = "openai".into();
        common.rmodel = "gpt-4o-mini".into();
        common.rkey = "k".into();
        common.gloss = "A => B".into();

        let map = build_job_fields(&v, &style, &common, r"D:\Out", "tap-01", "Be natural", "0-30");
        assert_eq!(map["tgt"], "en");
        assert_eq!(map["src"], "ja");
        assert_eq!(map["tts"], "xtts");
        assert_eq!(map["voice"], "myvoice");
        assert_eq!(map["formats"], "srt,ass");
        assert_eq!(map["speaker_voices"], "1=sapi,2=piper:v1");

        v.tts = "vieneu".into();
        v.speaker_voices = vec!["vieneu:An".into(), "xtts:Binh".into()];
        let map = build_job_fields(&v, &style, &common, r"D:\Out", "tap-01", "Be natural", "0-30");
        assert_eq!(map["tts"], "vieneu"); // a trained voice keeps a cloning engine
        assert_eq!(map["speaker_voices"], "1=vieneu:An,2=xtts:Binh");
        assert!(is_clone_engine("xtts") && !is_clone_engine("piper"));
        assert!(is_clone_engine("vieneu-rust"));
        v.tts = "vieneu-rust".into();
        assert_eq!(build_job_fields(&v, &style, &common, r"D:\Out", "tap-01", "Be natural", "0-30")["tts"], "vieneu-rust", "a trained voice keeps the Rust engine");
        // the Rust engine is a valid stored engine and comes back from JSON
        assert_eq!(VideoSettings::from_json(&json!({"tts": "vieneu-rust"})).tts, "vieneu-rust");
        assert_eq!(default_clone_engine("vi", true), "vieneu");
        assert_eq!(default_clone_engine("vi", false), "xtts");
        assert_eq!(default_clone_engine("en", true), "xtts");
        assert_eq!(map["sub_size"], 24);
        assert_eq!((map["asr_engine"].clone(), map["asr_model"].clone()), (json!("local"), json!("")));
        v.asr_model = " whisper-large-v3 ".into();
        assert_eq!(build_job_fields(&v, &style, &common, "", "", "", "")["asr_model"], "", "the model goes only with the API engine");
        v.asr_engine = "api".into();
        assert_eq!(build_job_fields(&v, &style, &common, "", "", "", "")["asr_model"], "whisper-large-v3");
        let back = VideoSettings::from_json(&v.to_json());
        assert_eq!((back.asr_engine.as_str(), back.asr_model.as_str()), ("api", " whisper-large-v3 "));
        assert_eq!(VideoSettings::from_json(&json!({"asr_engine": "cloud"})).asr_engine, "local");
        assert_eq!(map["translate_engine"], "local");
        v.translate_engine = "ai".into();
        assert_eq!(build_job_fields(&v, &style, &common, "", "", "", "")["translate_engine"], "ai");
        assert_eq!(map["sub_color"], "#ffd23f");
        assert_eq!(map["sub_top"], true);
        assert_eq!(map["sub_bg"], "#112233");
        assert_eq!(map["sub_bg_opacity"], 0.75);
        assert_eq!(map["logo_pos"], "tr");
        assert_eq!(map["logo_opacity"], 0.8);
        assert_eq!(map["ocr_region"], "0,0.667,1,0.333");
        assert_eq!(map["vertical"], "blur");
        assert_eq!(map["export_dir"], r"D:\Out");
        assert_eq!(map["export_name"], "tap-01");
        assert_eq!(map["clip"], "0-30");
        assert_eq!(map["agents"], r#"["Be natural"]"#);

        let url_body = build_url_body(map, "https://example.com/v.mp4");
        assert_eq!(url_body["url"], "https://example.com/v.mp4");
        assert_eq!(url_body["src"], "ja");
    }

    #[test]
    fn presets_roundtrip_matches_web_format() {
        let mut map = BTreeMap::new();
        let mut v = VideoSettings::default();
        v.vertical = "crop".into();
        v.speakers = 3;
        let style = SubStyle { size: "20".into(), color: "#00e5ff".into(), pos: "top".into(), box_on: true, box_color: "#000000".into(), opacity: 50, extra: Map::new() };
        map.insert("shorts".into(), PresetEntry { v: v.clone(), style: style.clone() });
        let json_str = serialize_presets(&map);
        let back = parse_presets(&json_str);
        assert_eq!(back["shorts"].v, v);
        assert_eq!(back["shorts"].style, style);
    }

    /// The 2.1 `.ass` style fields the web editor stores on `vt-style` survive a save from this window and reach a job.
    #[test]
    fn sub_style_keeps_web_ass_fields_on_roundtrip_and_job() {
        let stored = json!({
            "font": "Be Vietnam Pro", "size": "24", "color": "#ffffff", "align": 8, "marginV": "12",
            "bold": true, "italic": false, "outline": "3", "outlineColor": "#ff0000", "shadow": "2",
            "spacing": "1", "box": false, "boxColor": "#000000", "opacity": "60", "effect": "highlight", "hiColor": "#00ff00"
        });
        let mut s = SubStyle::from_json(&stored);
        s.color = "#112233".into();
        let back = s.to_json();
        for k in ["font", "align", "marginV", "bold", "italic", "outline", "outlineColor", "shadow", "spacing", "effect", "hiColor"] {
            assert_eq!(back[k], stored[k], "kept {k}");
        }
        assert_eq!(back["color"], "#112233");
        let map = build_job_fields(&VideoSettings::default(), &s, &CommonSettings::default(), "", "", "", "");
        assert_eq!(map["sub_font"], "Be Vietnam Pro");
        assert_eq!(map["sub_align"], 8);
        assert_eq!(map["sub_top"], true);
        assert_eq!(map["sub_margin_v"], 12);
        assert_eq!(map["sub_bold"], true);
        assert_eq!(map["sub_outline"], 3);
        assert_eq!(map["sub_outline_color"], "#ff0000");
        assert_eq!(map["sub_shadow"], 2);
        assert_eq!(map["sub_spacing"], 1);
        assert_eq!(map["sub_effect"], "highlight");
        assert_eq!(map["sub_highlight_color"], "#00ff00");
        // an old 2.0.1 shape with only `pos` lands on align 8/2 like migrateStyle
        let top = SubStyle::from_json(&json!({"pos": "top", "size": "20"}));
        assert_eq!(build_job_fields(&VideoSettings::default(), &top, &CommonSettings::default(), "", "", "", "")["sub_align"], 8);
        let bottom = SubStyle::from_json(&json!({"size": "20"}));
        assert_eq!(build_job_fields(&VideoSettings::default(), &bottom, &CommonSettings::default(), "", "", "", "")["sub_align"], 2);
    }

    /// Saving `vt-video` or a preset from this window keeps what the web stored and this window does not know.
    #[test]
    fn stored_settings_keep_unknown_keys_and_web_engines() {
        let stored = json!({"tts": "api", "translate_engine": "ai", "future_key": {"a": 1}, "model": "medium"});
        let v = VideoSettings::from_json(&stored);
        assert_eq!((v.tts.as_str(), v.translate_engine.as_str()), ("api", "ai"));
        let back = v.to_json();
        assert_eq!(back["future_key"], json!({"a": 1}));
        assert_eq!((back["tts"].clone(), back["translate_engine"].clone(), back["model"].clone()), (json!("api"), json!("ai"), json!("medium")));
        assert_eq!(VideoSettings::from_json(&json!({"translate_engine": "cloud"})).translate_engine, "local");
    }

    #[test]
    fn ai_engines_need_a_provider_and_a_source_language() {
        let mut v = VideoSettings::default();
        assert_eq!(ai_check(&v, ""), None);
        v.translate_engine = "ai".into();
        assert_eq!(ai_check(&v, ""), Some((2, "AI_ENGINE_NEEDS_PROVIDER")));
        assert_eq!(ai_check(&v, "openai"), None);
        v.translate_engine = "local".into();
        v.tts = "api".into();
        assert_eq!(ai_check(&v, ""), None, "the AI voice counts only with dubbing");
        v.dub = true;
        assert_eq!(ai_check(&v, ""), Some((3, "AI_ENGINE_NEEDS_PROVIDER")));
        v.asr_engine = "api".into();
        assert_eq!(ai_check(&v, ""), Some((2, "AI_ENGINE_NEEDS_PROVIDER")));
        assert_eq!(ai_check(&v, "openai"), Some((2, "AI_STT_NEEDS_SOURCE_LANGUAGE")));
        v.src = "en".into();
        assert_eq!(ai_check(&v, "openai"), None);
    }

    #[test]
    fn the_export_folder_is_written_over_a_fresh_copy() {
        let old: Map<String, Value> = serde_json::from_str(r#"{"refine":"old","exp":"a"}"#).unwrap();
        let got = with_export_dir(Some(r#"{"refine":"new","rkey":"k","gloss":"g"}"#), &old, r"D:\out");
        assert_eq!(Value::Object(got), json!({"refine": "new", "gloss": "g", "exp": r"D:\out"}));
        assert_eq!(with_export_dir(None, &old, "b")["refine"], "old");
    }

    #[test]
    fn default_form_builds_the_same_request() {
        let map = build_job_fields(&VideoSettings::default(), &SubStyle::default(), &CommonSettings::default(), "", "", "", "");
        let want = json!({
            "tgt": "vi", "src": "", "model": "small", "ocr_mode": "erase", "ocr_region": "", "vertical": "", "logo_pos": "",
            "logo_opacity": 1.0, "sub": true, "dub": false, "ocr": false, "keep_bg": true, "expressive": true, "tts": "sapi",
            "voice": "", "formats": "srt", "bilingual": false, "denoise": false, "song": false, "translate_engine": "local", "asr_engine": "local", "asr_model": "", "review": false, "speakers": 1, "voice_fx": "",
            "speaker_voices": "", "sub_size": 0, "sub_color": "", "sub_top": false, "sub_bg": "", "sub_bg_opacity": 0.6,
            "fit_dub": false, "accents": true, "refine": "", "refine_model": "", "refine_url": "", "refine_key": "",
            "export_dir": "", "export_name": "", "glossary": "", "clip": "",
        });
        let mut want = want;
        for (k, v) in [
            ("sub_align", json!(2)), ("sub_font", json!("")), ("sub_margin_v", Value::Null), ("sub_bold", json!(false)),
            ("sub_italic", json!(false)), ("sub_outline", json!(2)), ("sub_outline_color", json!("")),
            ("sub_shadow", json!(1)), ("sub_spacing", json!(0)), ("sub_effect", json!("")), ("sub_highlight_color", json!("")),
        ] {
            want.as_object_mut().unwrap().insert(k.into(), v);
        }
        assert_eq!(Value::Object(map.clone()), want);
        let url_body = build_url_body(map, " https://e.com/v ");
        assert_eq!(url_body["url"], "https://e.com/v");
        assert_eq!(url_body["src"], Value::Null);
        assert_eq!(url_body["voice"], Value::Null);
    }

    /// stands in for `tx_with`: the code, then its arguments
    fn fake(code: &str, args: &[&str]) -> String {
        if args.is_empty() { code.to_string() } else { format!("{code}({})", args.join("|")) }
    }

    #[test]
    fn estimate_line_rules() {
        let one = [PathBuf::from("a.mp4")];
        let two = [PathBuf::from("a.mp4"), PathBuf::from("b.mp4")];
        assert_eq!(estimate_target(SrcMode::File, &one, "", " ", ""), Some(PathBuf::from("a.mp4")));
        assert_eq!(estimate_target(SrcMode::File, &two, "", "", ""), None);
        assert_eq!(estimate_target(SrcMode::File, &one, "", "1:00", ""), None);
        assert_eq!(estimate_target(SrcMode::Local, &[], " D:\\v.mp4 ", "", ""), Some(PathBuf::from("D:\\v.mp4")));
        assert_eq!(estimate_target(SrcMode::Local, &[], " ", "", ""), None);
        assert_eq!(estimate_target(SrcMode::Local, &[], "x", "", "2:30"), None);
        assert_eq!(estimate_target(SrcMode::Link, &one, "x", "", ""), None);
        assert_eq!(estimate_minutes(10.0), 1);
        assert_eq!(estimate_minutes(90.0), 2);
        assert_eq!(estimate_minutes(89.0), 1);
        assert_eq!(estimate_minutes(600.0), 10);
        let mut m = Map::new();
        m.insert("model".into(), json!("small"));
        m.insert("dub".into(), json!(true));
        m.insert("tts".into(), json!("sapi"));
        m.insert("ocr".into(), json!(false));
        assert_eq!(estimate_path(&m, 12.5), "/api/estimate?minutes=12.5&model=small&dub=true&tts=sapi&ocr=false");
        m.insert("dub".into(), json!(false));
        assert_eq!(estimate_path(&m, 2.0), "/api/estimate?minutes=2&model=small&dub=false&tts=&ocr=false");
    }

    #[test]
    fn sheet_summaries_follow_the_values() {
        let t: Words = &fake;
        assert_eq!(sum_clip(" ", "", t), "SHEET_WHOLE_VIDEO");
        assert_eq!(sum_clip("", "2:30", t), "SHEET_CLIP(0:00|2:30)");
        assert_eq!(sum_clip("1:00", "", t), "SHEET_CLIP(1:00|SHEET_TO_END)");

        let two = [PathBuf::from("C:\\a\\phim m\u{1ed9}t.mp4"), PathBuf::from("b.mp4")];
        assert_eq!(sum_source(SrcMode::File, &[], "", "", t), "SHEET_NO_FILE_YET");
        assert_eq!(sum_source(SrcMode::File, &two[..1], "", "", t), "phim m\u{1ed9}t.mp4");
        assert_eq!(sum_source(SrcMode::File, &two, "", "", t), "SHEET_N_FILES(2)");
        assert_eq!(sum_source(SrcMode::Link, &two, " ", "", t), "SHEET_NO_LINK_YET");
        assert_eq!(sum_source(SrcMode::Link, &[], " https://x ", "", t), "https://x");
        assert_eq!(sum_source(SrcMode::Local, &[], "", "", t), "SHEET_NO_PATH_YET");
        assert_eq!(sum_source(SrcMode::Local, &[], "", r" D:\v.mp4 ", t), r"D:\v.mp4");

        let mut v = VideoSettings::default();
        assert_eq!(sum_lang("AUTO", "VI", &v, t), "SHEET_LANG_SUM(AUTO|VI|small)");
        assert_eq!(sum_features(&v, t), "TRANSLATE_TEXT_SRT, BURN_TEXT_ONTO_VIDEO");
        assert_eq!(sum_output(&v, "", t), "KEEP_THE_ORIGINAL_FRAME");
        assert_eq!(sum_subs(&v, t), ".srt, SHEET_REVIEW_OFF");

        v.denoise = true;
        v.song = true;
        v.text = false;
        v.sub = false;
        v.vertical = "crop".into();
        v.logo_pos = "br".into();
        v.formats = vec!["srt".into(), "ass".into()];
        v.bilingual = true;
        v.review = true;
        assert_eq!(sum_lang("AUTO", "VI", &v, t), "SHEET_LANG_SUM(AUTO|VI|small), SHEET_DENOISE, SHEET_SONG");
        assert_eq!(sum_features(&v, t), "CHOOSE_AT_LEAST_ONE_FEATURE");
        assert_eq!(sum_output(&v, " t\u{1ead}p {name} ", t), "VERTICAL_9_16_CROP_CENTER, Logo: BOTTOM_RIGHT_CORNER, t\u{1ead}p {name}");
        assert_eq!(sum_subs(&v, t), ".srt, .ass, SHEET_BILINGUAL, SHEET_REVIEW_ON");
        v.formats.clear();
        assert_eq!(sum_subs(&v, t), "SHEET_BILINGUAL, SHEET_REVIEW_ON");
    }

    #[test]
    fn cut_text_splits_vietnamese_on_char_boundaries() {
        const HELLO: &str = "Xin ch\u{e0}o th\u{1ebf} gi\u{1edb}i";
        let (a, b) = cut_text(HELLO, 0.5);
        assert_eq!(format!("{a} {b}"), HELLO);
        let (a, b) = cut_text("\u{1ed7}\u{1ed7}\u{1ed7}\u{1ed7}", 0.5); // no space: cut between characters, never inside one
        assert_eq!((a.as_str(), b.as_str()), ("\u{1ed7}\u{1ed7}", "\u{1ed7}\u{1ed7}"));
    }

    #[test]
    fn language_codes_are_unique_and_valid() {
        let mut seen = HashSet::new();
        for &(code, _) in LANGS {
            assert!((2..=3).contains(&code.len()), "code length: {code}");
            assert!(code.bytes().all(|b| b.is_ascii_lowercase()), "code chars: {code}");
            assert!(seen.insert(code), "duplicate code: {code}");
        }
    }
}
