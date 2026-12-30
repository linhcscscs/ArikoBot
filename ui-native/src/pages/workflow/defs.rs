//! Node catalog: geometry constants, Txt/Opt/Kind/Field/NodeDef, static node table.
use super::*;

/// Node box size, the same `W`/`HEAD` as in workflow.js.
pub(super) const W: f32 = 236.;

/// The palette that floats over the left edge of the canvas, with its margins.
pub(super) const PALETTE_W: f32 = 236.;

/// The height the folded palette (its header only) covers at the top left of the canvas.
pub(super) const PALETTE_TOP: f32 = 48.;

pub(super) const HEAD: f32 = 36.;

/// The drawn body keeps a fixed height so hit-testing needs no layout query (the web measures the DOM).
pub(super) const NODE_H: f32 = 96.;

/// Click radius around a port dot that starts (or lands) a wire.
pub(super) const PORT_HIT: f32 = 12.;

/// How close to a wire's polyline a background click must land to cut it.
pub(super) const WIRE_HIT: f32 = 9.;

pub(super) const MAX_AGENT: usize = SKILL_MAX;

/// The twelve media block types (`GROUPS[1]` in workflow.js): a graph using only these runs from this page.
pub(super) const MEDIA: &[&str] = &["source_file", "source_local", "source_link", "translate", "subs", "burn", "ocr", "frame", "dub", "agent", "export", "voice"];

pub(super) fn is_media(t: &str) -> bool {
    MEDIA.contains(&t)
}

// --------------------------------------------------------------------- block table (T in workflow.js)

/// A label that is either an i18n code or a fixed string kept identical to the web (which hard-codes some).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Txt {
    C(&'static str),
    F(&'static str),
}

impl Txt {
    pub(super) fn show(self, cx: &App) -> SharedString {
        match self {
            Txt::C(code) => tx(cx, code),
            Txt::F(s) => s.into(),
        }
    }
}

/// One choice inside a select field: a stored value plus its label (code or fixed).
#[derive(Clone, Copy)]
pub(super) enum Opt {
    C(&'static str, &'static str),
    F(&'static str, &'static str),
}

impl Opt {
    pub(super) fn value(self) -> &'static str {
        match self {
            Opt::C(v, _) | Opt::F(v, _) => v,
        }
    }

    pub(super) fn label(self, cx: &App) -> SharedString {
        match self {
            Opt::C(_, code) => tx(cx, code),
            Opt::F(_, s) => s.into(),
        }
    }
}

pub(super) const fn fixed(v: &'static str, l: &'static str) -> Opt {
    Opt::F(v, l)
}

/// The property-panel widget for one config key (the kinds of `NodeField.jsx`). The web `voices` and `voicefx`
/// pickers read live lists from the server; here the raw string is edited as text, which stays pref-compatible.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Text,
    Area,
    Select(&'static [Opt]),
    Langs {
        auto: bool,
    },
    Models,
    Checks(&'static [&'static str]),
    Bool,
    Color,
    Hook,
    File,
    Skill,
}

#[derive(Clone, Copy)]
pub(super) struct Field {
    pub(super) k: &'static str,
    pub(super) kind: Kind,
    pub(super) label: Txt,
    pub(super) ph: Txt,
}

/// The web's `when` of a field (workflow.js `T`): the AI's speech model only shows with the AI engine.
pub(super) fn field_shown(f: &Field, config: &Map<String, Value>) -> bool {
    match f.k {
        "asr_model" => config.get("asr_engine").and_then(Value::as_str) == Some("api"),
        // the burn block's own box fields step aside when the shared subtitle style is used (Video tab)
        "box" | "box_color" | "box_opacity" => config.get("sub_share_style").and_then(Value::as_bool) != Some(true),
        _ => true,
    }
}

#[derive(Clone, Copy)]
pub(super) struct NodeDef {
    pub(super) title: Txt,
    pub(super) icon: &'static str,
    pub(super) color: &'static str,
    pub(super) ins: u8,
    pub(super) outs: u8,
    pub(super) needs: Option<&'static str>,
    pub(super) fields: &'static [Field],
    /// JSON text of `def` (the initial config), parsed whenever a node of this type is created or cleaned in.
    pub(super) defaults: &'static str,
}

pub(super) const NONE_TXT: Txt = Txt::F("");

pub(super) static T: &[(&str, NodeDef)] = &[
    (
        "source_file",
        NodeDef {
            title: Txt::C("SOURCE_FILE"),
            icon: "📁",
            color: "#3ecf8e",
            ins: 0,
            outs: 1,
            needs: None,
            defaults: "{}",
            fields: &[Field { k: "file", kind: Kind::File, label: Txt::C("VIDEO_AUDIO_FILE"), ph: NONE_TXT }],
        },
    ),
    (
        "source_local",
        NodeDef {
            title: Txt::C("SOURCE_FILE_ON_THIS_MACHINE"),
            icon: "🖥️",
            color: "#3ecf8e",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"path":""}"#,
            fields: &[Field { k: "path", kind: Kind::Text, label: Txt::C("FULL_PATH"), ph: Txt::F(r"C:\Videos\phim.mp4") }],
        },
    ),
    (
        "source_link",
        NodeDef {
            title: Txt::C("SOURCE_LINK"),
            icon: "🔗",
            color: "#3ecf8e",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"url":""}"#,
            fields: &[Field { k: "url", kind: Kind::Text, label: Txt::F("Link"), ph: Txt::F("https://…") }],
        },
    ),
    (
        "translate",
        NodeDef {
            title: Txt::C("TRANSLATE"),
            icon: "🌐",
            color: "#4f8cff",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"tgt":"vi","src":"","model":"small","denoise":false,"song":false,"from":"","to":"","asr_engine":"local","asr_model":"","translate_engine":"local"}"#,
            fields: &[
                Field { k: "tgt", kind: Kind::Langs { auto: false }, label: Txt::C("TRANSLATE_TO"), ph: NONE_TXT },
                Field { k: "src", kind: Kind::Langs { auto: true }, label: Txt::C("SOURCE_LANGUAGE"), ph: NONE_TXT },
                Field { k: "asr_engine", kind: Kind::Select(&[Opt::C("local", "ASR_ENGINE_LOCAL"), Opt::C("api", "ASR_ENGINE_API")]), label: Txt::C("SPEECH_RECOGNITION_ENGINE"), ph: NONE_TXT },
                Field { k: "asr_model", kind: Kind::Text, label: Txt::C("ASR_API_MODEL"), ph: Txt::F("whisper-1") },
                Field { k: "translate_engine", kind: Kind::Select(&[Opt::C("local", "TRANSLATE_ENGINE_LOCAL"), Opt::C("ai", "TRANSLATE_ENGINE_AI")]), label: Txt::C("TRANSLATE_ENGINE"), ph: NONE_TXT },
                Field { k: "model", kind: Kind::Models, label: Txt::C("SPEECH_MODEL"), ph: NONE_TXT },
                Field { k: "denoise", kind: Kind::Bool, label: Txt::C("REDUCE_NOISE_BEFORE_RECOGNITION"), ph: NONE_TXT },
                Field { k: "song", kind: Kind::Bool, label: Txt::C("SONG_SKIP_SPEECH_FILTER"), ph: NONE_TXT },
                Field { k: "from", kind: Kind::Text, label: Txt::C("TRANSLATE_ONLY_WORDS_EMPTY_TOP"), ph: Txt::F("0:00") },
                Field { k: "to", kind: Kind::Text, label: Txt::C("TO_EMPTY_END"), ph: Txt::F("2:30") },
            ],
        },
    ),
    (
        "subs",
        NodeDef {
            title: Txt::C("EXPORT_SUBTITLES"),
            icon: "📝",
            color: "#a78bfa",
            ins: 1,
            outs: 1,
            needs: Some("translate"),
            defaults: r#"{"formats":["srt"],"bilingual":false}"#,
            fields: &[
                Field { k: "formats", kind: Kind::Checks(&["srt", "vtt", "ass", "txt"]), label: Txt::C("FORMAT"), ph: NONE_TXT },
                Field { k: "bilingual", kind: Kind::Bool, label: Txt::C("BILINGUAL"), ph: NONE_TXT },
            ],
        },
    ),
    (
        "burn",
        NodeDef {
            title: Txt::C("BURN_TEXT_ONTO_VIDEO"),
            icon: "🎞️",
            color: "#a78bfa",
            ins: 1,
            outs: 1,
            needs: Some("translate"),
            defaults: r##"{"sub_share_style":false,"box":false,"box_color":"#000000","box_opacity":"60"}"##,
            fields: &[
                Field { k: "sub_share_style", kind: Kind::Bool, label: Txt::C("WF_BURN_USE_SHARED_STYLE"), ph: NONE_TXT },
                Field { k: "box", kind: Kind::Bool, label: Txt::C("BACKGROUND_BEHIND_SUBTITLES"), ph: NONE_TXT },
                Field { k: "box_color", kind: Kind::Color, label: Txt::C("BACKGROUND_COLOR"), ph: NONE_TXT },
                Field { k: "box_opacity", kind: Kind::Text, label: Txt::C("OPACITY_0_100"), ph: NONE_TXT },
            ],
        },
    ),
    (
        "ocr",
        NodeDef {
            title: Txt::C("TRANSLATE_ON_VIDEO_TEXT"),
            icon: "🔤",
            color: "#a78bfa",
            ins: 1,
            outs: 1,
            needs: Some("translate"),
            defaults: r#"{"ocr_mode":"erase","region":""}"#,
            fields: &[
                Field {
                    k: "ocr_mode",
                    kind: Kind::Select(&[Opt::C("erase", "REMOVE_OLD_TEXT_AND_REWRITE"), Opt::C("box", "COVER_WITH_AN_OVERLAY_BOX")]),
                    label: Txt::C("STYLE"),
                    ph: NONE_TXT,
                },
                Field {
                    k: "region",
                    kind: Kind::Select(&[Opt::C("", "WHOLE_FRAME"), Opt::C("0,0.667,1,0.333", "LOWER_THIRD"), Opt::C("0,0,1,0.333", "UPPER_THIRD")]),
                    label: Txt::C("TEXT_AREA"),
                    ph: NONE_TXT,
                },
            ],
        },
    ),
    (
        "frame",
        NodeDef {
            title: Txt::C("FRAME_LOGO"),
            icon: "📐",
            color: "#a78bfa",
            ins: 1,
            outs: 1,
            needs: Some("translate"),
            defaults: r#"{"vertical":"","logo_pos":""}"#,
            fields: &[
                Field {
                    k: "vertical",
                    kind: Kind::Select(&[Opt::C("", "KEEP_ORIGINAL_FRAME"), Opt::C("blur", "BLURRED_BACKGROUND"), Opt::C("crop", "CENTER_CROP")]),
                    label: Txt::C("VERTICAL_9_16_FRAME"),
                    ph: NONE_TXT,
                },
                Field {
                    k: "logo_pos",
                    kind: Kind::Select(&[
                        Opt::C("", "NO"),
                        Opt::C("tl", "TOP_LEFT"),
                        Opt::C("tr", "TOP_RIGHT"),
                        Opt::C("bl", "BOTTOM_LEFT"),
                        Opt::C("br", "BOTTOM_RIGHT"),
                    ]),
                    label: Txt::C("LOGO_IMAGE_UPLOADED_VIDEO_TAB"),
                    ph: NONE_TXT,
                },
            ],
        },
    ),
    (
        "dub",
        NodeDef {
            title: Txt::C("DUBBING"),
            icon: "🎙️",
            color: "#f59e0b",
            ins: 1,
            outs: 1,
            needs: Some("translate"),
            defaults: r#"{"tts":"sapi","voice":"","voice_profile":"","expressive":true,"keep_bg":true,"speakers":"1","speaker_voices":"","voice_fx":""}"#,
            fields: &[
                Field {
                    k: "tts",
                    kind: Kind::Select(&[fixed("sapi", "Windows (SAPI)"), fixed("piper", "Piper"), fixed("xtts", "XTTS"), Opt::C("vieneu", "VIENEU_ONNX_ENGINE"), Opt::C("vieneu-rust", "VIENEU_RUST_ENGINE"), Opt::C("api", "AI_VOICE_API")]),
                    label: Txt::C("ENGINE"),
                    ph: NONE_TXT,
                },
                Field { k: "voice", kind: Kind::Text, label: Txt::C("PIPER_VOICE"), ph: Txt::F("vi_VN-vais1000-medium") },
                Field { k: "voice_profile", kind: Kind::Text, label: Txt::C("TRAINED_VOICE_XTTS"), ph: NONE_TXT },
                Field { k: "expressive", kind: Kind::Bool, label: Txt::C("WITH_INTONATION"), ph: NONE_TXT },
                Field { k: "keep_bg", kind: Kind::Bool, label: Txt::C("KEEP_BACKGROUND_MUSIC"), ph: NONE_TXT },
                Field { k: "speakers", kind: Kind::Select(&[fixed("1", "1"), fixed("2", "2"), fixed("3", "3"), fixed("4", "4"), fixed("5", "5"), fixed("6", "6")]), label: Txt::C("READ_BY_ROLE_NUMBER_SPEAKERS"), ph: NONE_TXT },
                Field { k: "speaker_voices", kind: Kind::Text, label: Txt::C("VOICE_PER_SPEAKER"), ph: Txt::C("N_1_SAPI_2_PIPER_VOICE_NAME") },
                Field { k: "voice_fx", kind: Kind::Text, label: Txt::C("CHANGE_THE_VOICE_WHEN_SPEAKING"), ph: NONE_TXT },
            ],
        },
    ),
    (
        "agent",
        NodeDef {
            title: Txt::C("AI_AGENT_EXTERNAL"),
            icon: "🤖",
            color: "#e879f9",
            ins: 1,
            outs: 1,
            needs: Some("translate"),
            defaults: r#"{"instruction":"","skill":"*"}"#,
            fields: &[
                Field { k: "skill", kind: Kind::Skill, label: Txt::C("SKILL_FOR_THIS_AI"), ph: NONE_TXT },
                Field { k: "instruction", kind: Kind::Area, label: Txt::C("COMMAND_FOR_THE_AGENT"), ph: Txt::C("E_G_REWRITE_DIALOGUE_FRIENDLIER_USING") },
            ],
        },
    ),
    (
        "export",
        NodeDef {
            title: Txt::C("EXPORT_TO_COMPUTER"),
            icon: "💾",
            color: "#ef6b8a",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"dir":"","name":""}"#,
            fields: &[
                Field { k: "dir", kind: Kind::Text, label: Txt::C("EXPORT_FOLDER_SUBFOLDER_NAME_FULL_PATH"), ph: Txt::C("MOVIE_1_OR_D_TRANSLATE") },
                Field { k: "name", kind: Kind::Text, label: Txt::C("NAMING_PATTERN_EMPTY_GENERAL_SETTINGS"), ph: Txt::F("{name}.{lang}") },
            ],
        },
    ),
    (
        "voice",
        NodeDef {
            title: Txt::C("TRAIN_VOICE"),
            icon: "🧬",
            color: "#14b8a6",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"name":"","lang":"","ranges":"","denoise":true,"isolate":false}"#,
            fields: &[
                Field { k: "name", kind: Kind::Text, label: Txt::C("VOICE_NAME"), ph: Txt::F("giong-cua-toi") },
                Field { k: "lang", kind: Kind::Langs { auto: true }, label: Txt::C("SPOKEN_LANGUAGE"), ph: NONE_TXT },
                Field { k: "ranges", kind: Kind::Text, label: Txt::C("TIME_RANGE_OPTIONAL"), ph: Txt::F("00:10-01:30") },
                Field { k: "denoise", kind: Kind::Bool, label: Txt::C("NOISE_REDUCTION"), ph: NONE_TXT },
                Field { k: "isolate", kind: Kind::Bool, label: Txt::C("SEPARATE_FROM_BACKGROUND_MUSIC"), ph: NONE_TXT },
            ],
        },
    ),
    (
        "t_manual",
        NodeDef {
            title: Txt::C("TRIGGER_MANUAL"),
            icon: "▶️",
            color: "#22c55e",
            ins: 0,
            outs: 1,
            needs: None,
            defaults: r#"{"data":""}"#,
            fields: &[Field { k: "data", kind: Kind::Area, label: Txt::C("INPUT_DATA_JSON_OPTIONAL"), ph: Txt::F(r#"{"url": "https://…"}"#) }],
        },
    ),
    (
        "t_schedule",
        NodeDef {
            title: Txt::C("TRIGGER_SCHEDULE"),
            icon: "⏰",
            color: "#22c55e",
            ins: 0,
            outs: 1,
            needs: None,
            defaults: r#"{"every":"60","at":""}"#,
            fields: &[
                Field { k: "every", kind: Kind::Text, label: Txt::C("RUN_EVERY_MINUTES"), ph: NONE_TXT },
                Field { k: "at", kind: Kind::Text, label: Txt::C("EVERY_DAY_AT_HOUR_MINUTE"), ph: Txt::F("08:30") },
            ],
        },
    ),
    (
        "t_webhook",
        NodeDef {
            // the web hard-codes this label — kept byte-identical so both editors agree (spec §8)
            title: Txt::F("Trigger: webhook"),
            icon: "🪝",
            color: "#22c55e",
            ins: 0,
            outs: 1,
            needs: None,
            defaults: r#"{"token":""}"#,
            fields: &[Field { k: "token", kind: Kind::Hook, label: Txt::C("CALL_ADDRESS_THIS_COMPUTER_ONLY"), ph: NONE_TXT }],
        },
    ),
    (
        "t_folder",
        NodeDef {
            title: Txt::C("TRIGGER_NEW_FILE"),
            icon: "📂",
            color: "#22c55e",
            ins: 0,
            outs: 1,
            needs: None,
            defaults: r#"{"folder":"","ext":"mp4,mkv,mov"}"#,
            fields: &[
                Field { k: "folder", kind: Kind::Text, label: Txt::C("WATCHED_FOLDER"), ph: Txt::F(r"C:\Videos\moi") },
                Field { k: "ext", kind: Kind::Text, label: Txt::C("FILE_EXTENSIONS_EMPTY_ANY"), ph: NONE_TXT },
            ],
        },
    ),
    (
        "if",
        NodeDef {
            title: Txt::C("CONDITION_IF"),
            icon: "🔀",
            color: "#eab308",
            ins: 1,
            outs: 2,
            needs: None,
            defaults: r#"{"left":"","op":"contains","right":""}"#,
            fields: &[
                Field { k: "left", kind: Kind::Text, label: Txt::C("VALUE"), ph: Txt::F("{{title}}") },
                Field {
                    k: "op",
                    kind: Kind::Select(&[
                        Opt::C("contains", "CONTAINS"),
                        Opt::C("eq", "EQUALS"),
                        Opt::C("ne", "DIFFERS_FROM"),
                        Opt::C("gt", "GREATER_THAN_NUMBER"),
                        Opt::C("lt", "LESS_THAN_NUMBER"),
                        Opt::C("empty", "IS_EMPTY"),
                        Opt::C("notempty", "IS_NOT_EMPTY"),
                    ]),
                    label: Txt::C("COMPARISON"),
                    ph: NONE_TXT,
                },
                Field { k: "right", kind: Kind::Text, label: Txt::C("COMPARE_WITH"), ph: NONE_TXT },
            ],
        },
    ),
    (
        "set",
        NodeDef {
            title: Txt::C("SET_VALUES"),
            icon: "✏️",
            color: "#eab308",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"fields":"","only":false}"#,
            fields: &[
                Field { k: "fields", kind: Kind::Area, label: Txt::C("ONE_NAME_VALUE_PER_LINE"), ph: Txt::F("caption=Xem ngay: {{title}}") },
                Field { k: "only", kind: Kind::Bool, label: Txt::C("KEEP_ONLY_THESE_VALUES"), ph: NONE_TXT },
            ],
        },
    ),
    (
        "wait",
        NodeDef {
            title: Txt::C("WAIT"),
            icon: "⏳",
            color: "#eab308",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"seconds":"10"}"#,
            fields: &[Field { k: "seconds", kind: Kind::Text, label: Txt::C("SECONDS"), ph: NONE_TXT }],
        },
    ),
    (
        "http",
        NodeDef {
            title: Txt::C("HTTP_REQUEST"),
            icon: "🌍",
            color: "#38bdf8",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"method":"GET","url":"","headers":"","body":"","local":false,"retries":"0","keep_going":false}"#,
            fields: &[
                Field { k: "method", kind: Kind::Select(&[fixed("GET", "GET"), fixed("POST", "POST"), fixed("PUT", "PUT"), fixed("PATCH", "PATCH"), fixed("DELETE", "DELETE")]), label: Txt::C("METHOD"), ph: NONE_TXT },
                Field { k: "url", kind: Kind::Text, label: Txt::C("ADDRESS"), ph: Txt::F("https://api…/{{id}}") },
                Field { k: "headers", kind: Kind::Area, label: Txt::C("HEADERS_ONE_NAME_VALUE_PER_LINE"), ph: NONE_TXT },
                Field { k: "body", kind: Kind::Area, label: Txt::C("REQUEST_BODY"), ph: Txt::F(r#"{"text": "{{caption}}"}"#) },
                Field { k: "local", kind: Kind::Bool, label: Txt::C("ALLOW_LOCAL_NETWORK_ADDRESSES"), ph: NONE_TXT },
                F_RETRY,
                F_KEEP,
            ],
        },
    ),
    (
        "page",
        NodeDef {
            title: Txt::C("READ_WEB_PAGE"),
            icon: "🕸️",
            color: "#38bdf8",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"url":"{{url}}","retries":"0","keep_going":false}"#,
            fields: &[
                Field { k: "url", kind: Kind::Text, label: Txt::C("PAGE_ADDRESS"), ph: NONE_TXT },
                F_RETRY,
                F_KEEP,
            ],
        },
    ),
    (
        "ai",
        NodeDef {
            title: Txt::C("ASK_AI"),
            icon: "🧠",
            color: "#c084fc",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"prompt":"","out":"ai","retries":"0","keep_going":false}"#,
            fields: &[
                Field { k: "prompt", kind: Kind::Area, label: Txt::C("INSTRUCTION"), ph: Txt::C("WRITE_SHORT_CAPTION_TITLE") },
                Field { k: "out", kind: Kind::Text, label: Txt::C("SAVE_THE_ANSWER_AS"), ph: NONE_TXT },
                F_RETRY,
                F_KEEP,
            ],
        },
    ),
    (
        "voicefx",
        NodeDef {
            title: Txt::C("CHANGE_FILE_VOICE"),
            icon: "🎭",
            color: "#f97316",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"file":"{{path}}","voice":"","retries":"0","keep_going":false}"#,
            fields: &[
                Field { k: "file", kind: Kind::Text, label: Txt::C("AUDIO_OR_VIDEO_FILE"), ph: NONE_TXT },
                Field { k: "voice", kind: Kind::Text, label: Txt::C("VOICE"), ph: NONE_TXT },
                F_RETRY,
                F_KEEP,
            ],
        },
    ),
    (
        // ffmpeg on the server (Flows.cs `Reframe`); the new file becomes {{video}} for the next block
        "reframe",
        NodeDef {
            title: Txt::C("REFRAME"),
            icon: "🔳",
            color: "#f97316",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r##"{"file":"{{video}}","size":"9:16","mode":"crop","color":"#000000","retries":"0","keep_going":false}"##,
            fields: &[
                Field { k: "file", kind: Kind::Text, label: Txt::F("File video"), ph: NONE_TXT },
                Field {
                    k: "size",
                    kind: Kind::Select(&[fixed("9:16", "9:16 (1080×1920)"), fixed("1:1", "1:1 (1080×1080)"), fixed("16:9", "16:9 (1920×1080)"), fixed("4:5", "4:5 (1080×1350)")]),
                    label: Txt::C("TARGET_FRAME"),
                    ph: NONE_TXT,
                },
                Field {
                    k: "mode",
                    kind: Kind::Select(&[Opt::C("crop", "CENTER_CROP"), Opt::C("blur", "BLURRED_BACKGROUND"), Opt::C("pad", "ADD_BORDER")]),
                    label: Txt::C("STYLE"),
                    ph: NONE_TXT,
                },
                Field { k: "color", kind: Kind::Color, label: Txt::C("BACKGROUND_COLOR"), ph: NONE_TXT },
                F_RETRY,
                F_KEEP,
            ],
        },
    ),
    (
        // the browser renders an HTML template into an MP4 on the server (Flows.cs ComposeNode). The web's template and
        // size pickers read live lists; here they are plain text, which stays pref-compatible, like the voices above.
        "compose",
        NodeDef {
            title: Txt::C("COMPOSE"),
            icon: "🎬",
            color: "#f97316",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"template":"","html":"","data":"","size":"1280x720","fps":"30","seconds":"","audio":"","retries":"0","keep_going":false}"#,
            fields: &[
                Field { k: "template", kind: Kind::Text, label: Txt::C("COMPOSE_TEMPLATE"), ph: NONE_TXT },
                Field { k: "html", kind: Kind::Area, label: Txt::C("COMPOSE_HTML_LABEL"), ph: Txt::F("<!doctype html>… window.__seek = t => {}") },
                Field { k: "data", kind: Kind::Area, label: Txt::C("COMPOSE_DATA"), ph: Txt::F(r#"{"title": "…"}"#) },
                Field { k: "size", kind: Kind::Text, label: Txt::C("COMPOSE_RESOLUTION"), ph: Txt::F("1280x720") },
                Field { k: "fps", kind: Kind::Text, label: Txt::C("COMPOSE_FPS"), ph: Txt::F("30") },
                Field { k: "seconds", kind: Kind::Text, label: Txt::C("COMPOSE_DURATION"), ph: Txt::F("5") },
                Field { k: "audio", kind: Kind::Text, label: Txt::C("COMPOSE_AUDIO"), ph: Txt::F("{{audio}}") },
                F_RETRY,
                F_KEEP,
            ],
        },
    ),
    (
        // ffmpeg cuts the video into scenes and grabs one frame each (Flows.cs AnalyzeNode); with useAi the vision model
        // also names and plans every scene. Out: {{scenes}} and {{sceneCount}} for the next block.
        "analyze",
        NodeDef {
            title: Txt::C("ANALYZE"),
            icon: "🔍",
            color: "#f97316",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"file":"{{video}}","useAi":false,"exportRoot":"","retries":"0","keep_going":false}"#,
            fields: &[
                Field { k: "file", kind: Kind::Text, label: Txt::C("ANALYZE_FILE_LABEL"), ph: Txt::C("ANALYZE_FILE_PH") },
                Field { k: "useAi", kind: Kind::Bool, label: Txt::C("ANALYZE_USE_AI"), ph: NONE_TXT },
                Field { k: "exportRoot", kind: Kind::Text, label: Txt::C("EXPORT_FOLDER_SUBFOLDER_NAME_FULL_PATH"), ph: NONE_TXT },
                F_RETRY,
                F_KEEP,
            ],
        },
    ),
    (
        "social",
        NodeDef {
            title: Txt::C("SOCIAL_POSTING"),
            icon: "📣",
            color: "#fb7185",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"platforms":[],"video":"{{video}}","title":"{{name}}","description":"","comment":"","video_url":"","privacy":"public","delay":"0","kids":false,"synthetic":false,"retries":"0","keep_going":false}"#,
            fields: &[
                Field { k: "platforms", kind: Kind::Checks(&["youtube", "facebook", "instagram", "threads"]), label: Txt::C("POSTING_DESTINATION"), ph: NONE_TXT },
                Field { k: "video", kind: Kind::Text, label: Txt::F("File video"), ph: NONE_TXT },
                Field { k: "title", kind: Kind::Text, label: Txt::C("TITLE"), ph: NONE_TXT },
                Field { k: "description", kind: Kind::Area, label: Txt::C("DESCRIPTION"), ph: NONE_TXT },
                Field { k: "comment", kind: Kind::Area, label: Txt::C("FIRST_COMMENT_AFFILIATE_LINK"), ph: NONE_TXT },
                Field { k: "video_url", kind: Kind::Text, label: Txt::C("PUBLIC_VIDEO_LINK_THREADS"), ph: NONE_TXT },
                Field { k: "privacy", kind: Kind::Select(&[Opt::C("public", "PUBLIC"), Opt::C("unlisted", "UNLISTED"), Opt::C("private", "PRIVATE")]), label: Txt::C("VISIBILITY_YOUTUBE"), ph: NONE_TXT },
                Field { k: "delay", kind: Kind::Text, label: Txt::C("POST_AFTER_MINUTES"), ph: NONE_TXT },
                Field { k: "kids", kind: Kind::Bool, label: Txt::C("MADE_FOR_KIDS"), ph: NONE_TXT },
                Field { k: "synthetic", kind: Kind::Bool, label: Txt::C("CONTAINS_AI_MADE_ALTERED_CONTENT"), ph: NONE_TXT },
                F_RETRY,
                F_KEEP,
            ],
        },
    ),
    (
        "notify",
        NodeDef {
            title: Txt::C("SEND_BOT_MESSAGE"),
            icon: "💬",
            color: "#fb7185",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"platform":"telegram","bot":"","to":"","text":"","retries":"0","keep_going":false}"#,
            fields: &[
                Field { k: "platform", kind: Kind::Select(&[fixed("telegram", "Telegram"), fixed("discord", "Discord")]), label: Txt::C("CHANNEL"), ph: NONE_TXT },
                Field { k: "bot", kind: Kind::Text, label: Txt::C("BOT_NAME_EMPTY_FIRST_ENABLED_BOT"), ph: NONE_TXT },
                Field { k: "to", kind: Kind::Text, label: Txt::C("RECIPIENT_ID_EMPTY_ADMIN_BOT_CHANNEL"), ph: NONE_TXT },
                Field { k: "text", kind: Kind::Area, label: Txt::C("CONTENT"), ph: Txt::F("Xong: {{name}}") },
                F_RETRY,
                F_KEEP,
            ],
        },
    ),
    (
        "write",
        NodeDef {
            title: Txt::C("WF_WRITE_FILE"),
            icon: "🗒️",
            color: "#fb7185",
            ins: 1,
            outs: 1,
            needs: None,
            defaults: r#"{"file":"ghi-chu.txt","text":"","append":true}"#,
            fields: &[
                Field { k: "file", kind: Kind::Text, label: Txt::C("FILE_NAME_INSIDE_EXPORT_FOLDER"), ph: NONE_TXT },
                Field { k: "text", kind: Kind::Area, label: Txt::C("CONTENT"), ph: Txt::F("{{date}} {{title}}") },
                Field { k: "append", kind: Kind::Bool, label: Txt::C("APPEND"), ph: NONE_TXT },
            ],
        },
    ),
];

/// The two fields every block that talks to something offers (workflow.js:77–78 appends them to its `fields`).
pub(super) const RETRY_OPTS: &[Opt] = &[fixed("0", "0"), fixed("1", "1"), fixed("2", "2"), fixed("3", "3")];

pub(super) const F_RETRY: Field = Field { k: "retries", kind: Kind::Select(RETRY_OPTS), label: Txt::C("RETRIES_ON_ERROR"), ph: NONE_TXT };

pub(super) const F_KEEP: Field = Field { k: "keep_going", kind: Kind::Bool, label: Txt::C("CONTINUE_AFTER_AN_ERROR"), ph: NONE_TXT };

pub(super) fn node_def(t: &str) -> Option<&'static NodeDef> {
    T.iter().find(|(k, _)| *k == t).map(|(_, v)| v)
}

pub(super) fn type_title(t: &str, cx: &App) -> SharedString {
    node_def(t).map(|d| d.title.show(cx)).unwrap_or_else(|| t.to_string().into())
}

pub(super) fn type_icon(t: &str) -> &'static str {
    node_def(t).map(|d| d.icon).unwrap_or("?")
}

pub(super) fn type_color(t: &str) -> &'static str {
    node_def(t).map(|d| d.color).unwrap_or("#888888")
}

pub(super) fn hex_rgb(hex: &str) -> u32 {
    let h = hex.trim_start_matches('#');
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(h, 16).unwrap_or(0x888888)).unwrap_or(0x888888)
}

/// The palette groups exactly as `GROUPS` in workflow.js ("Trigger" and "Video" are plain strings there too).
pub(super) static GROUPS: &[(Txt, &[&str])] = &[
    (Txt::F("Trigger"), &["t_manual", "t_schedule", "t_webhook", "t_folder"]),
    (Txt::F("Video"), &["source_file", "source_local", "source_link", "translate", "subs", "burn", "ocr", "frame", "dub", "agent", "export", "voice"]),
    (Txt::C("DATA"), &["if", "set", "wait", "http", "page", "ai", "voicefx", "reframe", "compose", "analyze"]),
    (Txt::C("SEND_OUT"), &["social", "notify", "write"]),
];

pub(super) const COLOR_SWATCHES: &[&str] = &["#000000", "#14213d", "#222222", "#333333", "#ffffff", "#ff6b6b"];
