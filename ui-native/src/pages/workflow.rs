//! Workflow page (GPUI-17, porting `modules/auto/WorkflowPage.jsx` + `workflow/WorkflowNode.jsx` + `workflow/RunList.jsx`):
//! a node canvas where blocks are placed and wired together. The graph logic mirrors `frontend/src/lib/workflow.js`
//! exactly, so a flow saved here opens unchanged in the web editor and in the server engine (`Flows.cs`).
//!
//! v1+v2 (this file): canvas pan, node drag, drag-a-wire from port to port, click a wire to cut it, palette add,
//! data-driven property panel, `vt-workflow` pref roundtrip with the freshly compiled `job` of every server flow,
//! video-only run through `/api/jobs*`, server run + history + stop, trigger enable, import/export JSON,
//! duplicate/delete flow.
//! v3: undo/redo per workflow, keyboard (Tab, arrows, Delete, C / Enter wiring, Esc), "connect to…", zoom
//! (Ctrl+wheel, − / + / ⤢) with a first view that fits the whole flow.
//! Not here yet: palette search, drag-from-palette, hover-to-delete wires (clicking near a wire cuts it).
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, AnyView, App, Bounds, Context, Entity, Focusable as _, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, PromptLevel,
    ScrollEvent, SharedString, Subscription, Window, canvas, div, point, prelude::*, px, rgb, rgba,
};
use gpui_component::{
    ActiveTheme, Disableable as _, Sizable as _,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
};
use serde_json::{json, Map, Value};

use crate::kit::{self, encode, from_server, request, text, tx, tx_with, Method};
use crate::pages::agent::file_url;
use crate::pages::source::{parse_common_settings, parse_skills, BUILTIN_SKILLS, CommonSettings, LANGS, MODELS, SKILL_MAX, SkillsData};

/// Node box size, the same `W`/`HEAD` as in workflow.js.
/// Past this long without a render the page counts as hidden.
const HIDDEN: Duration = Duration::from_secs(7);
const W: f32 = 236.;
/// The palette that floats over the left edge of the canvas, with its margins.
const PALETTE_W: f32 = 236.;
/// The height the folded palette (its header only) covers at the top left of the canvas.
const PALETTE_TOP: f32 = 48.;
const HEAD: f32 = 36.;
/// The drawn body keeps a fixed height so hit-testing needs no layout query (the web measures the DOM).
const NODE_H: f32 = 96.;
/// Click radius around a port dot that starts (or lands) a wire.
const PORT_HIT: f32 = 12.;
/// How close to a wire's polyline a background click must land to cut it.
const WIRE_HIT: f32 = 9.;
const MAX_AGENT: usize = SKILL_MAX;

/// The twelve media block types (`GROUPS[1]` in workflow.js): a graph using only these runs from this page.
const MEDIA: &[&str] = &["source_file", "source_local", "source_link", "translate", "subs", "burn", "ocr", "frame", "dub", "agent", "export", "voice"];

fn is_media(t: &str) -> bool {
    MEDIA.contains(&t)
}

// --------------------------------------------------------------------- block table (T in workflow.js)

/// A label that is either an i18n code or a fixed string kept identical to the web (which hard-codes some).
#[derive(Clone, Copy, PartialEq)]
enum Txt {
    C(&'static str),
    F(&'static str),
}

impl Txt {
    fn show(self, cx: &App) -> SharedString {
        match self {
            Txt::C(code) => tx(cx, code),
            Txt::F(s) => s.into(),
        }
    }
}

/// One choice inside a select field: a stored value plus its label (code or fixed).
#[derive(Clone, Copy)]
enum Opt {
    C(&'static str, &'static str),
    F(&'static str, &'static str),
}

impl Opt {
    fn value(self) -> &'static str {
        match self {
            Opt::C(v, _) | Opt::F(v, _) => v,
        }
    }
    fn label(self, cx: &App) -> SharedString {
        match self {
            Opt::C(_, code) => tx(cx, code),
            Opt::F(_, s) => s.into(),
        }
    }
}

const fn fixed(v: &'static str, l: &'static str) -> Opt {
    Opt::F(v, l)
}

/// The property-panel widget for one config key (the kinds of `NodeField.jsx`). The web `voices` and `voicefx`
/// pickers read live lists from the server; here the raw string is edited as text, which stays pref-compatible.
#[derive(Clone, Copy)]
enum Kind {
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
struct Field {
    k: &'static str,
    kind: Kind,
    label: Txt,
    ph: Txt,
}

/// The web's `when` of a field (workflow.js `T`): the AI's speech model only shows with the AI engine.
fn field_shown(f: &Field, config: &Map<String, Value>) -> bool {
    match f.k {
        "asr_model" => config.get("asr_engine").and_then(Value::as_str) == Some("api"),
        // the burn block's own box fields step aside when the shared subtitle style is used (Video tab)
        "box" | "box_color" | "box_opacity" => config.get("sub_share_style").and_then(Value::as_bool) != Some(true),
        _ => true,
    }
}

#[derive(Clone, Copy)]
struct NodeDef {
    title: Txt,
    icon: &'static str,
    color: &'static str,
    ins: u8,
    outs: u8,
    needs: Option<&'static str>,
    fields: &'static [Field],
    /// JSON text of `def` (the initial config), parsed whenever a node of this type is created or cleaned in.
    defaults: &'static str,
}

const NONE_TXT: Txt = Txt::F("");

static T: &[(&str, NodeDef)] = &[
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
const RETRY_OPTS: &[Opt] = &[fixed("0", "0"), fixed("1", "1"), fixed("2", "2"), fixed("3", "3")];
const F_RETRY: Field = Field { k: "retries", kind: Kind::Select(RETRY_OPTS), label: Txt::C("RETRIES_ON_ERROR"), ph: NONE_TXT };
const F_KEEP: Field = Field { k: "keep_going", kind: Kind::Bool, label: Txt::C("CONTINUE_AFTER_AN_ERROR"), ph: NONE_TXT };

fn node_def(t: &str) -> Option<&'static NodeDef> {
    T.iter().find(|(k, _)| *k == t).map(|(_, v)| v)
}

fn type_title(t: &str, cx: &App) -> SharedString {
    node_def(t).map(|d| d.title.show(cx)).unwrap_or_else(|| t.to_string().into())
}

fn type_icon(t: &str) -> &'static str {
    node_def(t).map(|d| d.icon).unwrap_or("?")
}

fn type_color(t: &str) -> &'static str {
    node_def(t).map(|d| d.color).unwrap_or("#888888")
}

fn hex_rgb(hex: &str) -> u32 {
    let h = hex.trim_start_matches('#');
    (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(h, 16).unwrap_or(0x888888)).unwrap_or(0x888888)
}

/// The palette groups exactly as `GROUPS` in workflow.js ("Trigger" and "Video" are plain strings there too).
static GROUPS: &[(Txt, &[&str])] = &[
    (Txt::F("Trigger"), &["t_manual", "t_schedule", "t_webhook", "t_folder"]),
    (Txt::F("Video"), &["source_file", "source_local", "source_link", "translate", "subs", "burn", "ocr", "frame", "dub", "agent", "export", "voice"]),
    (Txt::C("DATA"), &["if", "set", "wait", "http", "page", "ai", "voicefx", "reframe", "compose", "analyze"]),
    (Txt::C("SEND_OUT"), &["social", "notify", "write"]),
];

const COLOR_SWATCHES: &[&str] = &["#000000", "#14213d", "#222222", "#333333", "#ffffff", "#ff6b6b"];

// --------------------------------------------------------------------- model

#[derive(Clone, Debug, PartialEq)]
struct WfNode {
    id: String,
    r#type: String,
    x: f64,
    y: f64,
    config: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
struct Edge {
    from: String,
    to: String,
    /// 0 = the single output or the true branch of an `if`; 1 = the false branch (the third JSON element).
    port: u8,
}

#[derive(Clone, Debug, PartialEq)]
struct WfFlow {
    id: String,
    name: String,
    enabled: bool,
    nodes: Vec<WfNode>,
    edges: Vec<Edge>,
}

#[derive(Clone, Debug)]
struct Wf {
    current: String,
    flows: Vec<WfFlow>,
}

impl Wf {
    fn flow(&self) -> Option<&WfFlow> {
        self.flows.iter().find(|f| f.id == self.current)
    }
    fn flow_mut(&mut self) -> Option<&mut WfFlow> {
        self.flows.iter_mut().find(|f| f.id == self.current)
    }
}

impl WfFlow {
    fn node(&self, id: &str) -> Option<&WfNode> {
        self.nodes.iter().find(|n| n.id == id)
    }
    fn free_id(&self) -> String {
        let mut i = self.nodes.len() + 1;
        while self.nodes.iter().any(|n| n.id == format!("n{i}")) {
            i += 1;
        }
        format!("n{i}")
    }
}

/// `uid(prefix, bytes)` from workflow.js: random bytes as hex. Time and a counter mixed through splitmix64 —
/// ids and webhook tokens only need to be unpredictable between this app's own runs.
fn uid(prefix: &str, bytes: usize) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mut state = time ^ COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);
    let mut out = String::with_capacity(prefix.len() + bytes * 2);
    out.push_str(prefix);
    for _ in 0..bytes {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        out.push_str(&format!("{:02x}", (z & 0xff) as u8));
    }
    out
}

/// JS `/^\w{min,max}$/` (ASCII word characters only).
fn is_word(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn clean_node_id(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(20).collect()
}

/// JS `Math.max(0, +value || 0)` for canvas coordinates (`""`, `null`, garbage → 0).
fn js_num(v: &Value) -> f64 {
    let n = match v {
        Value::Number(_) => v.as_f64().unwrap_or(0.0),
        Value::Bool(b) => i64::from(*b) as f64,
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    };
    if n.is_nan() {
        0.0
    } else {
        n.max(0.0)
    }
}

fn str_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// JS `typeof v === typeof def[k] && Array.isArray(v) === Array.isArray(def[k])`
/// (null has typeof "object", so it only passes against an object default, which none here are).
fn type_ok(v: &Value, d: &Value) -> bool {
    matches!(
        (v, d),
        (Value::String(_), Value::String(_)) | (Value::Bool(_), Value::Bool(_)) | (Value::Array(_), Value::Array(_)) | (Value::Number(_), Value::Number(_)) | (Value::Null, Value::Object(_))
    )
}

/// `clean(g)`: known types only, known config keys of the right type, edges between real nodes, the `if`
/// false-branch port kept, a fresh webhook token when the stored one is unusable. Guards imported JSON too.
fn clean_graph(v: &Value) -> (Vec<WfNode>, Vec<Edge>) {
    let mut nodes: Vec<WfNode> = Vec::new();
    let empty: Vec<Value> = Vec::new();
    for (i, n) in v["nodes"].as_array().unwrap_or(&empty).iter().filter(|n| n["type"].as_str().is_some_and(|t| node_def(t).is_some())).take(60).enumerate() {
        let ty = n["type"].as_str().unwrap_or_default().to_string();
        let mut config: Map<String, Value> = serde_json::from_str(node_def(&ty).unwrap().defaults).unwrap_or_default();
        for (k, val) in n["config"].as_object().cloned().unwrap_or_default() {
            // unknown keys are dropped as on the web (clean() also caps their size); block_defaults_match_the_web
            // keeps this window's keys equal to the web's, so nothing the web stores is lost here
            if let Some(d) = config.get(&k) {
                if type_ok(&val, d) {
                    config.insert(k, val);
                }
            }
        }
        if ty == "t_webhook" && !config.get("token").and_then(Value::as_str).is_some_and(|t| is_word(t, 24, 64)) {
            config.insert("token".into(), json!(uid("", 16)));
        }
        // JS `String(n.id)` of a missing id is "undefined", of a JSON null "null" — both survive the cleaner
        let raw_id = match n.get("id") {
            None => "undefined".to_string(),
            Some(Value::Null) => "null".to_string(),
            Some(other) => str_of(other),
        };
        let id = clean_node_id(&raw_id);
        nodes.push(WfNode {
            id: if id.is_empty() { format!("i{i}") } else { id },
            r#type: ty,
            x: js_num(&n["x"]),
            y: js_num(&n["y"]),
            config,
        });
    }
    let ids: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let mut edges = Vec::new();
    for e in v["edges"].as_array().unwrap_or(&empty) {
        let [a, b, rest @ ..] = e.as_array().map(Vec::as_slice).unwrap_or(&[]) else { continue };
        let (Some(a), Some(b)) = (a.as_str(), b.as_str()) else { continue };
        if a == b || !ids.contains(a) || !ids.contains(b) {
            continue;
        }
        let from_if = nodes.iter().any(|n| n.id == a && n.r#type == "if");
        let port = if rest.first().is_some_and(|p| p.as_i64() == Some(1)) && from_if { 1 } else { 0 };
        edges.push(Edge { from: a.into(), to: b.into(), port });
    }
    (nodes, edges)
}

/// The graph the first run seeds: link → dịch → subs + burn → export (workflow.js `sample`).
fn sample_graph() -> Value {
    json!({
        "nodes": [
            { "id": "n1", "type": "source_link", "x": 20, "y": 60, "config": { "url": "" } },
            { "id": "n2", "type": "translate", "x": 300, "y": 40, "config": { "tgt": "vi", "src": "", "model": "small", "denoise": false, "from": "", "to": "" } },
            { "id": "n3", "type": "subs", "x": 580, "y": 20, "config": { "formats": ["srt", "vtt"], "bilingual": false } },
            { "id": "n4", "type": "burn", "x": 580, "y": 330, "config": { "box": false, "box_color": "#000000", "box_opacity": "60" } },
            { "id": "n5", "type": "export", "x": 860, "y": 100, "config": { "dir": "", "name": "" } }
        ],
        "edges": [["n1", "n2"], ["n2", "n3"], ["n2", "n4"], ["n3", "n5"], ["n4", "n5"]]
    })
}

/// The second template (workflow.js `linkToPost`): link → dịch → lồng tiếng → export → 9:16 → đăng. No trigger, and the
/// post block starts with no platform ticked and YouTube private: nothing is published until the user chooses.
fn link_to_post_graph() -> Value {
    let def = |ty: &str, change: Value| {
        let mut c: Value = serde_json::from_str(node_def(ty).map_or("{}", |d| d.defaults)).unwrap_or_default();
        if let (Some(c), Some(more)) = (c.as_object_mut(), change.as_object()) {
            c.extend(more.clone());
        }
        c
    };
    let ids = ["n1", "n2", "n3", "n4", "n5", "n6"];
    let kinds = [
        ("source_link", json!({})),
        ("translate", json!({})),
        ("dub", json!({})),
        ("export", json!({})),
        ("reframe", json!({ "mode": "blur" })),
        ("social", json!({ "privacy": "private" })),
    ];
    let nodes: Vec<Value> =
        kinds.into_iter().enumerate().map(|(i, (ty, change))| json!({ "id": ids[i], "type": ty, "x": 20 + 280 * i as i64, "y": if i == 0 { 60 } else { 40 }, "config": def(ty, change) })).collect();
    json!({ "nodes": nodes, "edges": [["n1", "n2"], ["n2", "n3"], ["n3", "n4"], ["n4", "n5"], ["n5", "n6"]] })
}

/// `cleanStore`: the stored form with many named workflows; a bare graph saved by an older version becomes the
/// first flow, damaged or missing data seeds the sample.
fn clean_store(data: Option<&Value>) -> Wf {
    let list: Vec<Value> = match data {
        Some(d) if d["flows"].is_array() => d["flows"].as_array().cloned().unwrap_or_default().into_iter().take(50).collect(),
        Some(d) if d["nodes"].is_array() => vec![d.clone()],
        _ => vec![sample_graph()],
    };
    let mut flows: Vec<WfFlow> = Vec::new();
    for (i, f) in list.iter().enumerate() {
        let id = f["id"].as_str().filter(|s| is_word(s, 1, 40)).map(str::to_string).unwrap_or_else(|| uid("f", 6));
        let name_raw = match &f["name"] {
            Value::String(s) if !s.is_empty() => s.clone(),
            Value::Number(n) if n.to_string() != "0" => n.to_string(),
            _ => format!("Workflow {}", i + 1),
        };
        let name: String = name_raw.chars().take(80).collect();
        let enabled = f["enabled"].as_bool() == Some(true);
        let (nodes, edges) = clean_graph(f);
        flows.push(WfFlow { id, name, enabled, nodes, edges });
    }
    if flows.is_empty() {
        let (nodes, edges) = clean_graph(&sample_graph());
        flows.push(WfFlow { id: uid("f", 6), name: "Workflow 1".into(), enabled: false, nodes, edges });
    }
    let current = data
        .and_then(|d| d["current"].as_str())
        .filter(|c| flows.iter().any(|f| f.id == *c))
        .map(str::to_string)
        .unwrap_or_else(|| flows[0].id.clone());
    Wf { current, flows }
}

/// The flows to write: the stored ones (`fresh`) with this window's changes since it read `seen` (`mine`), by id —
/// a flow deleted here goes, one made here is added, one edited here takes only the fields edited (name, on/off,
/// the graph). A flow changed elsewhere and not here, or deleted elsewhere, stays as stored.
fn merge_flows(seen: &[WfFlow], mine: &[WfFlow], fresh: &[WfFlow]) -> Vec<WfFlow> {
    let find = |list: &[WfFlow], id: &str| list.iter().find(|f| f.id == id).cloned();
    let mut out: Vec<WfFlow> = fresh
        .iter()
        .filter_map(|f| match (find(seen, &f.id), find(mine, &f.id)) {
            (Some(_), None) => None, // deleted here
            (Some(was), Some(now)) => {
                let mut f = f.clone();
                if now.name != was.name {
                    f.name = now.name;
                }
                if now.enabled != was.enabled {
                    f.enabled = now.enabled;
                }
                if now.nodes != was.nodes || now.edges != was.edges {
                    (f.nodes, f.edges) = (now.nodes, now.edges);
                }
                Some(f)
            }
            (None, Some(now)) => Some(now), // made here under an id the store also has now: this window's
            (None, None) => Some(f.clone()),
        })
        .collect();
    out.extend(mine.iter().filter(|m| !seen.iter().any(|s| s.id == m.id) && !fresh.iter().any(|f| f.id == m.id)).cloned());
    out
}

/// The body of `POST /api/flows/{id}/run`: `sure` only once the user said yes to running after a cut run.
fn run_body(sure: bool) -> Value {
    if sure { json!({ "sure": true }) } else { json!({}) }
}

/// A run refused because the last one was cut after its post block began asks the user; a run already sent with
/// `sure` is never asked again.
fn run_needs_yes(code: Option<&str>, sure: bool) -> bool {
    !sure && code == Some("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS")
}

/// The run list of flow `id` after a read of `/api/flows/runs`, the newest first (Flows.cs inserts at 0).
/// A refused read (503 FILE_USE_TRY_AGAIN_LATER while the history file is held; the plain Python server has no
/// engine) keeps quiet like RunList.jsx and keeps what was shown for this flow: emptied, a live run would vanish and
/// its 1 s polling stop.
fn runs_after(old: Vec<Value>, old_for: &str, id: &str, answer: Result<Value, String>) -> Vec<Value> {
    match answer {
        Ok(v) => v.as_array().cloned().unwrap_or_default().into_iter().filter(|r| r["flow"].as_str() == Some(id)).collect(),
        Err(_) if old_for == id => old,
        Err(_) => Vec::new(),
    }
}

/// A run's error line (RunList.jsx `runError`): with a code, the block it stopped at by its title (`errorNode` is the
/// block's type). Without a code the server's sentence already starts with the node (Flows.cs SetError).
fn run_error(r: &Value, said: impl Fn(Option<&str>, Option<&[Value]>, &str) -> String, words: impl Fn(&str, &[&str]) -> String) -> Option<String> {
    let (code, error) = (r["errorCode"].as_str(), r["error"].as_str().unwrap_or_default());
    if error.is_empty() && code.is_none() {
        return None;
    }
    let msg = said(code, r["errorArgs"].as_array().map(Vec::as_slice), error);
    Some(match r["errorNode"].as_str().filter(|s| !s.is_empty() && code.is_some()) {
        Some(node) => {
            let title = match node_def(node).map(|d| d.title) {
                Some(Txt::C(code)) => words(code, &[]),
                Some(Txt::F(fixed)) => fixed.to_string(),
                None => node.to_string(),
            };
            words("LABEL_VALUE", &[&title, &msg])
        }
        None => msg,
    })
}

/// What a block gave out, short enough for the run list: its start and its end. A block adds its own fields after
/// the item's (Flows.cs `With`), so the end is where an HTTP block's `location` of a 3xx answer is.
fn block_sample(ns: &Value) -> Option<String> {
    let sample = ns["sample"].as_str().filter(|s| !s.is_empty() && *s != "[]")?;
    let all: Vec<char> = sample.chars().collect();
    if all.len() <= 240 {
        return Some(sample.to_string());
    }
    Some(format!("{} … {}", all[..140].iter().collect::<String>(), all[all.len() - 100..].iter().collect::<String>()))
}

// --------------------------------------------------------------------- (de)serialisation for the pref and the API

/// Integers go out without a decimal point so the text matches what the web writes.
fn num_json(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

fn node_json(n: &WfNode) -> Value {
    json!({ "id": n.id, "type": n.r#type, "x": num_json(n.x), "y": num_json(n.y), "config": n.config })
}

fn edge_json(e: &Edge) -> Value {
    if e.port == 1 {
        json!([e.from, e.to, 1])
    } else {
        json!([e.from, e.to])
    }
}

fn flow_json(f: &WfFlow, job: Option<&Value>) -> Value {
    let mut v = json!({
        "id": f.id,
        "name": f.name,
        "enabled": f.enabled,
        "nodes": f.nodes.iter().map(node_json).collect::<Vec<_>>(),
        "edges": f.edges.iter().map(edge_json).collect::<Vec<_>>(),
    });
    if let Some(j) = job {
        v["job"] = j.clone();
    }
    v
}

/// The `vt-workflow` pref text, exactly the shape web writes: `{current, flows:[…plus job when server-run…]}`.
fn store_json(wf: &Wf, st: &SkillTexts, common: &Map<String, Value>, err_text: &dyn Fn(&WfError) -> String) -> String {
    let flows: Vec<Value> = wf
        .flows
        .iter()
        .map(|f| {
            let job = if on_server(f) { server_job_json(f, st, common, err_text) } else { None };
            flow_json(f, job.as_ref())
        })
        .collect();
    json!({ "current": wf.current, "flows": flows }).to_string()
}

/// `onServer`: any block outside the twelve media types makes the server run the workflow.
fn on_server(f: &WfFlow) -> bool {
    f.nodes.iter().any(|n| !is_media(&n.r#type))
}

/// A schedule/folder/webhook trigger exists: the toolbar shows the enable checkbox and runs keep arriving.
fn listening(f: &WfFlow) -> bool {
    f.nodes.iter().any(|n| n.r#type.starts_with("t_") && n.r#type != "t_manual")
}

// --------------------------------------------------------------------- graph edits

/// `reach(edges, from, forward)`: everything reachable through the wires, in one direction or the other.
fn reach(edges: &[Edge], from: &str, forward: bool) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut q = vec![from.to_string()];
    while let Some(x) = q.pop() {
        for e in edges {
            let (here, next) = if forward { (&e.from, &e.to) } else { (&e.to, &e.from) };
            if *here == x && !seen.contains(next.as_str()) {
                seen.insert(next.clone());
                q.push(next.clone());
            }
        }
    }
    seen
}

#[derive(Clone, Debug, PartialEq)]
struct WfError {
    code: &'static str,
    /// an extra piece the message fills in: the node type for NEEDS_TRANSLATE…
    arg: Option<String>,
}

impl WfError {
    fn show(&self, cx: &App) -> String {
        match self.arg.as_deref() {
            Some(t) => tx_with(cx, self.code, &[&type_title(t, cx)]).to_string(),
            None => tx(cx, self.code).to_string(),
        }
    }
}

/// `newNode(type, id, x, y)`: the type's defaults, rounded position, fresh webhook token.
fn new_node(ty: &str, id: String, x: f64, y: f64) -> WfNode {
    let mut config: Map<String, Value> = serde_json::from_str(node_def(ty).map(|d| d.defaults).unwrap_or("{}")).unwrap_or_default();
    if ty == "t_webhook" {
        config.insert("token".into(), json!(uid("", 16)));
    }
    WfNode { id, r#type: ty.to_string(), x: x.max(0.).round(), y: y.max(0.).round(), config }
}

/// `addEdge` with all its guards: no self-loop, both ports exist, no duplicate (per port), no cycle.
/// Silent where the web silently returns; the loop case reports so the page can show the message.
fn add_edge(flow: &mut WfFlow, a: &str, b: &str, side: u8) -> Result<(), WfError> {
    let (Some(from), Some(to)) = (flow.node(a), flow.node(b)) else { return Ok(()) };
    let ins = node_def(&to.r#type).map_or(0, |d| d.ins);
    let outs = node_def(&from.r#type).map_or(0, |d| d.outs);
    if a == b || ins == 0 || outs == 0 || side >= outs {
        return Ok(());
    }
    if flow.edges.iter().any(|e| e.from == a && e.to == b && e.port == side) {
        return Ok(());
    }
    if reach(&flow.edges, b, true).contains(a) {
        return Err(WfError { code: "CONNECTION_WOULD_CREATE_LOOP", arg: None });
    }
    flow.edges.push(Edge { from: a.into(), to: b.into(), port: side });
    Ok(())
}

fn remove_node(flow: &mut WfFlow, id: &str) {
    flow.nodes.retain(|n| n.id != id);
    flow.edges.retain(|e| e.from != id && e.to != id);
}

fn wired(flow: &WfFlow, a: &str, b: &str, side: u8) -> bool {
    flow.edges.iter().any(|e| e.from == a && e.to == b && e.port == side)
}

/// `toggleEdge`: an existing wire is removed, a new one goes through `add_edge` (no doubles, no loops).
fn toggle_edge(flow: &mut WfFlow, a: &str, b: &str, side: u8) -> Result<(), WfError> {
    if wired(flow, a, b, side) {
        flow.edges.retain(|e| !(e.from == a && e.to == b && e.port == side));
        return Ok(());
    }
    add_edge(flow, a, b, side)
}

/// `targets(n)`: the "connect to…" list of a block — (target id, output side, 1-based number, already wired)
/// for every other block with an input, for each output of the block.
fn targets(flow: &WfFlow, id: &str) -> Vec<(String, u8, usize, bool)> {
    let outs = flow.node(id).and_then(|n| node_def(&n.r#type)).map_or(0, |d| d.outs);
    (0..outs)
        .flat_map(|side| {
            flow.nodes.iter().enumerate().filter(move |(_, m)| m.id != id && node_def(&m.r#type).is_some_and(|d| d.ins > 0)).map(move |(i, m)| (m.id.clone(), side, i + 1, wired(flow, id, &m.id, side)))
        })
        .collect()
}

/// Tab order of the blocks: left to right, then top to bottom (the web sorts by x, then y).
fn focus_order(nodes: &[WfNode]) -> Vec<String> {
    let mut order: Vec<&WfNode> = nodes.iter().collect();
    order.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    order.into_iter().map(|n| n.id.clone()).collect()
}

/// The block after (or before) `from` in tab order; the first one when nothing is focused yet.
fn focus_step(nodes: &[WfNode], from: Option<&str>, back: bool) -> Option<String> {
    let order = focus_order(nodes);
    match from.and_then(|id| order.iter().position(|x| x == id)) {
        None => order.into_iter().next(),
        Some(i) if back => i.checked_sub(1).map(|j| order[j].clone()),
        Some(i) => order.get(i + 1).cloned(),
    }
}

/// An arrow-key move, kept inside the web's 2600 × 1800 world.
fn nudge(n: &mut WfNode, dx: f64, dy: f64) {
    n.x = (n.x + dx).clamp(0., 2600. - f64::from(W));
    n.y = (n.y + dy).clamp(0., 1800. - f64::from(HEAD));
}

// --------------------------------------------------------------------- undo history (WorkflowPage.jsx `hist`)

/// The part of a workflow that undo covers; the name and the trigger switch are not in it (as on the web).
type Snap = (Vec<WfNode>, Vec<Edge>);
const HISTORY_CAP: usize = 100;

#[derive(Default)]
struct History {
    past: Vec<Snap>,
    future: Vec<Snap>,
}

impl History {
    /// `remember(key)` with `before` = the graph before the edit. Repeated edits with the same non-empty key
    /// (typing in one box, arrow moves of one block) make a single step.
    fn remember(&mut self, last: &mut String, key: &str, before: Snap) {
        if !key.is_empty() && key == last.as_str() {
            return;
        }
        *last = key.to_string();
        self.past.push(before);
        if self.past.len() > HISTORY_CAP {
            self.past.remove(0);
        }
        self.future.clear();
    }

    /// `step(back)`: the graph to show instead of `now`, which moves onto the other stack.
    fn step(&mut self, back: bool, now: Snap) -> Option<Snap> {
        let was = if back { self.past.pop() } else { self.future.pop() }?;
        if back { &mut self.future } else { &mut self.past }.push(now);
        Some(was)
    }
}

/// After a reload: drop the history of every flow that is gone or whose nodes/edges differ from `old`;
/// an identical flow keeps it (the page's own save comes back unchanged). True when any history was dropped.
fn prune_history(hist: &mut HashMap<String, History>, old: &[WfFlow], new: &[WfFlow]) -> bool {
    let before = hist.len();
    let mut dropped = false;
    hist.retain(|id, _| {
        let same = match (old.iter().find(|f| &f.id == id), new.iter().find(|f| &f.id == id)) {
            (Some(a), Some(b)) => a.nodes == b.nodes && a.edges == b.edges,
            _ => false,
        };
        dropped |= !same;
        same
    });
    dropped || hist.len() != before
}

// --------------------------------------------------------------------- zoom (screen = world × zoom − pan)

const ZOOM_MIN: f32 = 0.4;
const ZOOM_MAX: f32 = 1.5;

/// `zoomBy`: tenths, between 40 % and 150 %.
fn zoom_step(z: f32, d: f32) -> f32 {
    (((z + d) * 10.).round() / 10.).clamp(ZOOM_MIN, ZOOM_MAX)
}

fn to_world(s: (f32, f32), pan: (f32, f32), z: f32) -> (f32, f32) {
    ((s.0 + pan.0) / z, (s.1 + pan.1) / z)
}

fn to_screen(w: (f32, f32), pan: (f32, f32), z: f32) -> (f32, f32) {
    (w.0 * z - pan.0, w.1 * z - pan.1)
}

/// The pan that keeps the world point under `anchor` (canvas pixels) in place while the zoom goes from z0 to z1.
fn zoom_pan(anchor: (f32, f32), pan: (f32, f32), z0: f32, z1: f32) -> (f32, f32) {
    let w = to_world(anchor, pan, z0);
    (w.0 * z1 - anchor.0, w.1 * z1 - anchor.1)
}

/// Zoom (never above 100 %) and pan that show the box `min..max` in a `cw × ch` canvas whose left `reserve`
/// pixels (the open palette) or top `top` pixels (the folded one) are covered: centred across, 16 px below `top`.
fn fit_view(min: (f32, f32), max: (f32, f32), cw: f32, ch: f32, reserve: f32, top: f32) -> (f32, (f32, f32)) {
    let (aw, ah) = (cw - reserve - 32., ch - top - 32.);
    let (sw, sh) = ((max.0 - min.0).max(1.), (max.1 - min.1).max(1.));
    let z = (aw / sw).min(ah / sh).min(1.).max(ZOOM_MIN);
    (z, (min.0 * z - reserve - 16. - ((aw - sw * z) / 2.).max(0.), min.1 * z - top - 16.))
}

// --------------------------------------------------------------------- port geometry

/// Output port anchor of a node in world coordinates; `side` picks between the two outputs of an `if` (workflow.js:86).
fn out_port(n: &WfNode, side: u8) -> (f32, f32) {
    (n.x as f32 + W, n.y as f32 + HEAD / 2. + f32::from(side) * 30.)
}

fn in_port(n: &WfNode) -> (f32, f32) {
    (n.x as f32, n.y as f32 + HEAD / 2.)
}

/// The cubic curve the web draws (`curve` in WorkflowPage.jsx): control points pushed sideways.
fn curve_dx(ax: f32, bx: f32) -> f32 {
    ((bx - ax).abs() / 2.).max(50.)
}

/// Samples the wire into `steps` points so it is stroked as a plain polyline (`PathBuilder::line_to`):
/// the safe drawing route on the Windows backend (spec §10 risk 1) — no curvature API needed, and the same
/// points serve as the wire hit-test data.
fn bezier_points(a: (f32, f32), b: (f32, f32), steps: usize) -> Vec<(f32, f32)> {
    let dx = curve_dx(a.0, b.0);
    let c1 = (a.0 + dx, a.1);
    let c2 = (b.0 - dx, b.1);
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1. - t;
            (
                u * u * u * a.0 + 3. * u * u * t * c1.0 + 3. * u * t * t * c2.0 + t * t * t * b.0,
                u * u * u * a.1 + 3. * u * u * t * c1.1 + 3. * u * t * t * c2.1 + t * t * t * b.1,
            )
        })
        .collect()
}

fn dist_sq(p: (f32, f32), q: (f32, f32)) -> f32 {
    (p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1)
}

fn seg_dist_sq(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len2 = vx * vx + vy * vy;
    if len2 <= 0.0 {
        return dist_sq(p, a);
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0., 1.);
    dist_sq(p, (a.0 + t * vx, a.1 + t * vy))
}

// --------------------------------------------------------------------- compile (workflow.js compile)

/// A trained voice needs a cloning engine: XTTS unless the block already chose one (`compile` in workflow.js).
fn dub_engine(tts: &str, profile: &str) -> String {
    if profile.is_empty() || tts == "xtts" || tts == "vieneu" || tts == "vieneu-rust" { tts } else { "xtts" }.to_string()
}

#[derive(Debug)]
enum Compiled {
    Video { src: WfNode, cfg: Map<String, Value>, over: Map<String, Value> },
    Voice { src: WfNode, cfg: Map<String, Value> },
}

/// `clipRange(from, to, false)` from segments.js.
fn clip_plain(from: &str, to: &str) -> String {
    let (f, t) = (from.trim(), to.trim());
    if f.is_empty() && t.is_empty() {
        String::new()
    } else {
        format!("{f}-{t}")
    }
}

/// Skill instruction texts, ready for compile: builtin names are language strings, so this is built with `cx`
/// in hand and then captured by value (`skillText` + the `*` → `def.agent` rule in workflow.js).
struct SkillTexts {
    map: HashMap<String, String>,
    def_agent: String,
}

impl SkillTexts {
    fn build(skills: &SkillsData, cx: &App) -> Self {
        let mut map: HashMap<String, String> = HashMap::new();
        for (id, _, _, code) in BUILTIN_SKILLS {
            map.insert((*id).to_string(), tx(cx, code).to_string());
        }
        for s in &skills.mine {
            map.insert(s.id.clone(), s.text.clone());
        }
        SkillTexts { map, def_agent: skills.def_agent.clone() }
    }
    fn text(&self, raw: &str) -> String {
        let id = if raw == "*" { self.def_agent.as_str() } else { raw };
        self.map.get(id).cloned().unwrap_or_default()
    }
}

/// `agentText(node, skills)`: the chosen skill plus the node's own command.
fn agent_text(node: &WfNode, st: &SkillTexts) -> String {
    let head = st.text(node.config.get("skill").and_then(Value::as_str).unwrap_or_default());
    let instruction = node.config.get("instruction").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let mut parts: Vec<String> = Vec::new();
    if !head.is_empty() {
        parts.push(head);
    }
    if !instruction.is_empty() {
        parts.push(instruction);
    }
    parts.join("\n\n")
}

/// Agents run in order of their distance from the source along the graph (`agentOrder`): the longest way counts,
/// so an agent fed by another agent always runs after it.
fn agent_order<'a>(edges: &[Edge], src_id: &str, agents: Vec<&'a WfNode>) -> Vec<&'a WfNode> {
    let mut depth: HashMap<&str, usize> = HashMap::new();
    depth.insert(src_id, 0);
    let mut q: VecDeque<&str> = VecDeque::from([src_id]);
    while let Some(x) = q.pop_front() {
        let d = depth[x];
        if d >= edges.len() {
            continue; // a loop in imported JSON ends here
        }
        for e in edges.iter().filter(|e| e.from == x) {
            if depth.get(e.to.as_str()).is_none_or(|old| *old < d + 1) {
                depth.insert(e.to.as_str(), d + 1);
                q.push_back(e.to.as_str());
            }
        }
    }
    let mut out = agents;
    out.sort_by_key(|n| *depth.get(n.id.as_str()).unwrap_or(&0));
    out
}

fn cfg_str(cfg: &Map<String, Value>, k: &str) -> String {
    cfg.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn cfg_bool(cfg: &Map<String, Value>, k: &str) -> bool {
    cfg.get(k).and_then(Value::as_bool).unwrap_or(false)
}

/// JS `+value` for the loose numeric config fields (strings in the pref).
fn cfg_num(cfg: &Map<String, Value>, k: &str) -> f64 {
    match cfg.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0.0),
        Some(Value::Bool(b)) => i64::from(*b) as f64,
        _ => 0.0,
    }
}

/// `compile(g, skills, hasAi)` — the whole video graph folded into one job (spec §2).
fn compile(nodes: &[WfNode], edges: &[Edge], st: &SkillTexts, has_ai: bool) -> Result<Compiled, WfError> {
    let srcs: Vec<&WfNode> = nodes.iter().filter(|n| n.r#type.starts_with("source_")).collect();
    if srcs.len() != 1 {
        return Err(WfError { code: "EXACTLY_ONE_SOURCE_NODE_FILE_LINK", arg: None });
    }
    let src = srcs[0];
    let r = reach(edges, &src.id, true);
    let used: Vec<&WfNode> = nodes.iter().filter(|n| r.contains(&n.id)).collect();
    let of = |t: &str| used.iter().copied().filter(|n| n.r#type == t).collect::<Vec<&WfNode>>();
    let agents = of("agent");
    let actions: Vec<&&WfNode> = used.iter().filter(|n| ["translate", "subs", "burn", "ocr", "frame", "dub", "voice"].contains(&n.r#type.as_str())).collect();
    if actions.is_empty() {
        return Err(WfError { code: "CONNECT_SOURCE_AT_LEAST_ONE_PROCESSING", arg: None });
    }
    for n in &used {
        if let Some(need) = node_def(&n.r#type).and_then(|d| d.needs) {
            let before = reach(edges, &n.id, false);
            if !used.iter().any(|m| m.r#type == need && before.contains(&m.id)) {
                return Err(WfError { code: "NEEDS_TRANSLATE_NODE_CONNECTED_BEFORE", arg: Some(n.r#type.clone()) });
            }
        }
    }
    for a in &agents {
        let t = agent_text(a, st);
        if t.is_empty() || t.chars().count() > MAX_AGENT {
            return Err(WfError { code: "AI_AGENT_NODE_NEEDS_SKILL_COMMAND", arg: None });
        }
    }
    if !agents.is_empty() && !has_ai {
        return Err(WfError { code: "AI_AGENT_NEEDS_PROVIDER_ANTHROPIC_OPENAI", arg: None });
    }
    if let Some(v) = of("voice").first() {
        if actions.len() > 1 {
            return Err(WfError { code: "VOICE_TRAINING_RUNS_OWN_REMOVE_OTHER", arg: None });
        }
        if cfg_str(&v.config, "name").is_empty() {
            return Err(WfError { code: "NAME_THE_VOICE_TO_TRAIN", arg: None });
        }
        return Ok(Compiled::Voice { src: src.clone(), cfg: v.config.clone() });
    }
    let tr = of("translate").first().map(|n| n.config.clone()).unwrap_or_default();
    let dub = of("dub").first().map(|n| n.config.clone());
    let ex = of("export").first().map(|n| n.config.clone());
    let burn = of("burn").first().map(|n| n.config.clone());
    let frame = of("frame").first().map(|n| n.config.clone());
    let ocrs = of("ocr");
    let subs_list = of("subs");

    // `Math.min(100, Math.max(0, +(burn?.box_opacity ?? 60) || 0)) / 100`
    let opacity = {
        let raw = match burn.as_ref().and_then(|b| b.get("box_opacity")) {
            None | Some(Value::Null) => 60.0,
            Some(_) => cfg_num(burn.as_ref().unwrap(), "box_opacity"),
        };
        let n = if raw.is_nan() { 0.0 } else { raw };
        n.max(0.0).min(100.0) / 100.0
    };

    let mut formats: Vec<&str> = Vec::new();
    for s in &subs_list {
        if let Some(arr) = s.config.get("formats").and_then(Value::as_array) {
            for f in arr.iter().filter_map(Value::as_str) {
                if !formats.contains(&f) {
                    formats.push(f);
                }
            }
        }
    }

    let mut cfg = Map::new();
    cfg.insert("tgt".into(), json!(cfg_str(&tr, "tgt")));
    cfg.insert("src".into(), json!(cfg_str(&tr, "src")));
    cfg.insert("model".into(), json!(cfg_str(&tr, "model")));
    cfg.insert("denoise".into(), json!(cfg_bool(&tr, "denoise")));
    cfg.insert("song".into(), json!(cfg_bool(&tr, "song")));
    cfg.insert("clip".into(), json!(clip_plain(&cfg_str(&tr, "from"), &cfg_str(&tr, "to"))));
    // graphs saved before these fields have none (workflow.js:217)
    cfg.insert("translate_engine".into(), json!(cfg_str(&tr, "translate_engine").if_empty("local")));
    cfg.insert("asr_engine".into(), json!(cfg_str(&tr, "asr_engine").if_empty("local")));
    let asr_model = if cfg_str(&tr, "asr_engine") == "api" { cfg_str(&tr, "asr_model").trim().to_string() } else { String::new() };
    cfg.insert("asr_model".into(), json!(asr_model));
    cfg.insert("ocr_region".into(), json!(ocrs.first().map(|n| cfg_str(&n.config, "region")).unwrap_or_default()));
    cfg.insert("vertical".into(), json!(frame.as_ref().map(|c| cfg_str(c, "vertical")).unwrap_or_default()));
    cfg.insert("logo_pos".into(), json!(frame.as_ref().map(|c| cfg_str(c, "logo_pos")).unwrap_or_default()));
    cfg.insert("logo_opacity".into(), json!(1));
    cfg.insert("sub".into(), json!(burn.is_some()));
    cfg.insert("sub_bg".into(), json!(burn.as_ref().filter(|b| cfg_bool(b, "box")).map(|b| cfg_str(b, "box_color")).unwrap_or_default()));
    cfg.insert("sub_bg_opacity".into(), json!(opacity));
    cfg.insert("dub".into(), json!(dub.is_some()));
    cfg.insert("ocr".into(), json!(!ocrs.is_empty()));
    cfg.insert("ocr_mode".into(), json!(ocrs.first().map(|n| cfg_str(&n.config, "ocr_mode")).unwrap_or_default().if_empty("erase")));
    cfg.insert("formats".into(), json!(if formats.is_empty() { "srt".to_string() } else { formats.join(",") }));
    cfg.insert("bilingual".into(), json!(subs_list.iter().any(|s| cfg_bool(&s.config, "bilingual"))));
    cfg.insert("tts".into(), json!("sapi"));
    cfg.insert("voice".into(), json!(""));
    cfg.insert("expressive".into(), json!(true));
    cfg.insert("keep_bg".into(), json!(true));
    cfg.insert("speakers".into(), json!(1));
    cfg.insert("speaker_voices".into(), json!(""));

    if let Some(d) = &dub {
        let profile = cfg_str(d, "voice_profile");
        let tts = cfg_str(d, "tts");
        cfg.insert("tts".into(), json!(dub_engine(&tts, &profile)));
        cfg.insert("voice".into(), json!(if !profile.is_empty() { profile } else if tts == "piper" || tts == "api" { cfg_str(d, "voice") } else { String::new() }));
        cfg.insert("expressive".into(), json!(cfg_bool(d, "expressive")));
        cfg.insert("keep_bg".into(), json!(cfg_bool(d, "keep_bg")));
        let fx = cfg_str(d, "voice_fx");
        if !fx.is_empty() {
            cfg.insert("voice_fx".into(), json!(fx));
        }
        let speakers = cfg_num(d, "speakers") as i64; // `+dub.speakers || 1`
        let speakers = if speakers == 0 { 1 } else { speakers };
        cfg.insert("speakers".into(), json!(speakers));
        cfg.insert("speaker_voices".into(), json!(if speakers > 1 { cfg_str(d, "speaker_voices").trim().to_string() } else { String::new() }));
    }

    let uses_ai = cfg["translate_engine"] == "ai" || cfg["asr_engine"] == "api" || dub.is_some() && cfg["tts"] == "api";
    if uses_ai && !has_ai {
        return Err(WfError { code: "AI_ENGINE_NEEDS_PROVIDER", arg: None });
    }
    if cfg["asr_engine"] == "api" && cfg["src"] == "" {
        return Err(WfError { code: "AI_STT_NEEDS_SOURCE_LANGUAGE", arg: None });
    }
    if !agents.is_empty() {
        let ordered = agent_order(edges, &src.id, agents.clone());
        let texts: Vec<String> = ordered.iter().map(|a| agent_text(a, st)).collect();
        cfg.insert("agents".into(), json!(serde_json::to_string(&texts).unwrap_or_default()));
    }

    // a node's own folder / name pattern wins over the common settings (workflow.js:200)
    let mut over = Map::new();
    if let Some(e) = &ex {
        let dir = cfg_str(e, "dir");
        let name = cfg_str(e, "name");
        if !dir.is_empty() {
            over.insert("export_dir".into(), json!(dir));
        }
        if !name.is_empty() {
            over.insert("export_name".into(), json!(name));
        }
    }
    Ok(Compiled::Video { src: src.clone(), cfg, over })
}

trait IfEmpty {
    fn if_empty(self, d: &str) -> String;
}
impl IfEmpty for String {
    fn if_empty(self, d: &str) -> String {
        if self.is_empty() {
            d.to_string()
        } else {
            self
        }
    }
}

/// `serverJob(g, skills, common)` (workflow.js:125): the video part of a server workflow as stored job settings.
/// `None` = no media nodes at all, exactly when the web stores no `job`. Compile failures are kept as
/// `{error: <sentence in the current language>}`, the same shape Flows.cs reports back to the editor.
fn server_job_json(f: &WfFlow, st: &SkillTexts, common: &Map<String, Value>, err_text: &dyn Fn(&WfError) -> String) -> Option<Value> {
    let nodes: Vec<WfNode> = f.nodes.iter().filter(|n| is_media(&n.r#type)).cloned().collect();
    if nodes.is_empty() {
        return None;
    }
    let ids: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let edges: Vec<Edge> = f.edges.iter().filter(|e| ids.contains(e.from.as_str()) && ids.contains(e.to.as_str())).cloned().collect();
    let has_ai = common.get("refine").is_some_and(|v| !v.is_null() && v.as_bool() != Some(false) && v.as_str() != Some(""));
    let p = match compile(&nodes, &edges, st, has_ai) {
        Ok(p) => p,
        Err(e) => return Some(json!({ "error": err_text(&e) })),
    };
    let (src, cfg, over) = match &p {
        Compiled::Video { src, cfg, over } => (src, cfg.clone(), over.clone()),
        Compiled::Voice { src, cfg } => {
            if src.r#type == "source_file" {
                return Some(json!({ "error": err_text(&WfError { code: "SERVER_WORKFLOW_TAKES_NO_UPLOADED_FILE", arg: None }) }));
            }
            let link = src.r#type == "source_link";
            let raw = if link { cfg_str(&src.config, "url") } else { cfg_str(&src.config, "path") };
            let source = if raw.trim().is_empty() { (if link { "{{url}}" } else { "{{path}}" }).to_string() } else { raw.trim().to_string() };
            return Some(json!({ "kind": "voice", "source": source, "settings": cfg }));
        }
    };
    if src.r#type == "source_file" {
        // an uploaded file cannot exist on the server side (workflow.js:131)
        return Some(json!({ "error": err_text(&WfError { code: "SERVER_WORKFLOW_TAKES_NO_UPLOADED_FILE", arg: None }) }));
    }
    let link = src.r#type == "source_link";
    let raw = if link { cfg_str(&src.config, "url") } else { cfg_str(&src.config, "path") };
    let source = if raw.trim().is_empty() { (if link { "{{url}}" } else { "{{path}}" }).to_string() } else { raw.trim().to_string() };

    let mut settings = cfg;
    for (k, v) in common {
        settings.insert(k.clone(), v.clone());
    }
    for (k, v) in over {
        settings.insert(k, v);
    }
    settings.remove("refine_key"); // the key stays in the settings, never in a workflow
    if settings.get("src").is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
        settings.insert("src".into(), Value::Null);
    }
    if settings.get("voice").is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
        settings.insert("voice".into(), Value::Null);
    }
    Some(json!({ "kind": "video", "source": source, "settings": settings }))
}

/// The `{accents, refine, …}` map `common()` in context.jsx builds; `with_key` adds `refine_key` (client jobs send it).
fn common_map(c: &CommonSettings, with_key: bool) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("accents".into(), json!(c.accents));
    m.insert("refine".into(), json!(c.refine));
    m.insert("refine_model".into(), json!(c.rmodel));
    m.insert("refine_url".into(), json!(c.rurl));
    if with_key {
        m.insert("refine_key".into(), json!(c.rkey));
    }
    m.insert("export_dir".into(), json!(c.exp));
    m.insert("export_name".into(), json!(c.name));
    m.insert("glossary".into(), json!(c.gloss));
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

fn job_error_text(job: &Value, cx: &App) -> Option<String> {
    let msg = from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), job["error"].as_str().unwrap_or_default());
    (!msg.is_empty()).then(|| msg.to_string())
}

/// `2026-12-21T08:30:00+07:00` → `2026-12-21 08:30` (the history row's cut, same as post.rs).
fn fmt_started(raw: &str) -> String {
    raw.chars().take(16).collect::<String>().replace('T', " ")
}

// --------------------------------------------------------------------- page state

#[derive(Clone, Copy, PartialEq)]
enum DragKind {
    Node,
    Pan,
    Wire,
}

enum Drag {
    Node { id: String, dx: f32, dy: f32 },
    Pan { start: (f32, f32), pan0: (f32, f32) },
    Wire { from: String, side: u8 },
}

impl Drag {
    fn kind(&self) -> DragKind {
        match self {
            Drag::Node { .. } => DragKind::Node,
            Drag::Pan { .. } => DragKind::Pan,
            Drag::Wire { .. } => DragKind::Wire,
        }
    }
}

struct Workflow {
    wf: Wf,
    prefs: Option<Value>,
    loading: bool,
    prefs_tried: Option<Instant>,
    visit: u64,
    seen: Option<Instant>,
    ticking: bool,
    skills: SkillsData,
    common: CommonSettings,
    sel: Option<String>,
    drag: Option<Drag>,
    wire_to: Option<(f32, f32)>,
    pan: (f32, f32),
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// wire ends in screen coordinates, rebuilt every render for the paint closure (spec §10 risk 1: polylines)
    wires: Rc<RefCell<Vec<([f32; 4], bool)>>>,
    msg: Option<(bool, String)>,
    error: Option<String>,
    palette: bool,
    /// the first view was fitted to the flow (view only, saved data untouched)
    fitted: bool,
    /// canvas scale: screen = world × zoom − pan
    zoom: f32,
    /// undo/redo per workflow id (memory only) and the key of the last edit, for coalescing
    hist: HashMap<String, History>,
    last_edit: String,
    /// the graph before the node drag in progress: one undo step per drag
    drag_from: Option<Snap>,
    /// keyboard: the block (and output) a connection starts from, waiting for Enter on a target
    link: Option<(String, u8)>,
    /// the page's own focus: keys reach the canvas only while no text box holds the focus
    focus: gpui::FocusHandle,
    shot_done: bool,
    /// node id → the file chosen for a `source_file` node; never written into the pref (spec §10 risk 4)
    files: HashMap<String, PathBuf>,
    /// property panel widgets of the selected node ("node:field" → input), rebuilt when the node changes
    texts: HashMap<String, Entity<InputState>>,
    areas: HashMap<String, Entity<TextareaState>>,
    panel_for: Option<String>,
    syncing: bool,
    name_cut: bool,
    _input_subs: Vec<Subscription>,
    name_in: Entity<InputState>,
    name_for: String,
    _name_sub: Subscription,
    runs: Vec<Value>,
    runs_busy: bool,
    /// a server run asked for and not answered yet (its save, its call or its question): a second Run is refused,
    /// or a double click would start the workflow twice and a post block post twice
    run_asked: bool,
    last_runs_poll: Option<Instant>,
    runs_for: String,
    job: Option<Value>,
    job_id: String,
    sending: bool,
    poll_token: u64,
    poll_fails: u32,
    save_token: u64,
    /// the flows as last read or written: a save sends only the flows (and their fields) changed since
    saved_flows: Vec<WfFlow>,
    /// `saved_flows` before the write on its way: put back if that write fails, or the next save would take the
    /// failed edit for the stored state and the server's old values would win without a word
    saved_before: Option<Vec<WfFlow>>,
    /// a run refused because the last one was cut after posting began: the server's sentence and the flow, asked next frame
    ask_run: Option<(String, String)>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Workflow>| {
        let name_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "WORKFLOW_NAME")));
        let name_sub = cx.subscribe(&name_in, |p: &mut Workflow, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) && !p.syncing {
                let (name, was_cut) = kit::cut(&input.read(cx).value(), 80);
                p.name_cut |= was_cut; // the box must not keep showing what is not saved
                if let Some(f) = p.wf.flow_mut() {
                    f.name = name;
                }
                p.schedule_save(cx);
                cx.notify();
            }
        });
        let mut page = Workflow {
            wf: Wf { current: String::new(), flows: Vec::new() },
            prefs: None,
            prefs_tried: None,
            visit: 0,
            seen: None,
            ticking: false,
            loading: false,
            skills: SkillsData::default(),
            common: CommonSettings::default(),
            sel: None,
            drag: None,
            wire_to: None,
            pan: (-PALETTE_W, 0.), // the canvas starts beside the palette that floats over its left edge
            bounds: Rc::new(Cell::new(Bounds::default())),
            wires: Rc::new(RefCell::new(Vec::new())),
            msg: None,
            error: None,
            palette: true,
            fitted: false,
            zoom: 1.,
            hist: HashMap::new(),
            last_edit: String::new(),
            drag_from: None,
            link: None,
            focus: cx.focus_handle(),
            shot_done: false,
            files: HashMap::new(),
            texts: HashMap::new(),
            areas: HashMap::new(),
            panel_for: None,
            syncing: false,
            name_cut: false,
            _input_subs: Vec::new(),
            name_in,
            name_for: String::new(),
            _name_sub: name_sub,
            runs: Vec::new(),
            runs_busy: false,
            run_asked: false,
            last_runs_poll: None,
            runs_for: String::new(),
            job: None,
            job_id: String::new(),
            sending: false,
            poll_token: 0,
            poll_fails: 0,
            save_token: 0,
            saved_flows: Vec::new(),
            saved_before: None,
            ask_run: None,
        };
        page.load_prefs(cx);
        page
    })
    .into()
}

// --------------------------------------------------------------------- page logic

impl Workflow {
    fn flow(&self) -> Option<&WfFlow> {
        self.wf.flow()
    }

    fn on_server(&self) -> bool {
        self.flow().is_some_and(on_server)
    }

    fn listening(&self) -> bool {
        self.flow().is_some_and(listening)
    }

    /// `statusOf`: the newest run's per-node status drives the node border (RunList.jsx / WorkflowPage.jsx:66).
    fn status_of(&self, node_id: &str) -> Option<Value> {
        self.runs.first().and_then(|r| r["nodes"].get(node_id).cloned())
    }

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.prefs_tried = Some(Instant::now());
        let stamp = self.save_token;
        request(cx, Method::Get, "/api/prefs", move |page, answer, cx| {
            page.loading = false;
            // an edit made while the answer was on its way is newer than the answer
            if let Some(prefs) = answer.ok().filter(|_| page.prefs.is_none() || page.save_token == stamp) {
                page.apply_prefs(&prefs, cx);
                cx.notify();
            }
        });
    }

    /// What render used to do alone: prefs (retried every 2 s, not every frame) and the run list.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.prefs.is_none() && self.prefs_tried.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.load_prefs(cx);
        }
        // runs: once per flow, then 1 s while a run is live, 5 s when an enabled flow listens (JSX:58–64)
        if self.on_server() {
            let working = self.runs.iter().any(|r| matches!(text(r, "status").as_ref(), "queued" | "running"));
            let changed = self.flow().is_some_and(|f| f.id != self.runs_for);
            let due = self.last_runs_poll.is_none_or(|t| t.elapsed() > if working { Duration::from_millis(1000) } else { Duration::from_millis(5000) });
            let keep_polling = working || (self.listening() && self.flow().is_some_and(|f| f.enabled));
            if !self.runs_busy && (changed || (due && keep_polling)) {
                self.poll_runs(cx);
            }
        }
    }

    /// Render alone never comes back by itself: this clock keeps the run list moving while the page is shown.
    fn start_ticking(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.ticking = false;
                    return false;
                }
                page.tick(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn apply_prefs(&mut self, prefs: &Value, _cx: &mut Context<Self>) {
        self.prefs = Some(prefs.clone());
        self.common = parse_common_settings(prefs);
        self.skills = parse_skills(prefs["values"]["vt-skills"].as_str().unwrap_or("{}"));
        let stored = prefs["values"]["vt-workflow"].as_str().and_then(|raw| serde_json::from_str::<Value>(raw).ok());
        let wf = clean_store(stored.as_ref());
        // a re-read keeps the flow and the node being looked at, when they still exist
        let open = std::mem::take(&mut self.wf.current);
        let mut wf = wf;
        if wf.flows.iter().any(|f| f.id == open) {
            wf.current = open;
        }
        let keep_sel = self.sel.take_if(|s| wf.flow().is_some_and(|f| f.node(s).is_some()));
        // history of a flow the server changed (or dropped) is stale: undo would write an older graph over the newer copy
        let changed = prune_history(&mut self.hist, &self.wf.flows, &wf.flows);
        if changed {
            self.last_edit.clear();
        }
        let current = wf.flow();
        if self.link.as_ref().is_some_and(|(id, _)| !current.is_some_and(|f| f.node(id).is_some())) {
            self.link = None;
        }
        if self.drag_from.is_some() && (changed || current.is_none()) {
            self.drag_from = None;
        }
        self.saved_flows = wf.flows.clone();
        self.wf = wf;
        self.sel = keep_sel;
        self.name_for = String::new();
    }

    /// PUT `vt-workflow` with the `job` of every server-run flow freshly compiled (spec §5: a stale job would
    /// silently run old settings, so it is recomputed at save time and never carried over).
    fn save_now(&mut self, cx: &mut Context<Self>, after: Option<Box<dyn FnOnce(&mut Self, &mut Context<Self>)>>) {
        if self.prefs.is_none() {
            return; // the saved flows were not read yet: writing now would replace them with the empty sample
        }
        self.save_token += 1; // a prefs answer asked for before this write is older than it
        // over `vt-workflow` as stored now, flow by flow: a flow switched off, edited or deleted elsewhere is not put
        // back by this window unless it changed that very flow (and then only the fields it changed)
        kit::put_prefs_fresh(
            cx,
            |page: &mut Self, prefs, cx| {
                let stored = prefs["values"]["vt-workflow"].as_str().and_then(|raw| serde_json::from_str::<Value>(raw).ok());
                let fresh = stored.as_ref().map_or_else(|| page.saved_flows.clone(), |v| clean_store(Some(v)).flows);
                let wf = Wf { current: page.wf.current.clone(), flows: merge_flows(&page.saved_flows, &page.wf.flows, &fresh) };
                let st = SkillTexts::build(&page.skills, cx);
                let map = common_map(&page.common, false);
                let body = store_json(&wf, &st, &map, &|e| e.show(cx));
                page.saved_before = Some(page.saved_flows.clone());
                if wf.flows == page.wf.flows {
                    page.saved_flows = wf.flows;
                } else {
                    // something came from elsewhere: show it, as a re-read would
                    let mut shown = prefs.clone();
                    shown["values"]["vt-workflow"] = json!(body);
                    page.apply_prefs(&shown, cx);
                }
                Some(json!({ "values": { "vt-workflow": body } }))
            },
            move |page, answer, cx| match answer {
                Ok(_) => {
                    page.saved_before = None;
                    if let Some(done) = after {
                        done(page, cx);
                    }
                }
                Err(e) => {
                    if let Some(before) = page.saved_before.take() {
                        page.saved_flows = before; // the edit stays on screen and goes with the next save
                    }
                    page.run_asked = false; // a run waiting for this save is not started
                    page.error = Some(e);
                }
            },
        );
    }

    /// Coalesces bursts of keystrokes into one PUT, like the web's debounced `store` (500 ms).
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.save_token += 1;
        let token = self.save_token;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            this.update(cx, |page, cx| {
                if page.save_token == token {
                    page.save_now(cx, None);
                }
            })
            .ok();
        })
        .detach();
    }

    // ----------------------------------------------------------------- edits

    fn snap(&self) -> Option<Snap> {
        self.flow().map(|f| (f.nodes.clone(), f.edges.clone()))
    }

    /// One undo step from `before` to the graph now, when they differ (`remember` in WorkflowPage.jsx).
    fn commit(&mut self, before: Snap, key: &str) {
        let Some(f) = self.wf.flow() else { return };
        if f.nodes == before.0 && f.edges == before.1 {
            return;
        }
        let id = f.id.clone();
        self.hist.entry(id).or_default().remember(&mut self.last_edit, key, before);
    }

    /// `edit(change, key)`: change the current graph and remember the old one for undo.
    fn edit<R>(&mut self, key: &str, change: impl FnOnce(&mut WfFlow) -> R) -> Option<R> {
        let before = self.snap()?;
        let out = self.wf.flow_mut().map(change);
        self.commit(before, key);
        out
    }

    fn can_step(&self, back: bool) -> bool {
        self.flow().and_then(|f| self.hist.get(&f.id)).is_some_and(|h| if back { !h.past.is_empty() } else { !h.future.is_empty() })
    }

    /// Undo (`back`) or redo; saved through the same path as an edit.
    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        self.last_edit.clear();
        let (Some(now), Some(id)) = (self.snap(), self.flow().map(|f| f.id.clone())) else { return };
        let Some((nodes, edges)) = self.hist.entry(id).or_default().step(back, now) else { return };
        if let Some(f) = self.wf.flow_mut() {
            f.nodes = nodes;
            f.edges = edges;
        }
        self.link = None;
        let Some(f) = self.wf.flow() else { return };
        if self.sel.as_ref().is_some_and(|s| f.node(s).is_none()) {
            self.sel = None;
        }
        self.save_now(cx, None);
        cx.notify();
    }

    fn set_config(&mut self, node_id: &str, k: &str, v: Value, cx: &mut Context<Self>) {
        self.edit(&format!("{node_id}:{k}"), |f| {
            if let Some(n) = f.nodes.iter_mut().find(|n| n.id == node_id) {
                n.config.insert(k.to_string(), v);
            }
        });
        self.schedule_save(cx);
        cx.notify();
    }

    fn add_node(&mut self, ty: &'static str, cx: &mut Context<Self>) {
        let Some(f) = self.flow() else { return };
        let i = f.nodes.len();
        // near the top left of the visible area, with a small cascade (JSX:231)
        let (x, y) = to_world((40., 40.), self.pan, self.zoom);
        let node = new_node(ty, f.free_id(), f64::from(x) + (i % 6) as f64 * 30., f64::from(y) + (i % 6) as f64 * 40.);
        let id = node.id.clone();
        self.edit("", |f| f.nodes.push(node));
        self.sel = Some(id);
        self.msg = None;
        self.save_now(cx, None);
        cx.notify();
    }

    fn copy_node(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(f) = self.flow() else { return };
        let Some(n) = f.node(id) else { return };
        let mut added = new_node(&n.r#type, f.free_id(), n.x + 40., n.y + 40.);
        added.config = n.config.clone();
        if added.r#type == "t_webhook" {
            added.config.insert("token".into(), json!(uid("", 16)));
        }
        self.edit("", |f| f.nodes.push(added));
        self.save_now(cx, None);
        cx.notify();
    }

    fn delete_node(&mut self, id: &str, cx: &mut Context<Self>) {
        self.edit("", |f| remove_node(f, id));
        if self.sel.as_deref() == Some(id) {
            self.sel = None;
        }
        self.files.remove(id);
        self.save_now(cx, None);
        cx.notify();
    }

    fn try_connect(&mut self, a: String, b: String, side: u8, cx: &mut Context<Self>) {
        let result = self.edit("", |f| add_edge(f, &a, &b, side)).unwrap_or(Ok(()));
        match result {
            Ok(()) => {
                self.msg = None;
                self.save_now(cx, None);
            }
            Err(e) => self.msg = Some((false, e.show(cx))),
        }
        cx.notify();
    }

    /// The "connect to…" choice and Enter on a target: wire, or unwire when already wired.
    fn toggle_connect(&mut self, a: String, b: String, side: u8, cx: &mut Context<Self>) {
        match self.edit("", |f| toggle_edge(f, &a, &b, side)).unwrap_or(Ok(())) {
            Ok(()) => {
                self.msg = None;
                self.save_now(cx, None);
            }
            Err(e) => self.msg = Some((false, e.show(cx))),
        }
        cx.notify();
    }

    fn cut_edge_near(&mut self, world: (f32, f32)) -> bool {
        let Some(f) = self.flow() else { return false };
        let mut victim = None;
        for (i, e) in f.edges.iter().enumerate() {
            let (Some(a), Some(b)) = (f.node(&e.from), f.node(&e.to)) else { continue };
            let pts = bezier_points(out_port(a, e.port), in_port(b), 16);
            if pts.windows(2).any(|w| seg_dist_sq(world, w[0], w[1]) < WIRE_HIT * WIRE_HIT) {
                victim = Some(i);
                break;
            }
        }
        if let Some(i) = victim {
            self.edit("", |f| f.edges.remove(i));
            return true;
        }
        false
    }

    // ----------------------------------------------------------------- running

    fn job_live(&self) -> bool {
        self.job.as_ref().map(|j| matches!(text(j, "status").as_ref(), "queued" | "running")).unwrap_or(false)
    }

    /// `run()` from WorkflowPage.jsx:155 — server graphs go through `/api/flows/{id}/run` right after the pref
    /// write, video-only graphs compile to a client job (spec §4 table).
    fn run(&mut self, cx: &mut Context<Self>) {
        self.msg = None;
        self.error = None;
        if self.sending || self.job_live() || self.run_asked {
            return;
        }
        let st = SkillTexts::build(&self.skills, cx);
        let map = common_map(&self.common, false);
        if self.on_server() {
            let Some(f) = self.flow() else { return };
            let id = f.id.clone();
            if let Some(j) = server_job_json(f, &st, &map, &|e| e.show(cx)) {
                if let Some(e) = j["error"].as_str() {
                    self.msg = Some((false, e.to_string()));
                    cx.notify();
                    return;
                }
            }
            if self.prefs.is_none() {
                return; // save_now writes nothing yet, so nothing would ever clear `run_asked`
            }
            self.run_asked = true;
            self.save_now(cx, Some(Box::new(move |page, cx| page.run_on_server(id, false, cx))));
            return;
        }
        let (nodes, edges) = match self.flow() {
            Some(f) => (f.nodes.clone(), f.edges.clone()),
            None => return,
        };
        let has_ai = !self.common.refine.is_empty();
        let p = match compile(&nodes, &edges, &st, has_ai) {
            Ok(p) => p,
            Err(e) => {
                self.msg = Some((false, e.show(cx)));
                cx.notify();
                return;
            }
        };
        match p {
            Compiled::Voice { src, cfg } => {
                if src.r#type != "source_file" || !self.files.contains_key(&src.id) {
                    self.msg = Some((false, tx(cx, "VOICE_TRAINING_NEEDS_SOURCE_NODE_FILE").to_string()));
                    cx.notify();
                    return;
                }
                let path = self.files[&src.id].clone();
                let fields = vec![
                    ("name".into(), cfg_str(&cfg, "name")),
                    ("lang".into(), cfg_str(&cfg, "lang")),
                    ("ranges".into(), cfg_str(&cfg, "ranges")),
                    ("denoise".into(), cfg_bool(&cfg, "denoise").to_string()),
                    ("isolate".into(), cfg_bool(&cfg, "isolate").to_string()),
                ];
                self.begin_job(Method::Multipart(fields, vec![("file".into(), path)]), "/api/voices", cx);
            }
            Compiled::Video { src, cfg, over } => {
                // `{...p.cfg, ...common(), ...p.override}` — the override wins last (JSX:166)
                let mut body = cfg;
                for (k, v) in common_map(&self.common, true) {
                    body.insert(k, v);
                }
                for (k, v) in over {
                    body.insert(k, v);
                }
                match src.r#type.as_str() {
                    "source_link" => {
                        let link = cfg_str(&src.config, "url");
                        if link.trim().is_empty() {
                            self.msg = Some((false, tx(cx, "ENTER_LINK_SOURCE_NODE").to_string()));
                            cx.notify();
                            return;
                        }
                        body.insert("url".into(), json!(link.trim()));
                        if body.get("src").is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
                            body.insert("src".into(), Value::Null);
                        }
                        if body.get("voice").is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
                            body.insert("voice".into(), Value::Null);
                        }
                        self.begin_job(Method::Post(Value::Object(body)), "/api/jobs/url", cx);
                    }
                    "source_local" => {
                        let path = cfg_str(&src.config, "path");
                        if path.trim().is_empty() {
                            self.msg = Some((false, tx(cx, "ENTER_PATH_SOURCE_NODE").to_string()));
                            cx.notify();
                            return;
                        }
                        let mut fields = fields_to_form(&body);
                        fields.push(("local_path".into(), path.trim().to_string()));
                        self.begin_job(Method::Form(fields), "/api/jobs", cx);
                    }
                    _ => {
                        let Some(path) = self.files.get(&src.id).cloned() else {
                            self.msg = Some((false, tx(cx, "CHOOSE_FILE_SOURCE_NODE").to_string()));
                            cx.notify();
                            return;
                        };
                        let fields = fields_to_form(&body);
                        self.begin_job(Method::Multipart(fields, vec![("file".into(), path)]), "/api/jobs", cx);
                    }
                }
            }
        }
    }

    /// `sure` only after the user's yes to LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS (the last run was cut after its post
    /// block began: running again may post twice).
    fn run_on_server(&mut self, id: String, sure: bool, cx: &mut Context<Self>) {
        let path = format!("/api/flows/{}/run", encode(&id));
        self.runs_busy = true;
        kit::request_coded(cx, Method::Post(run_body(sure)), path, move |page, answer, cx| {
            page.runs_busy = false;
            page.run_asked = false;
            match answer {
                Ok(_) => page.last_runs_poll = None,
                Err((code, e)) if run_needs_yes(code.as_deref(), sure) => {
                    page.run_asked = true; // until the question is answered
                    page.ask_run = Some((e, id));
                }
                Err((_, e)) => page.msg = Some((false, e)), // 404 / 429 arrive as the server's own sentence
            }
            cx.notify();
        });
    }

    /// The question after a refused run: the server's sentence; only Run sends the run again with `sure`.
    fn ask_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((said, id)) = self.ask_run.take() else { return };
        // Cancel first (the default): an Enter held or pressed twice after Run must not answer this question yes
        let buttons = [tx(cx, "CANCEL"), tx(cx, "RUN_WORKFLOW")];
        let prompt = window.prompt(PromptLevel::Warning, &said, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            let yes = prompt.await == Ok(1);
            this.update(cx, |page, cx| {
                if yes {
                    page.run_on_server(id, true, cx);
                } else {
                    page.run_asked = false;
                    page.msg = Some((false, said));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn poll_runs(&mut self, cx: &mut Context<Self>) {
        if self.runs_busy {
            return;
        }
        let Some(f) = self.flow() else { return };
        let id = f.id.clone();
        self.runs_busy = true;
        let path = format!("/api/flows/runs?flow={}", encode(&id));
        request(cx, Method::Get, path, move |page, answer, _| {
            page.runs_busy = false;
            page.last_runs_poll = Some(Instant::now());
            page.runs = runs_after(std::mem::take(&mut page.runs), &page.runs_for, &id, answer);
            page.runs_for = id;
        });
    }

    fn stop_run(&mut self, id: String, cx: &mut Context<Self>) {
        let path = format!("/api/flows/runs/{}/stop", encode(&id));
        request(cx, Method::Post(json!({})), path, |page, answer, cx| {
            if let Err(e) = answer {
                page.msg = Some((false, e));
            }
            page.poll_runs(cx);
        });
    }

    fn begin_job(&mut self, method: Method, path: &'static str, cx: &mut Context<Self>) {
        self.sending = true;
        self.job = None;
        self.job_id = String::new();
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

    fn apply_job(&mut self, job: Value, cx: &mut Context<Self>) {
        let status = text(&job, "status");
        self.error = if status == "error" { job_error_text(&job, cx).or_else(|| Some(tx(cx, "ERROR_2").to_string())) } else { None };
        self.job_id = text(&job, "id").to_string();
        self.job = Some(job);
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
                let path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, path, move |page, answer, cx| {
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
                            if page.poll_fails >= 5 {
                                page.poll_token += 1;
                                page.job = None; // no one updates it any more: Run must not lock forever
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

    fn cancel_job(&mut self, cx: &mut Context<Self>) {
        if self.job_id.is_empty() {
            return;
        }
        self.poll_token += 1;
        request(cx, Method::Delete, kit::cancel_path(&self.job_id), |page, answer, cx| {
            if let Err(e) = answer {
                page.error = Some(e);
            }
            page.job = None;
            cx.notify();
        });
    }

    // ----------------------------------------------------------------- flows (the many named graphs)

    fn pick_flow(&mut self, id: String, cx: &mut Context<Self>) {
        self.wf.current = id;
        self.sel = None;
        self.last_edit.clear(); // block ids repeat across workflows
        self.link = None;
        self.last_runs_poll = None;
        cx.notify();
    }

    fn add_flow(&mut self, cx: &mut Context<Self>) {
        if self.wf.flows.len() >= 50 {
            self.msg = Some((false, tx(cx, "AT_MOST_50_WORKFLOWS").to_string()));
            cx.notify();
            return;
        }
        let id = uid("f", 6);
        self.wf.flows.push(WfFlow { id: id.clone(), name: format!("Workflow {}", self.wf.flows.len() + 1), enabled: false, nodes: Vec::new(), edges: Vec::new() });
        self.pick_flow(id, cx);
        self.save_now(cx, None);
    }

    fn duplicate_flow(&mut self, cx: &mut Context<Self>) {
        if self.wf.flows.len() >= 50 {
            self.msg = Some((false, tx(cx, "AT_MOST_50_WORKFLOWS").to_string()));
            cx.notify();
            return;
        }
        let Some(mut copy) = self.flow().cloned() else { return };
        copy.id = uid("f", 6);
        copy.name = format!("{} (2)", copy.name);
        copy.enabled = false;
        for n in &mut copy.nodes {
            if n.r#type == "t_webhook" {
                n.config.insert("token".into(), json!(uid("", 16)));
            }
        }
        let id = copy.id.clone();
        self.wf.flows.push(copy);
        self.pick_flow(id, cx);
        self.save_now(cx, None);
    }

    fn delete_flow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let question = tx(cx, "DELETE_THIS_WORKFLOW");
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                page.hist.remove(&page.wf.current);
                page.last_edit.clear();
                page.link = None;
                page.wf.flows.retain(|f| f.id != page.wf.current);
                // re-clean the rest, exactly the web's `open(old => cleanStore({flows: …}))`
                let m = json!({ "flows": page.wf.flows.iter().map(|f| flow_json(f, None)).collect::<Vec<_>>() });
                page.wf = clean_store(Some(&m));
                page.sel = None;
                page.last_runs_poll = None;
                page.save_now(cx, None);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn toggle_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(f) = self.wf.flow_mut() {
            f.enabled = on;
        }
        // the server re-reads the pref on every poll loop, so this takes effect right away
        self.save_now(cx, None);
        cx.notify();
    }

    fn use_template(&mut self, graph: Value, cx: &mut Context<Self>) {
        let (nodes, edges) = clean_graph(&graph);
        self.edit("", |f| {
            f.nodes = nodes;
            f.edges = edges;
        });
        self.files.clear();
        self.msg = None;
        self.save_now(cx, None);
        cx.notify();
    }

    fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.edit("", |f| {
            f.nodes.clear();
            f.edges.clear();
        });
        self.link = None;
        self.sel = None;
        self.files.clear();
        self.save_now(cx, None);
        cx.notify();
    }

    /// The web's `⤓`: a bare graph with the webhook token washed out — never export a live password.
    fn export_json(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.flow() else { return };
        let nodes: Vec<Value> = f
            .nodes
            .iter()
            .map(|n| {
                let mut j = node_json(n);
                if n.r#type == "t_webhook" {
                    j["config"] = json!({ "token": "" });
                }
                j
            })
            .collect();
        let edges: Vec<Value> = f.edges.iter().map(edge_json).collect();
        let doc = json!({ "version": 2, "name": f.name, "edges": edges, "nodes": nodes });
        let text = serde_json::to_string_pretty(&doc).unwrap_or_else(|_| doc.to_string());
        let path = std::env::temp_dir().join("workflow.json");
        match std::fs::write(&path, text) {
            Ok(()) => cx.open_url(&file_url(&path)),
            Err(e) => self.msg = Some((false, e.to_string())),
        }
        cx.notify();
    }

    /// The web's `⤒`: clean through the same guards as a load, then neutralise what an outside file must not do
    /// (no local network from `http`, a fresh webhook token, triggers off).
    fn import_json(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let chosen = match prompt.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = chosen else { return };
            let read = cx
                .background_spawn(async move {
                    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > 1_000_000 {
                        return Err("too-large".to_string());
                    }
                    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                    serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |page, cx| match read {
                Ok(data) if data["nodes"].is_array() => {
                    let (mut nodes, edges) = clean_graph(&data);
                    for n in &mut nodes {
                        if n.r#type == "http" {
                            n.config.insert("local".into(), json!(false));
                        }
                        if n.r#type == "t_webhook" {
                            n.config.insert("token".into(), json!(uid("", 16)));
                        }
                    }
                    let count = nodes.len();
                    page.edit("", |f| {
                        f.nodes = nodes;
                        f.edges = edges;
                        f.enabled = false;
                    });
                    page.link = None;
                    page.files.clear();
                    page.sel = None;
                    page.msg = Some((true, tx_with(cx, "IMPORTED_NODES_RESELECT_FILE_SOURCE_NODE", &[&count.to_string()]).to_string()));
                    page.save_now(cx, None);
                }
                Ok(_) => page.msg = Some((false, tx(cx, "MISSING_NODES").to_string())),
                Err(_) => page.msg = Some((false, tx(cx, "INVALID_WORKFLOW_JSON_FILE").to_string())),
            })
            .ok();
        })
        .detach();
    }

    fn pick_file(&mut self, node_id: String, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let path = match prompt.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            if let Some(p) = path {
                this.update(cx, |page, cx| {
                    page.files.insert(node_id, p);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    // ----------------------------------------------------------------- canvas pointer handling

    /// World coordinates of a pointer position inside the canvas bounds (screen = world × zoom − pan; spec §2).
    fn world_at(&self, pos: Point<Pixels>) -> (f32, f32) {
        let b = self.bounds.get();
        to_world((f32::from(pos.x - b.origin.x), f32::from(pos.y - b.origin.y)), self.pan, self.zoom)
    }

    /// Zoom by `d` keeping the point under `anchor` (canvas pixels) still; `None` = the middle of the canvas.
    fn zoom_by(&mut self, d: f32, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let size = self.bounds.get().size;
        let anchor = anchor.unwrap_or((f32::from(size.width) / 2., f32::from(size.height) / 2.));
        let z1 = if d == 0. { 1. } else { zoom_step(self.zoom, d) };
        self.pan = zoom_pan(anchor, self.pan, self.zoom, z1);
        self.zoom = z1;
        cx.notify();
    }

    /// The whole flow in view, never above 100 %: beside the palette when it fits there, else with the palette folded.
    fn fit(&mut self) {
        let size = self.bounds.get().size;
        let (cw, ch) = (f32::from(size.width), f32::from(size.height));
        let Some(f) = self.flow().filter(|f| !f.nodes.is_empty() && cw > 0.) else { return };
        let min = f.nodes.iter().fold((f32::MAX, f32::MAX), |m, n| (m.0.min(n.x as f32), m.1.min(n.y as f32)));
        let max = f.nodes.iter().fold((f32::MIN, f32::MIN), |m, n| (m.0.max(n.x as f32 + W), m.1.max(n.y as f32 + NODE_H)));
        let (mut z, mut pan) = if self.palette { fit_view(min, max, cw, ch, PALETTE_W, 0.) } else { fit_view(min, max, cw, ch, 0., PALETTE_TOP) };
        if z < 1. && self.palette {
            self.palette = false;
            (z, pan) = fit_view(min, max, cw, ch, 0., PALETTE_TOP);
        }
        self.zoom = z;
        self.pan = pan;
    }

    /// Pan just enough to show a block that the keyboard moved or focused (the web's `scrollIntoView`).
    fn reveal(&mut self, id: &str) {
        let Some(n) = self.flow().and_then(|f| f.node(id)) else { return };
        let size = self.bounds.get().size;
        let (cw, ch) = (f32::from(size.width), f32::from(size.height));
        let z = self.zoom;
        let (x, y) = to_screen((n.x as f32, n.y as f32), self.pan, z);
        let (w, h) = (W * z, NODE_H * z);
        if x < 16. {
            self.pan.0 += x - 16.;
        } else if x + w > cw - 16. {
            self.pan.0 += x + w - cw + 16.;
        }
        if y < 16. {
            self.pan.1 += y - 16.;
        } else if y + h > ch - 16. {
            self.pan.1 += y + h - ch + 16.;
        }
    }

    /// The first text box of a block's panel: Enter goes there (a click on the canvas takes the keys back).
    fn first_box(&self, id: &str, cx: &App) -> Option<gpui::FocusHandle> {
        let fields = self.flow()?.node(id).and_then(|n| node_def(&n.r#type))?.fields;
        fields.iter().find_map(|f| {
            let key = format!("{id}:{}", f.k);
            match f.kind {
                Kind::Text => self.texts.get(&key).map(|e| e.read(cx).focus_handle(cx)),
                Kind::Area => self.areas.get(&key).map(|e| e.read(cx).focus_handle(cx)),
                _ => None,
            }
        })
    }

    /// Keys without a mouse (`nodeKey` in WorkflowPage.jsx): Tab walks the blocks, arrows move the focused one
    /// (Shift: further), Delete removes it, C starts a wire (Shift+C: the False output), Enter on a target ends it
    /// (on an already wired target: removes the wire), Esc cancels; Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z undo and redo.
    /// Only while the page itself holds the focus: a text box keeps its own keys and its own undo.
    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let k = &ev.keystroke;
        let (m, key) = (k.modifiers, k.key.to_lowercase());
        if m.control || m.platform {
            if !m.alt && (key == "z" || key == "y") {
                cx.stop_propagation();
                self.step(key == "z" && !m.shift, cx);
            }
            return;
        }
        if m.alt {
            return;
        }
        let Some(f) = self.flow() else { return };
        if key == "tab" {
            if let Some(next) = focus_step(&f.nodes, self.sel.as_deref(), m.shift) {
                cx.stop_propagation();
                self.reveal(&next);
                self.sel = Some(next);
                cx.notify();
            }
            return;
        }
        let Some(id) = self.sel.clone().filter(|id| f.node(id).is_some()) else { return };
        let d = if m.shift { 50. } else { 10. };
        let mv = match key.as_str() {
            "left" => Some((-d, 0.)),
            "right" => Some((d, 0.)),
            "up" => Some((0., -d)),
            "down" => Some((0., d)),
            _ => None,
        };
        let outs = f.node(&id).and_then(|n| node_def(&n.r#type)).map_or(0, |d| d.outs);
        let first_other = f.nodes.iter().find(|n| n.id != id).map(|n| n.id.clone());
        let title = f.node(&id).map(|n| type_title(&n.r#type, cx)).unwrap_or_default();
        match (key.as_str(), mv) {
            (_, Some((dx, dy))) => {
                self.edit(&format!("{id}:move"), |f| f.nodes.iter_mut().filter(|n| n.id == id).for_each(|n| nudge(n, dx, dy)));
                self.reveal(&id);
                self.schedule_save(cx);
            }
            ("delete", _) => {
                self.link = None;
                self.delete_node(&id, cx);
                self.sel = first_other;
            }
            ("escape", _) => {
                self.link = None;
                self.msg = None;
            }
            ("enter", _) => {
                if let Some((from, side)) = self.link.take() {
                    self.msg = None;
                    if self.flow().is_some_and(|f| f.node(&from).is_some()) {
                        self.toggle_connect(from, id, side, cx);
                    }
                } else if let Some(first) = self.first_box(&id, cx) {
                    window.focus(&first, cx);
                }
            }
            ("c", _) if outs > 0 => {
                let side = u8::from(m.shift && outs > 1);
                self.link = Some((id, side));
                self.msg = Some((true, tx_with(cx, "CONNECTING_FROM_ENTER_ON_TARGET_ESC_CANCELS", &[&title]).to_string()));
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Hit-test instead of the web's `elementFromPoint`: port dots first, then node boxes (header buttons, drag,
    /// select), then wires (click to cut), then the background starts a pan (spec §2).
    fn on_canvas_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx); // takes the keys back from a text box
        let world = self.world_at(ev.position);
        // decide the gesture while only reading the model, then act on it (GPUI wants self free for edits)
        enum Hit {
            Wire(String, u8),
            Del(String),
            Dup(String),
            Move(String, f32, f32),
            Cut,
        }
        let hit = match self.flow() {
            None => return,
            Some(f) => {
                let mut hit = None;
                for n in f.nodes.iter().rev() {
                    let Some(d) = node_def(&n.r#type) else { continue };
                    for side in 0..d.outs {
                        if dist_sq(world, out_port(n, side)) < PORT_HIT * PORT_HIT {
                            hit = Some(Hit::Wire(n.id.clone(), side));
                            break;
                        }
                    }
                    if hit.is_some() {
                        break;
                    }
                }
                if hit.is_none() {
                    'nodes: for n in f.nodes.iter().rev() {
                        let (nx, ny) = (n.x as f32, n.y as f32);
                        if world.0 >= nx && world.0 <= nx + W && world.1 >= ny && world.1 <= ny + NODE_H {
                            if world.1 <= ny + HEAD {
                                if world.0 >= nx + W - 20. {
                                    hit = Some(Hit::Del(n.id.clone()));
                                    break 'nodes;
                                }
                                if world.0 >= nx + W - 38. {
                                    hit = Some(Hit::Dup(n.id.clone()));
                                    break 'nodes;
                                }
                            }
                            hit = Some(Hit::Move(n.id.clone(), world.0 - nx, world.1 - ny));
                            break 'nodes;
                        }
                    }
                }
                hit.unwrap_or(Hit::Cut)
            }
        };
        match hit {
            Hit::Wire(id, side) => {
                self.drag = Some(Drag::Wire { from: id, side });
                self.wire_to = Some(world);
                cx.notify();
            }
            Hit::Del(id) => self.delete_node(&id, cx),
            Hit::Dup(id) => self.copy_node(&id, cx),
            Hit::Move(id, dx, dy) => {
                self.sel = Some(id.clone());
                self.drag_from = self.snap();
                self.drag = Some(Drag::Node { id, dx, dy });
                cx.notify();
            }
            Hit::Cut => {
                if self.cut_edge_near(world) {
                    self.save_now(cx, None);
                    cx.notify();
                    return;
                }
                let start = (f32::from(ev.position.x), f32::from(ev.position.y));
                self.drag = Some(Drag::Pan { start, pan0: self.pan });
                self.sel = None;
                cx.notify();
            }
        }
    }

    fn on_canvas_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(kind) = self.drag.as_ref().map(Drag::kind) else { return };
        if !ev.dragging() {
            return;
        }
        match kind {
            DragKind::Node => {
                let world = self.world_at(ev.position);
                if let (Some(Drag::Node { id, dx, dy }), Some(f)) = (&self.drag, self.wf.flow_mut()) {
                    if let Some(n) = f.nodes.iter_mut().find(|n| n.id == *id) {
                        n.x = (world.0 - dx).max(0.).round() as f64;
                        n.y = (world.1 - dy).max(0.).round() as f64;
                    }
                }
            }
            DragKind::Wire => {
                let world = self.world_at(ev.position);
                self.wire_to = Some(world);
            }
            DragKind::Pan => {
                if let Some(Drag::Pan { start, pan0 }) = &self.drag {
                    let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
                    self.pan = (pan0.0 - (x - start.0), pan0.1 - (y - start.1));
                }
            }
        }
        cx.notify();
    }

    fn on_canvas_up(&mut self, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        self.wire_to = None;
        match drag {
            Drag::Wire { from, side } => {
                let world = self.world_at(ev.position);
                let target = self.flow().and_then(|f| {
                    f.nodes.iter().rev().find(|n| {
                        let Some(d) = node_def(&n.r#type) else { return false };
                        if d.ins == 0 || n.id == from {
                            return false;
                        }
                        dist_sq(world, in_port(n)) < PORT_HIT * PORT_HIT
                            || (world.0 >= n.x as f32 && world.0 <= n.x as f32 + W && world.1 >= n.y as f32 && world.1 <= n.y as f32 + NODE_H)
                    })
                });
                let tid = target.map(|t| t.id.clone());
                if let Some(tid) = tid {
                    self.try_connect(from, tid, side, cx);
                    return;
                }
                cx.notify();
            }
            Drag::Node { .. } | Drag::Pan { .. } => {
                // a press without a move is no undo step
                if let Some(before) = self.drag_from.take() {
                    self.commit(before, "");
                }
                self.save_now(cx, None);
                cx.notify();
            }
        }
    }
}


// --------------------------------------------------------------------- rendering

/// A small bordered toggle used by the palette, the select fields and the flow list (the chip idiom of watch.rs).
fn chip(id: String, label: SharedString, on: bool, picked: gpui::Hsla, line: gpui::Hsla, ink: gpui::Hsla) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(line)
        .cursor_pointer()
        .text_xs()
        .when(on, |d| d.bg(picked).text_color(ink))
        .child(label)
}

impl Workflow {
    /// Two short config lines inside the node box (the web embeds the whole form; the panel holds it here).
    fn node_summary(&self, n: &WfNode, cx: &App) -> Vec<SharedString> {
        let mut lines: Vec<SharedString> = Vec::new();
        if n.r#type == "source_file" {
            let name = self.files.get(&n.id).and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default();
            lines.push(if name.is_empty() { tx(cx, "CHOOSE_FILE_SOURCE_NODE") } else { name.into() });
        } else if n.r#type == "t_webhook" {
            lines.push(kit::url(&format!("/api/hooks/{}", cfg_str(&n.config, "token"))).into());
        } else if let Some(d) = node_def(&n.r#type) {
            for f in d.fields {
                if matches!(f.kind, Kind::Hook | Kind::File) || !field_shown(f, &n.config) {
                    continue;
                }
                let v = match n.config.get(f.k) {
                    // a choice shows its label, not the stored value ("local")
                    Some(Value::String(s)) if !s.is_empty() => match f.kind {
                        Kind::Select(opts) => opts.iter().find(|o| o.value() == s).map_or_else(|| s.clone(), |o| o.label(cx).to_string()),
                        _ => s.clone(),
                    },
                    Some(Value::Array(a)) if !a.is_empty() => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","),
                    Some(Value::Bool(true)) => "✓".to_string(),
                    _ => continue,
                };
                let shown: String = v.chars().take(40).collect();
                lines.push(format!("{}: {}", f.label.show(cx), shown).into());
                if lines.len() == 2 {
                    break;
                }
            }
        }
        lines
    }

    fn canvas_area(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        if !self.fitted && self.bounds.get().size.width > px(0.) && self.prefs.is_some() {
            self.fitted = true;
            self.fit(); // the first view shows the whole flow (view only, the saved flow is untouched)
        }
        let theme = cx.theme();
        let (line, muted, accent, danger, ring, warn) = (theme.border, theme.muted_foreground, theme.primary, theme.danger, theme.ring, theme.warning);
        let (pan, z) = (self.pan, self.zoom);
        let screen = |p: (f32, f32)| to_screen(p, pan, z);
        // rebuild the wire list (screen coordinates) before handing it to the paint closure
        let mut ws: Vec<([f32; 4], bool)> = Vec::new();
        if let Some(f) = self.flow() {
            for e in &f.edges {
                let (Some(a), Some(b)) = (f.node(&e.from), f.node(&e.to)) else { continue };
                let (a, b) = (screen(out_port(a, e.port)), screen(in_port(b)));
                ws.push(([a.0, a.1, b.0, b.1], false));
            }
        }
        if let Some(Drag::Wire { from, side }) = self.drag.as_ref() {
            if let (Some(wt), Some(f)) = (self.wire_to, self.flow()) {
                if let Some(n) = f.node(from.as_str()) {
                    let (a, b) = (screen(out_port(n, *side)), screen(wt));
                    ws.push(([a.0, a.1, b.0, b.1], true));
                }
            }
        }
        *self.wires.borrow_mut() = ws;
        let focused = self.focus.is_focused(window);
        let link_from = self.link.as_ref().map(|(id, _)| id.clone());

        let bounds = self.bounds.clone();
        let wires = self.wires.clone();
        let edge_color: Hsla = cx.theme().muted_foreground; // seen on the light and the dark canvas
        let wire_surface = canvas(
            move |b, _, _| bounds.set(b),
            move |b, _, window, _| {
                // paint_path takes window coordinates; the wire ends are relative to the canvas like the nodes
                let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
                for ([ax, ay, bx, by], temp) in wires.borrow().iter().copied() {
                    // the bow scales with the drawing (curve_dx is in world units)
                    let pts: Vec<(f32, f32)> = bezier_points((ax / z, ay / z), (bx / z, by / z), 16).into_iter().map(|p| (p.0 * z, p.1 * z)).collect();
                    let mut path = PathBuilder::stroke(px((if temp { 2.5 } else { 2. }) * z.max(0.5)));
                    path.move_to(point(px(pts[0].0 + ox), px(pts[0].1 + oy)));
                    for p in &pts[1..] {
                        path.line_to(point(px(p.0 + ox), px(p.1 + oy)));
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, if temp { accent } else { Hsla { a: 0.9, ..edge_color } });
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let node_els: Vec<_> = self
            .flow()
            .map(|f| f.nodes.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|n| {
                let d = node_def(&n.r#type);
                let title = type_title(&n.r#type, cx);
                let color: Hsla = rgb(hex_rgb(type_color(&n.r#type))).into();
                let selected = self.sel.as_deref() == Some(n.id.as_str());
                let st = self.status_of(&n.id);
                let status = st.as_ref().and_then(|s| s["status"].as_str().map(str::to_string));
                let border: Hsla = match status.as_deref() {
                    Some("running") | Some("queued") => accent,
                    Some("ok") => rgb(0x22c55e).into(),
                    Some("error") => danger,
                    Some("skipped") => muted,
                    _ => color,
                };
                let mark: SharedString = match status.as_deref() {
                    Some("error") => "✕".into(),
                    Some("running") | Some("queued") => "…".into(),
                    Some("ok") => format!("✓ {}", st.and_then(|s| s["items"].as_i64()).unwrap_or(0)).into(),
                    Some("skipped") => "–".into(),
                    _ => "".into(),
                };
                let outs = d.map_or(0, |d| d.outs);
                let ins = d.map_or(0, |d| d.ins);
                let summary = self.node_summary(&n, cx);
                let icon = type_icon(&n.r#type);
                // every size is scaled by hand (GPUI has no transform), from the same world numbers the hit-test uses
                let s = |v: f32| px(v * z);
                let (x, y) = screen((n.x as f32, n.y as f32));
                // keyboard focus (the page holds the keys) and the block a keyboard wire starts from: a ring outside the box
                let halo = if link_from.as_deref() == Some(n.id.as_str()) { Some(warn) } else if focused && selected { Some(ring) } else { None };
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(s(W))
                    .h(s(NODE_H))
                    .rounded_md()
                    .border_2()
                    .border_color(if selected { accent } else { border })
                    .bg(cx.theme().secondary)
                    .when_some(halo, |d, c| d.child(div().absolute().left(px(-6.)).top(px(-6.)).w(s(W) + px(8.)).h(s(NODE_H) + px(8.)).rounded_lg().border_2().border_color(c)))
                    .child(
                        div()
                            .h(s(HEAD))
                            .rounded_t_md()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(s(4.))
                            .px(s(8.))
                            .text_size(s(14.))
                            .bg(rgba((hex_rgb(type_color(&n.r#type)) << 8) | 0x33)) // a tint of the node colour: readable under the theme text in light and dark
                            .child(div().child(icon))
                            .child(div().flex_1().min_w_0().overflow_hidden().child(title))
                            .when(!mark.is_empty(), |d| d.child(div().text_size(s(12.)).child(mark)))
                            .child(div().w(s(16.)).text_center().cursor_pointer().child("⧉"))
                            .child(div().w(s(16.)).text_center().cursor_pointer().child("×")),
                    )
                    .child(div().flex().flex_col().gap(s(4.)).px(s(8.)).py(s(4.)).max_h(s(NODE_H - HEAD - 4.)).overflow_hidden().text_size(s(12.)).text_color(muted).children(summary.into_iter().map(|l| div().truncate().child(l))))
                    // port dots: known offsets, so the canvas hit-test matches the drawing (workflow.js:86)
                    .when(ins > 0, |d| d.child(div().absolute().left(px(-5.)).top(s(HEAD / 2.) - px(5.)).size(px(10.)).rounded_full().border_1().border_color(line).bg(accent)))
                    .when(outs > 0, |d| d.child(div().absolute().left(s(W) - px(5.)).top(s(HEAD / 2.) - px(5.)).size(px(10.)).rounded_full().border_1().border_color(line).bg(color)))
                    .when(outs > 1, |d| d.child(div().absolute().left(s(W) - px(5.)).top(s(HEAD / 2. + 30.) - px(5.)).size(px(10.)).rounded_full().border_1().border_color(line).bg(rgb(0xeab308))))
            })
            .collect();

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor_pointer()
            .child(wire_surface)
            .children(node_els)
            .on_mouse_down(MouseButton::Left, cx.listener(|page, ev: &MouseDownEvent, window, cx| page.on_canvas_down(ev, window, cx)))
            .on_scroll(cx.listener(|page, ev: &ScrollEvent, _, cx| {
                // Ctrl + wheel zooms around the pointer, like the web canvas
                let dy = f32::from(ev.delta.pixel_delta(px(16.)).y);
                if ev.modifiers.control && dy != 0. {
                    let o = page.bounds.get().origin;
                    page.zoom_by(if dy > 0. { 0.1 } else { -0.1 }, Some((f32::from(ev.position.x - o.x), f32::from(ev.position.y - o.y))), cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|page, ev: &MouseMoveEvent, _, cx| page.on_canvas_move(ev, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|page, ev: &MouseUpEvent, _, cx| page.on_canvas_up(ev, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|page, ev: &MouseUpEvent, _, cx| page.on_canvas_up(ev, cx)))
    }

    fn palette(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, picked, ink) = (theme.border, theme.muted_foreground, theme.secondary, theme.primary);
        let groups: Vec<_> = GROUPS
            .iter()
            .map(|(title, types)| {
                let rows: Vec<_> = types
                    .iter()
                    .map(|ty| {
                        let d = node_def(ty).unwrap();
                        chip(format!("wf-pal-{ty}"), format!("{} {}", d.icon, d.title.show(cx)).into(), false, picked, line, ink)
                            .w_full()
                            .on_click(cx.listener(move |page, _, _, cx| page.add_node(ty, cx)))
                    })
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(muted).child(title.show(cx)))
                    .child(div().flex().flex_col().gap_1().children(rows))
            })
            .collect();
        div()
            .absolute()
            .left_2()
            .top_2()
            .when(self.palette, |d| d.bottom_2()) // folded: only the header, so the nodes beside it stay reachable
            .w(px(220.))
            .p_2()
            .rounded_lg()
            .border_1()
            .border_color(line)
            .bg(cx.theme().secondary)
            .occlude()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().child(tx(cx, "WORKFLOW_BLOCKS")))
                    .child(div().flex_1())
                    .child(Button::new("wf-pal-fold").label(if self.palette { "◀" } else { "▶" }).xsmall().on_click(cx.listener(|page, _, _, cx| {
                        page.palette = !page.palette;
                        cx.notify();
                    }))),
            )
            .when(self.palette, |d| d.child(div().id("wf-pal-scroll").flex().flex_col().gap_2().overflow_y_scroll().children(groups)))
    }

    fn property_panel(&mut self, node: &WfNode, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, accent, picked) = (theme.border, theme.muted_foreground, theme.primary, theme.secondary);
        let node_id = node.id.clone();
        let title = type_title(&node.r#type, cx);
        let icon = type_icon(&node.r#type);

        // the text widgets live as long as their node is selected: rebuilt on switch, kept in step every render
        if self.panel_for.as_deref() != Some(node_id.as_str()) {
            self.panel_for = Some(node_id.clone());
            self.texts.clear();
            self.areas.clear();
            self._input_subs.clear();
        }
        // `WF_BLOCK_KEYS` is the web block's accessible name; here it sits under the block's title
        let index = self.flow().and_then(|f| f.nodes.iter().position(|n| n.id == node_id)).map_or(0, |i| i + 1);
        let keys = tx_with(cx, "WF_BLOCK_KEYS", &[&format!("{title} {index}")]);
        // "connect to…": every block with an input, both outputs of a condition; a wired one offers to unwire
        let two = node_def(&node.r#type).is_some_and(|d| d.outs > 1);
        let links: Vec<_> = self
            .flow()
            .map(|f| targets(f, &node_id))
            .unwrap_or_default()
            .into_iter()
            .map(|(to, side, i, on)| {
                let name = format!("{} {i}", self.flow().and_then(|f| f.node(&to)).map(|m| type_title(&m.r#type, cx)).unwrap_or_default());
                let branch = if two { format!("{} → ", tx(cx, if side == 1 { "FALSE" } else { "TRUE" })) } else { String::new() };
                let label = if on { tx_with(cx, "WF_DISCONNECT", &[&name]).to_string() } else { name };
                let from = node_id.clone();
                chip(format!("wf-link-{node_id}-{to}-{side}"), format!("{branch}{label}").into(), on, picked, line, accent)
                    .on_click(cx.listener(move |page, _, _, cx| page.toggle_connect(from.clone(), to.clone(), side, cx)))
            })
            .collect();
        let fields: &[Field] = node_def(&node.r#type).map(|d| d.fields).unwrap_or(&[]);
        let mut rows = Vec::new();
        for f in fields.iter().filter(|f| field_shown(f, &node.config)) {
            let key = format!("{node_id}:{}", f.k);
            let fk = f.k;
            let want = node.config.get(f.k).and_then(Value::as_str).unwrap_or_default().to_string();
            let body = match f.kind {
                Kind::Text => {
                    let nid = node_id.clone();
                    let e = match self.texts.get(&key) {
                        Some(e) => e.clone(),
                        None => {
                            let ph = f.ph.show(cx);
                            let st = cx.new(|cx| InputState::new(window, cx).placeholder(ph));
                            let sub = cx.subscribe(&st, move |p: &mut Workflow, input, ev: &InputEvent, cx| {
                                if matches!(ev, InputEvent::Change) && !p.syncing {
                                    p.set_config(&nid, fk, json!(input.read(cx).value().to_string()), cx);
                                }
                            });
                            self._input_subs.push(sub);
                            self.texts.insert(key.clone(), st.clone());
                            st
                        }
                    };
                    self.syncing = true;
                    if e.read(cx).value().as_ref() != want {
                        let w = want.clone();
                        e.update(cx, |s, cx| s.set_value(w, window, cx));
                    }
                    self.syncing = false;
                    div().w_full().child(Input::new(&e).small().w_full()).into_any_element()
                }
                Kind::Area => {
                    let nid = node_id.clone();
                    let e = match self.areas.get(&key) {
                        Some(e) => e.clone(),
                        None => {
                            let ph = f.ph.show(cx);
                            let st = cx.new(|cx| TextareaState::new(window, cx).placeholder(ph));
                            let sub = cx.subscribe(&st, move |p: &mut Workflow, input, ev: &InputEvent, cx| {
                                if matches!(ev, InputEvent::Change) && !p.syncing {
                                    p.set_config(&nid, fk, json!(input.read(cx).value().to_string()), cx);
                                }
                            });
                            self._input_subs.push(sub);
                            self.areas.insert(key.clone(), st.clone());
                            st
                        }
                    };
                    self.syncing = true;
                    if e.read(cx).value().as_ref() != want {
                        let w = want.clone();
                        e.update(cx, |s, cx| s.set_value(w, window, cx));
                    }
                    self.syncing = false;
                    div().h(px(84.)).w_full().child(Textarea::new(&e).small().w_full().h(px(84.))).into_any_element()
                }
                Kind::Select(opts) => {
                    let rows: Vec<_> = opts
                        .iter()
                        .map(|o| {
                            let v = o.value().to_string();
                            let label = o.label(cx);
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), label, want == v, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                page.set_config(&nid, fk, json!(v.clone()), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
                Kind::Langs { auto } => {
                    let mut opts: Vec<(String, SharedString)> = Vec::new();
                    if auto {
                        opts.push((String::new(), tx(cx, "AUTO_DETECT")));
                    }
                    opts.extend(LANGS.iter().map(|(code, lab)| ((*code).to_string(), lab.show(cx))));
                    let rows: Vec<_> = opts
                        .into_iter()
                        .map(|(v, label)| {
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), label, want == v, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                page.set_config(&nid, fk, json!(v.clone()), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
                Kind::Models => {
                    let rows: Vec<_> = MODELS
                        .iter()
                        .map(|m| {
                            let v = m.to_string();
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), v.clone().into(), want == v, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                page.set_config(&nid, fk, json!(v.clone()), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
                Kind::Checks(opts) => {
                    let chosen: Vec<String> =
                        node.config.get(f.k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
                    let rows: Vec<_> = opts
                        .iter()
                        .map(|o| {
                            let v = o.to_string();
                            let on = chosen.contains(&v);
                            let cur = chosen.clone();
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), v.clone().into(), on, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                let mut next = cur.clone();
                                if let Some(pos) = next.iter().position(|x| *x == v) {
                                    next.remove(pos);
                                } else {
                                    next.push(v.clone());
                                }
                                page.set_config(&nid, fk, json!(next), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
                Kind::Bool => {
                    let nid = node_id.clone();
                    Checkbox::new(format!("wf-{key}"))
                        .checked(cfg_bool(&node.config, f.k))
                        .label(f.label.show(cx))
                        .small()
                        .on_click(cx.listener(move |page, ev: &bool, _, cx| {
                            page.set_config(&nid, fk, json!(*ev), cx);
                        }))
                        .into_any_element()
                }
                Kind::Color => {
                    let rows: Vec<_> = COLOR_SWATCHES
                        .iter()
                        .map(|hex| {
                            let v = hex.to_string();
                            let nid = node_id.clone();
                            div()
                                .id(SharedString::from(format!("wf-{key}-{v}")))
                                .size(px(22.))
                                .rounded_md()
                                .border_2()
                                .border_color(if want == v { accent } else { line })
                                .bg(rgb(hex_rgb(&v)))
                                .cursor_pointer()
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    page.set_config(&nid, fk, json!(v.clone()), cx);
                                }))
                        })
                        .collect();
                    div().flex().items_center().gap_2().children(rows).child(div().text_xs().text_color(muted).child(want.clone())).into_any_element()
                }
                Kind::Hook => {
                    let full = kit::url(&format!("/api/hooks/{}", cfg_str(&node.config, "token")));
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().child(full.clone()))
                        .child(Button::new(format!("wf-{key}-copy")).label(tx(cx, "COPY_TO_CLIPBOARD")).xsmall().on_click(cx.listener(move |_, _, _, app| kit::copy(&full, app))))
                        .child(div().text_xs().text_color(muted).child(tx(cx, "CALL_GET_POST_JSON_WHILE_WORKFLOW")))
                        .into_any_element()
                }
                Kind::File => {
                    let chosen = self.files.get(&node_id).cloned();
                    let nid = node_id.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(Button::new(format!("wf-{key}-pick")).label(tx(cx, "CHOOSE")).xsmall().on_click(cx.listener(move |page, _, _, cx| page.pick_file(nid.clone(), cx))))
                        .when_some(chosen, |d, p| {
                            d.child(div().text_xs().text_color(accent).child(tx_with(cx, "SELECTED", &[&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()])))
                        })
                        .into_any_element()
                }
                Kind::Skill => {
                    let mut opts: Vec<(String, SharedString)> = vec![("*".to_string(), tx(cx, "DEFAULT_2"))];
                    for (id, role, name_code, _) in BUILTIN_SKILLS {
                        if *role == "agent" {
                            opts.push(((*id).to_string(), tx(cx, name_code)));
                        }
                    }
                    for s in self.skills.mine.iter().filter(|s| s.role == "agent") {
                        opts.push((s.id.clone(), s.name.clone().into()));
                    }
                    let cur = cfg_str(&node.config, "skill");
                    let rows: Vec<_> = opts
                        .into_iter()
                        .map(|(v, label)| {
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), label, cur == v, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                page.set_config(&nid, fk, json!(v.clone()), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
            };
            let label = match f.kind {
                Kind::Bool => None,
                _ => Some(div().text_xs().text_color(muted).child(f.label.show(cx))),
            };
            rows.push(div().flex().flex_col().gap_1().children(label).child(body).into_any_element());
        }
        div()
            .id(SharedString::from(format!("wf-panel-scroll-{node_id}")))
            .absolute()
            .right_2()
            .top_2()
            .bottom_2()
            .w(px(300.))
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(line)
            .bg(cx.theme().secondary)
            .overflow_y_scroll()
            .occlude()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(format!("{icon} {title}")))
                    .child(div().text_xs().text_color(muted).child(format!("#{node_id}")))
                    .child(Button::new(format!("wf-panel-close-{node_id}")).label("×").xsmall().on_click(cx.listener(|page, _, _, cx| {
                        page.sel = None;
                        cx.notify();
                    }))),
            )
            .child(div().text_xs().text_color(muted).child(keys))
            .when(rows.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "NO_OPTIONS"))))
            .children(rows)
            .when(!links.is_empty(), |d| {
                d.child(div().flex().flex_col().gap_1().child(div().text_xs().text_color(muted).child(tx(cx, "WF_CONNECT_TO"))).child(div().flex().flex_wrap().gap_1().children(links)))
            })
    }

    fn runs_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, muted, danger) = (theme.border, theme.muted_foreground, theme.danger);
        let mark = |s: &str| match s {
            "ok" => "✓",
            "error" => "✕",
            "skipped" => "–",
            _ => "…",
        };
        let rows: Vec<_> = self
            .runs
            .iter()
            .take(8)
            .enumerate()
            .map(|(idx, r)| {
                let status = text(r, "status");
                let why = match text(r, "trigger").as_ref() {
                    "manual" => tx(cx, "MANUAL").to_string(),
                    "schedule" => tx(cx, "SCHEDULED").to_string(),
                    "folder" => tx(cx, "NEW_FILE").to_string(),
                    other => other.to_string(),
                };
                let err = run_error(r, |code, args, fallback| from_server(cx, code, args, fallback).to_string(), |code, args| tx_with(cx, code, args).to_string());
                let rid = text(r, "id").to_string();
                let live = matches!(status.as_ref(), "queued" | "running");
                let mut block = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().child(format!("{} {}", mark(&status), fmt_started(&text(r, "started")))))
                            .child(div().text_xs().text_color(muted).child(why))
                            .when(live, |d| {
                                d.child(Button::new(format!("wf-stop-{rid}")).label(tx(cx, "STOP")).xsmall().on_click(cx.listener({
                                    let rid = rid.clone();
                                    move |page: &mut Workflow, _, _, cx| {
                                        let id = rid.clone();
                                        page.stop_run(id, cx);
                                    }
                                })))
                            }),
                    )
                    .children(err.map(|e| div().text_xs().text_color(danger).child(e)));
                if idx == 0 {
                    if let Some(map) = r["nodes"].as_object() {
                        let details: Vec<_> = map
                            .iter()
                            .map(|(id, ns)| {
                                let title = self
                                    .flow()
                                    .and_then(|f| f.node(id))
                                    .map(|n| format!("{} {}", type_icon(&n.r#type), type_title(&n.r#type, cx)))
                                    .unwrap_or_else(|| id.clone());
                                let tail = from_server(cx, ns["errorCode"].as_str(), ns["errorArgs"].as_array().map(Vec::as_slice), ns["error"].as_str().unwrap_or_default());
                                let tail = if tail.is_empty() { String::new() } else { format!(" · {tail}") };
                                let secs = format!("{:.1}", ns["ms"].as_f64().unwrap_or(0.0) / 1000.0);
                                // each block's own output under its line (RunList.jsx): the first sample alone could be any block's
                                div()
                                    .flex()
                                    .flex_col()
                                    .text_xs()
                                    .child(div().text_color(muted).child(tx_with(cx, "ITEMS_S", &[&mark(text(ns, "status").as_ref()), &title, &ns["items"].as_i64().unwrap_or(0).to_string(), &secs, &tail])))
                                    .children(block_sample(ns))
                                    .into_any_element()
                            })
                            .collect();
                        block = block.child(div().flex().flex_col().children(details));
                    }
                }
                block.into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_sm().child(tx(cx, "RUN_HISTORY")))
            .when(self.runs.is_empty(), |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "NO_RUNS_YET"))))
            .children(rows)
            .into_any_element()
    }

    fn dock(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let (muted, accent, danger) = (theme.muted_foreground, theme.primary, theme.danger);
        let server = self.on_server();
        let empty_flow = self.flow().is_none_or(|f| f.nodes.is_empty());
        let mut col = div()
            .flex()
            .flex_col()
            .gap_1()
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .when(empty_flow, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "CONNECT_STEPS_BY_DRAG_DROP"))))
            .when(server, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "WORKFLOW_RUNS_SERVER_EVEN_BROWSER_CLOSED"))));
        if server {
            col = col.child(self.runs_card(cx));
        } else if let Some(job) = self.job.clone() {
                let status = text(&job, "status");
                let step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), text(&job, "step").as_ref());
                let pct = job["percent"].as_f64().map(|p| format!(" · {}%", p.round() as i64)).unwrap_or_default();
                let line_txt: String = match status.as_ref() {
                    "queued" => tx(cx, "WAITING").to_string(),
                    "done" => tx(cx, "DONE_2").to_string(),
                    "error" => tx(cx, "ERROR_2").to_string(),
                    _ if !step.is_empty() => format!("{step}{pct}"),
                    _ => tx(cx, "RUNNING").to_string(),
                };
                col = col
                    .child(div().text_sm().child(line_txt))
                    .when(matches!(status.as_ref(), "queued" | "running"), |d| {
                        d.child(Button::new("wf-job-cancel").label(tx(cx, "CANCEL")).xsmall().on_click(cx.listener(|page, _, _, cx| page.cancel_job(cx))))
                    });
                let files: Vec<(String, String)> = job["files"]
                    .as_object()
                    .map(|o| o.iter().map(|(k, v)| (k.clone(), str_of(v))).filter(|(_, v)| !v.is_empty()).collect())
                    .unwrap_or_default();
                let jid = text(&job, "id").to_string();
                for (kind, name) in files {
                    let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&jid), encode(&name)));
                    col = col.child(
                        div()
                            .id(SharedString::from(format!("wf-file-{kind}-{name}")))
                            .text_sm()
                            .text_color(accent)
                            .cursor_pointer()
                            .child(kit::file_label(cx, &kind))
                            .on_click(move |_, _, app| app.open_url(&link)),
                    );
                }
            } else if self.msg.is_none() && self.error.is_none() && !empty_flow {
                return None; // nothing to say: no empty box (an empty flow keeps its hint)
            }
        Some(col.into_any_element())
    }

    fn toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, picked, ink, danger) = (theme.border, theme.muted_foreground, theme.secondary, theme.primary, theme.danger);
        // the name box follows the current flow when it changes (never while typing in it)
        if self.name_for != self.wf.current || self.name_cut {
            self.name_cut = false;
            let want = self.flow().map(|f| f.name.clone()).unwrap_or_default();
            self.name_for = self.wf.current.clone();
            self.syncing = true;
            self.name_in.update(cx, |s, cx| s.set_value(want, window, cx));
            self.syncing = false;
        }
        let flow_chips: Vec<_> = self
            .wf
            .flows
            .iter()
            .map(|f| {
                let id = f.id.clone();
                let on = id == self.wf.current;
                chip(format!("wf-flow-{id}"), format!("{}{}", if f.enabled { "● " } else { "" }, f.name).into(), on, picked, line, ink)
                    .on_click(cx.listener(move |page, _, _, cx| page.pick_flow(id.clone(), cx)))
            })
            .collect();
        let listening = self.listening();
        let enabled = self.flow().is_some_and(|f| f.enabled);
        let server = self.on_server();
        let busy_run = self.sending || self.job_live();
        let msg = self.msg.clone();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(line)
            .bg(cx.theme().background)
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .children(flow_chips)
                    .child(div().w(px(200.)).child(Input::new(&self.name_in).small().w_full()))
                    .child(Button::new("wf-new").label("＋").xsmall().on_click(cx.listener(|page, _, _, cx| page.add_flow(cx))))
                    .child(Button::new("wf-dup").label("⧉").xsmall().on_click(cx.listener(|page, _, _, cx| page.duplicate_flow(cx))))
                    .child(Button::new("wf-delf").label("🗑").xsmall().on_click(cx.listener(|page, _, window, cx| page.delete_flow(window, cx))))
                    .when(listening, |d| {
                        d.child(
                            Checkbox::new("wf-enabled")
                                .checked(enabled)
                                .label(tx(cx, "TRIGGERS_ON").replace("{0}", "").trim().to_string())
                                .small()
                                .on_click(cx.listener(|page, ev: &bool, _, cx| page.toggle_enabled(*ev, cx))),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("wf-run")
                            .label(tx(cx, "RUN_WORKFLOW"))
                            .primary()
                            .xsmall()
                            .disabled(if server { self.run_asked } else { busy_run || self.prefs.is_none() })
                            .on_click(cx.listener(|page, _, _, cx| page.run(cx))),
                    )
                    .child(Button::new("wf-template").label("✨").tooltip(tx(cx, "TEMPLATE_TRANSLATE_SUBTITLES")).xsmall().on_click(cx.listener(|page, _, _, cx| page.use_template(sample_graph(), cx))))
                    .child(
                        Button::new("wf-template-post")
                            .label(format!("✨ {}", tx(cx, "TEMPLATE_LINK_TO_POST")))
                            .xsmall()
                            .on_click(cx.listener(|page, _, _, cx| page.use_template(link_to_post_graph(), cx))),
                    )
                    .child(Button::new("wf-clear").label("⌫").xsmall().on_click(cx.listener(|page, _, _, cx| page.clear_all(cx))))
                    .child(Button::new("wf-undo").label(tx(cx, "UNDO")).tooltip("Ctrl+Z").xsmall().disabled(!self.can_step(true)).on_click(cx.listener(|page, _, _, cx| page.step(true, cx))))
                    .child(Button::new("wf-redo").label(tx(cx, "REDO")).tooltip("Ctrl+Y").xsmall().disabled(!self.can_step(false)).on_click(cx.listener(|page, _, _, cx| page.step(false, cx))))
                    .child(Button::new("wf-export").label("⤓").xsmall().on_click(cx.listener(|page, _, _, cx| page.export_json(cx))))
                    .child(Button::new("wf-import").label("⤒").xsmall().on_click(cx.listener(|page, _, _, cx| page.import_json(cx))))
                    .child(Button::new("wf-zoom-out").label("−").tooltip(tx(cx, "ZOOM_OUT")).xsmall().on_click(cx.listener(|page, _, _, cx| page.zoom_by(-0.1, None, cx))))
                    .child(Button::new("wf-zoom").label(format!("{}%", (self.zoom * 100.).round())).xsmall().on_click(cx.listener(|page, _, _, cx| page.zoom_by(0., None, cx))))
                    .child(Button::new("wf-zoom-in").label("+").tooltip(tx(cx, "ZOOM_IN")).xsmall().on_click(cx.listener(|page, _, _, cx| page.zoom_by(0.1, None, cx))))
                    .child(Button::new("wf-fit").label("⤢").xsmall().on_click(cx.listener(|page, _, _, cx| {
                        page.fit();
                        cx.notify();
                    })))
                    .when_some(msg, |d, (ok, m)| d.child(div().text_xs().when(ok, |x| x.text_color(ink)).when(!ok, |x| x.text_color(danger)).child(m)))
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(muted).child(tx(cx, "WORKFLOW")))
            )
    }
}

impl Render for Workflow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // shown again after a while: Settings, Skills or the web may have changed what was read at startup
        if kit::shown_again(&mut self.visit, cx) && self.prefs.is_some() {
            self.load_prefs(cx);
        }
        self.seen = Some(Instant::now());
        self.ask_run(window, cx);
        self.tick(cx);
        self.start_ticking(cx);
        let sel_node = self.sel.clone().and_then(|id| self.flow().and_then(|f| f.node(&id)).cloned());
        let toolbar = self.toolbar(window, cx);
        // screenshots cannot press keys: `VT_SHOT=WORKFLOW,node=n2` shows block n2 focused (kit::shot)
        if !self.shot_done && self.fitted {
            self.shot_done = true;
            if let Some(id) = kit::shot("node").filter(|id| self.flow().is_some_and(|f| f.node(id).is_some())) {
                self.sel = Some(id);
                self.focus.focus(window, cx);
            }
        }
        let canvas = self.canvas_area(window, cx);
        let palette = self.palette(cx);
        let panel = sel_node.as_ref().map(|n| self.property_panel(n, window, cx));
        let dock = self.dock(cx);
        // the toolbar sits above the canvas, not over it: nodes near the top were drawn under it, and the palette's first rows too
        let board = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(div().absolute().inset_0().child(canvas))
            .child(palette)
            .children(panel)
            .children(dock.map(|d| {
                div()
                    .id("wf-dock")
                    .absolute()
                    .bottom_2()
                    .left(px(246.))
                    .right(px(316.))
                    .max_h(px(220.))
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().secondary)
                    .overflow_y_scroll()
                    .occlude()
                    .child(d)
            }));
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|page, ev: &KeyDownEvent, window, cx| page.on_key(ev, window, cx)))
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .child(toolbar)
            .child(board)
    }
}

// --------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn st() -> SkillTexts {
        let mut map = HashMap::new();
        map.insert("b-agent-editor".to_string(), "polish the text".to_string());
        map.insert("u-x".to_string(), "other".to_string());
        SkillTexts { map, def_agent: "b-agent-editor".into() }
    }

    fn nodes_edges(v: Value) -> (Vec<WfNode>, Vec<Edge>) {
        clean_graph(&v)
    }

    fn defaults_json(ty: &str) -> Map<String, Value> {
        serde_json::from_str(node_def(ty).unwrap().defaults).unwrap()
    }

    /// The config keys of each block's `def: {...}` in frontend/src/lib/workflow.js, read from the JS source itself:
    /// keys at depth 1, quoted strings skipped (values such as '{{url}}' hold braces).
    fn web_defaults() -> Vec<(String, Vec<String>)> {
        let js = include_str!("../../../frontend/src/lib/workflow.js");
        let head = regex::Regex::new(r"(?m)^  (\w+): \{ title:").unwrap();
        head.captures_iter(js)
            .map(|c| {
                let rest = &js[c.get(0).unwrap().end()..];
                let at = rest.find("def: {").expect("def of a block") + "def: ".len();
                let (mut depth, mut quote, mut keys, mut word) = (0, None::<char>, Vec::new(), String::new());
                for ch in rest[at..].chars() {
                    if let Some(q) = quote {
                        if ch == q {
                            quote = None;
                        }
                        continue;
                    }
                    match ch {
                        '\'' | '"' => quote = Some(ch),
                        '{' | '[' => depth += 1,
                        '}' | ']' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        ':' if depth == 1 && !word.is_empty() => keys.push(std::mem::take(&mut word)),
                        c if depth == 1 && (c.is_alphanumeric() || c == '_') => word.push(c),
                        _ => word.clear(),
                    }
                }
                keys.sort();
                (c[1].to_string(), keys)
            })
            .collect()
    }

    /// Guards the data-loss class: a key the web stores but this window does not know used to be dropped on save.
    #[test]
    fn block_defaults_match_the_web() {
        let web = web_defaults();
        assert!(web.len() >= 27, "parsed {} blocks", web.len());
        let mut ours: Vec<&str> = T.iter().map(|(k, _)| *k).collect();
        let mut theirs: Vec<&str> = web.iter().map(|(k, _)| k.as_str()).collect();
        ours.sort();
        theirs.sort();
        assert_eq!(ours, theirs, "block types");
        for (ty, keys) in &web {
            let mut mine: Vec<String> = defaults_json(ty).keys().cloned().collect();
            mine.sort();
            assert_eq!(&mine, keys, "default keys of {ty}");
        }
    }

    #[test]
    fn the_bot_of_a_notify_block_survives_cleaning() {
        let (nodes, _) = nodes_edges(json!({"nodes": [{"id": "a", "type": "notify", "config": {"bot": "shop"}}]}));
        assert_eq!(nodes[0].config["bot"], "shop");
    }

    #[test]
    fn a_run_says_sure_only_after_the_yes_to_a_cut_run() {
        assert_eq!(run_body(false), json!({}));
        assert_eq!(run_body(true), json!({ "sure": true }));
        assert!(run_needs_yes(Some("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS"), false));
        assert!(!run_needs_yes(Some("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS"), true), "never asked twice");
        assert!(!run_needs_yes(Some("TOO_MANY_RUNS_WORKFLOW_WAITING"), false));
        assert!(!run_needs_yes(None, false));
    }

    #[test]
    fn a_run_error_names_its_block_by_title_not_by_type_id() {
        let said = |code: Option<&str>, args: Option<&[Value]>, fallback: &str| match code {
            Some(c) => format!("<{c}{}>", args.unwrap_or(&[]).iter().map(|a| format!(" {}", a.as_str().unwrap_or_default())).collect::<String>()),
            None => fallback.to_string(),
        };
        let words = |code: &str, args: &[&str]| format!("{code}({})", args.join("|"));
        // an HTTP block refused: a value put into the address would change its host
        let http = json!({ "status": "error", "error": "http: Giá trị…", "errorNode": "http", "errorCode": "VALUE_ADDRESS_CHANGED_SERVER_NOTHING_SENT" });
        assert_eq!(run_error(&http, said, words).as_deref(), Some("LABEL_VALUE(HTTP_REQUEST()|<VALUE_ADDRESS_CHANGED_SERVER_NOTHING_SENT>)"));
        // the history could not be read: no block, the name of the kept file is the parameter
        let lost = json!({ "status": "error", "error": "Không đọc…", "errorCode": "RUN_HISTORY_UNREADABLE_CHECK_SCHEDULE_BEFORE_RUNNING", "errorArgs": ["flow-runs.json.bad"] });
        assert_eq!(run_error(&lost, said, words).as_deref(), Some("<RUN_HISTORY_UNREADABLE_CHECK_SCHEDULE_BEFORE_RUNNING flow-runs.json.bad>"));
        // no code (an older server): its sentence already names the node
        assert_eq!(run_error(&json!({ "error": "http: x", "errorNode": "http" }), said, words).as_deref(), Some("http: x"));
        assert_eq!(run_error(&json!({ "status": "ok", "error": "" }), said, words), None);
    }

    #[test]
    fn a_redirect_shows_where_it_points_however_long_the_body_is() {
        // Flows.cs Request: a 3xx is the block's result, `location` added last, after the item's own fields and the body
        let body = "<html><head><title>301 Moved Permanently</title></head><body><center><h1>301 Moved Permanently</h1></center><hr><center>nginx</center></body></html>".repeat(2);
        let sample = json!([{ "name": "clip.mp4", "status": 301, "body": body, "json": null, "location": "https://new.example/api/v2/clip" }]).to_string();
        let short = block_sample(&json!({ "sample": sample })).unwrap();
        assert!(short.starts_with(r#"[{"name":"clip.mp4","status":301"#), "{short}");
        assert!(short.ends_with(r#""location":"https://new.example/api/v2/clip"}]"#), "{short}");
        assert!(short.chars().count() <= 243, "{short}");
        assert_eq!(block_sample(&json!({ "sample": r#"[{"status":200}]"# })).as_deref(), Some(r#"[{"status":200}]"#));
        assert_eq!(block_sample(&json!({ "sample": "[]" })), None);
        assert_eq!(block_sample(&json!({ "status": "running" })), None);
    }

    #[test]
    fn a_refused_run_list_keeps_the_runs_of_the_same_flow() {
        let live = vec![json!({ "id": "r1", "flow": "f1", "status": "running" })];
        let held = Err("File is in use, try again later".to_string()); // 503 FILE_USE_TRY_AGAIN_LATER
        assert_eq!(runs_after(live.clone(), "f1", "f1", held.clone()), live, "a live run must not vanish (the 1 s polling would stop)");
        assert!(runs_after(live.clone(), "f1", "f2", held).is_empty(), "another flow's runs are never shown");
        let fresh = json!([{ "id": "r2", "flow": "f1" }, { "id": "x", "flow": "f2" }]);
        assert_eq!(runs_after(live, "f1", "f1", Ok(fresh)), vec![json!({ "id": "r2", "flow": "f1" })]);
    }

    #[test]
    fn a_save_merges_flow_by_flow_and_never_turns_a_trigger_back_on() {
        let flow = |id: &str, on: bool, x: f64| WfFlow {
            id: id.into(),
            name: id.to_uppercase(),
            enabled: on,
            nodes: vec![WfNode { id: "n1".into(), r#type: "t_schedule".into(), x, y: 0., config: Map::new() }],
            edges: Vec::new(),
        };
        let seen = vec![flow("a", true, 0.), flow("b", true, 0.), flow("c", true, 0.)];
        // here: a's block moved, c deleted, d made
        let mine = vec![flow("a", true, 50.), flow("b", true, 0.), flow("d", false, 0.)];
        // elsewhere: a and b switched off, b renamed, e made
        let mut fresh = vec![flow("a", false, 0.), flow("b", false, 0.), flow("c", true, 0.), flow("e", true, 0.)];
        fresh[1].name = "Renamed".into();
        let out = merge_flows(&seen, &mine, &fresh);
        let ids: Vec<&str> = out.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "e", "d"], "c deleted here goes, e made elsewhere stays, d made here is added");
        assert!(!out[0].enabled && out[0].nodes[0].x == 50., "a: off as stored, with the move made here");
        assert_eq!((out[1].enabled, out[1].name.as_str()), (false, "Renamed"), "b untouched here: as stored");
        // deleted elsewhere while edited here: stays deleted
        let out = merge_flows(&seen, &mine, &[flow("b", true, 0.)]);
        assert_eq!(out.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["b", "d"]);
    }

    #[test]
    fn clean_store_wraps_old_graphs_and_seeds_the_sample() {
        // damaged or absent data → the sample graph as the single first flow
        let wf = clean_store(None);
        assert_eq!(wf.flows.len(), 1);
        assert_eq!(wf.flows[0].nodes.len(), 5);
        assert_eq!(wf.flows[0].edges.len(), 5);
        assert_eq!(wf.current, wf.flows[0].id);
        assert!(!wf.flows[0].enabled);

        // an old single-graph pref becomes the first named workflow
        let legacy = json!({"nodes": [{"id": "a", "type": "source_link", "x": 1, "y": 2, "config": {"url": "u"}}], "edges": []});
        let wf = clean_store(Some(&legacy));
        assert_eq!(wf.flows.len(), 1);
        assert_eq!(wf.flows[0].name, "Workflow 1");
        assert_eq!(wf.flows[0].nodes[0].id, "a");

        // ids must match ^\w{1,40}$, names cut to 80, at most 50 flows
        let many = json!({"flows": (0..60).map(|i| json!({"id": format!("bad id {i}!"), "name": "n".repeat(120), "enabled": i == 0, "nodes": [], "edges": []})).collect::<Vec<_>>()});
        let wf = clean_store(Some(&many));
        assert_eq!(wf.flows.len(), 50);
        assert_ne!(wf.flows[0].id, "bad id 0!"); // regenerated
        assert!(is_word(&wf.flows[0].id, 1, 40));
        assert_eq!(wf.flows[0].name.chars().count(), 80);
        assert!(wf.flows[0].enabled && !wf.flows[1].enabled);

        // a known current id survives, an unknown one falls back to the first flow
        let two = json!({"current": "nope", "flows": [{"id": "f1", "nodes": [], "edges": []}, {"id": "f2", "nodes": [], "edges": []}]});
        assert_eq!(clean_store(Some(&two)).current, "f1");
        let two = json!({"current": "f2", "flows": [{"id": "f1", "nodes": [], "edges": []}, {"id": "f2", "nodes": [], "edges": []}]});
        assert_eq!(clean_store(Some(&two)).current, "f2");
    }

    #[test]
    fn clean_keeps_known_keys_of_the_right_type_only() {
        let g = json!({
            "nodes": [
                {"id": " n1!! ", "type": "translate", "x": -5, "y": "10.5", "config": {"tgt": 5, "src": "", "model": "medium", "denoise": "yes", "unknown": true}},
                {"id": "n2", "type": "subs", "x": 0, "y": 0, "config": {"formats": "srt", "bilingual": true}},
                {"id": "n3", "type": "t_webhook", "x": 0, "y": 0, "config": {"token": "short"}},
                {"id": "n4", "type": "t_webhook", "x": 0, "y": 0, "config": {"token": "a0a0a0a0b1b1b1b1c2c2c2c2d3d3d3"}},
                {"id": "n5", "type": "no_such", "x": 0, "y": 0, "config": {}},
                {"type": "wait", "x": 0, "y": 0, "config": {}}
            ],
            "edges": [["n1", "n1"], ["n1", "missing"], ["n3", "n4", 1], ["n4", "n3", 2]]
        });
        let (nodes, edges) = nodes_edges(g);
        assert_eq!(nodes.len(), 5, "unknown type dropped");
        let n1 = nodes.iter().find(|n| n.r#type == "translate").unwrap();
        assert_eq!(n1.id, "n1", "punctuation cut from the id");
        assert_eq!(n1.x, 0.0, "negative clamps to 0");
        assert_eq!(n1.y, 10.5, "numeric strings convert");
        assert_eq!(n1.config["tgt"], json!("vi"), "wrong-typed value falls back to the default");
        assert_eq!(n1.config["model"], json!("medium"));
        assert_eq!(n1.config["denoise"], json!(false), "a string is not a bool");
        assert!(!n1.config.contains_key("unknown"));
        let subs = nodes.iter().find(|n| n.r#type == "subs").unwrap();
        assert_eq!(subs.config["formats"], json!(["srt"]), "a string is not an array");
        let hook_short = nodes.iter().find(|n| n.id == "n3").unwrap();
        assert!(is_word(hook_short.config["token"].as_str().unwrap(), 24, 64), "short token is regenerated");
        let hook_ok = nodes.iter().find(|n| n.id == "n4").unwrap();
        assert_eq!(hook_ok.config["token"], json!("a0a0a0a0b1b1b1b1c2c2c2c2d3d3d3"), "valid 30-char token kept");
        assert_eq!(nodes[4].id, "undefined", "JS String(undefined) survives as the id of an id-less node");
        assert_eq!(edges.len(), 2, "self-loops and dead ends are dropped, the rest stays as written");
        assert_eq!(edges[0], Edge { from: "n3".into(), to: "n4".into(), port: 0 }, "a non-if source never keeps port 1");
        assert_eq!(edges[1], Edge { from: "n4".into(), to: "n3".into(), port: 0 }, "a number other than 1 means the true branch");
    }

    #[test]
    fn edges_serde_keeps_the_if_false_branch() {
        let g = json!({
            "nodes": [
                {"id": "if1", "type": "if", "x": 0, "y": 0, "config": {}},
                {"id": "a", "type": "notify", "x": 0, "y": 0, "config": {}},
                {"id": "b", "type": "notify", "x": 0, "y": 0, "config": {}}
            ],
            "edges": [["if1", "a", 1], ["if1", "b", 0], ["if1", "b", 1]]
        });
        let (_, edges) = nodes_edges(g);
        assert_eq!(edges.len(), 3);
        assert_eq!(edges[0], Edge { from: "if1".into(), to: "a".into(), port: 1 });
        assert_eq!(edges[1].port, 0);
        let json_edges: Vec<Value> = edges.iter().map(edge_json).collect();
        assert_eq!(json_edges[0], json!(["if1", "a", 1]));
        assert_eq!(json_edges[1], json!(["if1", "b"]));
        // only a strict number 1 selects the false branch (JS `e[2] === 1`)
        let weird = json!({"nodes": [{"id":"if1","type":"if","x":0,"y":0,"config":{}},{"id":"a","type":"if","x":0,"y":0,"config":{}}], "edges": [["if1","a","1"], ["if1","a",true]]});
        let (_, edges) = nodes_edges(weird);
        assert!(edges.iter().all(|e| e.port == 0));
    }

    #[test]
    fn connect_dedupes_and_blocks_loops() {
        let wf = clean_store(Some(&json!({
            "nodes": [
                {"id": "s", "type": "source_link", "x": 0, "y": 0, "config": {}},
                {"id": "t", "type": "translate", "x": 0, "y": 0, "config": {}},
                {"id": "i", "type": "if", "x": 0, "y": 0, "config": {}},
                {"id": "z", "type": "wait", "x": 0, "y": 0, "config": {}},
                {"id": "m", "type": "t_folder", "x": 0, "y": 0, "config": {}}
            ],
            "edges": [["s", "t"]]
        })));
        let mut f = wf.flows.into_iter().next().unwrap();
        add_edge(&mut f, "s", "t", 0).unwrap();
        assert_eq!(f.edges.len(), 1, "duplicate connections are silently ignored");
        add_edge(&mut f, "t", "t", 0).unwrap();
        assert_eq!(f.edges.len(), 1, "self-connect refused");
        // t -> s would close the cycle s -> t
        assert_eq!(add_edge(&mut f, "t", "s", 0), Err(WfError { code: "CONNECTION_WOULD_CREATE_LOOP", arg: None }));
        assert_eq!(f.edges.len(), 1);
        // ports: only `if` has port 1, and a second connect on the same port dedupes
        add_edge(&mut f, "i", "z", 1).unwrap();
        add_edge(&mut f, "i", "z", 1).unwrap();
        assert_eq!(f.edges.iter().filter(|e| e.port == 1).count(), 1);
        // a trigger node has no input port: refused even when there is no loop
        // (source_link has ins = 1, exactly like the web table, since triggers feed it)
        let before = f.edges.len();
        add_edge(&mut f, "z", "m", 0).unwrap();
        assert_eq!(f.edges.len(), before);
    }

    #[test]
    fn compile_carries_the_ai_engines_and_checks_them_like_the_web() {
        let (nodes, edges) = nodes_edges(sample_graph());
        let Compiled::Video { cfg, .. } = compile(&nodes, &edges, &st(), false).unwrap() else { panic!() };
        assert_eq!((cfg["translate_engine"].clone(), cfg["asr_engine"].clone()), (json!("local"), json!("local")), "old graphs default to local");
        let graph = |tr: Value, dub: Value| {
            nodes_edges(json!({"nodes": [
                {"id": "s", "type": "source_link", "config": {"url": "x"}},
                {"id": "t", "type": "translate", "config": tr},
                {"id": "d", "type": "dub", "config": dub}
            ], "edges": [["s", "t"], ["t", "d"]]}))
        };
        let (n, e) = graph(json!({"translate_engine": "ai"}), json!({"tts": "sapi"}));
        assert_eq!(compile(&n, &e, &st(), false).unwrap_err().code, "AI_ENGINE_NEEDS_PROVIDER");
        let Compiled::Video { cfg, .. } = compile(&n, &e, &st(), true).unwrap() else { panic!() };
        assert_eq!(cfg["translate_engine"], json!("ai"));
        let (n, e) = graph(json!({"asr_engine": "api", "src": ""}), json!({"tts": "sapi"}));
        assert_eq!(compile(&n, &e, &st(), true).unwrap_err().code, "AI_STT_NEEDS_SOURCE_LANGUAGE");
        // asr_model: trimmed with the AI engine, empty otherwise and in graphs saved before it (workflow_lib_test.mjs:45-47)
        let asr = |tr: Value| {
            let (n, e) = graph(tr, json!({"tts": "sapi"}));
            let Compiled::Video { cfg, .. } = compile(&n, &e, &st(), true).unwrap() else { panic!() };
            cfg["asr_model"].clone()
        };
        assert_eq!(asr(json!({"asr_engine": "api", "src": "en", "asr_model": " whisper-large-v3 "})), json!("whisper-large-v3"));
        assert_eq!(asr(json!({"asr_engine": "local", "asr_model": "whisper-large-v3"})), json!(""));
        assert_eq!(asr(json!({"asr_engine": "api", "src": "en"})), json!(""));
        let def = node_def("translate").unwrap();
        let field = def.fields.iter().find(|f| f.k == "asr_model").unwrap();
        let cfg = |v: Value| v.as_object().cloned().unwrap();
        assert!(field_shown(field, &cfg(json!({"asr_engine": "api"}))) && !field_shown(field, &cfg(json!({"asr_engine": "local"}))));
        let (n, e) = graph(json!({}), json!({"tts": "api", "voice": "alloy"}));
        assert_eq!(compile(&n, &e, &st(), false).unwrap_err().code, "AI_ENGINE_NEEDS_PROVIDER");
        let Compiled::Video { cfg, .. } = compile(&n, &e, &st(), true).unwrap() else { panic!() };
        assert_eq!((cfg["tts"].clone(), cfg["voice"].clone()), (json!("api"), json!("alloy")), "api keeps the typed voice name");
    }

    #[test]
    fn compile_of_the_sample_matches_the_web_shape() {
        let (nodes, edges) = nodes_edges(sample_graph());
        let p = compile(&nodes, &edges, &st(), false).expect("sample compiles");
        let Compiled::Video { src, cfg, over } = p else { panic!("sample is a video job") };
        assert_eq!(src.id, "n1");
        assert_eq!(cfg["tgt"], json!("vi"));
        assert_eq!(cfg["src"], json!(""));
        assert_eq!(cfg["model"], json!("small"));
        assert_eq!(cfg["denoise"], json!(false));
        assert_eq!(cfg["clip"], json!(""));
        assert_eq!(cfg["formats"], json!("srt,vtt"), "subs formats union, first-seen order");
        assert_eq!(cfg["bilingual"], json!(false));
        assert_eq!(cfg["sub"], json!(true), "a burn node means burned subtitles");
        assert_eq!(cfg["sub_bg"], json!(""), "box off means no background");
        assert_eq!(cfg["sub_bg_opacity"], json!(0.6), "\"60\" percent as a fraction");
        assert_eq!(cfg["dub"], json!(false));
        assert_eq!(cfg["ocr"], json!(false));
        assert_eq!(cfg["ocr_mode"], json!("erase"));
        assert_eq!(cfg["tts"], json!("sapi"));
        assert_eq!(cfg["voice"], json!(""));
        assert_eq!(cfg["speakers"], json!(1));
        assert_eq!(cfg["logo_opacity"], json!(1));
        assert!(!cfg.contains_key("agents"));
        assert!(over.is_empty(), "empty export dir/name produce no override");
    }

    #[test]
    fn compile_two_node_video_chain_and_export_override() {
        let (nodes, edges) = nodes_edges(json!({
            "nodes": [
                {"id": "n1", "type": "source_link", "x": 0, "y": 0, "config": {"url": "https://x"}},
                {"id": "n2", "type": "translate", "x": 0, "y": 0, "config": {"tgt": "en", "src": "ja", "model": "medium", "denoise": true, "from": "0:10", "to": ""}},
                {"id": "n3", "type": "export", "x": 0, "y": 0, "config": {"dir": "phim", "name": ""}}
            ],
            "edges": [["n1", "n2"], ["n2", "n3"]]
        }));
        let p = compile(&nodes, &edges, &st(), false).unwrap();
        let Compiled::Video { cfg, over, .. } = p else { panic!() };
        assert_eq!(cfg["tgt"], json!("en"));
        assert_eq!(cfg["denoise"], json!(true));
        assert_eq!(cfg["clip"], json!("0:10-"), "a from-only clip keeps the dash");
        assert_eq!(over["export_dir"], json!("phim"));
        assert!(!over.contains_key("export_name"));
    }

    #[test]
    fn an_agent_fed_by_another_runs_after_it() {
        // translate -> A -> B plus translate -> B: B sits two steps deep, not one (workflow.js agentOrder)
        let (nodes, edges) = nodes_edges(json!({"nodes": [
            {"id": "s", "type": "source_link", "config": {}},
            {"id": "t", "type": "translate", "config": {}},
            {"id": "b", "type": "agent", "config": {}},
            {"id": "a", "type": "agent", "config": {}}
        ], "edges": [["s", "t"], ["t", "b"], ["t", "a"], ["a", "b"]]}));
        let agents: Vec<&WfNode> = nodes.iter().filter(|n| n.r#type == "agent").collect();
        let order: Vec<&str> = agent_order(&edges, "s", agents).iter().map(|n| n.id.as_str()).collect();
        assert_eq!(order, ["a", "b"]);
        // a loop in imported JSON still ends
        let (nodes, edges) = nodes_edges(json!({"nodes": [{"id": "s", "type": "source_link", "config": {}}, {"id": "a", "type": "agent", "config": {}}, {"id": "b", "type": "agent", "config": {}}], "edges": [["s", "a"], ["a", "b"], ["b", "a"]]}));
        assert_eq!(agent_order(&edges, "s", nodes.iter().filter(|n| n.r#type == "agent").collect()).len(), 2);
    }

    #[test]
    fn compile_errors_follow_the_web_order() {
        let (nodes, edges) = nodes_edges(json!({"nodes": [{"id": "a", "type": "source_link", "config": {}}, {"id": "b", "type": "source_link", "config": {}}], "edges": []}));
        assert_eq!(compile(&nodes, &edges, &st(), true).unwrap_err().code, "EXACTLY_ONE_SOURCE_NODE_FILE_LINK");

        let (nodes, edges) = nodes_edges(json!({"nodes": [{"id": "a", "type": "source_link", "config": {}}, {"id": "b", "type": "if", "config": {}}], "edges": [["a", "b"]]}));
        assert_eq!(compile(&nodes, &edges, &st(), true).unwrap_err().code, "CONNECT_SOURCE_AT_LEAST_ONE_PROCESSING");

        // subs without a translate upstream: the message names the block type as its argument
        let (nodes, edges) = nodes_edges(json!({"nodes": [{"id": "a", "type": "source_link", "config": {}}, {"id": "b", "type": "subs", "config": {}}], "edges": [["a", "b"]]}));
        let e = compile(&nodes, &edges, &st(), true).unwrap_err();
        assert_eq!(e.code, "NEEDS_TRANSLATE_NODE_CONNECTED_BEFORE");
        assert_eq!(e.arg.as_deref(), Some("subs"));

        // translate after the action does not count either (reach must come from upstream)
        let (nodes, edges) = nodes_edges(json!({"nodes": [
            {"id": "a", "type": "source_link", "config": {}},
            {"id": "b", "type": "subs", "config": {}},
            {"id": "c", "type": "translate", "config": {}}
        ], "edges": [["a", "b"], ["b", "c"]]}));
        assert_eq!(compile(&nodes, &edges, &st(), true).unwrap_err().code, "NEEDS_TRANSLATE_NODE_CONNECTED_BEFORE");

        // voice alone trains; voice plus another action errors
        let (nodes, edges) = nodes_edges(json!({"nodes": [
            {"id": "a", "type": "source_file", "config": {}},
            {"id": "b", "type": "voice", "config": {"name": "v", "lang": "vi", "ranges": "", "denoise": true, "isolate": false}}
        ], "edges": [["a", "b"]]}));
        assert!(matches!(compile(&nodes, &edges, &st(), true).unwrap(), Compiled::Voice { .. }));
        let mut nodes2 = nodes.clone();
        let mut edges2 = edges.clone();
        nodes2.push(WfNode { id: "c".into(), r#type: "translate".into(), x: 0., y: 0., config: defaults_json("translate") });
        edges2.push(Edge { from: "a".into(), to: "c".into(), port: 0 });
        assert_eq!(compile(&nodes2, &edges2, &st(), true).unwrap_err().code, "VOICE_TRAINING_RUNS_OWN_REMOVE_OTHER");

        // an agent needs skill text or a command, and an AI provider
        let (nodes, edges) = nodes_edges(json!({"nodes": [
            {"id": "a", "type": "source_link", "config": {}},
            {"id": "t", "type": "translate", "config": {}},
            {"id": "g", "type": "agent", "config": {"instruction": "", "skill": ""}}
        ], "edges": [["a", "t"], ["t", "g"]]}));
        assert_eq!(compile(&nodes, &edges, &st(), true).unwrap_err().code, "AI_AGENT_NODE_NEEDS_SKILL_COMMAND");
        let (nodes, edges) = nodes_edges(json!({"nodes": [
            {"id": "a", "type": "source_link", "config": {}},
            {"id": "t", "type": "translate", "config": {}},
            {"id": "g", "type": "agent", "config": {"instruction": "be nice", "skill": "*"}}
        ], "edges": [["a", "t"], ["t", "g"]]}));
        assert_eq!(compile(&nodes, &edges, &st(), false).unwrap_err().code, "AI_AGENT_NEEDS_PROVIDER_ANTHROPIC_OPENAI");
        let Compiled::Video { cfg, .. } = compile(&nodes, &edges, &st(), true).unwrap() else { panic!() };
        let want = serde_json::to_string(&["polish the text\n\nbe nice".to_string()]).unwrap();
        assert_eq!(cfg["agents"], json!(want), "agents travel as a JSON string; * resolves the agent default");
    }

    #[test]
    fn server_job_bakes_the_video_part_and_drops_the_key() {
        let f = clean_store(Some(&json!({
            "nodes": [
                {"id": "t", "type": "t_folder", "x": 0, "y": 0, "config": {"folder": "D:\\x", "ext": "mp4"}},
                {"id": "s", "type": "source_link", "x": 0, "y": 0, "config": {"url": ""}},
                {"id": "tr", "type": "translate", "x": 0, "y": 0, "config": {"tgt": "vi", "src": "", "model": "small", "denoise": false, "from": "", "to": ""}},
                {"id": "e", "type": "export", "x": 0, "y": 0, "config": {"dir": "ra", "name": ""}}
            ],
            "edges": [["t", "s"], ["s", "tr"], ["tr", "e"]]
        })))
        .flows
        .into_iter()
        .next()
        .unwrap();
        let common = common_map(&CommonSettings::default(), false);
        let job = server_job_json(&f, &st(), &common, &|e| e.show_stub()).expect("media nodes present");
        assert_eq!(job["kind"], json!("video"));
        assert_eq!(job["source"], json!("{{url}}"), "an empty link field falls back to the trigger data");
        assert_eq!(job["settings"]["formats"], json!("srt"));
        assert_eq!(job["settings"]["tgt"], json!("vi"));
        assert_eq!(job["settings"]["export_dir"], json!("ra"), "the node's own folder beats the common one");
        assert_eq!(job["settings"]["src"], Value::Null);
        assert_eq!(job["settings"]["voice"], Value::Null);
        assert!(job["settings"].get("refine_key").is_none());

        // an uploaded file cannot run on the server
        let f = clean_store(Some(&json!({
            "nodes": [
                {"id": "w", "type": "wait", "x": 0, "y": 0, "config": {}},
                {"id": "s", "type": "source_file", "x": 0, "y": 0, "config": {}},
                {"id": "tr", "type": "translate", "x": 0, "y": 0, "config": {}}
            ],
            "edges": [["s", "tr"], ["w", "s"]]
        })))
        .flows
        .into_iter()
        .next()
        .unwrap();
        let job = server_job_json(&f, &st(), &common, &|e| e.show_stub()).unwrap();
        assert_eq!(job["error"], "SERVER_WORKFLOW_TAKES_NO_UPLOADED_FILE");
        // …and neither can a voice trained from one (workflow.js:131 checks before the kind)
        let f = clean_store(Some(&json!({
            "nodes": [
                {"id": "w", "type": "wait", "x": 0, "y": 0, "config": {}},
                {"id": "s", "type": "source_file", "x": 0, "y": 0, "config": {}},
                {"id": "v", "type": "voice", "x": 0, "y": 0, "config": {"name": "v", "lang": "vi"}}
            ],
            "edges": [["s", "v"], ["w", "s"]]
        })))
        .flows
        .into_iter()
        .next()
        .unwrap();
        assert_eq!(server_job_json(&f, &st(), &common, &|e| e.show_stub()).unwrap()["error"], "SERVER_WORKFLOW_TAKES_NO_UPLOADED_FILE");

        // a graph with no media nodes stores no job at all …
        let f = clean_store(Some(&json!({"nodes": [{"id": "t", "type": "t_manual", "config": {}}], "edges": []}))).flows.into_iter().next().unwrap();
        assert!(server_job_json(&f, &st(), &common, &|e| e.show_stub()).is_none());
        // …but it is still a server graph (t_manual is not a media type)
        assert!(on_server(&f));
    }

    #[test]
    fn store_json_roundtrips_like_the_web_pref() {
        let wf = clean_store(None);
        let s = st();
        let common = common_map(&CommonSettings::default(), false);
        let text = store_json(&wf, &s, &common, &|e| e.show_stub());
        let parsed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["current"], json!(wf.current));
        // a video-only graph stores no job
        assert!(parsed["flows"][0].get("job").is_none());
        // positions serialize as integers, exactly what the web writes
        assert_eq!(parsed["flows"][0]["nodes"][0]["x"], json!(20));
        assert_eq!(parsed["flows"][0]["edges"][0], json!(["n1", "n2"]));
        // re-loading the native pref gives the same graph back
        let again = clean_store(Some(&parsed));
        assert_eq!(again.flows[0].nodes.len(), 5);
        assert_eq!(again.flows[0].edges.len(), 5);
        assert_eq!(again.current, wf.current);

        // with a trigger the stored flow carries the compiled job the engine reads (Flows.cs:456)
        let mut wf = clean_store(None);
        wf.flow_mut().unwrap().nodes.push(new_node("t_schedule", "n9".into(), 0., 0.));
        wf.flow_mut().unwrap().edges.push(Edge { from: "n9".into(), to: "n1".into(), port: 0 });
        let text = store_json(&wf, &s, &common, &|e| e.show_stub());
        let parsed: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["flows"][0]["job"]["kind"], json!("video"));
        assert_eq!(parsed["flows"][0]["job"]["source"], json!("{{url}}"));

        // ids generated here look like the web's: prefix + lowercase hex, tokens 32 chars
        let id = uid("f", 6);
        assert!(id.starts_with('f') && id.chars().count() == 13);
        assert!(is_word(&uid("", 16), 32, 32));
        assert_ne!(uid("", 6), uid("", 6));
    }

    #[test]
    fn reframe_block_and_link_to_post_template() {
        // a reframe block saved by the web survives the cleaner with its values; unknown values of the wrong type do not
        let (nodes, _) = nodes_edges(json!({"nodes": [{"id": "r", "type": "reframe", "x": 0, "y": 0, "config": {"size": "4:5", "mode": "pad", "color": "#ff0000", "bogus": 1, "retries": 2}}], "edges": []}));
        assert_eq!(nodes[0].config["size"], json!("4:5"));
        assert_eq!(nodes[0].config["mode"], json!("pad"));
        assert_eq!(nodes[0].config["file"], json!("{{video}}"));
        assert_eq!(nodes[0].config["retries"], json!("0"), "a number is not the string the default is");
        assert!(nodes[0].config.get("bogus").is_none());
        assert_eq!(defaults_json("reframe")["size"], json!("9:16"));

        // the template: same blocks and wires as workflow.js linkToPost, compiles, and cannot post by itself
        let (nodes, edges) = nodes_edges(link_to_post_graph());
        let types: Vec<&str> = nodes.iter().map(|n| n.r#type.as_str()).collect();
        assert_eq!(types, ["source_link", "translate", "dub", "export", "reframe", "social"]);
        assert_eq!(edges.len(), 5);
        assert_eq!(nodes[1].x, 300.);
        assert_eq!(nodes[5].x, 1420.);
        assert_eq!(nodes[4].config["mode"], json!("blur"));
        assert_eq!(nodes[5].config["platforms"], json!([]), "no platform ticked: the post block refuses to post");
        assert_eq!(nodes[5].config["privacy"], json!("private"));
        assert_eq!(nodes[5].config["video"], json!("{{video}}"));
        let f = WfFlow { id: "f".into(), name: "f".into(), enabled: false, nodes, edges };
        assert!(on_server(&f) && !listening(&f), "runs on the server, only from the Run button");
        let job = server_job_json(&f, &st(), &common_map(&CommonSettings::default(), false), &|e| e.show_stub()).expect("video part");
        assert!(job.get("error").is_none(), "{job}");
        assert_eq!(job["kind"], json!("video"));
        assert_eq!(job["source"], json!("{{url}}"));
        assert_eq!(job["settings"]["dub"], json!(true));
    }

    #[test]
    fn port_geometry_and_wire_sampling() {
        let n = WfNode { id: "n1".into(), r#type: "source_link".into(), x: 20., y: 60., config: Map::new() };
        assert_eq!(out_port(&n, 0), (20. + W, 60. + 18.));
        assert_eq!(out_port(&n, 1), (20. + W, 60. + 48.));
        assert_eq!(in_port(&n), (20., 78.));
        let pts = bezier_points((0., 0.), (400., 100.), 16);
        assert_eq!(pts.len(), 17);
        assert_eq!(pts[0], (0., 0.));
        assert_eq!(pts[16], (400., 100.));
        assert_eq!(curve_dx(0., 20.), 50., "short spans still bow by at least 50");
        // a click on the middle of the wire lands within the cut radius, far away does not
        let mid = pts[8];
        assert!(seg_dist_sq(mid, pts[7], pts[9]) < 0.01);
        assert!(seg_dist_sq((0., 500.), pts[7], pts[9]) > WIRE_HIT * WIRE_HIT);
        // a click right on a port dot is inside the hit radius, further away than PORT_HIT is not
        let p = out_port(&n, 0);
        assert!(dist_sq(p, (p.0 + 8., p.1 - 8.)) < PORT_HIT * PORT_HIT);
        assert!(dist_sq(p, (p.0 + 13., p.1 + 3.)) > PORT_HIT * PORT_HIT);
    }

    #[test]
    fn on_server_matches_the_media_table() {
        let media_only = clean_store(None).flows.into_iter().next().unwrap();
        assert!(!on_server(&media_only) && !listening(&media_only));
        for ty in ["t_manual", "if", "set", "http", "page", "ai", "voicefx", "reframe", "social", "notify", "write", "wait"] {
            let mut f = media_only.clone();
            f.nodes.push(new_node(ty, format!("x{ty}"), 0., 0.));
            assert!(on_server(&f), "{ty} forces a server run");
        }
        for ty in MEDIA {
            let mut f = media_only.clone();
            f.nodes.push(new_node(ty, format!("y{ty}"), 0., 0.));
            assert!(!on_server(&f), "{ty} is a media block");
        }
        let folder = clean_store(Some(&json!({"nodes": [{"id": "a", "type": "t_folder", "config": {"folder": "D:\\v", "ext": ""}}], "edges": []}))).flows.into_iter().next().unwrap();
        assert!(listening(&folder));
        let manual = clean_store(Some(&json!({"nodes": [{"id": "a", "type": "t_manual", "config": {}}], "edges": []}))).flows.into_iter().next().unwrap();
        assert!(!listening(&manual), "a manual-only trigger needs no enable switch");
    }

    #[test]
    fn graph_edits_and_flow_helpers() {
        let mut wf = clean_store(None);
        let f = wf.flow_mut().unwrap();
        let before = f.nodes.len();
        let n = new_node("if", f.free_id(), 5.6, 7.2);
        assert_eq!(n.id, "n6");
        assert_eq!((n.x, n.y), (6.0, 7.0), "new nodes land on whole pixels like the web");
        f.nodes.push(n);
        assert_eq!(f.nodes.len(), before + 1);
        remove_node(f, "n2");
        assert!(f.nodes.iter().all(|n| n.id != "n2"));
        assert!(f.edges.iter().all(|e| e.from != "n2" && e.to != "n2"), "wires die with their node");
        // webhook nodes always start with a usable token
        let h = new_node("t_webhook", "h".into(), 0., 0.);
        assert!(is_word(h.config["token"].as_str().unwrap(), 24, 64));
    }

    #[test]
    fn a_trained_voice_keeps_a_cloning_engine() {
        assert_eq!(dub_engine("sapi", ""), "sapi");
        assert_eq!(dub_engine("vieneu", ""), "vieneu");
        assert_eq!(dub_engine("sapi", "me"), "xtts", "SAPI cannot speak a trained voice");
        assert_eq!(dub_engine("piper", "me"), "xtts");
        assert_eq!(dub_engine("xtts", "me"), "xtts");
        assert_eq!(dub_engine("vieneu", "me"), "vieneu", "VieNeu + a trained voice must not turn into XTTS");
        assert_eq!(dub_engine("vieneu-rust", ""), "vieneu-rust");
        assert_eq!(dub_engine("vieneu-rust", "me"), "vieneu-rust", "VieNeu (Rust) + a trained voice stays on the Rust engine");
        assert_eq!(dub_engine("sapi", "me"), "xtts");
        // through compile, the path the saved server job takes
        let (nodes, edges) = nodes_edges(json!({
            "nodes": [
                {"id": "a", "type": "source_link", "config": {"url": "https://x"}},
                {"id": "b", "type": "translate", "config": {}},
                {"id": "c", "type": "dub", "config": {"tts": "vieneu", "voice_profile": "me"}}
            ],
            "edges": [["a", "b"], ["b", "c"]]
        }));
        let Ok(Compiled::Video { cfg, .. }) = compile(&nodes, &edges, &st(), false) else { panic!("compiles") };
        assert_eq!(cfg["tts"], "vieneu");
        assert_eq!(cfg["voice"], "me");
        let vieneu = node_def("dub").unwrap().fields.iter().find(|f| f.k == "tts").unwrap();
        assert!(matches!(vieneu.kind, Kind::Select(o) if o.iter().any(|o| o.value() == "vieneu")));
        assert!(matches!(vieneu.kind, Kind::Select(o) if o.iter().any(|o| o.value() == "vieneu-rust")), "the web engine list has VieNeu (Rust)");
    }

    fn snap_of(xs: &[f64]) -> Snap {
        (xs.iter().enumerate().map(|(i, x)| new_node("translate", format!("n{i}"), *x, 0.)).collect(), Vec::new())
    }

    #[test]
    fn history_steps_coalesce_and_cap() {
        let mut h = History::default();
        let mut last = String::new();
        h.remember(&mut last, "", snap_of(&[0.]));
        h.remember(&mut last, "n1:url", snap_of(&[1.]));
        h.remember(&mut last, "n1:url", snap_of(&[2.]));
        assert_eq!(h.past.len(), 2, "typing in one box is one step");
        h.remember(&mut last, "n1:move", snap_of(&[3.]));
        h.remember(&mut last, "n1:move", snap_of(&[4.]));
        h.remember(&mut last, "", snap_of(&[5.]));
        h.remember(&mut last, "", snap_of(&[6.]));
        assert_eq!(h.past.len(), 5, "arrow moves coalesce, keyless edits (drags) never do");
        // undo hands back the newest snapshot and keeps the present for redo
        let back = h.step(true, snap_of(&[9.])).unwrap();
        assert_eq!(back.0[0].x, 6.);
        assert_eq!(h.future.len(), 1);
        let fwd = h.step(false, back).unwrap();
        assert_eq!(fwd.0[0].x, 9.);
        assert!(h.step(false, fwd.clone()).is_none(), "nothing left to redo");
        // a new edit drops the redo branch
        h.step(true, fwd).unwrap();
        h.remember(&mut last, "", snap_of(&[7.]));
        assert!(h.future.is_empty());
        let mut h = History::default();
        for i in 0..130 {
            h.remember(&mut last, "", snap_of(&[f64::from(i)]));
        }
        assert_eq!(h.past.len(), HISTORY_CAP);
        assert_eq!(h.past[0].0[0].x, 30., "the oldest steps fall off");
        assert!(History::default().step(true, snap_of(&[0.])).is_none());
    }

    #[test]
    fn reload_prunes_history_of_changed_flows_only() {
        let flow = |id: &str, xs: &[f64]| WfFlow { id: id.into(), name: id.into(), enabled: false, nodes: snap_of(xs).0, edges: Vec::new() };
        let mut hist: HashMap<String, History> = HashMap::new();
        for id in ["a", "b", "c"] {
            hist.entry(id.into()).or_default().past.push(snap_of(&[0.]));
        }
        let old = vec![flow("a", &[1.]), flow("b", &[1.]), flow("c", &[1.])];
        // (a) identical reload keeps everything
        assert!(!prune_history(&mut hist, &old, &old.clone()));
        assert_eq!(hist.len(), 3);
        // (b) b changed, c removed, a identical (a name-only change is not an undo-covered change)
        let mut a2 = flow("a", &[1.]);
        a2.name = "renamed".into();
        let new = vec![a2, flow("b", &[2.])];
        assert!(prune_history(&mut hist, &old, &new));
        assert!(hist.contains_key("a"), "unchanged flow keeps its history");
        assert!(!hist.contains_key("b"), "changed flow loses it");
        assert!(!hist.contains_key("c"), "removed flow loses it");
    }

    #[test]
    fn keyboard_order_moves_and_connect_choices() {
        let mut f = clean_store(None).flows.remove(0); // sample: n1 (20,60) n2 (300,40) n3 (580,20) n4 (580,330) n5 (860,100)
        assert_eq!(focus_order(&f.nodes), ["n1", "n2", "n3", "n4", "n5"]);
        assert_eq!(focus_step(&f.nodes, None, false).as_deref(), Some("n1"));
        assert_eq!(focus_step(&f.nodes, Some("n3"), false).as_deref(), Some("n4"), "same x: top first");
        assert_eq!(focus_step(&f.nodes, Some("n3"), true).as_deref(), Some("n2"));
        assert_eq!(focus_step(&f.nodes, Some("n5"), false), None);
        assert_eq!(focus_step(&f.nodes, Some("n1"), true), None);
        let n = &mut f.nodes[0];
        nudge(n, -50., 10.);
        assert_eq!((n.x, n.y), (0., 70.), "never left of the world");
        nudge(n, 9999., 9999.);
        assert_eq!((n.x, n.y), (2600. - f64::from(W), 1800. - f64::from(HEAD)));
        // connect to…: every other block with an input; wired ones are marked
        let t = targets(&f, "n1");
        assert_eq!(t.len(), 4);
        assert!(t.contains(&("n2".into(), 0, 2, true)) && t.contains(&("n5".into(), 0, 5, false)));
        // toggling: a second Enter on a wired target unwires, a loop is refused, a double is impossible
        assert!(toggle_edge(&mut f, "n1", "n5", 0).is_ok() && wired(&f, "n1", "n5", 0));
        assert!(toggle_edge(&mut f, "n1", "n5", 0).is_ok() && !wired(&f, "n1", "n5", 0));
        assert_eq!(toggle_edge(&mut f, "n5", "n1", 0).unwrap_err().code, "CONNECTION_WOULD_CREATE_LOOP");
        // a condition offers both outputs
        f.nodes.push(new_node("if", "c".into(), 0., 0.));
        let t = targets(&f, "c");
        assert!(t.iter().any(|x| x.1 == 1) && t.iter().any(|x| x.1 == 0));
        assert!(toggle_edge(&mut f, "c", "n5", 1).is_ok() && wired(&f, "c", "n5", 1) && !wired(&f, "c", "n5", 0));
    }

    #[test]
    fn zoom_maths_round_trip_and_fit() {
        for (z, pan) in [(1., (0., 0.)), (0.6, (-236., 12.)), (1.5, (40., -8.))] {
            let w = (123.5, 456.25);
            let back = to_world(to_screen(w, pan, z), pan, z);
            assert!((back.0 - w.0).abs() < 1e-3 && (back.1 - w.1).abs() < 1e-3, "screen and world agree at {z}");
            // the port a wire is drawn from is the port the click finds
            let n = WfNode { id: "a".into(), r#type: "translate".into(), x: 300., y: 40., config: Map::new() };
            let p = to_world(to_screen(out_port(&n, 0), pan, z), pan, z);
            assert!(dist_sq(p, out_port(&n, 0)) < PORT_HIT * PORT_HIT);
        }
        assert_eq!(zoom_step(1., 0.1), 1.1);
        assert_eq!(zoom_step(0.4, -0.1), ZOOM_MIN);
        assert_eq!(zoom_step(1.5, 0.1), ZOOM_MAX);
        assert_eq!(zoom_step(0.83, 0.1), 0.9, "steps land on tenths");
        // zooming keeps the point under the pointer
        let (anchor, pan) = ((300., 200.), (-50., 10.));
        let pan1 = zoom_pan(anchor, pan, 1., 0.5);
        let a = to_world(anchor, pan, 1.);
        let b = to_world(anchor, pan1, 0.5);
        assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3);
        // the sample flow (20..1096 × 20..426) in a 900 × 600 canvas: shrunk to fit, whole flow inside
        let (min, max) = ((20., 20.), (1096., 426.));
        let (z, pan) = fit_view(min, max, 900., 600., 0., PALETTE_TOP);
        assert!(z < 1. && z >= ZOOM_MIN);
        let (l, t) = to_screen(min, pan, z);
        let (r, b) = to_screen(max, pan, z);
        assert!(l >= 15.9 && r <= 900. - 15.9 && t >= PALETTE_TOP + 15.9 && b <= 600., "{l} {r} {t} {b}");
        // a wide canvas never zooms above 100 % and keeps the flow right of the palette
        let (z, pan) = fit_view(min, max, 1800., 800., PALETTE_W, 0.);
        assert_eq!(z, 1.);
        assert!(to_screen(min, pan, z).0 >= PALETTE_W + 16.);
    }

    #[test]
    fn started_times_and_form_fields() {
        assert_eq!(fmt_started("2026-12-21T08:30:05+07:00"), "2026-12-21 08:30");
        let m: Map<String, Value> = serde_json::from_str(r#"{"a":1,"b":true,"c":"","d":null,"e":"x"}"#).unwrap();
        let fields = fields_to_form(&m);
        let got: HashMap<&str, &str> = fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(got["a"], "1");
        assert_eq!(got["b"], "true");
        assert_eq!(got["c"], "");
        assert!(!got.contains_key("d"), "nulls never reach the form");
        assert_eq!(got["e"], "x");
    }
}

#[cfg(test)]
impl WfError {
    /// tests: the raw code stands in for the translated sentence (which needs the language map)
    fn show_stub(&self) -> String {
        match self.arg.as_deref() {
            Some(a) => format!("{}:{a}", self.code),
            None => self.code.to_string(),
        }
    }
}
