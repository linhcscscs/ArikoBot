//! What every page shares: the words of the chosen language and calls to the running server.
use gpui::{App, ClipboardItem, Global, SharedString};
use serde_json::{Map, Value};
use std::collections::HashMap;

mod http;
pub use http::*;

mod widgets;
pub use widgets::*;

mod job_poll;
pub use job_poll::*;

mod setup_poll;
pub use setup_poll::*;

mod prefs;
pub use prefs::*;

mod lang {
    include!(concat!(env!("OUT_DIR"), "/lang.rs"));
}

// 2.0.1: Chinese is hidden (owner's order); the zh dictionary stays built in and a saved "zh" falls back to "vi"
pub const LANGUAGES: [(&str, &str); 2] = [("vi", "Tiếng Việt"), ("en", "English")];

/// Pages switched off in Settings, the same list the web menu hides (`frontend/src/lib/features.js`, pref `vt-hidden`).
struct Hidden(std::collections::HashSet<String>);
impl Global for Hidden {}

/// The id the web interface hides a page under, from its title code.
pub fn feature_id(code: &str) -> String {
    match code {
        "VIDEO" => "video",
        "IMAGE_TRANSLATION" => "comic",
        "SCREEN_TRANSLATION" => "screen",
        "VOICE_TRANSLATION" => "live",
        "READ_SCRIPT" => "script",
        "RESULT" => "result",
        "HISTORY" => "history",
        "VOICE_LIBRARY" => "library",
        "CREATE_VOICE" => "voice",
        "LIVE_VOICE_CHANGER" => "changer",
        "SOUNDS_AND_SHORTCUTS" => "sounds",
        "WORKFLOW" => "workflow",
        "COMPOSE" => "compose",
        "ANALYZE" => "analyze",
        "WATCHED_FOLDER" => "watch",
        "POSTING_SCHEDULE" => "post",
        "CONNECT_ACCOUNT" => "connect",
        "CREATE_AFFILIATE_LINK" => "aff",
        "DATA_COLLECTION" => "crawl",
        "AGENT" => "agent",
        "SKILLS" => "skills",
        "SKILL_STORE" => "market",
        "OVERVIEW" => "home",
        "SY_APPEARANCE" => "settings", // the web kept the old id for the first system page
        "SY_TRANSLATION" => "translation",
        "SY_FEATURES" => "features",
        "SY_MACHINE" => "machine",
        "GD_NAME" => "guide",
        "DOWNLOAD_VIDEOS" => "download",
        "SHORTS" => "shorts",
        "THUMB_PICTURE" => "thumbnail",
        "CAL_TITLE" => "calendar",
        "POST_STATS" => "stats",
        "PRODUCTS_BOOK" => "products",
        "PRODUCT_VIDEO" => "pvideo",
        "BIO_TITLE" => "bio",
        "LEDGER_TITLE" => "ledger",
        "CHANNEL_WATCH" => "channels",
        other => other,
    }
    .to_string()
}

/// Overview, Video and the four system pages stay always on, as in the web interface.
pub fn feature_fixed(code: &str) -> bool {
    matches!(code, "OVERVIEW" | "VIDEO" | "SY_APPEARANCE" | "SY_TRANSLATION" | "SY_FEATURES" | "SY_MACHINE")
}

pub fn hidden(code: &str, cx: &App) -> bool {
    cx.try_global::<Hidden>().is_some_and(|h| h.0.contains(&feature_id(code)))
}

pub fn hidden_list(cx: &App) -> Vec<String> {
    cx.try_global::<Hidden>().map(|h| h.0.iter().cloned().collect()).unwrap_or_default()
}

pub fn set_hidden(ids: impl IntoIterator<Item = String>, cx: &mut App) {
    cx.set_global(Hidden(ids.into_iter().collect()));
    cx.refresh_windows();
}

/// A page asking to see another page (docs: GPUI-14): one title code waiting for `Shell::render` to consume.
pub struct GoTo(pub SharedString);
impl Global for GoTo {}

/// Jumps the window to the page with this title code, when the menu has one; pages call it instead of a link.
pub fn goto(code: &str, cx: &mut App) {
    cx.set_global(GoTo(code.into()));
    cx.refresh_windows();
}

/// What the overview hands to the Video page (frontend/src/modules/home/handoff.js): chosen files, or a link.
pub enum Handoff {
    Files(Vec<std::path::PathBuf>),
    Link(String),
}
impl Global for Handoff {}

/// Hands a source to the Video page and opens it.
pub fn hand_to_video(what: Handoff, cx: &mut App) {
    cx.set_global(what);
    goto("VIDEO", cx);
}

/// For the Video page's `render`: the source handed over, once.
pub fn take_handoff(cx: &mut App) -> Option<Handoff> {
    cx.has_global::<Handoff>().then(|| cx.remove_global::<Handoff>())
}

/// Takes the pending jump out of the global state, whatever it is.
pub fn take_goto(cx: &mut App) -> Option<SharedString> {
    let code = cx.try_global::<GoTo>().map(|g| g.0.clone())?;
    cx.remove_global::<GoTo>();
    Some(code)
}

/// Where a jump lands: the position of its code among the page titles, `None` keeps the current page.
pub fn goto_target(codes: &[&'static str], want: &str) -> Option<usize> {
    codes.iter().position(|c| *c == want)
}

/// The copy buttons of the pages: text onto the system clipboard (gpui, used first here in the affiliate page).
pub fn copy(text: &str, cx: &App) {
    cx.write_to_clipboard(ClipboardItem::from(text.to_string()));
}

/// The text of a field, empty when it is missing or not a string.
pub fn text(value: &Value, name: &str) -> SharedString {
    value[name].as_str().unwrap_or_default().to_string().into()
}

struct Pattern {
    parts: Vec<String>,
    order: Vec<usize>,
    code: String,
    weight: usize,
}

struct Words {
    code: &'static str,
    picked: bool,
    map: Map<String, Value>,
    /// Vietnamese sentence → its code: the server and the pipeline speak Vietnamese, and this finds the same sentence in the chosen
    /// language. Empty when Vietnamese is chosen.
    vietnamese: HashMap<String, String>,
    patterns: Vec<Pattern>,
}
impl Global for Words {}

pub fn normalize_language(code: &str) -> Option<&'static str> {
    match code {
        "vi" => Some("vi"),
        "en" => Some("en"),
        _ => None,
    }
}

pub fn language(cx: &App) -> &'static str {
    cx.global::<Words>().code
}

pub fn language_picked(cx: &App) -> bool {
    cx.global::<Words>().picked
}

fn apply_language(code: &str, picked: bool, cx: &mut App) {
    let code = normalize_language(code).unwrap_or("vi");
    let files = match code {
        "en" => lang::EN,
        "zh" => lang::ZH,
        _ => lang::VI,
    };
    let (vietnamese, patterns) = if code == "vi" {
        (HashMap::new(), Vec::new())
    } else {
        let vi = words(lang::VI);
        (sentences(&vi), build_patterns(&vi))
    };
    let picked = picked || cx.try_global::<Words>().is_some_and(|w| w.picked);
    cx.set_global(Words { code, picked, map: words(files), vietnamese, patterns });
    cx.refresh_windows();
}

pub fn set_language(code: &str, cx: &mut App) {
    apply_language(code, false, cx);
}

pub fn pick_language(code: &str, cx: &mut App) {
    apply_language(code, true, cx);
}

fn sentences(vi: &Map<String, Value>) -> HashMap<String, String> {
    vi.iter().filter_map(|(code, text)| Some((text.as_str()?.to_string(), code.clone()))).collect()
}

fn parse_template(template: &str) -> Option<(Vec<String>, Vec<usize>)> {
    let mut parts = Vec::new();
    let mut order = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        let inside = &after[..close];
        if !inside.is_empty() && inside.bytes().all(|b| b.is_ascii_digit()) {
            let idx: usize = inside.parse().ok()?;
            parts.push(rest[..open].to_string());
            order.push(idx);
            rest = &after[close + 1..];
        } else {
            break;
        }
    }
    if order.is_empty() {
        return None;
    }
    parts.push(rest.to_string());
    Some((parts, order))
}

fn build_patterns(vi: &Map<String, Value>) -> Vec<Pattern> {
    let mut list: Vec<Pattern> = vi
        .iter()
        .filter_map(|(code, text)| {
            let (parts, order) = parse_template(text.as_str()?)?;
            let weight: usize = parts.iter().map(|p| p.chars().filter(|c| !c.is_whitespace()).count()).sum();
            (weight >= 2).then(|| Pattern { parts, order, code: code.clone(), weight })
        })
        .collect();
    list.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.code.cmp(&b.code)));
    list
}

fn match_pattern<'a>(p: &Pattern, input: &'a str) -> Option<Vec<&'a str>> {
    let mut rest = input.strip_prefix(p.parts[0].as_str())?;
    let mut captures = Vec::with_capacity(p.order.len());
    for i in 1..p.parts.len() {
        let sep = p.parts[i].as_str();
        if i == p.parts.len() - 1 {
            if sep.is_empty() {
                captures.push(rest);
                rest = "";
            } else {
                let (val, _) = rest.rsplit_once(sep)?;
                captures.push(val);
                rest = "";
            }
        } else if sep.is_empty() {
            return None;
        } else {
            let pos = rest.find(sep)?;
            captures.push(&rest[..pos]);
            rest = &rest[pos + sep.len()..];
        }
    }
    rest.is_empty().then_some(captures)
}

/// A sentence the server sent in Vietnamese, in the chosen language when some code has that sentence or pattern.
fn translate(own: &Map<String, Value>, vietnamese: &HashMap<String, String>, patterns: &[Pattern], sentence: &str) -> String {
    let trimmed = sentence.trim();
    if trimmed.is_empty() || (vietnamese.is_empty() && patterns.is_empty()) {
        return sentence.to_string();
    }
    if let Some(found) = vietnamese.get(trimmed).and_then(|code| own.get(code)).and_then(Value::as_str) {
        return found.to_string();
    }
    for p in patterns {
        if let Some(captures) = match_pattern(p, trimmed) {
            if let Some(target) = own.get(&p.code).and_then(Value::as_str) {
                let max_idx = p.order.iter().copied().max().unwrap_or(0);
                let mut args = vec![String::new(); max_idx + 1];
                for (&slot, cap) in p.order.iter().zip(captures) {
                    args[slot] = translate(own, vietnamese, patterns, cap);
                }
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                return fill(target, &refs);
            }
        }
    }
    sentence.to_string()
}

pub fn said(cx: &App, sentence: &str) -> SharedString {
    let words = cx.global::<Words>();
    said_with(&words.map, &words.vietnamese, &words.patterns, sentence).into()
}

/// Marks an error that carries the server's language code (see `error_message`), so `said` translates by code.
pub(crate) const CODED: char = '\u{1}';

fn said_with(own: &Map<String, Value>, vietnamese: &HashMap<String, String>, patterns: &[Pattern], sentence: &str) -> String {
    if let Some(coded) = sentence.strip_prefix(CODED).and_then(|rest| serde_json::from_str::<Value>(rest).ok()) {
        let args = coded["args"].as_array().map(Vec::as_slice);
        return from_server_with(own, vietnamese, patterns, coded["code"].as_str(), args, coded["text"].as_str().unwrap_or_default());
    }
    translate(own, vietnamese, patterns, sentence)
}

/// The server's language code of a refusal (`e.code` on the web), read before `said` turns it into words.
pub fn error_code(raw: &str) -> Option<String> {
    let coded = serde_json::from_str::<Value>(raw.strip_prefix(CODED)?).ok()?;
    coded["code"].as_str().map(str::to_string)
}

/// Standard base64 (the `x-i18n-args` header); None on anything malformed.
pub(crate) fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.trim().bytes().filter(|&c| c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

fn from_server_with(
    own: &Map<String, Value>,
    vietnamese: &HashMap<String, String>,
    patterns: &[Pattern],
    code: Option<&str>,
    args: Option<&[Value]>,
    fallback: &str,
) -> String {
    if let Some(code) = code.filter(|c| !c.is_empty()) {
        if let Some(template) = own.get(code).and_then(Value::as_str) {
            let list: Vec<String> = args
                .unwrap_or(&[])
                .iter()
                .map(|a| {
                    if let Some(obj) = a.as_object() {
                        if let Some(sub_code) = obj.get("code").and_then(Value::as_str) {
                            let sub_args = obj.get("args").and_then(Value::as_array).map(Vec::as_slice);
                            let sub_fb = obj.get("text").and_then(Value::as_str).unwrap_or_default();
                            return from_server_with(own, vietnamese, patterns, Some(sub_code), sub_args, sub_fb);
                        }
                    }
                    match a {
                        Value::Null | Value::Bool(_) => String::new(),
                        Value::String(s) => translate(own, vietnamese, patterns, s),
                        Value::Number(n) => n.to_string(),
                        other => other.to_string(),
                    }
                })
                .collect();
            let needed = parse_template(template)
                .and_then(|(_, order)| order.into_iter().max().map(|m| m + 1))
                .unwrap_or(0);
            if list.len() >= needed || fallback.is_empty() {
                let refs: Vec<&str> = list.iter().map(String::as_str).collect();
                return fill(template, &refs);
            }
        }
    }
    if fallback.is_empty() {
        String::new()
    } else {
        translate(own, vietnamese, patterns, fallback)
    }
}

/// A sentence from the server: prefers its language code (`stepCode`, `errorCode`, `messageCode`) when known, else translates the fallback text.
pub fn from_server(cx: &App, code: Option<&str>, args: Option<&[Value]>, fallback: &str) -> SharedString {
    let words = cx.global::<Words>();
    from_server_with(&words.map, &words.vietnamese, &words.patterns, code, args, fallback).into()
}

/// Human-readable label for a job output file kind (`video`, `srt`, `wav`, `bi_srt`, …).
pub fn file_label(cx: &App, kind: &str) -> SharedString {
    match kind {
        "video" => "Video".into(),
        "wav" => tx(cx, "WAV_AUDIO"),
        "srt" => tx(cx, "SRT_SUBTITLES"),
        "vtt" => tx(cx, "VTT_SUBTITLES"),
        "ass" => tx(cx, "ASS_SUBTITLES"),
        "txt" => tx(cx, "TRANSCRIPT_TXT"),
        "bi_srt" => tx(cx, "BILINGUAL_SRT"),
        "bi_vtt" => tx(cx, "BILINGUAL_VTT"),
        "bi_ass" => tx(cx, "BILINGUAL_ASS"),
        "bi_txt" => tx(cx, "BILINGUAL_TXT"),
        "cbz" => tx(cx, "DOWNLOAD_COMIC_CBZ"),
        "json" => tx(cx, "JSON_TO_EDIT"),
        "csv" => tx(cx, "CSV_TABLE"),
        other => other.to_string().into(),
    }
}

fn words(files: &[&str]) -> Map<String, Value> {
    files.iter().flat_map(|f| serde_json::from_str::<Map<String, Value>>(f).expect("language file")).collect()
}

/// The sentence of a code, `{0}`, `{1}`… replaced by the arguments; the code itself when unknown.
pub fn tx_with(cx: &App, code: &str, args: &[&str]) -> SharedString {
    let text = cx.global::<Words>().map.get(code).and_then(Value::as_str).unwrap_or(code);
    fill(text, args).into()
}

pub fn tx(cx: &App, code: &str) -> SharedString {
    tx_with(cx, code, &[])
}

/// One pass over the template: an argument that itself contains `{1}` (a file name, a title) stays as it is.
fn fill(text: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let slot = after.find('}').and_then(|close| {
            let digits = &after[..close];
            let index = digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse::<usize>().ok()).flatten()?;
            Some((*args.get(index)?, close))
        });
        match slot {
            Some((arg, close)) => {
                out.push_str(arg);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Server paths get the `VT_URL` prefix; a full `http(s)` address (the market calls GitHub directly) passes through.
pub fn url(path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        return path.to_string();
    }
    let base = std::env::var("VT_URL").unwrap_or_else(|_| "http://127.0.0.1:5000".into());
    format!("{base}{path}", base = base.trim_end_matches('/'))
}

/// The first `max` characters of what was typed (characters, never bytes), and whether anything was cut off:
/// the page then refills the box, which would otherwise keep showing text that is not sent.
pub fn cut(typed: &str, max: usize) -> (String, bool) {
    let kept: String = typed.chars().take(max).collect();
    let was_cut = kept.len() != typed.len();
    (kept, was_cut)
}

/// Percent-encodes a value for a URL path segment or an `application/x-www-form-urlencoded` body.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Which page the window shows, and how many times that changed.
#[derive(Default)]
struct Shown {
    page: usize,
    visit: u64,
}
impl Global for Shown {}

/// `Shell::render` reports the page it is about to draw.
pub fn showing(page: usize, cx: &mut App) {
    let shown = cx.default_global::<Shown>();
    if shown.visit == 0 || shown.page != page {
        *shown = Shown { page, visit: shown.visit + 1 };
    }
}

/// For a page's `render`: true once each time the menu opens the page (again). That is the moment to read the
/// preferences again: another page, or the web interface, may have saved something since this page last read them,
/// and writing an old copy back would erase it.
pub fn shown_again(seen: &mut u64, cx: &App) -> bool {
    let visit = cx.try_global::<Shown>().map_or(0, |s| s.visit);
    std::mem::replace(seen, visit) != visit
}

/// For screenshots, which cannot click: the value of the part `key=value` of `VT_SHOT` (main.rs), `None` in normal use.
pub fn shot(key: &str) -> Option<String> {
    let all = std::env::var("VT_SHOT").ok()?;
    all.split(',').find_map(|part| part.trim().strip_prefix(key)?.strip_prefix('=').map(str::to_string))
}

/// The scroll position of the page for a screenshot (`VT_SHOT=…,scroll=900`), applied once the page has its content.
pub struct ShotScroll(pub gpui::ScrollHandle);
impl Global for ShotScroll {}
pub fn shot_scroll(cx: &App) -> Option<gpui::ScrollHandle> {
    cx.try_global::<ShotScroll>().map(|s| s.0.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_argument_that_looks_like_a_slot_is_not_filled_again() {
        assert_eq!(fill("{0} → {1}", &["phim {1}.mp4", "vi"]), "phim {1}.mp4 → vi");
        assert_eq!(fill("{1}{0}{0}", &["a", "b"]), "baa");
        assert_eq!(fill("giờ {0} {2} {x} {", &["ờ"]), "giờ ờ {2} {x} {", "unknown slots and stray braces stay");
    }

    #[test]
    fn a_cut_counts_characters_and_says_when_it_cut() {
        assert_eq!(cut("giờ", 5), ("giờ".to_string(), false));
        assert_eq!(cut("21 giờ 30", 5), ("21 gi".to_string(), true));
        assert_eq!(cut("ờờờ", 2), ("ờờ".to_string(), true), "two letters, not two bytes");
        assert_eq!(cut("", 0), (String::new(), false));
    }

    #[test]
    fn every_language_loads_and_fills_arguments() {
        let required = [
            "NO_JOBS_YET",
            "GENERAL_SETTINGS",
            "INTERFACE_LANGUAGE",
            "THEME",
            "UPDATE",
            "PYTHON_LIBRARIES",
            "BACKUP_AND_MIGRATION",
            "REMOTE_USERS",
            "MODULES_AND_FEATURES",
            "IMPROVE_WORDING_WITH_EXTERNAL_AI",
            "GLOSSARY",
            "PRE_DOWNLOAD_MODELS_OFFLINE_USE",
            "FILE_EXPORT_PATTERN",
            "TRANSLATED_TEXT",
            "RESOURCE_LIMITS",
            "COMPONENTS",
            "WAV_AUDIO",
            "SRT_SUBTITLES",
            "VTT_SUBTITLES",
            "ASS_SUBTITLES",
            "TRANSCRIPT_TXT",
            "BILINGUAL_SRT",
            "BILINGUAL_VTT",
            "BILINGUAL_ASS",
            "BILINGUAL_TXT",
            "DOWNLOAD_COMIC_CBZ",
            "JSON_TO_EDIT",
            "CSV_TABLE",
            "FFMPEG_NOT_FOUND_SET_VT_FFMPEG",
            "NO_SOUND_OUTPUT_DEVICE",
            "SOUND_DEVICE_NEEDS_32_BIT_FLOAT",
            "VOICE_LIBRARY",
            "PIPER_VOICE",
            "DOWNLOAD_FROM_RHASSPY_PIPER_VOICES",
            "LANGUAGE",
            "QUALITY",
            "ALL",
            "MEDIUM",
            "NAME",
            "VOICE",
            "SIZE",
            "LISTEN",
            "STOP",
            "DELETE",
            "CANCEL",
            "DOWNLOAD",
            "DOWNLOADING",
            "AVAILABLE",
            "MISSING",
            "NOTHING_YET",
            "CHECK_AGAIN",
            "THIS_VOICE_HAS_NO_PREVIEW",
            "DELETE_ALONG_DOWNLOADED_MODEL_WILL_NEED",
            "PRESET_NAME",
            "SAVE",
            "DEFAULT_2",
            "N_1_SOURCE",
            "UPLOAD_FILE",
            "PASTE_LINK",
            "FILE_ON_THIS_MACHINE",
            "FROM_EMPTY_START_OF_VIDEO",
            "TO_EMPTY_END_OF_VIDEO",
            "N_2_LANGUAGE_RECOGNITION",
            "N_3_FEATURES",
            "TRANSLATE_TEXT_SRT",
            "SKILL_AI_SUBTITLE_POLISHING_NEEDS_EXTERNAL",
            "NO_SKILL",
            "ON_VIDEO_TEXT_REPLACEMENT_STYLE",
            "REMOVE_OLD_TEXT_AND_REWRITE",
            "COVER_ORIGINAL_TEXT_OVERLAY_BOX",
            "TEXT_AREA_TRANSLATE_DRAG_FRAME_NONE",
            "LOWER_THIRD_SUBTITLES",
            "WHOLE_FRAME",
            "WINDOWS_VOICE_SAPI",
            "XTTS_VOICE_CLONING_NO_VIETNAMESE",
            "PIPER_VOICE_NAME_AUTO_DOWNLOAD",
            "IMPORT_VOICE_ONNX_ONNX_JSON_PIPER",
            "TRAINED_VOICE_VOICES_TAB_USES_XTTS",
            "CHANGE_THE_VOICE_WHEN_SPEAKING",
            "READ_WITH_INTONATION",
            "KEEP_BACKGROUND_MUSIC_AMBIENCE",
            "SHORTEN_OVERLONG_SENTENCES_FIT_SPEECH_NEEDS",
            "READ_BY_ROLE_NUMBER_SPEAKERS_VIDEO",
            "N_1_SINGLE_VOICE",
            "N_4_OUTPUT_VIDEO_IMAGES",
            "FRAME",
            "KEEP_THE_ORIGINAL_FRAME",
            "VERTICAL_9_16_FULL_PICTURE_BLURRED",
            "VERTICAL_9_16_CROP_CENTER",
            "DO_NOT_INSERT",
            "TOP_LEFT_CORNER",
            "TOP_RIGHT_CORNER",
            "BOTTOM_LEFT_CORNER",
            "BOTTOM_RIGHT_CORNER",
            "CLARITY",
            "ON_VIDEO_SUBTITLE_STYLE",
            "FONT_SIZE_EMPTY_DEFAULT",
            "TEXT_COLOR",
            "POSITION",
            "BOTTOM",
            "TOP",
            "DRAW_BACKGROUND_BEHIND_BURNED_SUBTITLES",
            "BACKGROUND_COLOR",
            "OPACITY",
            "N_5_SUBTITLE_FILE_REVIEW",
            "REVIEW_EDIT_SUBTITLES_BEFORE_EXPORT",
            "REDUCE_NOISE_BEFORE_RECOGNITION",
            "BILINGUAL_ORIGINAL_BELOW_THE_TRANSLATION",
            "OUTPUT_FOLDER",
            "OUTPUT_FILE_NAME",
            "PREVIEW_30_SECONDS",
            "START_TRANSLATING",
            "EDIT_SUBTITLES_THEN_EXPORT_VIDEO",
            "SPLIT",
            "MERGE",
            "EXPORT_VIDEO_FROM_EDITED_VERSION",
        ];
        for files in [lang::VI, lang::EN, lang::ZH] {
            let map = words(files);
            for code in required {
                assert!(map.contains_key(code), "missing required code: {code}");
            }
            for &(page_code, _) in crate::pages::PAGES {
                assert!(map.contains_key(page_code), "missing page title code: {page_code}");
            }
        }
        assert_eq!(fill("{1} of {0}", &["3", "2"]), "2 of 3");
        assert_eq!(normalize_language("vi"), Some("vi"));
        assert_eq!(normalize_language("en"), Some("en"));
        assert_eq!(normalize_language("zh"), None); // hidden in 2.0.1: a saved "zh" falls back
        assert_eq!(normalize_language("fr"), None);
    }

    #[test]
    fn hidden_pages_keep_the_web_ids() {
        assert_eq!(feature_id("SY_APPEARANCE"), "settings");
        assert_eq!(feature_id("SY_MACHINE"), "machine");
        assert_eq!(feature_id("OVERVIEW"), "home");
        assert_eq!(feature_id("VOICE_LIBRARY"), "library");
        assert_eq!(feature_id("HISTORY"), "history");
        assert_eq!(feature_id("RESULT"), "result");
        assert_eq!(feature_id("VIDEO"), "video");
        assert_eq!(feature_id("SKILLS"), "skills");
        assert_eq!(feature_id("SKILL_STORE"), "market");
        assert_eq!(feature_id("POSTING_SCHEDULE"), "post");
        assert_eq!(feature_id("CONNECT_ACCOUNT"), "connect");
        assert_eq!(feature_id("CREATE_AFFILIATE_LINK"), "aff");
        assert_eq!(feature_id("DATA_COLLECTION"), "crawl");
        assert_eq!(feature_id("LIVE_VOICE_CHANGER"), "changer");
        assert_eq!(feature_id("SOUNDS_AND_SHORTCUTS"), "sounds");
        assert_eq!(feature_id("SCREEN_TRANSLATION"), "screen");
        assert_eq!(feature_id("VOICE_TRANSLATION"), "live");
        assert!(feature_fixed("VIDEO") && feature_fixed("SY_APPEARANCE") && feature_fixed("SY_FEATURES") && feature_fixed("OVERVIEW"));
        assert!(!feature_fixed("HISTORY"));
    }

    #[test]
    fn a_jump_finds_its_page_by_the_title_code() {
        let codes = ["VIDEO", "HISTORY", "POSTING_SCHEDULE"];
        assert_eq!(goto_target(&codes, "POSTING_SCHEDULE"), Some(2));
        assert_eq!(goto_target(&codes, "HISTORY"), Some(1));
        assert_eq!(goto_target(&codes, "NO_SUCH_PAGE"), None, "an unknown code keeps the current page");
        assert_eq!(goto_target(&[], "VIDEO"), None);
    }

    #[test]
    fn absolute_addresses_pass_through_server_paths_get_the_prefix() {
        let github = "https://api.github.com/repos/anthropics/skills/git/trees/HEAD?recursive=1";
        assert_eq!(url(github), github);
        let raw = "http://127.0.0.1:11434/api/chat";
        assert_eq!(url(raw), raw);
        let base = std::env::var("VT_URL").unwrap_or_else(|_| "http://127.0.0.1:5000".into()).trim_end_matches('/').to_string();
        assert_eq!(url("/api/prefs"), format!("{base}/api/prefs"));
        assert_eq!(url("hTtps://x"), format!("{base}hTtps://x")); // only exact http/https passes through
    }

    /// The server's answers of 2026-12-22 (Flows.cs, LocalOnly on GET /api/voices/{name}/{file}): each is a sentence
    /// in every language, as a refusal's header code and as a run's errorCode / errorArgs.
    #[test]
    fn the_new_server_answers_are_sentences_in_every_language() {
        let vi = words(lang::VI);
        let (reverse, patterns) = (sentences(&vi), build_patterns(&vi));
        let bad = "flow-runs.json.bad";
        for (files, moved, lost, cut, local) in [
            (lang::VI, "làm đổi máy chủ", "Không đọc được lịch sử chạy cũ (file flow-runs.json.bad)", "Lượt chạy trước bị ngắt", "Chỉ dùng được trên chính máy"),
            (lang::EN, "changed the server it calls", "could not be read (file flow-runs.json.bad)", "The last run was cut short", "Only available on the machine running the app"),
            (lang::ZH, "未发送任何内容", "（文件 flow-runs.json.bad）", "上一次运行被中途中断", "只能在运行应用的电脑上使用"),
        ] {
            let own = words(files);
            let run = |code: &str, args: &[Value], text: &str| from_server_with(&own, &reverse, &patterns, Some(code), Some(args), text);
            let got = run("VALUE_ADDRESS_CHANGED_SERVER_NOTHING_SENT", &[], "Giá trị điền vào địa chỉ làm đổi máy chủ được gọi: không gửi gì.");
            assert!(got.contains(moved), "{got}");
            let got = run("RUN_HISTORY_UNREADABLE_CHECK_SCHEDULE_BEFORE_RUNNING", &[Value::from(bad)], "Không đọc được lịch sử chạy cũ (file flow-runs.json.bad). …");
            assert!(got.contains(lost) && !got.contains("{0}"), "{got}");
            // a refusal: the code in the header, the Vietnamese sentence in the body (I18n.Conflict / I18n.Forbidden)
            let refused = |code: &str, text: &str| said_with(&own, &reverse, &patterns, &http::coded_error(&serde_json::json!({ "error": text }), "", 409, Some(code), None));
            let got = refused("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS", "Lượt chạy trước bị ngắt giữa chừng…");
            assert!(got.contains(cut), "{got}");
            let got = refused("ONLY_AVAILABLE_MACHINE_RUNNING_APP_OPENED", "Chỉ dùng được trên chính máy chạy ứng dụng (mở bằng http://127.0.0.1).");
            assert!(got.contains(local) && got.contains("http://127.0.0.1"), "{got}");
        }
        // the code reaches the page that asks before it runs again
        let raw = http::coded_error(&Value::Null, "", 409, Some("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS"), None);
        assert_eq!(error_code(&raw).as_deref(), Some("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS"));
    }

    #[test]
    fn server_sentences_come_out_in_the_chosen_language() {
        let (vi, en) = (words(lang::VI), words(lang::EN));
        let reverse = sentences(&vi);
        let patterns = build_patterns(&vi);
        let sentence = vi["INTERFACE_LANGUAGE"].as_str().unwrap();
        let code = &reverse[sentence];
        assert_eq!(translate(&en, &reverse, &patterns, sentence), en[code].as_str().unwrap());
        assert_eq!(translate(&en, &reverse, &patterns, &format!("  {sentence}\n")), en[code].as_str().unwrap());
        assert_eq!(translate(&en, &reverse, &patterns, "not a known sentence"), "not a known sentence");
        assert_eq!(translate(&en, &HashMap::new(), &[], sentence), sentence);

        // Parameterized server sentences (steps and errors)
        assert_eq!(translate(&en, &reverse, &patterns, "Không lưu được: disk full"), "Could not save: disk full");
        assert_eq!(
            translate(&en, &reverse, &patterns, "Tải model nhận dạng giọng nói (small)"),
            "Download speech recognition model (small)"
        );
        assert_eq!(
            translate(&en, &reverse, &patterns, "Tải gói dịch en -> vi"),
            "Download translation package en -> vi"
        );
        assert_eq!(translate(&en, &reverse, &patterns, "Tăng tốc card NVIDIA"), "NVIDIA GPU acceleration");
        assert_eq!(
            from_server_with(&en, &reverse, &patterns, Some("DOWNLOAD_SPEECH_RECOGNITION_MODEL"), Some(&[serde_json::json!("small")]), "fallback"),
            "Download speech recognition model (small)"
        );
        assert_eq!(
            from_server_with(&en, &reverse, &patterns, Some("UNKNOWN_CODE"), None, "Tăng tốc card NVIDIA"),
            "NVIDIA GPU acceleration"
        );

        // a refusal with its code: header first (args base64 JSON), then the body's {code, args}
        let header = http::coded_error(&serde_json::json!({"error": "x"}), "", "400", Some("DOWNLOAD_SPEECH_RECOGNITION_MODEL"), Some("WyJzbWFsbCJd"));
        assert_eq!(said_with(&en, &reverse, &patterns, &header), "Download speech recognition model (small)");
        let body = http::coded_error(&serde_json::json!({"error": "x", "code": "DOWNLOAD_SPEECH_RECOGNITION_MODEL", "args": ["small"]}), "", "400", None, None);
        assert_eq!(said_with(&en, &reverse, &patterns, &body), "Download speech recognition model (small)");
        let unknown = http::coded_error(&serde_json::json!({"code": "NO_SUCH_CODE"}), "", "400", None, None);
        assert_eq!(said_with(&en, &reverse, &patterns, &unknown), "400", "an unknown code falls back to the sentence");
        assert_eq!(http::coded_error(&serde_json::json!({"error": "Tăng tốc card NVIDIA"}), "", "400", None, None), "Tăng tốc card NVIDIA");
        assert_eq!(said_with(&en, &reverse, &patterns, "Tăng tốc card NVIDIA"), "NVIDIA GPU acceleration");
        assert_eq!(base64_decode("WyJzbWFsbCJd").unwrap(), b"[\"small\"]");
        assert_eq!(base64_decode("w6E="), Some("á".as_bytes().to_vec()));
        assert_eq!(base64_decode("!!"), None);
        assert_eq!(error_code(&body).as_deref(), Some("DOWNLOAD_SPEECH_RECOGNITION_MODEL"));
        assert_eq!(error_code("Tăng tốc card NVIDIA"), None);
    }
}