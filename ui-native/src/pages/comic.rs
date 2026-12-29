//! Image translation page (mirroring frontend/src/modules/translate/ComicPage.jsx): page images or a
//! folder/.zip/.cbz already on this machine, the language in the image and the target language, OCR &
//! clean-up choices, progress & cancel, and the edit loop that re-renders a comic from an edited JSON.
use std::path::PathBuf;
use std::time::Duration;

use gpui::{AnyView, Context, Entity, PathPromptOptions, SharedString, Subscription, Window, div, prelude::*};
use gpui::App;
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    progress::Progress,
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, encode, file_label, from_server, request, text, tx, tx_with, Method};
use super::source::{lang_label, name_preview};

/// Polling gives up after this many failed answers in a row.
const POLL_FAILS: u32 = 5;

/// (value, the label of the kind, the hint shown under it)
const KINDS: [(&str, &str, &str); 3] = [
    ("comic", "COMICS_MANGA", "GROUPS_TEXT_BY_SPEECH_BUBBLE_READS"),
    ("photo", "ORDINARY_PICTURE_SIGNS_POSTERS_PACKAGING", "KEEPS_ORIGINAL_TEXT_COLOUR_PLACES_TRANSLATION"),
    ("document", "DOCUMENT_SCREENSHOT", "TRANSLATED_PARAGRAPH_BY_PARAGRAPH_LEFT_ALIGNED"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenMenu {
    SrcLang,
    TgtLang,
}

/// The settings of the Settings page that a comic job carries along (Web `common()`), read-only here.
/// Shared with the crawl page, which reads the same four refine fields (GPUI-15 §2).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Common {
    pub(crate) accents: bool,
    pub(crate) refine: String,
    pub(crate) rmodel: String,
    pub(crate) rurl: String,
    pub(crate) rkey: String,
    pub(crate) exp: String,
    pub(crate) name: String,
    pub(crate) gloss: String,
}

impl Default for Common {
    fn default() -> Self {
        Self {
            accents: true,
            refine: String::new(),
            rmodel: String::new(),
            rurl: String::new(),
            rkey: String::new(),
            exp: String::new(),
            name: String::new(),
            gloss: String::new(),
        }
    }
}

/// The same parse of `vt-settings` that `source::parse_common_settings` does, keys slot included.
pub(crate) fn parse_common(prefs: &Value) -> Common {
    let mut c = Common::default();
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
            c.gloss = obj.get("gloss").and_then(Value::as_str).unwrap_or_default().into();
        }
    }
    if !c.refine.is_empty() {
        let slot = format!("{}|{}", c.refine, c.rurl);
        c.rkey = prefs["keys"][&slot].as_str().unwrap_or_default().into();
    }
    c
}

/// The text fields of `POST /api/comics`: the form plus `common()`, `export_name` overridden by the typed name,
/// `local_path` instead of file parts when a machine path is given (`ComicPage.jsx submit`).
fn comic_fields(
    kind: &str,
    src: &str,
    tgt: &str,
    ocr_engine: &str,
    clean: &str,
    local: &str,
    out_name: &str,
    common: &Common,
) -> Vec<(String, String)> {
    let export_name = if out_name.trim().is_empty() { common.name.as_str() } else { out_name.trim() };
    let mut fields = vec![
        ("kind".into(), kind.to_string()),
        ("src".into(), src.to_string()),
        ("tgt".into(), tgt.to_string()),
        ("ocr_engine".into(), ocr_engine.to_string()),
        ("clean".into(), clean.to_string()),
        ("accents".into(), common.accents.to_string()),
        ("refine".into(), common.refine.clone()),
        ("refine_model".into(), common.rmodel.clone()),
        ("refine_url".into(), common.rurl.clone()),
        ("refine_key".into(), common.rkey.clone()),
        ("export_dir".into(), common.exp.trim().to_string()),
        ("export_name".into(), export_name.to_string()),
        ("glossary".into(), common.gloss.clone()),
    ];
    if !local.trim().is_empty() {
        fields.push(("local_path".into(), local.trim().to_string()));
    }
    fields
}

/// The text fields of `POST /api/comics/{id}/apply` (`ComicPage.jsx apply`).
fn apply_fields(clean: &str, out_name: &str, common: &Common) -> Vec<(String, String)> {
    let export_name = if out_name.trim().is_empty() { common.name.as_str() } else { out_name.trim() };
    vec![
        ("clean".into(), clean.to_string()),
        ("accents".into(), common.accents.to_string()),
        ("export_dir".into(), common.exp.trim().to_string()),
        ("export_name".into(), export_name.to_string()),
    ]
}

/// The image-language names differ for the three comic tongues (`COMIC_LANGS` in `frontend/src/lib/langs.js`).
fn comic_lang_label(code: &str, cx: &App) -> SharedString {
    match code {
        "ja" => "日本語 (manga)".into(),
        "ko" => "한국어 (manhwa)".into(),
        "zh" => "中文 (manhua)".into(),
        _ => lang_label(code, cx),
    }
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

struct ComicPage {
    kind: String,
    upload_files: Vec<PathBuf>,
    local: String,
    src: String,
    tgt: String,
    ocr_engine: String,
    clean: String,
    out_name: String,
    // the edit loop: the job whose JSON can be re-applied, and the edited file picked from disk
    edited: Option<(String, String)>,
    edits: Option<PathBuf>,
    module_hint: Option<String>,

    local_input: Entity<InputState>,
    out_name_input: Entity<InputState>,
    _subs: Vec<Subscription>,
    inputs_dirty: bool,

    common: Common,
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
    cx.new(|cx: &mut Context<ComicPage>| {
        let local_input = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Truyen\chap1"));
        let out_name_input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "FROM_THE_ORIGINAL_FILE_NAME")));
        let subs = vec![
            cx.subscribe(&local_input, |page: &mut ComicPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.local = input.read(cx).value().to_string();
                    page.error = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&out_name_input, |page: &mut ComicPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 150);
                    page.out_name = kept;
                    page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                    cx.notify();
                }
            }),
        ];
        ComicPage {
            kind: "comic".into(),
            upload_files: Vec::new(),
            local: String::new(),
            src: "ja".into(),
            tgt: "vi".into(),
            ocr_engine: "auto".into(),
            clean: "auto".into(),
            out_name: String::new(),
            edited: None,
            edits: None,
            module_hint: None,

            local_input,
            out_name_input,
            _subs: subs,
            inputs_dirty: false,

            common: Common::default(),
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

impl ComicPage {
    fn start_init(&mut self, cx: &mut Context<Self>) {
        if self.init_started {
            return;
        }
        self.init_started = true;
        self.load_prefs(cx);
        self.start_setup_poll(cx);
    }

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/prefs", |page, answer, _| {
            let Ok(prefs) = answer else { return };
            page.common = parse_common(&prefs);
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
        sync(&self.local_input, &self.local, window, cx);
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
        let id = text(&job, "id").to_string();
        if status == "done" && !id.is_empty() {
            if let Some(json_name) = job["files"]["json"].as_str() {
                // keep the chain: a fresh apply job becomes the new source of the edit loop, as Web `keep` does
                self.edited = Some((id, json_name.to_string()));
            }
        }
        self.job = Some(job);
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

    fn pick_local_folder(&mut self, cx: &mut Context<Self>) {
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
                        page.local = path.to_string_lossy().into_owned();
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

    fn pick_local_file(&mut self, cx: &mut Context<Self>) {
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
                        page.local = path.to_string_lossy().into_owned();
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

    fn pick_edits_file(&mut self, cx: &mut Context<Self>) {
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
                        page.edits = Some(path);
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

    /// `needs('lama')`: the value sticks only when the module answers installed; a server that cannot tell lets it through.
    fn choose_clean(&mut self, value: &'static str, cx: &mut Context<Self>) {
        if value != "lama" {
            self.clean = value.into();
            self.module_hint = None;
            cx.notify();
            return;
        }
        request(cx, Method::Get, "/api/modules", |page, answer, cx| {
            let missing = match &answer {
                Ok(list) => list
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|m| m["id"] == json!("lama") && !m["installed"].as_bool().unwrap_or(false))),
                Err(_) => false,
            };
            if missing {
                page.module_hint = Some(tx(cx, "COMPONENT_NOT_INSTALLED_CANNOT_REMOVED").to_string());
            } else {
                page.clean = value.into();
                page.module_hint = None;
            }
            cx.notify();
        });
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
        let local = self.local.trim().to_string();
        if self.upload_files.is_empty() && local.is_empty() {
            self.error = Some(tx(cx, "CHOOSE_IMAGES_ZIP_CBZ_FILE").to_string());
            cx.notify();
            return;
        }
        let fields = comic_fields(&self.kind, &self.src, &self.tgt, &self.ocr_engine, &self.clean, &local, &self.out_name, &self.common);
        let files: Vec<_> = if local.is_empty() {
            self.upload_files.iter().map(|p| ("files".into(), p.clone())).collect()
        } else {
            Vec::new()
        };
        self.begin_job_request(Method::Multipart(fields, files), "/api/comics", cx);
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some((id, _)) = self.edited.clone() else { return };
        let Some(edits) = self.edits.clone() else { return };
        let fields = apply_fields(&self.clean, &self.out_name, &self.common);
        let path = format!("/api/comics/{}/apply", encode(&id));
        self.edits = None;
        self.begin_job_request(Method::Multipart(fields, vec![("edits".into(), edits)]), path, cx);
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
                    Button::new(SharedString::from(format!("comic-file-{id}-{kind}")))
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
            let bar = Progress::new(SharedString::from(format!("comic-prog-{id}")));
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
                            Button::new("comic-cancel")
                                .label(tx(cx, "CANCEL"))
                                .on_click(cx.listener(move |page, _, _, cx| page.cancel_job(cancel_id.clone(), cx))),
                        )
                    }),
            )
            .when(!files.is_empty(), |d| d.child(div().flex().flex_wrap().gap_2().children(files)))
            .children(exported_note.map(|n| div().text_xs().text_color(muted).child(n)))
    }

    fn type_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let chips: Vec<_> = KINDS
            .iter()
            .map(|&(value, label_code, _)| {
                Self::chip(SharedString::from(format!("comic-kind-{value}")), tx(cx, label_code), self.kind == value, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.kind = value.into();
                        page.src = if value == "comic" { "ja".into() } else { "en".into() };
                        page.open = None;
                        cx.notify();
                    }))
            })
            .collect();
        let hint = KINDS
            .iter()
            .find(|(value, _, _)| *value == self.kind)
            .map(|(_, _, hint_code)| *hint_code)
            .unwrap_or(KINDS[0].2);
        self.card(cx, Some(tx(cx, "IMAGE_TYPE")))
            .child(div().flex().flex_wrap().gap_2().children(chips))
            .child(div().text_xs().text_color(muted).child(tx(cx, hint)))
    }

    fn images_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let empty = self.upload_files.is_empty();
        let summary: SharedString = if empty {
            tx(cx, "CHOOSE_IMAGES_ZIP_CBZ_FILE")
        } else {
            self.upload_files
                .iter()
                .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()))
                .collect::<Vec<_>>()
                .join(", ")
                .into()
        };
        self.card(cx, Some(tx(cx, "IMAGES_TO_TRANSLATE")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("comic-pick-files")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_upload_files(cx))),
                    )
                    .child(div().flex_1().min_w_0().text_sm().when(empty, |d| d.text_color(muted)).child(summary)),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "CHOOSE_ONE_MORE_IMAGES_ORDERED_BY")))
            .child(div().text_xs().text_color(muted).child(tx(cx, "USE_FOLDER_CBZ_ZIP_ALREADY_MACHINE")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.local_input).small().w_full()))
                    .child(
                        Button::new("comic-pick-folder")
                            .label(tx(cx, "FOLDER_2"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_local_folder(cx))),
                    )
                    .child(
                        Button::new("comic-pick-file")
                            .label("File…")
                            .on_click(cx.listener(|page, _, _, cx| page.pick_local_file(cx))),
                    ),
            )
    }

    fn language_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.muted, theme.primary, theme.muted_foreground);

        let src_open = self.open == Some(OpenMenu::SrcLang);
        let tgt_open = self.open == Some(OpenMenu::TgtLang);
        let lang_panel = match self.open {
            Some(OpenMenu::SrcLang) | Some(OpenMenu::TgtLang) => {
                let is_src = src_open;
                let current = if is_src { self.src.as_str() } else { self.tgt.as_str() };
                let prefix = if is_src { "src" } else { "tgt" };
                let btns: Vec<_> = super::source::LANGS
                    .iter()
                    .map(|&(code, _)| {
                        let on = code == current;
                        let shown = if is_src { comic_lang_label(code, cx) } else { lang_label(code, cx) };
                        div()
                            .id(SharedString::from(format!("comic-lang-{prefix}-{code}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_sm()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(shown)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                if is_src {
                                    page.src = code.into();
                                } else {
                                    page.tgt = code.into();
                                }
                                page.open = None;
                                cx.notify();
                            }))
                    })
                    .collect();
                Some(div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(btns))
            }
            _ => None,
        };

        self.card(cx, Some(tx(cx, "LANGUAGE")))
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
                            .child(div().text_sm().text_color(muted).child(tx(cx, "LANGUAGE_IN_THE_IMAGE")))
                            .child(
                                Self::chip("comic-pick-src".into(), comic_lang_label(&self.src, cx), src_open, cx).on_click(cx.listener(
                                    |page, _, _, cx| {
                                        page.open = if page.open == Some(OpenMenu::SrcLang) { None } else { Some(OpenMenu::SrcLang) };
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
                            .child(div().text_sm().text_color(muted).child(tx(cx, "TRANSLATE_TO")))
                            .child(
                                Self::chip("comic-pick-tgt".into(), lang_label(&self.tgt, cx), tgt_open, cx).on_click(cx.listener(
                                    |page, _, _, cx| {
                                        page.open = if page.open == Some(OpenMenu::TgtLang) { None } else { Some(OpenMenu::TgtLang) };
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .children(lang_panel)
    }

    fn quality_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let ocr_chips: Vec<_> = [
            ("auto", Some("AUTO_SELECT_MANGA_OCR_JAPANESE")),
            ("manga-ocr", Some("MANGA_OCR_MOST_ACCURATE_MANGA")),
            ("easyocr", None),
        ]
        .into_iter()
        .map(|(value, label_code)| {
            let label: SharedString = label_code.map_or_else(|| "EasyOCR".into(), |c| tx(cx, c));
            Self::chip(SharedString::from(format!("comic-ocr-{value}")), label, self.ocr_engine == value, cx).on_click(cx.listener(
                move |page, _, _, cx| {
                    page.ocr_engine = value.into();
                    cx.notify();
                },
            ))
        })
        .collect();
        let clean_chips: Vec<_> = [
            ("auto", Some("AUTO_SELECT_LAMA_IF_AVAILABLE")),
            ("lama", Some("LAMA_AI_CLEAN_PRESERVES_LINE_ART")),
            ("cv2", None),
        ]
        .into_iter()
        .map(|(value, label_code)| {
            let label: SharedString = label_code.map_or_else(|| "OpenCV (nhanh)".into(), |c| tx(cx, c));
            Self::chip(SharedString::from(format!("comic-clean-{value}")), label, self.clean == value, cx)
                .on_click(cx.listener(move |page, _, _, cx| page.choose_clean(value, cx)))
        })
        .collect();

        self.card(cx, Some(tx(cx, "QUALITY")))
            .when(self.kind == "comic", |d| {
                d.child(div().text_xs().text_color(muted).child(tx(cx, "TEXT_READING_OCR")))
                    .child(div().flex().flex_wrap().gap_2().children(ocr_chips))
            })
            .child(div().text_xs().text_color(muted).child(tx(cx, "REMOVE_OLD_TEXT")))
            .child(div().flex().flex_wrap().gap_2().children(clean_chips))
            .children(self.module_hint.clone().map(|h| div().text_xs().text_color(muted).child(h)))
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(tx_with(cx, "TIP_SWITCH_AI_WORDING_IMPROVEMENT_TAB", &[tx(cx, "GENERAL_SETTINGS").as_ref()])),
            )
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

    fn edit_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let (id, json_name) = self.edited.clone().unwrap_or_else(|| (String::new(), String::new()));
        let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&id), encode(&json_name)));
        let downloads = tx(cx, "DOWNLOAD_JSON");
        let hint = tx_with(cx, "N_1_EDIT_EACH_REGION_CAN_CHANGE", &[downloads.as_ref(), "text", "bbox", "erase:false", "\n"]);
        let edits_name: SharedString = self
            .edits
            .as_ref()
            .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()).into())
            .unwrap_or_else(|| tx(cx, "NONE"));
        let has_edits = self.edits.is_some();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "EDIT_TEXT_ON_TRANSLATED_PAGES")))
            .child(div().text_xs().text_color(muted).child(hint))
            .child(
                Button::new("comic-json-link")
                    .link()
                    .label(downloads)
                    .on_click(move |_, _, cx| cx.open_url(&link)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("comic-pick-edits")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_edits_file(cx))),
                    )
                    .child(div().flex_1().min_w_0().text_sm().text_color(muted).child(edits_name)),
            )
            .child(
                Button::new("comic-apply")
                    .primary()
                    .label(tx(cx, "APPLY_EDITED_JSON"))
                    .disabled(!has_edits)
                    .on_click(cx.listener(|page, _, _, cx| page.apply(cx))),
            )
    }
}

impl Render for ComicPage {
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
        let edit_view = (self.edited.is_some() && !self.busy()).then(|| self.edit_panel(cx));

        div()
            .flex()
            .flex_col()
            .gap_4()
            .pb_6()
            .children(setup_banner)
            .child(self.type_card(cx))
            .child(self.images_card(cx))
            .child(self.language_card(cx))
            .child(self.quality_card(cx))
            .child(self.name_card(cx))
            .child(
                div().flex().child(
                    Button::new("comic-go")
                        .primary()
                        .label(tx(cx, if self.sending { "SENDING" } else { "IMAGE_TRANSLATION" }))
                        .disabled(!can_submit)
                        .on_click(cx.listener(|page, _, _, cx| page.submit(cx))),
                ),
            )
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(job_view)
            .children(edit_view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefs(settings: serde_json::Map<String, Value>, keys: Value) -> Value {
        json!({ "values": { "vt-settings": Value::Object(settings).to_string() }, "keys": keys })
    }

    #[test]
    fn common_settings_default_accents_on_and_read_the_key_slot() {
        let c = parse_common(&json!({}));
        assert!(c.accents);
        assert_eq!(c.exp, "");

        let prefs = prefs(
            serde_json::from_str(r#"{"accents":false,"refine":"openai","rmodel":"gpt","rurl":"u","exp":" D:\\Out ","name":"tap","gloss":"a=>b"}"#).unwrap(),
            json!({ "openai|u": "k" }),
        );
        let c = parse_common(&prefs);
        assert!(!c.accents);
        assert_eq!((c.refine.as_str(), c.rmodel.as_str(), c.rurl.as_str()), ("openai", "gpt", "u"));
        assert_eq!(c.rkey, "k");
        assert_eq!(c.exp, " D:\\Out ");
        assert_eq!(c.name, "tap");
        assert_eq!(c.gloss, "a=>b");
    }

    #[test]
    fn comic_fields_follow_the_web_form() {
        let mut common = Common::default();
        common.exp = r"C:\Exports".into();
        common.name = "{name}.{lang}".into();
        common.refine = "openai".into();
        common.rkey = "k".into();

        let fields = comic_fields("photo", "en", "vi", "auto", "cv2", "", "  Chap 1  ", &common);
        let map: std::collections::HashMap<_, _> = fields.into_iter().collect();
        assert_eq!(map["kind"], "photo");
        assert_eq!(map["ocr_engine"], "auto");
        assert_eq!(map["clean"], "cv2");
        assert_eq!(map["accents"], "true");
        assert_eq!(map["refine"], "openai");
        assert_eq!(map["refine_key"], "k");
        assert_eq!(map["export_dir"], r"C:\Exports");
        assert_eq!(map["export_name"], "Chap 1");
        assert!(!map.contains_key("local_path"));

        let fields = comic_fields("comic", "ja", "vi", "manga-ocr", "lama", r"C:\Truyen\chap1", "  ", &common);
        let map: std::collections::HashMap<_, _> = fields.into_iter().collect();
        assert_eq!(map["local_path"], r"C:\Truyen\chap1");
        // an empty typed name keeps the pattern from the settings, as the Web `...common()` spread does
        assert_eq!(map["export_name"], "{name}.{lang}");

        let fields = comic_fields("comic", "", "vi", "auto", "auto", "", "", &common);
        let map: std::collections::HashMap<_, _> = fields.into_iter().collect();
        // the server turns an empty src into "ja" itself
        assert_eq!(map["src"], "");
    }

    #[test]
    fn apply_fields_match_the_web_apply_form() {
        let mut common = Common::default();
        common.exp = "D:\\Out".into();
        common.name = "pat".into();
        common.accents = false;
        let map: std::collections::HashMap<_, _> = apply_fields("cv2", "", &common).into_iter().collect();
        assert_eq!(map["clean"], "cv2");
        assert_eq!(map["accents"], "false");
        assert_eq!(map["export_dir"], "D:\\Out");
        assert_eq!(map["export_name"], "pat");
        let map: std::collections::HashMap<_, _> = apply_fields("auto", "final", &common).into_iter().collect();
        assert_eq!(map["export_name"], "final");
    }
}
