//! What every page shares: the words of the chosen language and calls to the running server.
use gpui::{App, AppContext as _, ClipboardItem, Context, Global, SharedString};
use serde_json::{Map, Value};
use std::collections::HashMap;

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
const CODED: char = '\u{1}';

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
fn base64_decode(text: &str) -> Option<Vec<u8>> {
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
    format!("{}{path}", base.trim_end_matches('/'))
}

pub enum Method {
    Get,
    Post(Value),
    Put(Value),
    Form(Vec<(String, String)>),
    /// `multipart/form-data`: text fields, then files read from disk (form field name, path).
    Multipart(Vec<(String, String)>, Vec<(String, std::path::PathBuf)>),
    Delete,
}

fn quoted(name: &str) -> String {
    name.replace(['"', '\r', '\n'], "_")
}

fn write_multipart(w: &mut impl std::io::Write, boundary: &str, fields: &[(String, String)], files: &[(String, std::path::PathBuf)]) -> Result<(), String> {
    for (name, value) in fields {
        write!(w, "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{value}\r\n", quoted(name)).map_err(|e| e.to_string())?;
    }
    for (name, path) in files {
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        write!(
            w,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
            quoted(name),
            quoted(&file_name)
        )
        .map_err(|e| e.to_string())?;
        // copy in chunks: a multi-GB video must never sit in RAM twice
        let mut src = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        std::io::copy(&mut src, w).map_err(|e| format!("{}: {e}", path.display()))?;
        write!(w, "\r\n").map_err(|e| e.to_string())?;
    }
    write!(w, "--{boundary}--\r\n").map_err(|e| e.to_string())
}

/// Builds a multipart body in memory — kept for tests of the exact wire format.
#[cfg(test)]
fn multipart_body(boundary: &str, fields: &[(String, String)], files: &[(String, std::path::PathBuf)]) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    write_multipart(&mut buf, boundary, fields, files)?;
    Ok(buf)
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

fn form_body(fields: &[(String, String)]) -> String {
    fields.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&")
}

fn error_message(value: &Value, text: &str, status: impl std::fmt::Display) -> String {
    value["error"]
        .as_str()
        .or_else(|| value["title"].as_str())
        .or_else(|| value.as_str())
        .map(str::to_string)
        .or_else(|| (!text.trim().is_empty()).then(|| text.to_string()))
        .unwrap_or_else(|| status.to_string())
}

/// The `x-i18n-code` / `x-i18n-args` headers of a refusal (api.js `responseError`).
fn i18n_headers(response: &ureq::http::Response<ureq::Body>) -> (Option<String>, Option<String>) {
    let get = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    (get("x-i18n-code"), get("x-i18n-args"))
}

/// The refusal as `said` reads it: the header code (args base64 JSON), else the body's `{code, args}`, then
/// today's sentence as the fallback. A coded refusal is marked so it is translated by code, not by its Vietnamese.
fn coded_error(value: &Value, text: &str, status: impl std::fmt::Display, code: Option<&str>, args: Option<&str>) -> String {
    let fallback = error_message(value, text, status);
    let (code, args) = match code.filter(|c| !c.is_empty()) {
        Some(c) => (c, args.and_then(base64_decode).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(Value::is_array)),
        None => match value["code"].as_str() {
            Some(c) if !c.is_empty() => (c, value.get("args").filter(|a| a.is_array()).cloned()),
            _ => return fallback,
        },
    };
    format!("{CODED}{}", serde_json::json!({ "code": code, "args": args, "text": fallback }))
}

/// How long a call may take. A read, a delete or a small write (`quick`) answers at once or the server is stuck:
/// 60 s for all of it. An upload, a question to an AI or a first model load may rightly take minutes: only the
/// connection (10 s) and the wait for the answer to begin (30 min) are bounded, so no call hangs for ever.
fn agent(quick: bool) -> ureq::Agent {
    use std::time::Duration;
    let config = ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(Some(Duration::from_secs(10)));
    let config = if quick { config.timeout_global(Some(Duration::from_secs(60))) } else { config.timeout_recv_response(Some(Duration::from_secs(30 * 60))) };
    config.build().into()
}

/// `DELETE /api/jobs/{id}?cancel=true` only cancels (JobsController.Remove): it never deletes a job that ended after
/// the page read it, and answers 409 then. The cancel button's work is done, so the page just reads the job again.
pub fn cancel_path(id: &str) -> String {
    format!("/api/jobs/{}?cancel=true", encode(id))
}

fn ended_before_cancel(status: u16, path: &str) -> bool {
    status == 409 && path.starts_with("/api/jobs/") && path.ends_with("?cancel=true")
}

/// One blocking call. A refused request gives the server's own sentence (`{"error": …}` or plain text).
fn call(method: Method, path: &str) -> Result<Value, String> {
    let agent = agent(matches!(method, Method::Get | Method::Delete | Method::Put(_)));
    let url = url(path);
    let response = match method {
        Method::Get => agent.get(&url).call(),
        Method::Delete => agent.delete(&url).call(),
        Method::Post(body) => agent.post(&url).header("Content-Type", "application/json").send(body.to_string()),
        Method::Put(body) => agent.put(&url).header("Content-Type", "application/json").send(body.to_string()),
        Method::Form(fields) => agent.post(&url).header("Content-Type", "application/x-www-form-urlencoded").send(form_body(&fields)),
        Method::Multipart(fields, files) => {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let boundary = format!("----vtnative{nanos:x}");
            // a kill during an earlier upload left its staged body behind: clear those older than a day
            for old in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
                let stale = old.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 86_400);
                if stale && old.file_name().to_string_lossy().starts_with("vt-upload-") {
                    let _ = std::fs::remove_file(old.path());
                }
            }
            // stage the body in a temp file and stream it: uploads stay memory-flat
            let tmp = std::env::temp_dir().join(format!("vt-upload-{nanos:x}.tmp"));
            {
                let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
                let wrote = write_multipart(&mut out, &boundary, &fields, &files);
                drop(out);
                if let Err(e) = wrote {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
            }
            let file = std::fs::File::open(&tmp).map_err(|e| e.to_string())?;
            let r = agent.post(&url).header("Content-Type", format!("multipart/form-data; boundary={boundary}").as_str()).send(&file);
            drop(file);
            let _ = std::fs::remove_file(&tmp);
            r
        }
    };
    let mut response = response.map_err(|e| e.to_string())?;
    let status = response.status();
    if ended_before_cancel(status.as_u16(), path) {
        return Ok(Value::Null);
    }
    let (code, args) = i18n_headers(&response);
    let text = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let value = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
    if status.is_success() {
        Ok(value)
    } else {
        Err(coded_error(&value, &text, status, code.as_deref(), args.as_deref()))
    }
}

/// One blocking call for raw bytes (e.g. a voice preview MP3 or `/api/logo`). On HTTP failure returns `(Some(status), message)`.
fn call_bytes(body: Option<Value>, path: &str) -> Result<Vec<u8>, (Option<u16>, String)> {
    let agent = agent(false); // a voice preview or a live sentence may wait for a model
    let url = url(path);
    let response = match body {
        None => agent.get(&url).call(),
        Some(json) => agent.post(&url).header("Content-Type", "application/json").send(json.to_string()),
    };
    let mut response = response.map_err(|e| (None, e.to_string()))?;
    let status = response.status();
    if status.is_success() {
        response.body_mut().read_to_vec().map_err(|e| (None, e.to_string()))
    } else {
        let (i18n, args) = i18n_headers(&response);
        let code = status.as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let value = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
        Err((Some(code), coded_error(&value, &text, status, i18n.as_deref(), args.as_deref())))
    }
}

/// One blocking GET of a file to save: its bytes and the `Content-Disposition` header the server sent with it.
fn call_file(path: &str) -> Result<(Vec<u8>, String), String> {
    let mut response = agent(true).get(&url(path)).call().map_err(|e| e.to_string())?;
    let status = response.status();
    if status.is_success() {
        let disposition = response.headers().get("content-disposition").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        response.body_mut().read_to_vec().map(|b| (b, disposition)).map_err(|e| e.to_string())
    } else {
        let (code, args) = i18n_headers(&response);
        let text = response.body_mut().read_to_string().unwrap_or_default();
        Err(coded_error(&serde_json::from_str::<Value>(&text).unwrap_or(Value::Null), &text, status, code.as_deref(), args.as_deref()))
    }
}

/// Fetches a file off the UI thread (bytes, `Content-Disposition`), the server's refusal in the chosen language.
pub fn request_file<T: 'static>(
    cx: &mut Context<T>,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<(Vec<u8>, String), String>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    cx.spawn(async move |this, cx| {
        let answer = cx.background_spawn(async move { call_file(&path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|e| said(cx, &e).to_string());
            done(page, answer, cx);
            cx.notify();
        })
    })
    .detach();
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

/// Calls the server off the UI thread, then hands the answer to the page.
pub fn request<T: 'static>(
    cx: &mut Context<T>,
    method: Method,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<Value, String>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    let ordered = in_pref_lane(&method, &path);
    let before = if ordered { cx.default_global::<PrefLane>().0.take() } else { None };
    let task = cx.spawn(async move |this, cx| {
        if let Some(before) = before {
            before.await;
        }
        let answer = cx.background_spawn(async move { call(method, &path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|e| said(cx, &e).to_string());
            done(page, answer, cx);
            cx.notify();
        })
        .ok();
    });
    if ordered {
        cx.set_global(PrefLane(Some(task)));
    } else {
        task.detach();
    }
}

/// `request` for a page that acts on a refusal's code (a second question, then the same call with consent):
/// the error comes with the server's code, if it gave one, beside the sentence in the chosen language.
pub fn request_coded<T: 'static>(
    cx: &mut Context<T>,
    method: Method,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<Value, (Option<String>, String)>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    cx.spawn(async move |this, cx| {
        let answer = cx.background_spawn(async move { call(method, &path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|e| (error_code(&e), said(cx, &e).to_string()));
            done(page, answer, cx);
            cx.notify();
        })
        .ok();
    })
    .detach();
}

/// Preference writes go one at a time, in the order they were made (prefs.js `send()`); the account test reads
/// what they wrote, so it waits behind them too (the web's `await flush()` before the test).
fn in_pref_lane(method: &Method, path: &str) -> bool {
    matches!(method, Method::Put(_)) && path == "/api/prefs" || matches!(method, Method::Post(_)) && path == "/api/prefs/test"
}

/// The preference write on its way. The next one waits for it: each keystroke sends its own write, and without
/// the queue an older text could reach the server after a newer one and stay saved.
#[derive(Default)]
struct PrefLane(Option<gpui::Task<()>>);
impl Global for PrefLane {}

/// Reads the preferences, then writes the body `make` builds from that fresh copy (`None` writes nothing): the web
/// or another window may have saved since this page read them, and an old copy written back would erase that. The
/// read and the write go together in the preference lane, so a second change waits for the first to land.
pub fn put_prefs_fresh<T: 'static>(
    cx: &mut Context<T>,
    make: impl FnOnce(&mut T, &Value, &mut Context<T>) -> Option<Value> + 'static,
    done: impl FnOnce(&mut T, Result<Value, String>, &mut Context<T>) + 'static,
) {
    let before = cx.default_global::<PrefLane>().0.take();
    let task = cx.spawn(async move |this, cx| {
        if let Some(before) = before {
            before.await;
        }
        let read = cx.background_spawn(async move { call(Method::Get, "/api/prefs") }).await;
        let mut done = Some(done);
        let body = this.update(cx, |page, cx| match read {
            Ok(prefs) => make(page, &prefs, cx),
            Err(e) => {
                if let Some(done) = done.take() {
                    done(page, Err(said(cx, &e).to_string()), cx);
                }
                cx.notify();
                None
            }
        });
        let (Ok(Some(body)), Some(done)) = (body, done) else { return };
        let answer = cx.background_spawn(async move { call(Method::Put(body), "/api/prefs") }).await;
        this.update(cx, |page, cx| {
            done(page, answer.map_err(|e| said(cx, &e).to_string()), cx);
            cx.notify();
        })
        .ok();
    });
    cx.set_global(PrefLane(Some(task)));
}

/// A record to write: the `fresh` copy just read, with every field this window changed (`mine` differs from `seen`,
/// the copy it last read or wrote) laid over it. A field changed elsewhere and not here stays as saved.
/// A field `mine` lacks is never removed (no caller removes one: they set it to null); a field `seen` lacks counts as changed.
pub fn changed_over(fresh: &Value, seen: &Value, mine: &Value) -> Value {
    // a copy that is not an object cannot take fields (and `out[key]` would panic on a list)
    let mut out = [fresh, seen].into_iter().find(|v| v.is_object()).cloned().unwrap_or_else(|| Value::Object(Map::new()));
    for (key, value) in mine.as_object().into_iter().flatten() {
        if seen.get(key) != Some(value) {
            out[key] = value.clone();
        }
    }
    out
}

/// The reads of this page that have not answered yet.
#[derive(Default)]
struct InFlight(std::collections::HashSet<(gpui::EntityId, String)>);
impl Global for InFlight {}

/// `request` for a timer loop: a GET that is skipped while the page's last one to the same address has not
/// answered. A stalled server then holds one waiting call per loop, not one more per tick, and two answers can
/// never be applied in the wrong order.
pub fn poll<T: 'static>(cx: &mut Context<T>, path: impl Into<String>, done: impl FnOnce(&mut T, Result<Value, String>, &mut Context<T>) + 'static) {
    let key = (cx.entity_id(), path.into());
    if !cx.default_global::<InFlight>().0.insert(key.clone()) {
        return;
    }
    request(cx, Method::Get, key.1.clone(), move |page, answer, cx| {
        cx.default_global::<InFlight>().0.remove(&key);
        done(page, answer, cx);
    });
}

/// Fetches raw bytes off the UI thread, translating any server error message into the chosen language.
pub fn request_bytes<T: 'static>(
    cx: &mut Context<T>,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<Vec<u8>, (Option<u16>, String)>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    cx.spawn(async move |this, cx| {
        let answer = cx.background_spawn(async move { call_bytes(None, &path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|(code, e)| (code, said(cx, &e).to_string()));
            done(page, answer, cx);
            cx.notify();
        })
    })
    .detach();
}

/// Sends a JSON POST and receives raw bytes off the UI thread (e.g. `POST /api/jobs/{id}/say`).
pub fn request_post_bytes<T: 'static>(
    cx: &mut Context<T>,
    body: Value,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<Vec<u8>, (Option<u16>, String)>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    cx.spawn(async move |this, cx| {
        let answer = cx.background_spawn(async move { call_bytes(Some(body), &path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|(code, e)| (code, said(cx, &e).to_string()));
            done(page, answer, cx);
            cx.notify();
        })
    })
    .detach();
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

/// The text of a field, empty when it is missing or not a string.
pub fn text(value: &Value, name: &str) -> SharedString {
    value[name].as_str().unwrap_or_default().to_string().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_takes_only_the_fields_changed_here_over_the_fresh_copy() {
        use serde_json::json;
        let seen = json!({ "enabled": true, "users": [1, 2], "name": "Bot" });
        let mine = json!({ "enabled": true, "users": [1, 2], "name": "Shop" });
        // switched off and a user removed elsewhere while the name was being typed here
        let fresh = json!({ "enabled": false, "users": [1], "name": "Bot", "extra": 7 });
        assert_eq!(changed_over(&fresh, &seen, &mine), json!({ "enabled": false, "users": [1], "name": "Shop", "extra": 7 }));
        assert_eq!(changed_over(&json!([1]), &seen, &mine)["name"], "Shop", "a broken fresh copy falls back to the one seen");
        assert_eq!(changed_over(&json!(null), &json!(null), &mine), mine);
    }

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
    fn reads_time_out_and_long_calls_do_not() {
        let secs = |n| Some(std::time::Duration::from_secs(n));
        assert_eq!(agent(true).config().timeouts().global, secs(60));
        assert_eq!(agent(false).config().timeouts().global, None, "an upload or an AI answer may take minutes");
        assert_eq!(agent(false).config().timeouts().connect, secs(10));
        assert_eq!(agent(false).config().timeouts().recv_response, secs(30 * 60));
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
            let refused = |code: &str, text: &str| said_with(&own, &reverse, &patterns, &coded_error(&serde_json::json!({ "error": text }), "", 409, Some(code), None));
            let got = refused("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS", "Lượt chạy trước bị ngắt giữa chừng…");
            assert!(got.contains(cut), "{got}");
            let got = refused("ONLY_AVAILABLE_MACHINE_RUNNING_APP_OPENED", "Chỉ dùng được trên chính máy chạy ứng dụng (mở bằng http://127.0.0.1).");
            assert!(got.contains(local) && got.contains("http://127.0.0.1"), "{got}");
        }
        // the code reaches the page that asks before it runs again
        let raw = coded_error(&Value::Null, "", 409, Some("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS"), None);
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
        let header = coded_error(&serde_json::json!({"error": "x"}), "", "400", Some("DOWNLOAD_SPEECH_RECOGNITION_MODEL"), Some("WyJzbWFsbCJd"));
        assert_eq!(said_with(&en, &reverse, &patterns, &header), "Download speech recognition model (small)");
        let body = coded_error(&serde_json::json!({"error": "x", "code": "DOWNLOAD_SPEECH_RECOGNITION_MODEL", "args": ["small"]}), "", "400", None, None);
        assert_eq!(said_with(&en, &reverse, &patterns, &body), "Download speech recognition model (small)");
        let unknown = coded_error(&serde_json::json!({"code": "NO_SUCH_CODE"}), "", "400", None, None);
        assert_eq!(said_with(&en, &reverse, &patterns, &unknown), "400", "an unknown code falls back to the sentence");
        assert_eq!(coded_error(&serde_json::json!({"error": "Tăng tốc card NVIDIA"}), "", "400", None, None), "Tăng tốc card NVIDIA");
        assert_eq!(said_with(&en, &reverse, &patterns, "Tăng tốc card NVIDIA"), "NVIDIA GPU acceleration");
        assert_eq!(base64_decode("WyJzbWFsbCJd").unwrap(), b"[\"small\"]");
        assert_eq!(base64_decode("w6E="), Some("á".as_bytes().to_vec()));
        assert_eq!(base64_decode("!!"), None);
        assert_eq!(error_code(&body).as_deref(), Some("DOWNLOAD_SPEECH_RECOGNITION_MODEL"));
        assert_eq!(error_code("Tăng tốc card NVIDIA"), None);
    }

    #[test]
    fn a_cancel_of_an_ended_job_is_no_error() {
        assert_eq!(cancel_path("ab12cd34ef56"), "/api/jobs/ab12cd34ef56?cancel=true");
        assert!(ended_before_cancel(409, &cancel_path("ab12cd34ef56")));
        assert!(!ended_before_cancel(409, "/api/jobs/ab12cd34ef56"), "a delete keeps its refusal");
        assert!(!ended_before_cancel(404, &cancel_path("x")));
    }

    #[test]
    fn the_account_test_waits_for_pref_writes() {
        let body = || serde_json::json!({});
        assert!(in_pref_lane(&Method::Put(body()), "/api/prefs"));
        assert!(in_pref_lane(&Method::Post(body()), "/api/prefs/test"));
        assert!(!in_pref_lane(&Method::Get, "/api/prefs"));
        assert!(!in_pref_lane(&Method::Put(body()), "/api/config"));
    }

    #[test]
    fn multipart_body_has_each_field_and_the_closing_boundary() {
        let body = multipart_body("B", &[("a".into(), "1".into()), ("b\"x".into(), "2".into())], &[]).unwrap();
        let body = String::from_utf8(body).unwrap();
        assert!(body.contains("name=\"a\"\r\n\r\n1\r\n"));
        assert!(body.contains("name=\"b_x\"\r\n\r\n2\r\n"));
        assert!(body.ends_with("--B--\r\n"));
        assert!(multipart_body("B", &[], &[("file".into(), "no-such-file.bin".into())]).is_err());
    }

    #[test]
    fn multipart_body_carries_a_file_under_its_field_name() {
        let path = std::env::temp_dir().join("vt-native-test-sheet.xlsx");
        std::fs::write(&path, b"PK\x03\x04").unwrap();
        let body = multipart_body("B", &[], &[("file".into(), path.clone())]).unwrap();
        let _ = std::fs::remove_file(&path);
        let head = b"--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"vt-native-test-sheet.xlsx\"\r\nContent-Type: application/octet-stream\r\n\r\nPK\x03\x04\r\n--B--\r\n";
        assert_eq!(body, head);
    }

    #[test]
    fn encodes_form_fields_and_reads_plain_or_json_errors() {
        let body = form_body(&[
            ("local_path".into(), r"C:\Videos\phim mới.mp4".into()),
            ("tgt".into(), "vi".into()),
            ("src".into(), "".into()),
        ]);
        assert_eq!(body, "local_path=C%3A%5CVideos%5Cphim%20m%E1%BB%9Bi.mp4&tgt=vi&src=");
        assert_eq!(error_message(&serde_json::json!({"error": "bad"}), "", "400"), "bad");
        assert_eq!(error_message(&serde_json::json!({"title": "Not Found", "status": 404}), "{\"title\":\"Not Found\"}", "404"), "Not Found");
        assert_eq!(error_message(&Value::Null, "Thiếu file video", "400"), "Thiếu file video");
        assert_eq!(error_message(&Value::Null, "   ", "503"), "503");
    }
}
