//! Create-a-voice page (mirroring VoicePage.jsx + voice/Recorder.jsx): pick an audio/video file or record the
//! microphone with cpal, set name / spoken language / model / time ranges / denoise / isolate, train with
//! `POST /api/voices` (multipart) while polling the job, and list the trained profiles with their downloads and
//! the `reference.wav` sample. The server has no rename/delete endpoint for profiles — removing one means deleting
//! its folder `voices/<name>` by hand, exactly as in the web interface.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, AnyView, App, Context, Entity, SharedString, Subscription, Window};
use gpui_component::{
    ActiveTheme, Disableable as _, Sizable as _,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    progress::Progress,
};
use serde_json::Value;

use crate::kit::{self, encode, from_server, request, request_bytes, said, text, tx, tx_with, Method};
use crate::media::{self, Sound, Tracker};
use crate::recorder::{Recorder, temp_record_path};
use super::source::{LANGS, MODELS, lang_label};

const HIDDEN: Duration = Duration::from_secs(7);
/// The preview key of the recorded take; the colon keeps it apart from any voice name (`voice_name_ok`).
const REC_KEY: &str = ":record";
const HIDDEN_PREVIEW: Duration = Duration::from_secs(1);
/// Polling gives up after this many failed answers in a row.
const POLL_FAILS: u32 = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenMenu {
    Lang,
    Model,
}

/// One trained profile, as `GET /api/voices` returns the content of each `profile.json`.
#[derive(Clone, Debug, PartialEq)]
struct TrainedVoice {
    name: String,
    language: String,
    clips: String,
    minutes: String,
    denoise: bool,
}

struct VoicePage {
    // form
    name_input: Entity<InputState>,
    ranges_input: Entity<InputState>,
    name: String,
    ranges: String,
    lang: String,
    model: String,
    denoise: bool,
    isolate: bool,
    open: Option<OpenMenu>,

    // voice source
    picked_file: Option<PathBuf>,
    record_file: Option<PathBuf>,
    /// the file the running job was given: the only one to tidy up when that job is done
    sent_file: Option<PathBuf>,
    profiles_token: u64,
    recorder: Option<Recorder>,
    recording: bool,
    record_started: Instant,
    rec_token: u64,
    rec_error: Option<String>,

    // job
    setup_ready: bool,
    setup_message: String,
    setup_polling: bool,
    sending: bool,
    job: Option<Value>,
    poll_token: u64,
    poll_fails: u32,
    error: Option<String>,
    done_note: Option<String>,

    // trained list & preview
    profiles: Vec<TrainedVoice>,
    profiles_error: Option<String>,
    preview_key: Option<String>,
    preview_loading: bool,
    preview_sound: Option<Sound>,
    preview_token: u64,
    preview_cancel: Arc<AtomicBool>,
    preview_error: Option<String>,
    media_ops: Tracker,

    _subs: Vec<Subscription>,

    // timers
    poll_active: bool,
    /// When the page was last drawn: a page the menu has left is not drawn, and then its timers and recording stop.
    seen: Option<Instant>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<VoicePage>| {
        cx.on_app_quit(|page: &mut VoicePage, cx| {
            page.stop_preview(cx);
            page.abandon_recorder(cx);
            let ops = page.media_ops.clone();
            cx.background_spawn(async move {
                ops.wait(Duration::from_secs(2));
            })
        })
        .detach();

        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("giong-cua-toi"));
        let ranges_input = cx.new(|cx| InputState::new(window, cx).placeholder("00:10-01:30, 03:00-04:10"));
        let subs = vec![
            cx.subscribe(&name_input, |page: &mut VoicePage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.name = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&ranges_input, |page: &mut VoicePage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.ranges = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
        ];
        VoicePage {
            name_input,
            ranges_input,
            name: String::new(),
            ranges: String::new(),
            lang: String::new(),
            model: "small".into(),
            denoise: true,
            isolate: false,
            open: None,

            picked_file: None,
            record_file: None,
            sent_file: None,
            profiles_token: 0,
            recorder: None,
            recording: false,
            record_started: Instant::now(),
            rec_token: 0,
            rec_error: None,

            setup_ready: true,
            setup_message: String::new(),
            setup_polling: false,
            sending: false,
            job: None,
            poll_token: 0,
            poll_fails: 0,
            error: None,
            done_note: None,

            profiles: Vec::new(),
            profiles_error: None,
            preview_key: None,
            preview_loading: false,
            preview_sound: None,
            preview_token: 0,
            preview_cancel: Arc::new(AtomicBool::new(false)),
            preview_error: None,
            media_ops: Tracker::default(),

            _subs: subs,

            poll_active: false,
            seen: None,
        }
    })
    .into()
}

/// The server accepts `^[\w][\w.\-]{0,40}$` for a profile name; checked the same way, without a regex crate
/// (Python's `\w` is Unicode-aware, so letters of any language and digits and `_` are allowed).
fn voice_name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else { return false };
    if !(first.is_alphanumeric() || first == '_') {
        return false;
    }
    name.chars().count() <= 41 && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Form fields of `POST /api/voices`, with the `[FromForm]` names (booleans as "true"/"false").
fn build_voice_fields(name: &str, lang: &str, ranges: &str, denoise: bool, isolate: bool, model: &str) -> Vec<(String, String)> {
    vec![
        ("name".into(), name.trim().to_string()),
        ("lang".into(), lang.trim().to_lowercase()),
        ("ranges".into(), ranges.trim().to_string()),
        ("denoise".into(), denoise.to_string()),
        ("isolate".into(), isolate.to_string()),
        ("model".into(), model.to_string()),
    ]
}

fn parse_profiles(value: &Value) -> Vec<TrainedVoice> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let name = p["name"].as_str().filter(|s| !s.is_empty())?.to_string();
            let field = |v: &Value| match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            Some(TrainedVoice {
                name,
                language: field(&p["language"]),
                clips: field(&p["clips"]),
                minutes: field(&p["minutes"]),
                denoise: p["denoise"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

/// `m:ss`, like the web recorder's clock.
fn fmt_clock(total: u64) -> String {
    format!("{}:{:02}", total / 60, total % 60)
}

fn voice_file_path(name: &str, file: &str) -> String {
    format!("/api/voices/{}/{file}", encode(name))
}

fn job_step_summary(job: &Value, cx: &App) -> String {
    let step = from_server(
        cx,
        job["stepCode"].as_str(),
        job["stepArgs"].as_array().map(Vec::as_slice),
        job["step"].as_str().unwrap_or_default(),
    );
    let pct = job["percent"].as_f64().map(|p| format!(" {}%", p.round() as i64)).unwrap_or_default();
    if step.is_empty() { text(job, "status").to_string() } else { format!("{step}{pct}") }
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

impl VoicePage {
    fn busy(&self) -> bool {
        let live = self.job.as_ref().is_some_and(|j| matches!(text(j, "status").as_ref(), "queued" | "running"));
        self.sending || live
    }

    /// The file the train job will post: a picked one wins once chosen, otherwise the finished recording.
    fn current_file(&self) -> Option<PathBuf> {
        self.picked_file.clone().or_else(|| self.record_file.clone())
    }

    /// Forgets the recorded take and deletes its temp file, unless a running job is still reading it.
    fn drop_take(&mut self) {
        if let Some(p) = self.record_file.take() {
            if !(self.busy() && self.sent_file.as_ref() == Some(&p)) {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    fn start_polling(&mut self, cx: &mut Context<Self>) {
        if self.poll_active {
            return;
        }
        self.poll_active = true;
        self.load_profiles(cx);
        self.start_setup_poll(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.poll_active = false;
                    return false;
                }
                page.load_profiles(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn load_profiles(&mut self, cx: &mut Context<Self>) {
        self.profiles_token += 1;
        let token = self.profiles_token;
        request(cx, Method::Get, "/api/voices", move |page, answer, _| match answer {
            _ if page.profiles_token != token => {} // a newer read is on its way: this list may be the older one
            Ok(val) => {
                page.profiles = parse_profiles(&val);
                page.profiles_error = None;
            }
            Err(e) => page.profiles_error = Some(e),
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
            page.setup_message = if ready { String::new() } else { msg.to_string() };
            if ready || state != "installing" {
                page.setup_polling = false;
            }
        });
    }

    // ---------------------------------------------------------------- source

    fn pick_file(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.picked_file = Some(path);
                        page.drop_take();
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

    fn start_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording {
            return;
        }
        self.rec_error = None;
        self.drop_take();
        self.recording = true;
        self.record_started = Instant::now();
        self.rec_token += 1;
        let token = self.rec_token;
        cx.notify();
        // opening the device blocks a moment; the tracker lets app quit wait until the stream is really gone
        let guard = self.media_ops.start();
        cx.spawn(async move |this, cx| {
            let opened = cx
                .background_spawn(async move {
                    let _guard = guard;
                    Recorder::start()
                })
                .await;
            this.update(cx, |page, cx| {
                // the page may have stopped (or left) while the device was opening
                if page.rec_token != token || !page.recording {
                    if let Ok(rec) = opened {
                        page.drop_recorder(rec, cx);
                    }
                    return;
                }
                match opened {
                    Ok(rec) => {
                        page.recorder = Some(rec);
                        page.rec_tick(token, cx);
                    }
                    Err(e) => {
                        page.recording = false;
                        page.rec_error = Some(format!("{} {}", tx(cx, "CANNOT_USE_THE_MICROPHONE"), tx(cx, &e)));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn rec_tick(&mut self, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let keep = this.update(cx, |page, cx| {
                if page.rec_token != token || !page.recording {
                    return false;
                }
                // at the recorder's ceiling the take is closed: the clock must not count sound that is not kept
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) || page.record_started.elapsed().as_secs() >= crate::recorder::MAX_SECONDS {
                    let at_ceiling = page.record_started.elapsed().as_secs() >= crate::recorder::MAX_SECONDS;
                    page.stop_recording(cx);
                    if at_ceiling {
                        page.rec_error = Some(tx(cx, "RECORDING_STOPPED_AT_15_MINUTES").to_string());
                    }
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

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if !self.recording {
            return;
        }
        self.recording = false;
        self.rec_token += 1;
        cx.notify();
        let Some(recorder) = self.recorder.take() else { return };
        let guard = self.media_ops.start();
        cx.spawn(async move |this, cx| {
            let out = cx
                .background_spawn(async move {
                    let _guard = guard; // app quit waits until dropping the stream has finished
                    let wav = recorder.stop();
                    if wav.len() <= 44 {
                        return Err("RECORDING_HAS_NO_SOUND".to_string());
                    }
                    let path = temp_record_path();
                    std::fs::write(&path, wav).map_err(|e| e.to_string())?;
                    Ok(path)
                })
                .await;
            this.update(cx, |page, cx| {
                match out {
                    Ok(path) => {
                        page.record_file = Some(path);
                        page.picked_file = None;
                    }
                    Err(e) if e == "RECORDING_HAS_NO_SOUND" => page.rec_error = Some(tx(cx, &e).to_string()),
                    Err(e) => page.rec_error = Some(format!("{} {}", tx(cx, "CANNOT_USE_THE_MICROPHONE"), tx(cx, &e)).trim_end().to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn drop_recorder(&mut self, recorder: Recorder, cx: &mut Context<Self>) {
        let guard = self.media_ops.start();
        cx.background_spawn(async move {
            let _guard = guard;
            drop(recorder.stop());
        })
        .detach();
    }

    fn abandon_recorder(&mut self, cx: &mut Context<Self>) {
        self.recording = false;
        self.rec_token += 1;
        if let Some(recorder) = self.recorder.take() {
            self.drop_recorder(recorder, cx);
        }
    }

    // ---------------------------------------------------------------- job

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.error = None;
        self.done_note = None;
        let name = self.name.trim().to_string();
        if name.is_empty() || !voice_name_ok(&name) {
            self.error = Some(tx(cx, "VOICE_NAME_MAY_CONTAIN_ONLY_LETTERS").to_string());
            cx.notify();
            return;
        }
        let Some(path) = self.current_file() else {
            self.error = Some(tx(cx, "CHOOSE_AUDIO_VIDEO_FILE_RECORD").to_string());
            cx.notify();
            return;
        };
        let fields = build_voice_fields(&name, &self.lang, &self.ranges, self.denoise, self.isolate, &self.model);
        self.sent_file = Some(path.clone());
        self.sending = true;
        self.job = None;
        self.poll_token += 1;
        self.poll_fails = 0;
        cx.notify();
        request(cx, Method::Multipart(fields, vec![("file".into(), path)]), "/api/voices", |page, answer, cx| {
            page.sending = false;
            match answer {
                Ok(job) => {
                    let id = text(&job, "id").to_string();
                    page.apply_job(job, cx);
                    if !id.is_empty() && page.busy() {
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
                if page.poll_token != token || !page.busy() {
                    return false;
                }
                let path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, path, move |page, answer, cx| {
                    if page.poll_token != token {
                        return;
                    }
                    match answer {
                        Ok(job) => {
                            if std::mem::take(&mut page.poll_fails) > 0 {
                                page.error = None; // the failed read before this one is over
                            }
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

    fn apply_job(&mut self, job: Value, cx: &mut Context<Self>) {
        let status = text(&job, "status").to_string();
        if status != "done" && status != "error" {
            self.job = Some(job);
            return;
        }
        if status == "done" {
            self.job = None;
            self.poll_token += 1;
            self.done_note = Some(tx(cx, "VOICE_CREATED_SEE_TRAINED_VOICES_LIST").to_string());
            // the file this job was given, not whatever was recorded while it trained
            if let Some(p) = self.sent_file.take() {
                if self.record_file.as_ref() == Some(&p) {
                    self.record_file = None;
                }
                if p.file_name().map(|n| n.to_string_lossy().starts_with("vt-ghi-am")).unwrap_or(false) {
                    let _ = std::fs::remove_file(p); // temp takes: not the user's to keep
                }
            }
            self.load_profiles(cx);
        } else {
            self.error = job_error_text(&job, cx).or_else(|| Some(tx(cx, "ERROR_2").to_string()));
            self.job = Some(job);
        }
    }

    fn cancel_job(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.job.as_ref().map(|j| text(j, "id").to_string()) else { return };
        if id.is_empty() {
            return;
        }
        request(cx, Method::Delete, kit::cancel_path(&id), |page, answer, cx| {
            match answer {
                Ok(_) => {
                    page.error = page.job.as_ref().and_then(|j| job_error_text(j, cx));
                    page.job = None;
                    page.poll_token += 1;
                }
                // not cancelled: a job that still runs still owns the voice name, so it stays on the page
                Err(e) => {
                    if !page.busy() {
                        page.job = None;
                        page.poll_token += 1;
                    }
                    page.error = Some(e);
                }
            }
            cx.notify();
        });
    }

    // ---------------------------------------------------------------- trained list

    fn drop_sound_in_background(&mut self, sound: Sound, cx: &mut Context<Self>) {
        let guard = self.media_ops.start();
        cx.background_spawn(async move {
            let _guard = guard;
            drop(sound);
        })
        .detach();
    }

    fn stop_preview(&mut self, cx: &mut Context<Self>) {
        self.preview_token = self.preview_token.wrapping_add(1);
        self.preview_cancel.store(true, Relaxed);
        self.preview_loading = false;
        self.preview_key = None;
        if let Some(sound) = self.preview_sound.take() {
            let guard = self.media_ops.start();
            cx.background_spawn(async move {
                let _guard = guard;
                drop(sound);
            })
            .detach();
        }
        cx.notify();
    }

    /// Plays bytes once they arrive, unless the slot was taken meanwhile (`cancel` stops a fetch already playing out).
    fn play_fetched(&mut self, token: u64, bytes: Result<Vec<u8>, String>, cancel: Arc<AtomicBool>, cx: &mut Context<Self>) {
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => {
                self.preview_loading = false;
                if !e.is_empty() {
                    self.preview_error = Some(said(cx, &e).to_string());
                }
                return;
            }
        };
        let guard = self.media_ops.start();
        let open_cancel = cancel.clone();
        cx.spawn(async move |this, cx| {
            let opened: Result<Option<Sound>, String> = cx
                .background_spawn(async move {
                    let _guard = guard;
                    if open_cancel.load(Relaxed) {
                        return Ok(None);
                    }
                    let exe = media::ffmpeg_path()?;
                    let sound = Sound::play_bytes_cancelable(&exe, bytes, &open_cancel)?;
                    if open_cancel.load(Relaxed) {
                        drop(sound);
                        return Ok(None);
                    }
                    Ok(Some(sound))
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                if page.preview_token != token {
                    if let Ok(Some(sound)) = opened {
                        page.drop_sound_in_background(sound, cx);
                    }
                    return;
                }
                // the watchdog may only treat the slot as idle once the player actually opened
                page.preview_loading = false;
                match opened {
                    Ok(Some(sound)) => page.preview_sound = Some(sound),
                    Ok(None) => {}
                    Err(e) => {
                        page.preview_key = None;
                        if !e.is_empty() {
                            page.preview_error = Some(tx(cx, &e).to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn begin_preview(&mut self, key: String, cx: &mut Context<Self>) -> (u64, Arc<AtomicBool>) {
        self.stop_preview(cx);
        self.seen = Some(Instant::now());
        self.preview_key = Some(key);
        self.preview_loading = true;
        self.preview_error = None;
        let token = self.preview_token;
        let cancel = Arc::new(AtomicBool::new(false));
        self.preview_cancel = cancel.clone();
        self.watch_preview(token, cx);
        cx.notify();
        (token, cancel)
    }

    fn toggle_preview(&mut self, name: String, cx: &mut Context<Self>) {
        if self.preview_key.as_deref() == Some(name.as_str()) {
            self.preview_error = None;
            self.stop_preview(cx);
            return;
        }
        let (token, cancel) = self.begin_preview(name.clone(), cx);
        let path = voice_file_path(&name, "reference.wav");
        request_bytes(cx, path, move |page, answer, cx| {
            if page.preview_token != token {
                return;
            }
            // a voice without `reference.wav` says so, not "Not Found" (the voices page does the same)
            let bytes = answer.map_err(|(status, msg)| if super::voices::is_generic_not_found(status, &msg) { tx(cx, "THIS_VOICE_HAS_NO_PREVIEW").to_string() } else { msg });
            page.play_fetched(token, bytes, cancel, cx);
        });
    }

    fn toggle_record_play(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.record_file.clone() else { return };
        if self.preview_key.as_deref() == Some(REC_KEY) {
            self.preview_error = None;
            self.stop_preview(cx);
            return;
        }
        let (token, cancel) = self.begin_preview(REC_KEY.into(), cx);
        let read_cancel = cancel.clone();
        cx.spawn(async move |this, cx| {
            let bytes = cx
                .background_spawn(async move {
                    if read_cancel.load(Relaxed) {
                        return Err(String::new());
                    }
                    std::fs::read(&path).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |page, cx| {
                if page.preview_token != token {
                    return;
                }
                page.play_fetched(token, bytes, cancel, cx);
            })
            .ok();
        })
        .detach();
    }

    fn watch_preview(&mut self, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let keep = this.update(cx, |page, cx| {
                if page.preview_token != token {
                    return false;
                }
                let hidden = page.seen.is_none_or(|t| t.elapsed() > HIDDEN_PREVIEW);
                let done = !page.preview_loading && page.preview_sound.as_ref().is_none_or(Sound::finished);
                if done || hidden {
                    page.stop_preview(cx);
                    return false;
                }
                // keep `seen` fresh while this page is visible so leaving the page stops playback promptly
                cx.notify();
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    // ---------------------------------------------------------------- render

    fn card(&self, title: SharedString, cx: &App) -> gpui::Div {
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
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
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

    /// One option inside an opened pick panel.
    fn option(id: SharedString, label: SharedString, on: bool, cx: &mut Context<Self>, pick: impl Fn(&mut VoicePage, &mut Context<VoicePage>) + 'static) -> gpui::Stateful<gpui::Div> {
        let theme = cx.theme();
        div()
            .id(id)
            .px_3()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .when(on, |d| d.bg(theme.secondary).text_color(theme.primary))
            .when(!on, |d| d.hover(|d| d.bg(theme.secondary)))
            .child(label)
            .on_click(cx.listener(move |page, _, _, cx| pick(page, cx)))
    }

    fn source_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let source = self.current_file();
        let file_name: Option<SharedString> = source.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned().into());
        let clock = fmt_clock(self.record_started.elapsed().as_secs());
        let rec_label = if self.recording { tx_with(cx, "STOP_2", &[&clock]) } else { tx(cx, "RECORD") };
        let rec_playing = self.preview_key.as_deref() == Some(REC_KEY);
        let record_play = self.record_file.as_ref().map(|_| {
            Button::new("voice-rec-play")
                .when(rec_playing, |b| b.primary())
                .label(if self.preview_loading && rec_playing {
                    tx(cx, "DOWNLOADING")
                } else if rec_playing {
                    tx(cx, "STOP")
                } else {
                    tx(cx, "LISTEN")
                })
                .on_click(cx.listener(|page, _, _, cx| page.toggle_record_play(cx)))
        });
        self.card(tx(cx, "VOICE_SOURCE"), cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("voice-pick-file")
                            .label(tx(cx, "UPLOAD_FILE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_file(cx))),
                    )
                    .child(div().text_sm().when(file_name.is_none(), |d| d.text_color(muted)).children(file_name)),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "OR_RECORD_NOW")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("voice-record")
                            .label(rec_label)
                            .when(self.recording, |b| b.primary())
                            .on_click(cx.listener(|page, _, _, cx| {
                                if page.recording {
                                    page.stop_recording(cx);
                                } else {
                                    page.start_recording(cx);
                                }
                            })),
                    )
                    .children(record_play),
            )
            .children(self.rec_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(tx_with(cx, "RECORD_VOICE_READ_NATURALLY_FEW_MINUTES", &[&tx(cx, "OR").to_string(), &tx(cx, "ONE_SPEAKER").to_string()])),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "READ_ANY_PASSAGE_NATURALLY_PREFERABLY_1")))
    }

    fn settings_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, panel_line) = (theme.muted_foreground, theme.border);
        let lang_on = self.open == Some(OpenMenu::Lang);
        let model_on = self.open == Some(OpenMenu::Model);
        let lang_value: SharedString = lang_label(&self.lang, cx);
        let lang_panel = lang_on.then(|| {
            let mut rows = Vec::new();
            let on = self.lang.is_empty();
            rows.push(Self::option("voice-lang-auto".into(), tx(cx, "AUTO_DETECT"), on, cx, |page, cx| {
                page.lang.clear();
                page.open = None;
                cx.notify();
            }));
            for &(code, label) in LANGS {
                let on = self.lang == code;
                let want = code.to_string();
                rows.push(Self::option(
                    SharedString::from(format!("voice-lang-{code}")),
                    label.show(cx),
                    on,
                    cx,
                    move |page, cx| {
                        page.lang = want.clone();
                        page.open = None;
                        cx.notify();
                    },
                ));
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(panel_line).children(rows)
        });
        let model_panel = model_on.then(|| {
            let mut rows = Vec::new();
            for &m in MODELS {
                let on = self.model == m;
                rows.push(Self::option(SharedString::from(format!("voice-model-{m}")), m.into(), on, cx, move |page, cx| {
                    page.model = m.to_string();
                    page.open = None;
                    cx.notify();
                }));
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(panel_line).children(rows)
        });
        self.card(tx(cx, "SETTINGS"), cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "VOICE_NAME")))
            .child(div().max_w(px_width()).child(Input::new(&self.name_input).small().w_full()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().text_color(muted).child(tx(cx, "SPOKEN_LANGUAGE")))
                    .child(
                        Self::chip("voice-lang-toggle".into(), lang_value, lang_on, cx).on_click(cx.listener(|page, _, _, cx| {
                            page.open = if page.open == Some(OpenMenu::Lang) { None } else { Some(OpenMenu::Lang) };
                            cx.notify();
                        })),
                    )
                    .child(div().text_sm().text_color(muted).child(tx(cx, "RECOGNITION_MODEL")))
                    .child(
                        Self::chip("voice-model-toggle".into(), self.model.clone().into(), model_on, cx).on_click(cx.listener(|page, _, _, cx| {
                            page.open = if page.open == Some(OpenMenu::Model) { None } else { Some(OpenMenu::Model) };
                            cx.notify();
                        })),
                    ),
            )
            .children(lang_panel)
            .children(model_panel)
            .child(div().text_sm().text_color(muted).child(tx(cx, "TIME_RANGE_OPTIONAL")))
            .child(div().max_w(px_width()).child(Input::new(&self.ranges_input).small().w_full()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        Checkbox::new("voice-denoise")
                            .checked(self.denoise)
                            .label(tx(cx, "REDUCE_NOISE_INTERFERENCE_BEFORE_TRAINING"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.denoise = *on;
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("voice-isolate")
                            .checked(self.isolate)
                            .label(tx(cx, "SEPARATE_VOICE_FROM_BACKGROUND_MUSIC_SLOW"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.isolate = *on;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(tx_with(cx, "NOISE_REDUCTION_REDUCES_HISS_ROOM_FAN", &["reference.wav"])),
            )
    }

    fn job_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, danger, ok) = (theme.muted_foreground, theme.danger, theme.primary);
        let live = self.job.as_ref().is_some_and(|j| matches!(text(j, "status").as_ref(), "queued" | "running"));
        let pct = self.job.as_ref().and_then(|j| j["percent"].as_f64()).map(|p| p.clamp(0.0, 100.0) as f32);
        self.card(tx(cx, "PROCESS_CREATE_VOICE"), cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("voice-submit")
                            .label(tx(cx, "PROCESS_CREATE_VOICE"))
                            .primary()
                            .disabled(!self.setup_ready || self.busy())
                            .on_click(cx.listener(|page, _, _, cx| page.submit(cx))),
                    )
                    .when(live, |d| {
                        d.child(
                            Button::new("voice-cancel")
                                .label(tx(cx, "CANCEL"))
                                .on_click(cx.listener(|page, _, _, cx| page.cancel_job(cx))),
                        )
                    }),
            )
            .when(self.busy(), |d| {
                let bar = Progress::new("voice-prog");
                d.child(div().w_full().when_some(pct, |d, v| d.child(bar.value(v))).when(pct.is_none(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "WAITING")))))
            })
            .when_some(self.job.clone().filter(|_| live).map(|j| job_step_summary(&j, cx)), |d, s| {
                d.child(div().text_sm().text_color(muted).child(s))
            })
            .children((!self.setup_ready && !self.setup_message.is_empty()).then(|| div().text_sm().text_color(muted).child(self.setup_message.clone())))
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(self.done_note.clone().map(|m| div().text_sm().text_color(ok).child(m)))
    }

    fn profiles_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, danger, line) = (theme.muted_foreground, theme.danger, theme.border);
        let rows: Vec<_> = self
            .profiles
            .iter()
            .map(|p| {
                let pname = p.name.clone();
                let active = self.preview_key.as_deref() == Some(pname.as_str());
                let listen = Button::new(SharedString::from(format!("voice-play-{pname}")))
                    .when(active, |b| b.primary())
                    .label(if self.preview_loading && active {
                        tx(cx, "DOWNLOADING")
                    } else if active {
                        tx(cx, "STOP")
                    } else {
                        tx(cx, "LISTEN")
                    })
                    .on_click(cx.listener(move |page, _, _, cx| page.toggle_preview(pname.clone(), cx)));
                let meta = tx_with(
                    cx,
                    "SEGMENTS_MIN",
                    &[
                        &p.clips,
                        &p.minutes,
                        &lang_label(&p.language, cx).to_string(),
                        &tx(cx, if p.denoise { "NOISE_REDUCED" } else { "NO_NOISE_REDUCTION" }).to_string(),
                    ],
                );
                let csv = kit::url(&voice_file_path(&p.name, "metadata.csv"));
                let profile = kit::url(&voice_file_path(&p.name, "profile.json"));
                div()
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
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(p.name.clone()))
                            .child(div().text_sm().text_color(muted).child(meta))
                            .child(div().flex_1())
                            .child(listen),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new(SharedString::from(format!("voice-csv-{}", p.name)))
                                    .link()
                                    .label(tx(cx, "DATASET_METADATA_CSV"))
                                    .on_click(move |_, _, cx| cx.open_url(&csv)),
                            )
                            .child(
                                Button::new(SharedString::from(format!("voice-json-{}", p.name)))
                                    .link()
                                    .label("profile.json")
                                    .on_click(move |_, _, cx| cx.open_url(&profile)),
                            ),
                    )
            })
            .collect();
        self.card(tx(cx, "CREATED_VOICES"), cx)
            .children(self.profiles_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(self.preview_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .when(rows.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "NO_VOICES_YET"))))
            .children(rows)
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(tx_with(cx, "USED_TAB_XTTS_ENGINE_CLONES_VOICE", &[&tx(cx, "VIDEO_DUBBING_TRAINED_VOICE").to_string()])),
            )
    }
}

fn px_width() -> gpui::Pixels {
    gpui::px(340.)
}

impl Render for VoicePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        if !self.poll_active {
            self.start_polling(cx);
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.source_card(cx))
            .child(self.settings_card(cx))
            .child(self.job_card(cx))
            .child(self.profiles_card(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn voice_name_matches_the_server_pattern() {
        assert!(voice_name_ok("giong-cua-toi"));
        assert!(voice_name_ok("_a"));
        assert!(voice_name_ok("a.1-b_c"));
        assert!(!voice_name_ok(""));
        assert!(!voice_name_ok("-start"));
        assert!(!voice_name_ok(".start"));
        assert!(!voice_name_ok("has space"));
        assert!(!voice_name_ok("bad/slash"));
        assert!(!voice_name_ok(&"x".repeat(42)));
        assert!(voice_name_ok(&"x".repeat(41)));
        assert!(voice_name_ok("giọng-tôi")); // \w is Unicode in the server's regex
    }

    #[test]
    fn voice_fields_use_the_form_names() {
        let f = build_voice_fields(" mine ", "VI", " 0:10-1:00 ", true, false, "small");
        assert_eq!(f[0], ("name".into(), "mine".into()));
        assert_eq!(f[1], ("lang".into(), "vi".into()));
        assert_eq!(f[2], ("ranges".into(), "0:10-1:00".into()));
        assert_eq!(f[3], ("denoise".into(), "true".into()));
        assert_eq!(f[4], ("isolate".into(), "false".into()));
        assert_eq!(f[5], ("model".into(), "small".into()));
    }

    #[test]
    fn parses_trained_profiles() {
        let raw = json!([
            {"name": "me", "language": "vi", "clips": 12, "minutes": 2.5, "denoise": true, "isolate_vocals": false},
            {"name": "", "language": "en", "clips": 1, "minutes": 1, "denoise": false},
            {"name": "other", "language": null, "denoise": "yes"}
        ]);
        let list = parse_profiles(&raw);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "me");
        assert_eq!(list[0].clips, "12");
        assert_eq!(list[0].minutes, "2.5");
        assert!(list[0].denoise);
        assert_eq!(list[1].name, "other");
        assert_eq!(list[1].language, "");
        assert!(!list[1].denoise);
        assert_eq!(parse_profiles(&json!({})), Vec::new());
    }

    #[test]
    fn record_clock_and_paths_read_like_the_web() {
        assert_eq!(fmt_clock(0), "0:00");
        assert_eq!(fmt_clock(59), "0:59");
        assert_eq!(fmt_clock(75), "1:15");
        assert_eq!(voice_file_path("my voice", "reference.wav"), "/api/voices/my%20voice/reference.wav");
        assert_eq!(voice_file_path("me", "metadata.csv"), "/api/voices/me/metadata.csv");
    }

    #[test]
    fn trained_list_has_no_delete_route_on_the_server() {
        // the web page only offers the downloads and the sample; keep that, a delete needs the folder by hand
        let raw = json!([{"name": "x", "clips": 3, "minutes": 1, "language": "vi", "denoise": true}]);
        let p = &parse_profiles(&raw)[0];
        assert_eq!(voice_file_path(&p.name, "profile.json"), "/api/voices/x/profile.json");
    }
}
