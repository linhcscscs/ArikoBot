//! State: settings structs/enums, constants, and the Source entity state.
use super::*;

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

pub(super) const AUTO: (&str, Label) = ("", Label::Code("AUTO_DETECT"));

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

pub(super) const SUB_FORMATS: &[&str] = &["srt", "vtt", "ass", "txt"];

pub(super) const TEXT_SWATCHES: &[&str] = &["#ffffff", "#ffd23f", "#00e5ff", "#7cff6b", "#ff6b6b", "#000000"];

pub(super) const BG_SWATCHES: &[&str] = &["#000000", "#14213d", "#222222", "#333333", "#ffffff"];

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
pub(super) const POLL_FAILS: u32 = 5;

pub(super) const HIDDEN_PREVIEW: Duration = Duration::from_secs(1);

pub(super) const REGION_W: f32 = 420.0;

pub(super) const REGION_H: f32 = 236.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SrcMode {
    File,
    Link,
    Local,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenMenu {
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
    pub(super) tgt: String,
    pub(super) src: String,
    pub(super) model: String,
    pub(super) text: bool,
    pub(super) sub: bool,
    pub(super) dub: bool,
    pub(super) ocr: bool,
    pub(super) ocr_mode: String,
    pub(super) ocr_region: String,
    pub(super) vertical: String,
    pub(super) logo_pos: String,
    pub(super) logo_opacity: u32,
    pub(super) skill: Option<String>,
    pub(super) tts: String,
    pub(super) voice: String,
    pub(super) voice_profile: String,
    pub(super) expressive: bool,
    pub(super) keep_bg: bool,
    pub(super) fit: bool,
    pub(super) speakers: u32,
    pub(super) speaker_voices: Vec<String>,
    pub(super) voice_fx: String,
    pub(super) formats: Vec<String>,
    pub(super) review: bool,
    pub(super) denoise: bool,
    pub(super) song: bool,
    pub(super) bilingual: bool,
    /// "local" (Whisper here) or "api" (the AI account of General settings, ai_engines.py)
    pub(super) asr_engine: String,
    /// the provider's speech model with the API engine; empty = the provider's default
    pub(super) asr_model: String,
    /// "local" or "ai" (the AI account translates, ai_engines.py)
    pub(super) translate_engine: String,
    /// the stored object as read: keys this window does not know are written back untouched
    pub(super) extra: Map<String, Value>,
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
    pub(super) size: String,
    pub(super) color: String,
    pub(super) pos: String,
    pub(super) box_on: bool,
    pub(super) box_color: String,
    pub(super) opacity: u32,
    /// the stored object as read: 2.1 `.ass` keys this window does not edit are written back untouched
    pub(super) extra: Map<String, Value>,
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
    pub(super) raw_settings: Map<String, Value>,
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
pub(super) struct PiperVoice {
    pub(super) name: String,
    pub(super) label: String,
}

#[derive(Clone, Debug)]
pub(super) struct VoiceProfile {
    pub(super) name: String,
    pub(super) minutes: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct VoiceFxOption {
    pub(super) value: String,
    pub(super) label: String,
    pub(super) ai_prefix: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BatchStatus {
    pub(super) sending: Option<String>,
    pub(super) ok: bool,
    pub(super) text: String,
}

pub(super) struct ReviewRowInputs {
    pub(super) start: Entity<InputState>,
    pub(super) end: Entity<InputState>,
    pub(super) text: Entity<InputState>,
    pub(super) _subs: Vec<Subscription>,
}

pub(super) struct ReviewRow {
    pub(super) start: String,
    pub(super) end: String,
    pub(super) source: String,
    pub(super) text: String,
    pub(super) inputs: Option<ReviewRowInputs>,
}

pub(super) struct ReviewState {
    pub(super) job_id: String,
    pub(super) dub: bool,
    pub(super) rows: Vec<ReviewRow>,
    pub(super) loading: bool,
    pub(super) load_error: Option<String>,
    pub(super) heard: HashMap<usize, String>,
    pub(super) render_sending: bool,
    pub(super) render_job: Option<Value>,
    pub(super) render_error: Option<String>,
    pub(super) render_poll_token: u64,
    pub(super) render_poll_fails: u32,
}

pub(super) struct Source {
    // Source & form settings
    pub(super) src_mode: SrcMode,
    pub(super) upload_files: Vec<PathBuf>,
    pub(super) local_path: String,
    pub(super) url: String,
    pub(super) from: String,
    pub(super) to: String,
    pub(super) out_name: String,
    pub(super) export_dir: String,
    pub(super) voice_files: Vec<PathBuf>,
    pub(super) v: VideoSettings,
    pub(super) style: SubStyle,

    // Inputs
    pub(super) preset_name_input: Entity<InputState>,
    pub(super) local_input: Entity<InputState>,
    pub(super) url_input: Entity<InputState>,
    pub(super) from_input: Entity<InputState>,
    pub(super) to_input: Entity<InputState>,
    pub(super) piper_voice_input: Entity<InputState>,
    pub(super) asr_model_input: Entity<InputState>,
    pub(super) sub_size_input: Entity<InputState>,
    pub(super) sub_color_input: Entity<InputState>,
    pub(super) sub_bg_color_input: Entity<InputState>,
    pub(super) export_dir_input: Entity<InputState>,
    pub(super) out_name_input: Entity<InputState>,
    pub(super) _subs: Vec<Subscription>,
    pub(super) inputs_dirty: bool,

    // Run-time estimate (`/api/estimate`): the one whole local file, its length, the query last asked, the answer
    pub(super) est_file: Option<PathBuf>,
    pub(super) est_len: Option<f64>,
    pub(super) est_key: String,
    pub(super) est_seconds: Option<Option<f64>>,

    // Presets & shared prefs
    pub(super) presets: BTreeMap<String, PresetEntry>,
    pub(super) preset_name: String,
    pub(super) common: CommonSettings,
    pub(super) skills: SkillsData,
    pub(super) export_root: String,
    pub(super) prefs_loaded: bool,
    pub(super) user_touched_video: bool,
    pub(super) user_touched_style: bool,
    pub(super) user_touched_export_dir: bool,

    // Remote metadata
    pub(super) setup_ready: bool,
    pub(super) setup_message: String,
    pub(super) setup_polling: bool,
    pub(super) piper_voices: Vec<PiperVoice>,
    pub(super) voice_profiles: Vec<VoiceProfile>,
    pub(super) voice_fx_options: Vec<VoiceFxOption>,
    pub(super) changer_loaded: bool,
    pub(super) has_logo: bool,
    pub(super) logo_image: Option<Arc<Image>>,
    pub(super) logo_error: Option<String>,
    pub(super) logo_uploading: bool,

    // UI transient state
    pub(super) open: Option<OpenMenu>,
    /// which of the five sheet rows are unfolded (row 1 at start: no source is chosen yet)
    pub(super) rows_open: [bool; 5],
    /// the row whose field stopped the job; `error` holds the sentence
    pub(super) bad_row: Option<usize>,
    pub(super) region_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub(super) region_drag: Option<(f32, f32)>,
    pub(super) logo_bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub(super) sub_bg_bar_bounds: Rc<Cell<Bounds<Pixels>>>,

    // Active job & batch
    pub(super) sending: bool,
    pub(super) batch: Option<BatchStatus>,
    pub(super) job: Option<Value>,
    pub(super) poll_token: u64,
    pub(super) poll_fails: u32,
    pub(super) error: Option<String>,

    // Review panel & audio preview
    pub(super) review: Option<ReviewState>,
    pub(super) say_sound: Option<Sound>,
    pub(super) say_token: u64,
    pub(super) say_cancel: Arc<AtomicBool>,
    pub(super) say_row: Option<usize>,
    pub(super) media_ops: Tracker,
    pub(super) seen: Option<Instant>,
    pub(super) init_started: bool,
    /// the visit (kit::shown_again) the preferences were read for
    pub(super) visit: u64,
}
