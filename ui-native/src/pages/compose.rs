//! Compose page (mirroring frontend/src/modules/auto/ComposePage.jsx, API in ComposeController.cs): make an MP4 from an
//! HTML template and JSON data, rendered on this machine. Pick a shipped template or paste HTML, edit the {{key}} data,
//! preview one frame (PNG), render (synchronous, seconds per rendered second), then play the file in the browser or copy
//! its path; the list keeps the renders of this session. Spec: docs/design/agy-2.1-s6-compose-ui.md.
//! The native window cannot play an MP4 inside the page: "Play" and "Download" open the file in the browser.
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    div, img, prelude::*, px, AnyView, App, Context, Entity, Image, ImageFormat, PathPromptOptions, SharedString, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Map, Value};

use crate::kit::{self, encode, from_server, request, request_post_bytes, tx, tx_with, Method};

const MAX_HTML: usize = 2_000_000; // Compose.MaxHtmlChars
const MAX_NAME: usize = 80;

// ----------------------------------------------------------------- pure helpers

fn template_label(id: &str, cx: &App) -> SharedString {
    match id {
        "intro" => tx(cx, "COMPOSE_TPL_INTRO"),
        "lower-third" => tx(cx, "COMPOSE_TPL_LOWER_THIRD"),
        "product" => tx(cx, "COMPOSE_TPL_PRODUCT"),
        other => other.to_string().into(),
    }
}

fn size_label(s: &str) -> SharedString {
    match s {
        "1280x720" => "1280×720 (16:9)".into(),
        "1920x1080" => "1920×1080 (16:9)".into(),
        "1080x1920" => "1080×1920 (9:16)".into(),
        other => other.to_string().into(),
    }
}

/// `parseJsonObject` of lib/compose.js: one plain JSON object; blank text means "override nothing" ({}).
fn parse_json_object(text: &str) -> Option<Value> {
    let t = text.trim();
    if t.is_empty() {
        return Some(json!({}));
    }
    match serde_json::from_str::<Value>(t) {
        Ok(v) if v.is_object() => Some(v),
        _ => None,
    }
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
}

fn format_bytes(n: f64) -> String {
    if n >= 1e6 {
        format!("{:.1} MB", n / 1_048_576.0)
    } else {
        format!("{} KB", ((n / 1024.0).round() as i64).max(1))
    }
}

/// `Number(s)` with a comma accepted as the decimal mark (the web page's asNumber).
fn as_number(s: &str) -> Option<f64> {
    let t = s.trim().replace(',', ".");
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn png_format(bytes: &[u8]) -> Option<ImageFormat> {
    bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]).then_some(ImageFormat::Png)
}

fn dir_of(p: &str) -> String {
    let cut = p.rfind(['/', '\\']).map(|i| i as isize).unwrap_or(-1);
    if cut < 0 { String::new() } else { p[..cut as usize].to_string() }
}

fn tpl_seconds(tpl: Option<&Value>) -> f64 {
    tpl.and_then(|t| t["seconds"].as_f64()).unwrap_or(5.0)
}

fn placeholders(tpl: Option<&Value>) -> Vec<String> {
    tpl.and_then(|t| t["placeholders"].as_array())
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

/// The duration sent/checked: blank = template default (`tpl?.seconds ?? 5`), else the typed number.
fn duration_of(seconds: &str, tpl: Option<&Value>) -> Option<f64> {
    if seconds.trim().is_empty() {
        Some(tpl_seconds(tpl))
    } else {
        as_number(seconds)
    }
}

/// 0.1 ≤ d ≤ maxSeconds (maxSeconds defaults to 60, ComposePage.jsx).
fn duration_ok(d: Option<f64>, max_seconds: f64) -> bool {
    d.is_some_and(|d| d >= 0.1 && d <= max_seconds)
}

fn meta_max_seconds(meta: Option<&Value>) -> f64 {
    meta.and_then(|m| m["maxSeconds"].as_f64()).unwrap_or(60.0)
}

fn meta_templates(meta: Option<&Value>) -> Vec<Value> {
    meta.and_then(|m| m["templates"].as_array().cloned()).unwrap_or_default()
}

fn find_template(meta: Option<&Value>, id: &str) -> Option<Value> {
    meta_templates(meta).into_iter().find(|t| t["id"].as_str() == Some(id))
}

fn opt_strings(v: &Value, name: &str) -> Vec<String> {
    v[name].as_array().map(|a| a.iter().filter_map(|x| match x {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }).collect()).unwrap_or_default()
}

/// The body ComposeController reads: exactly one source (template or html), the data object, the resolution, extras.
fn payload(mode: &str, template: &str, html: &str, data: &Value, resolution: &str, extra: Map<String, Value>) -> Value {
    let mut m = Map::new();
    if mode == "template" {
        m.insert("template".into(), json!(template));
    } else {
        m.insert("html".into(), json!(html));
    }
    m.insert("data".into(), data.clone());
    m.insert("resolution".into(), json!(resolution));
    for (k, v) in extra {
        m.insert(k, v);
    }
    Value::Object(m)
}

#[derive(Clone, Debug, PartialEq)]
struct RenderRec {
    name: String,
    video: String,
    bytes: f64,
    ms: f64,
    resolution: String,
    fps: String,
    seconds: f64,
}

fn rec_of(answer: &Value, resolution: &str, fps: &str, seconds: f64) -> RenderRec {
    RenderRec {
        name: answer["name"].as_str().unwrap_or_default().to_string(),
        video: answer["video"].as_str().unwrap_or_default().to_string(),
        bytes: answer["bytes"].as_f64().unwrap_or(0.0),
        ms: answer["ms"].as_f64().unwrap_or(0.0),
        resolution: resolution.to_string(),
        fps: fps.to_string(),
        seconds,
    }
}

fn push_history(old: &[RenderRec], rec: RenderRec) -> Vec<RenderRec> {
    let mut out = vec![rec.clone()];
    out.extend(old.iter().filter(|x| x.name != rec.name).cloned());
    out
}

fn video_url(name: &str) -> String {
    format!("/api/compose/video/{}", encode(name))
}

fn clamp_name(raw: &str) -> String {
    kit::cut(raw, MAX_NAME).0
}

fn token_matches(current: u64, expected: u64) -> bool {
    current == expected
}

fn can_send_state(
    setup_ready: bool,
    mode: &str,
    template: &str,
    html: &str,
    data_text: &str,
    seconds: &str,
    tpl: Option<&Value>,
    max_seconds: f64,
) -> bool {
    let source_ok = if mode == "template" { !template.is_empty() } else { !html.trim().is_empty() };
    setup_ready && source_ok && parse_json_object(data_text).is_some() && duration_ok(duration_of(seconds, tpl), max_seconds)
}

// ----------------------------------------------------------------- page

struct ComposePage {
    meta: Option<Value>,
    meta_error: Option<String>,
    loading_meta: bool,
    mode: &'static str,
    template: String,
    html: String,
    data_text: String,
    data_touched: bool,
    size: String,
    fps: String,
    seconds: String,
    name: String,
    audio: String,
    at: String,
    preview: Option<(Arc<Image>, f64, String)>,
    previewing: bool,
    preview_token: u64,
    preview_msg: Option<(bool, String)>,
    rendering: bool,
    render_token: u64,
    render_started: Option<Instant>,
    render_msg: Option<(bool, String)>,
    setup_ready: bool,
    setup_message: String,
    setup_polling: bool,
    history: Vec<RenderRec>,
    active: Option<String>,
    copy_msg: Option<(bool, String)>,
    html_in: Entity<TextareaState>,
    data_in: Entity<TextareaState>,
    seconds_in: Entity<InputState>,
    name_in: Entity<InputState>,
    audio_in: Entity<InputState>,
    at_in: Entity<InputState>,
    _subs: Vec<Subscription>,
    visit: u64,
    /// true once the meta has been asked for in this visit (re-asked each time the menu opens the page)
    asked: bool,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<ComposePage>| {
        let html_in = cx.new(|cx| TextareaState::new(window, cx).placeholder("<!doctype html>… window.__seek = t => {}"));
        let data_in = cx.new(|cx| TextareaState::new(window, cx).placeholder(r#"{"title": "…"}"#));
        let seconds_in = cx.new(|cx| InputState::new(window, cx).placeholder("5"));
        let name_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "COMPOSE_FILE_NAME_PH")));
        let audio_in = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Music\song.mp3"));
        let at_in = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
        let subs = vec![
            cx.subscribe(&html_in, |page: &mut ComposePage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.html = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&data_in, |page: &mut ComposePage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.data_touched = true;
                    page.data_text = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&seconds_in, |page: &mut ComposePage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.seconds = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&name_in, |page: &mut ComposePage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    // the server caps the file name at MAX_NAME characters (Compose.cs)
                    let typed = input.read(cx).value().to_string();
                    page.name = kit::cut(&typed, MAX_NAME).0;
                    cx.notify();
                }
            }),
            cx.subscribe(&audio_in, |page: &mut ComposePage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.audio = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&at_in, |page: &mut ComposePage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.at = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
        ];
        ComposePage {
            meta: None,
            meta_error: None,
            loading_meta: false,
            mode: "template",
            template: String::new(),
            html: String::new(),
            data_text: String::new(),
            data_touched: false,
            size: "1280x720".into(),
            fps: "30".into(),
            seconds: String::new(),
            name: String::new(),
            audio: String::new(),
            at: "0".into(),
            preview: None,
            previewing: false,
            preview_token: 0,
            preview_msg: None,
            rendering: false,
            render_token: 0,
            render_started: None,
            render_msg: None,
            setup_ready: true,
            setup_message: String::new(),
            setup_polling: false,
            history: Vec::new(),
            active: None,
            copy_msg: None,
            html_in,
            data_in,
            seconds_in,
            name_in,
            audio_in,
            at_in,
            _subs: subs,
            visit: 0,
            asked: false,
        }
    })
    .into()
}

impl ComposePage {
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

    fn load_meta(&mut self, cx: &mut Context<Self>) {
        if self.loading_meta {
            return;
        }
        self.loading_meta = true;
        self.meta_error = None;
        request(cx, Method::Get, "/api/compose/templates", |page, answer, cx| {
            page.loading_meta = false;
            match answer {
                Ok(m) => {
                    // defaults come from the API; an untouched data box follows the template's {{keys}}
                    if page.template.is_empty() {
                        page.template = meta_templates(Some(&m)).first().and_then(|t| t["id"].as_str()).map(str::to_string).unwrap_or_default();
                    }
                    let sizes = opt_strings(&m, "sizes");
                    if !sizes.is_empty() && !sizes.contains(&page.size) {
                        page.size = sizes[0].clone();
                    }
                    let fpsl = opt_strings(&m, "fps");
                    if !fpsl.is_empty() && !fpsl.contains(&page.fps) {
                        page.fps = if fpsl.iter().any(|f| f == "30") { "30".into() } else { fpsl[0].clone() };
                    }
                    let _ = cx;
                    page.meta = Some(m);
                    if !page.data_touched {
                        page.sync_data_with_template();
                    }
                }
                Err(e) => page.meta_error = Some(e),
            }
        });
    }

    fn sync_data_with_template(&mut self) {
        let ph = placeholders(self.tpl().as_ref());
        let text = if ph.is_empty() {
            String::new()
        } else {
            let mut obj = Map::new();
            for k in ph {
                obj.insert(k, json!(""));
            }
            pretty(&Value::Object(obj))
        };
        if self.data_text != text {
            self.data_text = text;
        }
    }

    fn tpl(&self) -> Option<Value> {
        find_template(self.meta.as_ref(), &self.template)
    }

    /// The model and the text box are two copies: the box is refilled from the model on the next render.
    fn sync_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.name = kit::cut(&self.name, MAX_NAME).0;
        if self.html_in.read(cx).value().as_ref() != self.html {
            let w = self.html.clone();
            self.html_in.update(cx, |s, cx| s.set_value(w, window, cx));
        }
        if self.data_in.read(cx).value().as_ref() != self.data_text {
            let w = self.data_text.clone();
            self.data_in.update(cx, |s, cx| s.set_value(w, window, cx));
        }
        for (entity, value) in [(&self.seconds_in, &self.seconds), (&self.name_in, &self.name), (&self.audio_in, &self.audio), (&self.at_in, &self.at)] {
            if entity.read(cx).value().as_ref() != value.as_str() {
                let w = value.clone();
                entity.update(cx, |s, cx| s.set_value(w, window, cx));
            }
        }
    }

    fn data_value(&self) -> Option<Value> {
        parse_json_object(&self.data_text)
    }

    fn eff_duration(&self) -> f64 {
        let maxs = meta_max_seconds(self.meta.as_ref());
        let d = duration_of(&self.seconds, self.tpl().as_ref());
        if duration_ok(d, maxs) { d.unwrap_or(5.0) } else { 5.0 }
    }

    fn can_send(&self) -> bool {
        can_send_state(
            self.setup_ready,
            self.mode,
            &self.template,
            &self.html,
            &self.data_text,
            &self.seconds,
            self.tpl().as_ref(),
            meta_max_seconds(self.meta.as_ref()),
        )
    }

    fn fill_keys(&mut self, cx: &mut Context<Self>) {
        let tpl = self.tpl();
        let ph = placeholders(tpl.as_ref());
        if ph.is_empty() {
            return;
        }
        let mut obj = Map::new();
        for k in ph {
            obj.insert(k, json!(""));
        }
        if let Some(Value::Object(existing)) = self.data_value() {
            for (k, v) in existing {
                obj.insert(k, v);
            }
        }
        self.data_touched = true;
        self.data_text = pretty(&Value::Object(obj));
        cx.notify();
    }

    fn format_json(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.data_value() {
            self.data_text = pretty(&v);
            cx.notify();
        }
    }

    fn pick_audio(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.audio = path.to_string_lossy().into_owned();
                        cx.notify();
                    })
                    .ok();
                }
            }
            _ => {}
        })
        .detach();
    }

    fn cancel_preview(&mut self, cx: &mut Context<Self>) {
        if !self.previewing {
            return;
        }
        self.preview_token = self.preview_token.wrapping_add(1);
        self.previewing = false;
        cx.notify();
    }

    fn do_preview(&mut self, cx: &mut Context<Self>) {
        if self.previewing || !self.can_send() {
            return;
        }
        let data = self.data_value().unwrap_or_else(|| json!({}));
        let at = as_number(&self.at).unwrap_or(0.0).max(0.0);
        let mut extra = Map::new();
        extra.insert("at".into(), json!(at));
        let body = payload(self.mode, &self.template, &self.html, &data, &self.size, extra);
        let size = self.size.clone();
        self.preview_token = self.preview_token.wrapping_add(1);
        let token = self.preview_token;
        self.previewing = true;
        self.preview_msg = None;
        cx.notify();
        request_post_bytes(cx, body, "/api/compose/preview", move |page, answer, _| {
            if !token_matches(page.preview_token, token) {
                return;
            }
            page.previewing = false;
            match answer {
                Ok(bytes) => match png_format(&bytes) {
                    Some(f) => {
                        page.preview = Some((Arc::new(Image::from_bytes(f, bytes)), at, size.clone()));
                        page.preview_msg = None;
                    }
                    None => page.preview_msg = Some((false, "not a PNG".into())),
                },
                Err((_, e)) => page.preview_msg = Some((false, e)),
            }
        });
    }

    fn cancel_render(&mut self, cx: &mut Context<Self>) {
        if !self.rendering {
            return;
        }
        self.render_token = self.render_token.wrapping_add(1);
        self.rendering = false;
        self.render_started = None;
        self.render_msg = Some((true, tx(cx, "COMPOSE_CANCELLED").to_string()));
        cx.notify();
    }

    fn do_render(&mut self, cx: &mut Context<Self>) {
        if self.rendering || !self.can_send() {
            return;
        }
        let data = self.data_value().unwrap_or_else(|| json!({}));
        let maxs = meta_max_seconds(self.meta.as_ref());
        let dur = duration_of(&self.seconds, self.tpl().as_ref()).unwrap_or(5.0);
        let fps = self.fps.clone();
        let mut extra = Map::new();
        extra.insert("fps".into(), json!(as_number(&fps).unwrap_or(30.0)));
        if !self.seconds.trim().is_empty() && duration_ok(Some(dur), maxs) {
            extra.insert("seconds".into(), json!(dur));
        } else {
            extra.insert("seconds".into(), Value::Null);
        }
        let audio = self.audio.trim();
        extra.insert("audio".into(), if audio.is_empty() { Value::Null } else { json!(audio) });
        let name = clamp_name(self.name.trim());
        extra.insert("name".into(), if name.is_empty() { Value::Null } else { json!(name) });
        let body = payload(self.mode, &self.template, &self.html, &data, &self.size, extra);
        let (size, fps) = (self.size.clone(), self.fps.replace(',', "."));
        let eff = if duration_ok(Some(dur), maxs) { dur } else { 5.0 };
        self.render_token = self.render_token.wrapping_add(1);
        let token = self.render_token;
        self.rendering = true;
        self.render_started = Some(Instant::now());
        self.render_msg = None;
        self.copy_msg = None;
        cx.notify();
        // the elapsed line ticks every second while rendering and stops the moment this run finishes or is cancelled
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let keep = this.update(cx, |page, cx| {
                if !page.rendering || !token_matches(page.render_token, token) {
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
        request(cx, Method::Post(body), "/api/compose/render", move |page, answer, _| {
            if !token_matches(page.render_token, token) {
                return;
            }
            page.rendering = false;
            page.render_started = None;
            match answer {
                Ok(d) => {
                    let rec = rec_of(&d, &size, &fps, eff);
                    page.active = Some(rec.name.clone());
                    page.history = push_history(&page.history, rec);
                }
                Err(e) => page.render_msg = Some((false, e)),
            }
        });
    }

    fn copy_path(&mut self, v: &RenderRec, cx: &mut Context<Self>) {
        kit::copy(&v.video, cx);
        self.copy_msg = Some((true, tx(cx, "COPIED_TO_CLIPBOARD").to_string()));
        cx.notify();
    }

    fn chip(&self, id: SharedString, label: SharedString, on: bool, cx: &App) -> gpui::Stateful<gpui::Div> {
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
            .when(on, |d| d.bg(theme.secondary).text_color(theme.primary))
            .child(label)
    }

    fn source_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, line, accent, danger) = (theme.muted_foreground, theme.border, theme.primary, theme.danger);
        let modes: Vec<_> = [("template", "COMPOSE_MODE_TEMPLATE"), ("html", "COMPOSE_MODE_HTML")]
            .into_iter()
            .map(|(k, code)| {
                self.chip(SharedString::from(format!("cp-mode-{k}")), tx(cx, code), self.mode == k, cx).on_click(cx.listener(move |page, _, _, cx| {
                    page.mode = k;
                    cx.notify();
                }))
            })
            .collect();
        let templates = meta_templates(self.meta.as_ref());
        let tpl_chips: Vec<_> = templates
            .iter()
            .filter_map(|t| t["id"].as_str().map(str::to_string))
            .map(|id| {
                let on = self.template == id;
                let label = template_label(&id, cx);
                let pick = id.clone();
                self.chip(SharedString::from(format!("cp-tpl-{id}")), label, on, cx).on_click(cx.listener(move |page, _, _, cx| {
                    page.template = pick.clone();
                    if !page.data_touched {
                        page.sync_data_with_template();
                    }
                    cx.notify();
                }))
            })
            .collect();
        let tpl = self.tpl();
        let tpl_meta: Option<SharedString> = tpl.as_ref().map(|t| {
            let ph = placeholders(Some(t));
            let secs = t["seconds"].as_f64().unwrap_or(5.0);
            if ph.is_empty() {
                tx_with(cx, "COMPOSE_TPL_NO_FIELDS", &[&secs.to_string()])
            } else {
                let joined = ph.iter().map(|p| format!("{{{{{p}}}}}")).collect::<Vec<_>>().join(", ");
                tx_with(cx, "COMPOSE_TPL_META", &[&joined, &secs.to_string()])
            }
        });
        let html_len = self.html.chars().count();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "COMPOSE_SOURCE")))
            .child(div().flex().flex_wrap().gap_2().children(modes))
            .when(self.mode == "template", |d| {
                d.child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_TEMPLATE")))
                    .child(div().flex().flex_wrap().gap_2().children(tpl_chips))
                    .children(tpl_meta.map(|m| div().text_xs().text_color(muted).child(m)))
                    .when(self.meta.is_none() && self.meta_error.is_none() && self.loading_meta, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_LOADING_TEMPLATES"))))
                    .when(self.meta.as_ref().is_some_and(|m| meta_templates(Some(m)).is_empty()), |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_NEED_TEMPLATE_OR_HTML"))))
            })
            .when(self.mode == "html", |d| {
                d.child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_HTML_LABEL")))
                    .child(div().w_full().child(Textarea::new(&self.html_in).small().w_full().h(px(140.))))
                    .child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_HTML_HINT")))
                    .when(html_len > 100_000, |d| d.child(div().text_xs().text_color(muted).child(tx_with(cx, "COMPOSE_HTML_CHARS", &[&html_len.to_string(), &MAX_HTML.to_string()]))))
            })
            .when(self.meta_error.is_some() && self.meta.is_none(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(danger).child(tx_with(cx, "COMPOSE_LOAD_FAILED", &[self.meta_error.as_deref().unwrap_or("")])))
                        .child(Button::new("cp-retry-meta").small().label(tx(cx, "COMPOSE_RETRY")).on_click(cx.listener(|page, _, _, cx| page.load_meta(cx)))),
                )
            })
            .when(self.mode == "template" && meta_templates(self.meta.as_ref()).is_empty() && self.meta.is_some(), |d| d.child(div().text_xs().text_color(accent).child(tx(cx, "COMPOSE_NEED_TEMPLATE_OR_HTML"))))
    }

    fn data_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, line, danger) = (theme.muted_foreground, theme.border, theme.danger);
        let valid = self.data_value().is_some();
        let tpl = self.tpl();
        let can_fill = self.mode == "template" && !placeholders(tpl.as_ref()).is_empty();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "COMPOSE_DATA")))
            .child(div().w_full().child(Textarea::new(&self.data_in).small().w_full().h(px(140.))))
            .when(!valid, |d| d.child(div().text_sm().text_color(danger).child(tx(cx, "COMPOSE_DATA_INVALID"))))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Button::new("cp-fill-keys").label(tx(cx, "COMPOSE_FILL_KEYS")).disabled(!can_fill).on_click(cx.listener(|page, _, _, cx| page.fill_keys(cx))))
                    .child(Button::new("cp-format-json").label(tx(cx, "COMPOSE_FORMAT_JSON")).disabled(!valid).on_click(cx.listener(|page, _, _, cx| page.format_json(cx)))),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_DATA_HINT")))
    }

    fn settings_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, line, accent, danger) = (theme.muted_foreground, theme.border, theme.primary, theme.danger);
        let sizes = opt_strings(self.meta.as_ref().unwrap_or(&Value::Null), "sizes");
        let sizes = if sizes.is_empty() { vec![self.size.clone()] } else { sizes };
        let fpsl = opt_strings(self.meta.as_ref().unwrap_or(&Value::Null), "fps");
        let fpsl = if fpsl.is_empty() { vec![self.fps.clone()] } else { fpsl };
        let size_chips: Vec<_> = sizes.iter().map(|s| {
            let s = s.clone();
            self.chip(SharedString::from(format!("cp-size-{s}")), size_label(&s), self.size == s, cx).on_click(cx.listener(move |page, _, _, cx| {
                page.size = s.clone();
                cx.notify();
            }))
        }).collect();
        let fps_chips: Vec<_> = fpsl.iter().map(|f| {
            let f = f.clone();
            self.chip(SharedString::from(format!("cp-fps-{f}")), f.clone().into(), self.fps == f, cx).on_click(cx.listener(move |page, _, _, cx| {
                page.fps = f.clone();
                cx.notify();
            }))
        }).collect();
        let tpl = self.tpl();
        let tpl_default = tpl_seconds(tpl.as_ref());
        let maxs = meta_max_seconds(self.meta.as_ref());
        let dur = duration_of(&self.seconds, tpl.as_ref());
        let dur_ok = duration_ok(dur, maxs);
        let eff = if dur_ok { dur.unwrap_or(5.0) } else { 5.0 };
        let fps_n = as_number(&self.fps).unwrap_or(30.0);
        let frames = (eff * fps_n).round() as i64;
        let hint = tx_with(cx, "COMPOSE_DURATION_HINT", &[&tpl_default.to_string(), &maxs.to_string(), &frames.to_string()]);
        let can_send = self.can_send();
        let preview_caption = self.preview.as_ref().map(|(_, at, size)| tx_with(cx, "COMPOSE_PREVIEW_CAPTION", &[&at.to_string(), &size_label(size)]));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "COMPOSE_SETTINGS")))
            .child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_RESOLUTION")))
            .child(div().flex().flex_wrap().gap_2().children(size_chips))
            .child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_FPS")))
            .child(div().flex().flex_wrap().gap_2().children(fps_chips))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(div().flex().flex_col().gap_1().w(px(170.)).child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_DURATION"))).child(Input::new(&self.seconds_in).small().w_full()))
                    .child(div().flex().flex_col().gap_1().w(px(240.)).child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_FILE_NAME"))).child(Input::new(&self.name_in).small().w_full())),
            )
            .child(div().text_xs().text_color(muted).child(hint))
            .when(!dur_ok && !self.seconds.trim().is_empty(), |d| d.child(div().text_sm().text_color(danger).child(tx(cx, "COMPOSE_BAD_DURATION"))))
            .child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_AUDIO")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(160.)).child(Input::new(&self.audio_in).small().w_full()))
                    .child(Button::new("cp-pick-audio").label(tx(cx, "CHOOSE")).on_click(cx.listener(|page, _, _, cx| page.pick_audio(cx)))),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_AUDIO_HINT")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_PREVIEW_AT")))
                    .child(div().w(px(90.)).child(Input::new(&self.at_in).small().w_full()))
                    .child(
                        Button::new("cp-preview-btn")
                            .primary()
                            .label(tx(cx, if self.previewing { "COMPOSE_PREVIEWING" } else { "COMPOSE_PREVIEW_BTN" }))
                            .disabled(!can_send || self.previewing)
                            .on_click(cx.listener(|page, _, _, cx| page.do_preview(cx))),
                    )
                    .when(self.previewing, |d| {
                        d.child(
                            Button::new("cp-preview-cancel")
                                .label(tx(cx, "CANCEL"))
                                .on_click(cx.listener(|page, _, _, cx| page.cancel_preview(cx))),
                        )
                    }),
            )
            .children(self.preview_msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            .when(self.preview.is_some(), |d| {
                d.child(div().flex().flex_col().gap_1().children(self.preview.as_ref().map(|(im, _, _)| img(im.clone()).max_w(px(560.)).rounded(px(8.)))).children(preview_caption.map(|c| div().text_xs().text_color(muted).child(c))))
            })
            .when(self.preview.is_none(), |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_PREVIEW_EMPTY"))))
    }

    fn render_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, line, accent, danger) = (theme.muted_foreground, theme.border, theme.primary, theme.danger);
        let can_send = self.can_send();
        let active = self.active.as_ref().and_then(|name| self.history.iter().find(|v| &v.name == name).cloned());
        let elapsed = self.render_started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
        let rendering_line = tx_with(
            cx,
            "COMPOSE_RENDERING",
            &[&size_label(&self.size), &self.fps, &self.eff_duration().to_string(), &elapsed.to_string()],
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "COMPOSE_RENDER_CARD")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("cp-render")
                            .primary()
                            .label(tx(cx, "COMPOSE_RENDER_BTN"))
                            .disabled(!can_send || self.rendering)
                            .on_click(cx.listener(|page, _, _, cx| page.do_render(cx))),
                    )
                    .when(self.rendering, |d| {
                        d.child(
                            Button::new("cp-cancel")
                                .label(tx(cx, "CANCEL"))
                                .on_click(cx.listener(|page, _, _, cx| page.cancel_render(cx))),
                        )
                    }),
            )
            .when(!self.setup_ready, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_SETUP_WAIT"))))
            .child(div().text_xs().text_color(muted).child(tx(cx, "COMPOSE_RENDER_HINT")))
            .when(self.rendering, |d| d.child(div().text_sm().text_color(accent).child(rendering_line)))
            .children(self.render_msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            .children(active.clone().map(|v| {
                let name = v.name.clone();
                let open = kit::url(&video_url(&name));
                let done = tx_with(cx, "COMPOSE_DONE_META", &[&v.name, &format_bytes(v.bytes), &format!("{:.1}", v.ms / 1000.0)]);
                let path = v.video.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).text_color(accent).child(done))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(Button::new("cp-download").primary().small().label(tx(cx, "COMPOSE_PLAY")).on_click(move |_, _, cx| cx.open_url(&open)))
                            .child(
                                Button::new("cp-copy-path")
                                    .small()
                                    .label(tx(cx, "COMPOSE_COPY_PATH"))
                                    .on_click(cx.listener(move |page, _, _, cx| {
                                        let _ = &path;
                                        if let Some(v) = page.history.iter().find(|x| x.name == name).cloned() {
                                            page.copy_path(&v, cx);
                                        }
                                    })),
                            ),
                    )
                    .child(div().text_xs().text_color(muted).child(v.video.clone()))
                    .children(self.copy_msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            }))
    }

    fn files_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, line) = (theme.muted_foreground, theme.border);
        let rows: Vec<_> = self
            .history
            .iter()
            .map(|v| {
                let on = self.active.as_deref() == Some(v.name.as_str());
                let open = kit::url(&video_url(&v.name));
                let rec = v.clone();
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .when(on, |d| d.bg(theme.secondary))
                    .child(div().min_w(px(160.)).text_sm().child(v.name.clone()))
                    .child(div().text_xs().text_color(muted).child(format!("{} · {} fps · {} s", size_label(&v.resolution), v.fps, v.seconds)))
                    .child(div().text_xs().text_color(muted).child(format!("{} · {:.1} s", format_bytes(v.bytes), v.ms / 1000.0)))
                    .child(Button::new(SharedString::from(format!("cp-play-{}", v.name))).small().label(tx(cx, "COMPOSE_PLAY")).on_click(move |_, _, cx| cx.open_url(&open)))
                    .child(
                        Button::new(SharedString::from(format!("cp-copy-{}", v.name)))
                            .small()
                            .label(tx(cx, "COMPOSE_COPY_PATH"))
                            .on_click(cx.listener(move |page, _, _, cx| page.copy_path(&rec, cx))),
                    )
            })
            .collect();
        let folder_hint = self.active.as_ref().and_then(|n| self.history.iter().find(|v| &v.name == n)).map(|v| format!(" ({})", dir_of(&v.video))).unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "COMPOSE_FILES_CARD")))
            .when(self.history.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "COMPOSE_FILES_EMPTY"))))
            .children(rows)
            .child(div().text_xs().text_color(muted).child(tx_with(cx, "COMPOSE_FILES_FOLDER_HINT", &[&folder_hint])))
    }
}

impl Render for ComposePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if kit::shown_again(&mut self.visit, cx) {
            self.asked = false;
            if !self.setup_ready {
                self.start_setup_poll(cx);
            }
        }
        if !self.asked {
            self.asked = true;
            self.load_meta(cx);
            self.start_setup_poll(cx);
        }
        // an untouched data box follows the template's {{keys}} until the user edits it
        self.sync_boxes(window, cx);
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let setup_banner = (!self.setup_ready && !self.setup_message.is_empty()).then(|| {
            div()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(border)
                .text_sm()
                .text_color(muted)
                .child(self.setup_message.clone())
        });
        let source = self.source_card(cx);
        let data = self.data_card(cx);
        let settings = self.settings_card(cx);
        let render = self.render_card(cx);
        let files = self.files_card(cx);
        div().flex().flex_col().gap_4().pb_6().children(setup_banner).child(source).child(data).child(settings).child(render).child(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_box_holds_one_plain_object() {
        assert_eq!(parse_json_object(""), Some(json!({})));
        assert_eq!(parse_json_object("  "), Some(json!({})));
        assert_eq!(parse_json_object(r#"{"title": "A"}"#), Some(json!({"title": "A"})));
        assert_eq!(parse_json_object("[1,2]"), None, "an array is not a data object");
        assert_eq!(parse_json_object("42"), None);
        assert_eq!(parse_json_object("{bad"), None);
    }

    #[test]
    fn duration_follows_the_template_default_or_the_typed_number() {
        let tpl = json!({"seconds": 6});
        assert_eq!(duration_of("", Some(&tpl)), Some(6.0));
        assert_eq!(duration_of("", None), Some(5.0));
        assert_eq!(duration_of("2,5", Some(&tpl)), Some(2.5), "comma decimal mark");
        assert_eq!(duration_of("abc", Some(&tpl)), None);
        assert!(duration_ok(Some(0.1), 60.0));
        assert!(!duration_ok(Some(0.05), 60.0));
        assert!(!duration_ok(Some(61.0), 60.0));
        assert!(!duration_ok(None, 60.0));
    }

    #[test]
    fn bytes_and_labels_match_the_web() {
        assert_eq!(format_bytes(1_500_000.0), "1.4 MB");
        assert_eq!(format_bytes(500.0), "1 KB");
        assert_eq!(format_bytes(2048.0), "2 KB");
        assert_eq!(size_label("1280x720"), "1280×720 (16:9)");
        assert_eq!(size_label("1080x1920"), "1080×1920 (9:16)");
        assert_eq!(size_label("640x480"), "640x480");
    }

    #[test]
    fn payload_sends_exactly_one_source() {
        let p = payload("template", "intro", "<p>x</p>", &json!({"title":"A"}), "1280x720", Map::new());
        assert_eq!(p["template"], "intro");
        assert!(p.get("html").is_none());
        assert_eq!(p["data"]["title"], "A");
        assert_eq!(p["resolution"], "1280x720");
        let p = payload("html", "intro", "<p>x</p>", &json!({}), "1280x720", Map::new());
        assert_eq!(p["html"], "<p>x</p>");
        assert!(p.get("template").is_none());
    }

    #[test]
    fn a_new_render_moves_to_the_front_and_replaces_the_same_name() {
        let rec = |name: &str| RenderRec { name: name.into(), video: format!(r"D:\out\{name}"), bytes: 1.0, ms: 10.0, resolution: "1280x720".into(), fps: "30".into(), seconds: 5.0 };
        let old = vec![rec("a.mp4"), rec("b.mp4")];
        assert_eq!(push_history(&old, rec("c.mp4")).iter().map(|r| r.name.clone()).collect::<Vec<_>>(), ["c.mp4", "a.mp4", "b.mp4"]);
        assert_eq!(push_history(&old, rec("b.mp4")).iter().map(|r| r.name.clone()).collect::<Vec<_>>(), ["b.mp4", "a.mp4"]);
    }

    #[test]
    fn preview_bytes_must_be_png() {
        assert_eq!(png_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]), Some(ImageFormat::Png));
        assert_eq!(png_format(b"GIF89a"), None);
    }

    #[test]
    fn a_render_record_reads_the_controller_answer() {
        let r = rec_of(&json!({"video": "D:\\out\\compose\\a.mp4", "name": "a.mp4", "bytes": 123456, "ms": 8100}), "1280x720", "30", 2.0);
        assert_eq!(r.name, "a.mp4");
        assert_eq!(r.bytes, 123456.0);
        assert_eq!(r.ms, 8100.0);
        assert_eq!(dir_of(&r.video), "D:\\out\\compose");
        assert_eq!(dir_of("plain.mp4"), "");
        assert_eq!(video_url("a b.mp4"), "/api/compose/video/a%20b.mp4");
    }

    #[test]
    fn setup_ready_gates_sending_and_tokens_drop_stale_callbacks() {
        let tpl = json!({"seconds": 5});
        assert!(!can_send_state(false, "template", "intro", "", "", "", Some(&tpl), 60.0));
        assert!(can_send_state(true, "template", "intro", "", "", "", Some(&tpl), 60.0));
        assert!(!can_send_state(true, "html", "", "   ", "", "", Some(&tpl), 60.0));
        assert!(token_matches(3, 3));
        assert!(!token_matches(4, 3));
    }

    #[test]
    fn name_is_clamped_to_max_chars_for_ascii_and_vietnamese() {
        let ascii = "a".repeat(MAX_NAME + 15);
        assert_eq!(clamp_name(&ascii).chars().count(), MAX_NAME);
        let vi = "ệ".repeat(MAX_NAME + 10);
        assert_eq!(clamp_name(&vi).chars().count(), MAX_NAME);
        assert_eq!(clamp_name("short"), "short");
    }
}
