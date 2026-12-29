//! Script reading page (mirroring frontend/src/modules/translate/ScriptPage.jsx): a multi-role script whose
//! turns get one voice each (SAPI / Piper / XTTS), pauses, emotion tags and intonation, progress & cancel.
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use gpui::{AnyView, App, Context, Entity, PathPromptOptions, SharedString, Subscription, Window, div, prelude::*, px};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    progress::Progress,
    ActiveTheme, Disableable as _, Sizable as _,
};
use regex::Regex;
use serde_json::{json, Value};

use crate::kit::{self, encode, file_label, from_server, request, text, tx, tx_with, Method};
use crate::need;
use super::source::{lang_label, name_preview, LANGS};

/// Polling gives up after this many failed answers in a row.
const POLL_FAILS: u32 = 5;

/// The cloning engine a picker value asks for (`vieneu-rust:` before `vieneu:` so the longer prefix wins), or None.
fn required_module(value: &str) -> Option<&'static str> {
    if value.starts_with("vieneu-rust:") {
        Some("vieneu-rust")
    } else if value.starts_with("vieneu:") {
        Some("vieneu")
    } else if value.starts_with("xtts:") {
        Some("xtts")
    } else {
        None
    }
}

/// The role matcher of `roleNames` in `ScriptPage.jsx`, applied to one trimmed line at a time.
fn role_regex() -> &'static Regex {
    static ROLE: OnceLock<Regex> = OnceLock::new();
    ROLE.get_or_init(|| Regex::new(r"^\s*(?:\[([^\]\n]{1,30})\]|([^\s:：\[][^:：\n]{0,29})[:：])\s*(.*)$").unwrap())
}

/// The names of the roles a script mentions, in order of first appearance (Web `roleNames`).
fn role_names(script: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for raw in script.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(cap) = role_regex().captures(line) else { continue };
        // the turn needs something spoken behind the role marker, exactly like `m[3].trim()` in the Web page
        if cap.get(3).is_none_or(|m| m.as_str().trim().is_empty()) {
            continue;
        }
        let name = [cap.get(1), cap.get(2)]
            .into_iter()
            .flatten()
            .map(|m| m.as_str().trim())
            .next()
            .unwrap_or_default()
            .to_string();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The settings of the Settings page this job needs (Web uses `common().export_dir/export_name` only).
#[derive(Clone, Debug, Default, PartialEq)]
struct Common {
    exp: String,
    name: String,
}

fn parse_common(prefs: &Value) -> Common {
    let mut c = Common::default();
    let Some(raw) = prefs["values"]["vt-settings"].as_str() else { return c };
    if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw) {
        c.exp = obj.get("exp").and_then(Value::as_str).unwrap_or_default().into();
        c.name = obj.get("name").and_then(Value::as_str).unwrap_or_default().into();
    }
    c
}

/// The voice of one role: hand-picked, else round-robin over the installed Piper voices, else SAPI (Web `voiceOf`).
fn voice_of(picked: &HashMap<String, String>, piper: &[(String, String)], role: &str, i: usize) -> String {
    if let Some(v) = picked.get(role) {
        return v.clone();
    }
    if !role.is_empty() && !piper.is_empty() {
        format!("piper:{}", piper[i % piper.len()].0)
    } else {
        "sapi".into()
    }
}

/// `name=engine:voice,...` for the roles that differ from the default line (Web `submit`).
fn roles_value(names: &[String], picked: &HashMap<String, String>, piper: &[(String, String)], default: &str) -> String {
    names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            let x = voice_of(picked, piper, n, i);
            (x != default).then(|| format!("{n}={x}"))
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_gap(s: &str) -> f64 {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.4)
}

fn parse_strength(s: &str) -> f64 {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(1.0)
}

/// The JSON of `POST /api/scripts` (`ScriptPage.jsx submit`): the default line splits on the first `:` into tts/voice.
fn build_script_body(
    script: &str,
    tgt: &str,
    default: &str,
    roles: &str,
    gap: &str,
    strength: &str,
    expressive: bool,
    emotions: bool,
    common: &Common,
    out_name: &str,
) -> Value {
    let (tts, voice) = match default.split_once(':') {
        Some((engine, name)) => (engine, name),
        None => (default, ""),
    };
    let export_name = if out_name.trim().is_empty() { common.name.as_str() } else { out_name.trim() };
    json!({
        "script": script,
        "tgt": tgt,
        "tts": tts,
        "voice": if voice.is_empty() { Value::Null } else { json!(voice) },
        "roles": roles,
        "gap": parse_gap(gap),
        "expressive": expressive,
        "emotions": emotions,
        "emotion_strength": parse_strength(strength),
        "export_dir": common.exp.trim(),
        "export_name": export_name,
    })
}

/// The first chip keeps its literal tag (Web lists `'vui'` untranslated); the rest follow the interface language,
/// the pipeline aliases both Vietnamese and English words.
const EMOTION_CODES: [&str; 9] = ["SAD", "ANGRY", "WHISPER", "FEAR", "SURPRISE", "CALM", "SHOUT", "TIRED", "SERIOUS"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenMenu {
    TgtLang,
    Voice(usize),
}

struct PiperVoice {
    name: String,
    label: String,
}

struct ScriptPage {
    text: String,
    tgt: String,
    gap: String,
    emotions: bool,
    strength: String,
    expressive: bool,
    out_name: String,
    // role name ("" = the default line) → the voice picked by hand
    picked: HashMap<String, String>,
    module_hint: Option<String>,

    text_input: Entity<TextareaState>,
    gap_input: Entity<InputState>,
    out_name_input: Entity<InputState>,
    _subs: Vec<Subscription>,
    inputs_dirty: bool,

    common: Common,
    piper: Vec<PiperVoice>,
    profiles: Vec<String>,
    setup_ready: bool,
    setup_message: String,
    setup_polling: bool,
    open: Option<OpenMenu>,

    sending: bool,
    job: Option<Value>,
    poll_token: u64,
    poll_fails: u32,
    error: Option<String>,
    init_started: bool,
    /// the visit (kit::shown_again) the preferences were read for
    visit: u64,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<ScriptPage>| {
        let text_input =
            cx.new(|cx| TextareaState::new(window, cx).placeholder(tx(cx, "NARRATOR_TODAY_TWO_FRIENDS_MEET_AT")));
        let gap_input = cx.new(|cx| InputState::new(window, cx).default_value("0.4"));
        let out_name_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "FROM_THE_ORIGINAL_FILE_NAME")));
        let subs = vec![
            cx.subscribe(&text_input, |page: &mut ScriptPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.text = input.read(cx).value().to_string();
                    page.error = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&gap_input, |page: &mut ScriptPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.gap = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&out_name_input, |page: &mut ScriptPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 150);
                    page.out_name = kept;
                    page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                    cx.notify();
                }
            }),
        ];
        ScriptPage {
            text: String::new(),
            tgt: "vi".into(),
            gap: "0.4".into(),
            emotions: true,
            strength: "1".into(),
            expressive: true,
            out_name: String::new(),
            picked: HashMap::new(),
            module_hint: None,

            text_input,
            gap_input,
            out_name_input,
            _subs: subs,
            inputs_dirty: false,

            common: Common::default(),
            piper: Vec::new(),
            profiles: Vec::new(),
            setup_ready: true,
            setup_message: String::new(),
            setup_polling: false,
            open: None,

            sending: false,
            job: None,
            poll_token: 0,
            poll_fails: 0,
            error: None,
            init_started: false,
            visit: 0,
        }
    })
    .into()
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

impl ScriptPage {
    fn start_init(&mut self, cx: &mut Context<Self>) {
        if self.init_started {
            return;
        }
        self.init_started = true;
        self.load_prefs(cx);
        self.load_voices(cx);
        self.start_setup_poll(cx);
    }

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/prefs", |page, answer, _| {
            let Ok(prefs) = answer else { return };
            page.common = parse_common(&prefs);
        });
    }

    /// `refreshVoices()` when the page opens: the Piper library and the trained XTTS profiles.
    fn load_voices(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/library/installed", |page, answer, _| {
            if let Ok(val) = answer {
                page.piper = val
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| {
                        let name = v["name"].as_str().filter(|s| !s.is_empty())?.to_string();
                        let label = v["label"].as_str().unwrap_or_default().to_string();
                        Some(PiperVoice { name, label })
                    })
                    .collect();
            }
        });
        request(cx, Method::Get, "/api/voices", |page, answer, _| {
            if let Ok(val) = answer {
                page.profiles = val
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p["name"].as_str().filter(|s| !s.is_empty()).map(str::to_string))
                    .collect();
            }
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
        if self.text_input.read(cx).value().as_ref() != self.text {
            let want = self.text.clone();
            self.text_input.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        sync(&self.gap_input, &self.gap, window, cx);
        sync(&self.out_name_input, &self.out_name, window, cx);
    }

    fn job_live(&self) -> bool {
        self.job
            .as_ref()
            .map(|j| matches!(text(j, "status").as_ref(), "queued" | "running"))
            .unwrap_or(false)
    }

    fn busy(&self) -> bool {
        self.sending || self.job_live()
    }

    fn apply_job(&mut self, job: Value, cx: &mut Context<Self>) {
        let status = text(&job, "status");
        if status == "error" {
            self.error = job_error_text(&job, cx).or_else(|| Some(tx(cx, "ERROR_2").to_string()));
        } else {
            self.error = None;
        }
        self.job = Some(job);
    }

    fn piper_names(&self) -> Vec<(String, String)> {
        self.piper.iter().map(|p| (p.name.clone(), p.label.clone())).collect()
    }

    fn voice_of(&self, role: &str, i: usize) -> String {
        voice_of(&self.picked, &self.piper_names(), role, i)
    }

    /// The picker value shown as a name (Web `options` labels).
    fn voice_label(&self, value: &str, cx: &App) -> SharedString {
        if value == "sapi" || value.is_empty() {
            return "Windows (SAPI)".into();
        }
        if let Some(name) = value.strip_prefix("piper:") {
            let shown = self.piper.iter().find(|p| p.name == name).filter(|p| !p.label.is_empty()).map(|p| p.label.clone()).unwrap_or_else(|| name.to_string());
            return format!("Piper · {shown}").into();
        }
        if let Some(name) = value.strip_prefix("xtts:") {
            return format!("XTTS · {name}").into();
        }
        if let Some(name) = value.strip_prefix("vieneu-rust:") {
            return format!("{} · {name}", tx(cx, "VIENEU_RUST_ENGINE")).into();
        }
        if let Some(name) = value.strip_prefix("vieneu:") {
            return format!("{} · {name}", tx(cx, "VIENEU_ONNX_ENGINE")).into();
        }
        value.to_string().into()
    }

    fn voice_options(&self, cx: &App) -> Vec<(String, SharedString)> {
        let mut opts: Vec<(String, SharedString)> = vec![("sapi".into(), "Windows (SAPI)".into())];
        for p in &self.piper {
            let shown = if p.label.is_empty() { &p.name } else { &p.label };
            opts.push((format!("piper:{}", p.name), format!("Piper · {shown}").into()));
        }
        for name in &self.profiles {
            opts.push((format!("xtts:{name}"), format!("XTTS · {name}").into()));
        }
        for name in &self.profiles {
            opts.push((format!("vieneu:{name}"), format!("{} · {name}", tx(cx, "VIENEU_ONNX_ENGINE")).into()));
        }
        for name in &self.profiles {
            opts.push((format!("vieneu-rust:{name}"), format!("{} · {name}", tx(cx, "VIENEU_RUST_ENGINE")).into()));
        }
        opts
    }

    /// `needsFor(value, apply)`: a cloning-engine choice sticks only when the module answers installed; anything else applies at once.
    fn choose_voice(&mut self, role: String, value: String, cx: &mut Context<Self>) {
        self.open = None;
        let Some(part) = required_module(&value) else {
            self.picked.insert(role, value);
            self.module_hint = None;
            cx.notify();
            return;
        };
        request(cx, Method::Get, "/api/modules", move |page, answer, cx| {
            let missing = match &answer {
                Ok(list) => list
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|m| m["id"] == json!(part) && !m["installed"].as_bool().unwrap_or(false))),
                Err(_) => false,
            };
            if missing {
                page.module_hint = Some(tx(cx, "COMPONENT_NOT_INSTALLED_CANNOT_REMOVED").to_string());
            } else {
                page.picked.insert(role, value);
                page.module_hint = None;
            }
            cx.notify();
        });
    }

    /// Opens a `.txt` and reads it straight into the textarea (Web's file input runs `f.text()`).
    fn pick_txt_file(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    // off the UI thread and with a ceiling: a wrong pick (a video) must not freeze or fill the window
                    let file = path.clone();
                    let read = cx
                        .background_spawn(async move {
                            if std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0) > 1_000_000 {
                                return Ok(None);
                            }
                            std::fs::read_to_string(&file).map(Some)
                        })
                        .await;
                    this.update(cx, |page, cx| {
                        let path = path.to_string_lossy().into_owned();
                        match read {
                            Ok(None) => page.error = Some(tx(cx, "SCRIPT_IS_TOO_LONG").to_string()),
                            Ok(Some(content)) => {
                                page.text = content;
                                page.inputs_dirty = true;
                                page.error = None;
                            }
                            Err(e) => page.error = Some(format!("{path}: {e}")),
                        }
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

    /// Inserts `(tag) ` over the textarea's selection at the caret, then focuses and parks the caret after it.
    fn insert_emotion(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let value: String = self.text_input.read(cx).value().to_string();
        let (start, end) = match self.text_input.read(cx).selections().first() {
            Some((range, _)) => (range.start, range.end),
            None => {
                let cursor = self.text_input.read(cx).cursor();
                (cursor, cursor)
            }
        };
        let len = value.len();
        let (start, end) = (start.min(len), end.min(len));
        let (start, end) = (start.min(end), start.max(end));
        let chip = format!("({tag}) ");
        let mut next = String::with_capacity(len + chip.len());
        next.push_str(&value[..start]);
        next.push_str(&chip);
        next.push_str(&value[end..]);
        self.text = next;
        self.inputs_dirty = true;
        let caret = (start + chip.len()).min(self.text.len());
        self.text_input.update(cx, |s, cx| {
            s.set_value(self.text.clone(), window, cx);
            s.set_selections(vec![(caret..caret, false)], cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn begin_job_request(&mut self, method: Method, path: impl Into<String>, cx: &mut Context<Self>) {
        self.sending = true;
        self.error = None;
        self.job = None;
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

    fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.setup_ready || self.busy() {
            return;
        }
        self.open = None;
        if self.text.trim().is_empty() {
            self.error = Some(tx(cx, "ENTER_SCRIPT").to_string());
            cx.notify();
            return;
        }
        let names = role_names(&self.text);
        let piper = self.piper_names();
        let default = voice_of(&self.picked, &piper, "", 0);
        let roles = roles_value(&names, &self.picked, &piper, &default);
        let body = build_script_body(
            &self.text,
            &self.tgt,
            &default,
            &roles,
            &self.gap,
            &self.strength,
            self.expressive,
            self.emotions,
            &self.common,
            &self.out_name,
        );
        self.begin_job_request(Method::Post(body), "/api/scripts", cx);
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

    fn render_job_card(&self, job: &Value, cx: &mut Context<Self>) -> gpui::Div {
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
                    Button::new(SharedString::from(format!("script-file-{id}-{kind}")))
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
            let bar = Progress::new(SharedString::from(format!("script-prog-{id}")));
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
                            Button::new("script-cancel")
                                .label(tx(cx, "CANCEL"))
                                .on_click(cx.listener(move |page, _, _, cx| page.cancel_job(cancel_id.clone(), cx))),
                        )
                    }),
            )
            .when(!files.is_empty(), |d| d.child(div().flex().flex_wrap().gap_2().children(files)))
            .children(exported_note.map(|n| div().text_xs().text_color(muted).child(n)))
    }

    fn script_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let hint = tx_with(cx, "ONE_TURN_PER_LINE_AS_LINES", &[tx(cx, "ROLE_NAME_LINE").as_ref(), tx(cx, "ROLE_NAME_LINE_2").as_ref()]);
        self.card(cx, Some(tx(cx, "MULTI_ROLE_SCRIPT")))
            .child(div().h(px(240.)).w_full().child(Textarea::new(&self.text_input).h(px(240.))))
            .child(div().text_xs().text_color(muted).child(hint))
            .child(div().text_xs().text_color(muted).child(tx(cx, "OR_OPEN_A_TXT_FILE")))
            .child(
                div().flex().child(
                    Button::new("script-pick-txt")
                        .label(tx(cx, "CHOOSE"))
                        .on_click(cx.listener(|page, _, _, cx| page.pick_txt_file(cx))),
                ),
            )
    }

    fn voices_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.muted, theme.primary, theme.muted_foreground);

        let tgt_open = self.open == Some(OpenMenu::TgtLang);
        let tgt_panel = tgt_open.then(|| {
            let btns: Vec<_> = LANGS
                .iter()
                .map(|&(code, _)| {
                    let on = code == self.tgt;
                    div()
                        .id(SharedString::from(format!("script-tgt-{code}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(lang_label(code, cx))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.tgt = code.into();
                            page.open = None;
                            cx.notify();
                        }))
                })
                .collect();
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(btns)
        });

        let names = role_names(&self.text);
        let rows: Vec<String> = std::iter::once(String::new()).chain(names.iter().cloned()).collect();
        let options = self.voice_options(cx);
        let (xtts_note, vieneu_note, vieneu_rust_note) = (need::note("xtts", cx), need::note("vieneu", cx), need::note("vieneu-rust", cx));
        let mut voice_rows: Vec<_> = Vec::with_capacity(rows.len());
        for (row, name) in rows.iter().enumerate() {
            let i = row.saturating_sub(1);
            let cur = self.voice_of(name, i);
            let is_open = self.open == Some(OpenMenu::Voice(row));
            let panel = is_open.then(|| {
                let role = name.clone();
                let btns: Vec<_> = options
                    .iter()
                    .enumerate()
                    .map(|(k, (value, label))| {
                        let on = cur == *value;
                        let value = value.clone();
                        let label = label.clone();
                        let role = role.clone();
                        div()
                            .id(SharedString::from(format!("script-voice-{row}-opt-{k}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_sm()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(label)
                            .on_click(cx.listener(move |page, _, _, cx| page.choose_voice(role.clone(), value.clone(), cx)))
                    })
                    .collect();
                div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(btns)
            });
            voice_rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(120.))
                                    .flex_shrink_0()
                                    .text_sm()
                                    .when(name.is_empty(), |d| d.text_color(muted))
                                    .child(if name.is_empty() { tx(cx, "DEFAULT_2") } else { SharedString::from(name.clone()) }),
                            )
                            .child(
                                Self::chip(SharedString::from(format!("script-voice-{row}")), self.voice_label(&cur, cx), is_open, cx)
                                    .on_click(cx.listener(move |page, _, _, cx| {
                                        page.open = if page.open == Some(OpenMenu::Voice(row)) { None } else { Some(OpenMenu::Voice(row)) };
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(panel),
            );
        }

        let strength_chips: Vec<_> = [
            ("0.6", "LIGHT_2"),
            ("1", "MEDIUM"),
            ("1.5", "STRONG"),
            ("2", "VERY_STRONG"),
        ]
        .into_iter()
        .map(|(value, label_code)| {
            Self::chip(SharedString::from(format!("script-strength-{value}")), tx(cx, label_code), self.strength == value, cx)
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.strength = value.into();
                    cx.notify();
                }))
        })
        .collect();

        let mut emotion_chips: Vec<_> = vec![(SharedString::from("vui"), SharedString::from("vui"))];
        emotion_chips.extend(EMOTION_CODES.iter().map(|&code| (tx(cx, code), SharedString::from(code))));
        let emotions: Vec<_> = emotion_chips
            .into_iter()
            .map(|(label, id_code)| {
                let tag: String = label.to_string();
                Self::chip(SharedString::from(format!("script-emo-{id_code}")), label, false, cx).on_click(
                    cx.listener(move |page, _, window, cx| page.insert_emotion(&tag, window, cx)),
                )
            })
            .collect();

        let emotion_hint = tx_with(
            cx,
            "WRITE_EMOTION_CHANGES_SPEED_PITCH_VOLUME",
            &[tx(cx, "AN_ANGRY_STOP_IT").as_ref(), tx(cx, "WHISPER_SOFTLY").as_ref()],
        );
        let roles_hint =
            tx_with(cx, "ROLES_WITHOUT_SELECTION_USE_DEFAULT_LINE", &[tx(cx, "VOICE_LIBRARY").as_ref(), tx(cx, "SPEECH").as_ref()]);
        let gap_hint = tx(cx, "PAUSE_BETWEEN_TURNS_SECONDS");

        self.card(cx, Some(tx(cx, "VOICE_FOR_EACH_ROLE")))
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
                            .child(div().text_sm().text_color(muted).child(tx(cx, "READING_LANGUAGE")))
                            .child(
                                Self::chip("script-pick-tgt".into(), lang_label(&self.tgt, cx), tgt_open, cx).on_click(cx.listener(
                                    |page, _, _, cx| {
                                        page.open = if page.open == Some(OpenMenu::TgtLang) { None } else { Some(OpenMenu::TgtLang) };
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().min_w(px(160.)).text_sm().text_color(muted).child(gap_hint))
                            .child(div().w(px(90.)).child(Input::new(&self.gap_input).small())),
                    ),
            )
            .children(tgt_panel)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .text_xs()
                    .text_color(muted)
                    .child(div().w(px(120.)).flex_shrink_0().child(tx(cx, "ROLE")))
                    .child(div().child(tx(cx, "VOICE"))),
            )
            .child(div().flex().flex_col().gap_1().children(voice_rows))
            .children(self.module_hint.clone().map(|h| div().text_xs().text_color(muted).child(h)))
            .children(xtts_note)
            .children(vieneu_note)
            .children(vieneu_rust_note)
            .child(
                div().pt_1().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "EMOTION_INTONATION")),
            )
            .child(
                Checkbox::new("script-emotions")
                    .checked(self.emotions)
                    .label(tx(cx, "USE_EMOTION_TAGS_SCRIPT"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.emotions = *on;
                        cx.notify();
                    })),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "EMOTION_INTENSITY")))
            .child(div().flex().flex_wrap().gap_2().children(strength_chips))
            .child(div().text_xs().text_color(muted).child(tx(cx, "INSERT_EMOTION_TAG_AT_CURSOR_SCRIPT")))
            .child(div().flex().flex_wrap().gap_2().children(emotions))
            .child(div().text_xs().text_color(muted).child(emotion_hint))
            .child(
                Checkbox::new("script-expressive")
                    .checked(self.expressive)
                    .label(tx(cx, "WITH_INTONATION"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.expressive = *on;
                        cx.notify();
                    })),
            )
            .child(div().text_xs().text_color(muted).child(roles_hint))
    }

    fn name_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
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
        self.card(cx, None)
            .child(div().text_xs().text_color(muted).child(tx(cx, "OUTPUT_FILE_NAME")))
            .child(Input::new(&self.out_name_input).small().w_full())
            .child(div().text_xs().text_color(muted).child(name_hint))
    }
}

impl Render for ScriptPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // opened again: Settings (or the web) may have changed the AI provider, key, glossary or folder meanwhile
        let back = kit::shown_again(&mut self.visit, cx);
        if !self.init_started {
            self.start_init(cx);
        } else if back {
            self.load_prefs(cx);
        }
        self.sync_inputs(window, cx);

        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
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
        let job_view = self.job.as_ref().map(|j| self.render_job_card(j, cx));

        div()
            .flex()
            .flex_col()
            .gap_4()
            .pb_6()
            .children(setup_banner)
            .child(self.script_card(cx))
            .child(self.voices_card(cx))
            .child(self.name_card(cx))
            .child(
                div().flex().child(
                    Button::new("script-go")
                        .primary()
                        .label(tx(cx, if self.sending { "SENDING" } else { "READ_SCRIPT" }))
                        .disabled(!can_submit)
                        .on_click(cx.listener(|page, _, _, cx| page.submit(cx))),
                ),
            )
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(job_view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        role_names(text).into_iter().collect()
    }

    #[test]
    fn role_names_follows_the_web_regex() {
        assert_eq!(names("Minh: xin chào\nLan: mình đi\nMinh: ừ"), ["Minh", "Lan"]);
        assert_eq!(names("[Người dẫn] ngày xửa\nNaruto: dattebayo"), ["Người dẫn", "Naruto"]);
        assert_eq!(names("no role here"), Vec::<String>::new());
        assert_eq!(names("# comment: text\n#tag"), Vec::<String>::new());
        assert_eq!(names("A:"), Vec::<String>::new());
        assert_eq!(names("A:   "), Vec::<String>::new());
        assert_eq!(names("X：chào"), ["X"]);
        // names longer than the 30-character cap are not roles
        assert_eq!(names(&format!("{}: x", "a".repeat(31))), Vec::<String>::new());
        assert_eq!(names(&format!("[{}] x", "b".repeat(31))), Vec::<String>::new());
        assert_eq!(names("[K] ok"), ["K"]);
        assert_eq!(names("[] x"), Vec::<String>::new());
        // a name may hold spaces but never a colon, brackets stay for the other form
        assert_eq!(names("Old Man: hello"), ["Old Man"]);
        assert_eq!(names("   An: 1"), ["An"]);
        assert_eq!(names("[Bracket: inside] hello"), ["Bracket: inside"]);
        // the Web regex keeps punctuation inside a spoken name; the server rejects it later, like Web does
        assert_eq!(names("Naruto!!: hey"), ["Naruto!!"]);
        assert_eq!(names("A: x\nB\nC: y"), ["A", "C"]);
    }

    #[test]
    fn voice_defaults_round_robin_piper_and_build_the_roles_string() {
        let piper = vec![("v1".to_string(), String::new()), ("v2".to_string(), "Hai".to_string())];
        let mut picked = HashMap::new();
        assert_eq!(voice_of(&picked, &piper, "", 0), "sapi");
        assert_eq!(voice_of(&picked, &piper, "An", 0), "piper:v1");
        assert_eq!(voice_of(&picked, &piper, "Bình", 1), "piper:v2");
        assert_eq!(voice_of(&picked, &piper, "Carol", 2), "piper:v1");
        picked.insert("An".into(), "sapi".into());
        assert_eq!(voice_of(&picked, &piper, "An", 0), "sapi");

        let names = vec!["An".to_string(), "Bình".to_string()];
        assert_eq!(roles_value(&names, &picked, &piper, "sapi"), "Bình=piper:v2");
        assert_eq!(roles_value(&names, &HashMap::new(), &[], "sapi"), "");
        assert_eq!(roles_value(&names, &HashMap::new(), &piper, "piper:v1"), "Bình=piper:v2");
    }

    #[test]
    fn script_body_matches_the_api_request() {
        let common = Common { exp: " D:\\Out ".into(), name: "pat".into() };
        let body = build_script_body("An: xin", "vi", "piper:v1", "Bình=sapi", "0.7", "1.5", true, false, &common, "");
        assert_eq!(body["script"], "An: xin");
        assert_eq!(body["tts"], "piper");
        assert_eq!(body["voice"], "v1");
        assert_eq!(body["roles"], "Bình=sapi");
        assert_eq!(body["gap"], 0.7);
        assert_eq!(body["emotion_strength"], 1.5);
        assert_eq!(body["emotions"], false);
        assert_eq!(body["expressive"], true);
        assert_eq!(body["export_dir"], "D:\\Out");
        assert_eq!(body["export_name"], "pat");

        let body = build_script_body("x", "vi", "sapi", "", "abc", "2", false, true, &common, "  my  ");
        assert!(body["voice"].is_null());
        assert_eq!(body["tts"], "sapi");
        assert_eq!(body["gap"], 0.4);
        assert_eq!(body["emotion_strength"], 2.0);
        assert_eq!(body["export_name"], "my");

        let empty = Common::default();
        let body = build_script_body("x", "vi", "xtts:mine", "", "inf", "", true, true, &empty, "");
        assert_eq!(body["tts"], "xtts");
        assert_eq!(body["voice"], "mine");
        assert_eq!(body["gap"], 0.4);
        assert_eq!(body["emotion_strength"], 1.0);
        assert_eq!(body["export_name"], "");
        let rust = build_script_body("x", "vi", "vieneu-rust:anh", "", "inf", "", true, true, &empty, "");
        assert_eq!((rust["tts"].clone(), rust["voice"].clone()), (json!("vieneu-rust"), json!("anh")));
        let onnx = build_script_body("x", "vi", "vieneu:anh", "", "inf", "", true, true, &empty, "");
        assert_eq!((onnx["tts"].clone(), onnx["voice"].clone()), (json!("vieneu"), json!("anh")));
        assert_eq!(required_module("vieneu-rust:myvoice"), Some("vieneu-rust"));
        assert_eq!(required_module("vieneu:myvoice"), Some("vieneu"));
        assert_eq!(required_module("xtts:a"), Some("xtts"));
        assert_eq!(required_module("piper:v"), None);
        assert_eq!(required_module("sapi"), None);
    }

    #[test]
    fn common_settings_reads_export_and_name() {
        assert_eq!(parse_common(&json!({})), Common::default());
        let prefs = json!({ "values": { "vt-settings": r#"{"exp":"C:\\X","name":"{name}"}"# } });
        let c = parse_common(&prefs);
        assert_eq!((c.exp.as_str(), c.name.as_str()), ("C:\\X", "{name}"));
    }
}
