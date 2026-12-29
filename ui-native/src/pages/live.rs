//! Live voice translation (mirroring frontend/src/modules/translate/LiveVoicePage.jsx): the microphone
//! or the computer's own sound is cut into sentences at the pauses, each is recognised and translated
//! by the local worker over `POST /api/live` (base64 PCM int16 mono 16 kHz, no WAV header), and the
//! answer may be read aloud with SAPI5 or sent into the virtual microphone of the changer engine.
//!
//! Skipped on purpose (docs/specs/gpui-18.md §2, §4, §6): the click-through subtitle overlay
//! (`caption` stays in the shared preference for the web page but native draws nothing over the
//! desktop — the gpui window cannot guarantee click-through + transparency without a hardware look);
//! choosing a specific speaker to listen to (always the default one, as the ears hear it);
//! enumerating Windows voices for the target language (native speaks with the default SAPI voice,
//! the hint appears only when `Speak` itself fails).

use std::collections::VecDeque;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, AnyElement, AnyView, App, Context, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    ActiveTheme, Disableable as _,
};
use serde_json::{json, Value};

use crate::capture::{self, LiveSource, Segmenter, SourceKind, Speaker};
use crate::kit::{self, request, request_post_bytes, said, tx, tx_with, Method};
use crate::media::Tracker;
use crate::pages::changer;
use crate::pages::settings::PROVIDERS;
use crate::pages::source::{self, CommonSettings, LANGS};

/// A page the menu has left is not drawn: the listening session stops once this long has passed.
const HIDDEN: Duration = Duration::from_secs(7);
/// The shared preference of the web page (spec §6: same JSON schema, both interfaces read one pref).
const PREF_KEY: &str = "vt-live";
/// LiveVoicePage.jsx:54 keeps the last hundred sentences.
const LINE_MAX: usize = 100;
/// `/api/changer/say` rejects more than 2000 characters (Changer.cs:193).
const SAY_MAX: usize = 2000;

/// `load()` of the web page, defaults first.
#[derive(Clone, Debug, PartialEq)]
struct LivePrefs {
    from: String,
    src: String,
    tgt: String,
    model: String,
    level: String,
    ai: bool,
    speak: bool,
    caption: bool,
    mic: bool,
    mic_voice: String,
}

impl Default for LivePrefs {
    fn default() -> Self {
        Self {
            from: "mic".into(),
            src: "en".into(),
            tgt: "vi".into(),
            model: "base".into(),
            level: "0.015".into(),
            ai: false,
            speak: false,
            caption: true,
            mic: false,
            mic_voice: String::new(),
        }
    }
}

/// `{...usual, ...JSON.parse(localStorage['vt-live'])}`: whatever typed value the saved object holds wins.
fn parse_live(raw: &str) -> LivePrefs {
    let saved = serde_json::from_str::<Value>(raw).unwrap_or(Value::Null);
    let base = LivePrefs::default();
    let str_of = |key: &str, d: String| saved[key].as_str().map(str::to_string).unwrap_or(d);
    let bool_of = |key: &str, d: bool| saved[key].as_bool().unwrap_or(d);
    LivePrefs {
        from: str_of("from", base.from),
        src: str_of("src", base.src),
        tgt: str_of("tgt", base.tgt),
        model: str_of("model", base.model),
        level: str_of("level", base.level),
        ai: bool_of("ai", base.ai),
        speak: bool_of("speak", base.speak),
        caption: bool_of("caption", base.caption),
        mic: bool_of("mic", base.mic),
        mic_voice: str_of("micVoice", base.mic_voice),
    }
}

fn live_pref_json(v: &LivePrefs) -> Value {
    json!({"from": v.from, "src": v.src, "tgt": v.tgt, "model": v.model, "level": v.level,
           "ai": v.ai, "speak": v.speak, "caption": v.caption, "mic": v.mic, "micVoice": v.mic_voice})
}

/// The `vt-live` value to write: the stored `raw` one, with the fields changed here (`mine` differs from `seen`).
fn live_over(raw: &str, seen: &LivePrefs, mine: &LivePrefs) -> Value {
    let fresh = serde_json::from_str::<Value>(raw).unwrap_or(Value::Null);
    kit::changed_over(&fresh, &live_pref_json(seen), &live_pref_json(mine))
}

/// `ask(audio)` of the web page: the exact `Sentence` record of `LiveController` (Screen.cs:69) —
/// `refine` only when the box is ticked and a provider is chosen, then its model/url/key travel with it.
fn live_body(audio: &str, v: &LivePrefs, common: Option<&CommonSettings>) -> Value {
    let mut body = json!({"audio": audio, "src": v.src, "tgt": v.tgt, "size": v.model});
    if let Some(c) = common.filter(|_| v.ai).filter(|c| !c.refine.is_empty()) {
        body["refine"] = json!(c.refine);
        body["model"] = json!(c.rmodel);
        body["url"] = json!(c.rurl);
        body["key"] = json!(c.rkey);
    }
    body
}

/// voice.py answers one line of JSON per POST: `{error}` → nothing to show, `{source, text}` → a sentence.
/// An empty `source` means "nothing heard" — the web page clears its status in that case (JSX:74-75).
fn parse_live_answer(raw: &[u8]) -> Result<Option<(String, String)>, String> {
    let value: Value = serde_json::from_slice(raw).unwrap_or(Value::Null);
    if let Some(error) = value["error"].as_str().filter(|s| !s.is_empty()) {
        return Err(error.to_string());
    }
    let source = value["source"].as_str().unwrap_or_default().to_string();
    if source.is_empty() {
        return Ok(None);
    }
    Ok(Some((source, value["text"].as_str().unwrap_or_default().to_string())))
}

/// `answer.text.slice(0, 2000)` — in characters, like JavaScript.
fn cut_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The mic-voice JSON the engine takes (`voiceOptions` values are JSON strings; `""` = `{}`).
fn mic_voice_json(raw: &str) -> Value {
    if raw.is_empty() {
        return json!({});
    }
    serde_json::from_str(raw).unwrap_or(json!({}))
}

/// An error string from the sound side is either a language code (shown translated) or raw device
/// text (shown as is, the same way the web page pastes `e.message`).
fn sound_detail(code: &str, cx: &App) -> String {
    if !code.is_empty() && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
        tx(cx, code).to_string()
    } else {
        code.to_string()
    }
}

struct LivePage {
    v: LivePrefs,
    /// `v` as last read or written: a save writes only the fields changed since, over the stored copy
    saved: LivePrefs,
    /// `saved` before the write on its way: put back if that write fails, so the next save still sends its fields
    saved_before: Option<LivePrefs>,
    prefs_loaded: bool,
    prefs_loading: bool,
    common: Option<CommonSettings>,
    changer_output: String,
    /// `useEngine`: `{missing, outputs, presets, voices}` once `/api/changer/info` has answered
    engine: Option<Value>,
    engine_loading: bool,
    setup_ready: bool,
    setup_check_at: Option<Instant>,
    lines: VecDeque<(String, String)>,
    status: Option<String>,
    running: bool,
    starting: bool,
    /// one sentence in flight: `/api/live` answers it inline, the worker is single-lined (429 while busy)
    busy: bool,
    live: Option<LiveSource>,
    seg: Segmenter,
    seg_level: String,
    pool: Vec<f32>,
    queue: VecDeque<String>,
    speaker: Option<Speaker>,
    warm_key: Option<(String, String, String)>,
    warm_loading: bool,
    token: u64,
    open: Option<&'static str>,
    media_ops: Tracker,
    seen: Option<Instant>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    let _ = window;
    cx.new(|cx| {
        cx.on_app_quit(|page: &mut LivePage, cx| {
            let src = page.live.take();
            page.speaker = None;
            let ops = page.media_ops.clone();
            cx.background_spawn(async move {
                if let Some(src) = src {
                    let guard = ops.start();
                    src.pause();
                    drop(src);
                    drop(guard);
                }
            })
        })
        .detach();
        LivePage {
            v: LivePrefs::default(),
            saved: LivePrefs::default(),
            saved_before: None,
            prefs_loaded: false,
            prefs_loading: false,
            common: None,
            changer_output: String::new(),
            engine: None,
            engine_loading: false,
            setup_ready: false,
            setup_check_at: None,
            lines: VecDeque::new(),
            status: None,
            running: false,
            starting: false,
            busy: false,
            live: None,
            seg: Segmenter::new(0.015),
            seg_level: "0.015".into(),
            pool: Vec::new(),
            queue: VecDeque::new(),
            speaker: None,
            warm_key: None,
            warm_loading: false,
            token: 0,
            open: None,
            media_ops: Tracker::default(),
            seen: None,
        }
    })
    .into()
}

impl LivePage {
    // ----------------------------------------------------------------- data

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        if self.prefs_loading {
            return;
        }
        self.prefs_loading = true;
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            page.prefs_loading = false;
            match answer {
                Ok(prefs) => {
                    page.v = parse_live(prefs["values"][PREF_KEY].as_str().unwrap_or("{}"));
                    page.saved = page.v.clone();
                    page.common = Some(source::parse_common_settings(&prefs));
                    page.changer_output =
                        changer::parse_changer(prefs["values"][changer::PREF_KEY].as_str().unwrap_or("{}"))["output"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string();
                    page.seg_level = page.v.level.clone();
                    page.seg = Segmenter::new(page.v.level.parse().unwrap_or(0.015));
                    page.prefs_loaded = true;
                }
                Err(e) => page.status = Some(e),
            }
            cx.notify();
        });
    }

    fn load_engine(&mut self, cx: &mut Context<Self>) {
        if self.engine_loading {
            return;
        }
        self.engine_loading = true;
        request(cx, Method::Get, "/api/changer/info", |page, answer, cx| {
            page.engine_loading = false;
            page.engine = Some(answer.unwrap_or_else(|e| json!({"missing": true, "message": e})));
            cx.notify();
        });
    }

    fn engine_present(&self) -> bool {
        self.engine.as_ref().is_some_and(|i| !i["missing"].as_bool().unwrap_or(false))
    }

    fn check_setup(&mut self, cx: &mut Context<Self>) {
        self.setup_check_at = Some(Instant::now());
        request(cx, Method::Get, "/api/setup", |page, answer, cx| {
            if let Ok(s) = answer {
                page.setup_ready = s["state"].as_str().unwrap_or_default() == "ready";
            }
            cx.notify();
        });
    }

    fn save_pref(&mut self, cx: &mut Context<Self>) {
        if !self.prefs_loaded {
            return; // nothing was read yet: a write now would put the defaults over what is saved
        }
        // over `vt-live` as stored now: the web may have changed another field since this page read it
        kit::put_prefs_fresh(
            cx,
            |page: &mut Self, prefs, _| {
                let merged = live_over(prefs["values"][PREF_KEY].as_str().unwrap_or("{}"), &page.saved, &page.v);
                page.v = parse_live(&merged.to_string());
                page.saved_before = Some(std::mem::replace(&mut page.saved, page.v.clone()));
                Some(json!({"values": {PREF_KEY: merged.to_string()}}))
            },
            |page, answer, _| {
                let before = page.saved_before.take();
                if let Err(e) = answer {
                    if let Some(before) = before {
                        page.saved = before; // the screen keeps the edit; the next save sends it again
                    }
                    page.status = Some(e);
                }
            },
        );
    }

    // ----------------------------------------------------------------- session

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.starting || self.running {
            return;
        }
        self.starting = true;
        self.token += 1;
        let token = self.token;
        cx.notify();
        let kind = if self.v.from == "computer" { SourceKind::Loopback } else { SourceKind::Mic };
        // opening the device blocks a moment: off the UI thread, like the recorder of the voice page
        let guard = self.media_ops.start();
        cx.spawn(async move |this, cx| {
            let opened = cx
                .background_spawn(async move {
                    let _guard = guard;
                    LiveSource::start(kind)
                })
                .await;
            this.update(cx, |page, cx| {
                // Stop was pressed while the device was opening
                if page.token != token || !page.starting {
                    if let Ok(src) = opened {
                        let guard = page.media_ops.start();
                        cx.background_spawn(async move {
                            src.pause();
                            drop(src);
                            drop(guard);
                        })
                        .detach();
                    }
                    return;
                }
                match opened {
                    Ok(src) => {
                        page.live = Some(src);
                        page.seg_level = page.v.level.clone();
                        page.seg = Segmenter::new(page.v.level.parse().unwrap_or(0.015));
                        page.pool.clear();
                        page.queue.clear();
                        page.running = true;
                        page.starting = false;
                        page.status = None;
                        page.ensure_tick(cx);
                    }
                    Err(e) => {
                        page.starting = false;
                        page.status = Some(format!("{} {}", tx(cx, "COULD_NOT_GET_THE_SOUND"), sound_detail(&e, cx)));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.token += 1;
        let was_running = self.running;
        self.running = false;
        self.starting = false;
        self.busy = false;
        self.pool.clear();
        self.queue.clear();
        if let Some(src) = self.live.take() {
            // dropping a cpal stream waits for its callback — never on the UI thread
            let guard = self.media_ops.start();
            cx.background_spawn(async move {
                src.pause();
                drop(src);
                drop(guard);
            })
            .detach();
        }
        if let Some(sp) = self.speaker.as_ref() {
            sp.stop();
        }
        if was_running {
            // JSX:43 catches the stop call and forgets — the worker idle-stops on its own anyway
            request(cx, Method::Delete, "/api/live", |_, _, _| {});
        }
        cx.notify();
    }

    /// The 200 ms receive loop (spec §2, the `watch_say` shape): feed the segmenter, drain one
    /// sentence at a time, stop the whole session when the menu has left this page for good.
    fn ensure_tick(&mut self, cx: &mut Context<Self>) {
        self.token += 1;
        let token = self.token;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let keep = this.update(cx, |page: &mut LivePage, cx| {
                if page.token != token || !page.running {
                    return false;
                }
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.stop(cx);
                    return false;
                }
                page.frame_tick(cx);
                cx.notify();
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn frame_tick(&mut self, cx: &mut Context<Self>) {
        if let Some(sp) = self.speaker.as_ref() {
            // a SAPI that cannot speak says so once (spec §6: the hint appears on error only)
            if let Some(err) = sp.last_error.lock().unwrap_or_else(|e| e.into_inner()).take() {
                self.status = Some(tx(cx, &err).to_string());
            }
        }
        if let Some(src) = &self.live {
            let speaking = self.v.speak && self.speaker.as_ref().is_some_and(|s| s.speaking.load(Relaxed));
            src.skip.store(speaking, Relaxed);
            let raw = src.take();
            if !raw.is_empty() {
                if self.v.level != self.seg_level {
                    self.seg_level = self.v.level.clone();
                    self.seg = Segmenter::new(self.v.level.parse().unwrap_or(0.015));
                }
                let mono = capture::mono_mix(&raw, src.channels);
                let low = capture::resample_mono(&mono, src.rate, capture::RATE as u32);
                self.pool.extend_from_slice(&low);
                while self.pool.len() >= capture::FRAME {
                    let frame: Vec<f32> = self.pool.drain(..capture::FRAME).collect();
                    if let Some(sentence) = self.seg.feed(&frame) {
                        self.queue.push_back(capture::b64(&capture::pcm16(&sentence)));
                        while self.queue.len() > capture::QUEUE_MAX {
                            self.queue.pop_front();
                        }
                    }
                }
            }
        }
        if !self.busy {
            if let Some(audio) = self.queue.pop_front() {
                self.busy = true;
                let body = live_body(&audio, &self.v, self.common.as_ref());
                let token = self.token;
                request_post_bytes(cx, body, "/api/live", move |page, answer, cx| {
                    if page.token != token {
                        return; // Stop was pressed meanwhile: nothing is shown or spoken (JSX:73 `now.alive()`)
                    }
                    page.busy = false;
                    match answer {
                        Ok(bytes) => page.live_answer(&bytes, cx),
                        // the worker is busy with another interface's sentence: silent, a newer one follows
                        Err((Some(429), _)) => {}
                        Err((_, e)) => page.status = Some(e),
                    }
                });
                return;
            }
            self.warm(cx);
        }
    }

    /// `ask('')` of JSX:117 — load the models while the settings are being chosen.
    fn warm(&mut self, cx: &mut Context<Self>) {
        if !self.setup_ready || self.warm_loading {
            return;
        }
        let key = (self.v.src.clone(), self.v.tgt.clone(), self.v.model.clone());
        if self.warm_key.as_ref() == Some(&key) {
            return;
        }
        self.warm_loading = true;
        let body = live_body("", &self.v, self.common.as_ref());
        request_post_bytes(cx, body, "/api/live", move |page, _answer, _| {
            page.warm_loading = false;
            // any answer (or any refusal) means the pair was submitted; JSX catches and forgets
            page.warm_key = Some(key);
        });
    }

    /// `show(answer)` of the web page, minus the desktop overlay (skipped, see the header).
    fn live_answer(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        match parse_live_answer(bytes) {
            Err(error) => self.status = Some(said(cx, &error).to_string()),
            Ok(None) => self.status = None,
            Ok(Some((source, text))) => {
                self.status = None;
                self.lines.push_back((text.clone(), source));
                while self.lines.len() > LINE_MAX {
                    self.lines.pop_front();
                }
                if self.v.mic {
                    let body = json!({
                        "text": cut_chars(&text, SAY_MAX),
                        "language": self.v.tgt,
                        "voice": mic_voice_json(&self.v.mic_voice),
                        "output": self.changer_output,
                    });
                    request(cx, Method::Post(body), "/api/changer/say", |page, answer, _| {
                        if let Err(e) = answer {
                            page.status = Some(e);
                        }
                    });
                }
                if self.v.speak {
                    if self.speaker.is_none() {
                        self.speaker = Some(Speaker::new());
                    }
                    if let Some(sp) = self.speaker.as_ref() {
                        sp.say(&text);
                    }
                }
            }
        }
    }

    // ----------------------------------------------------------------- render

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

    fn hint(text: impl IntoElement, cx: &App) -> gpui::Div {
        div().text_sm().text_color(cx.theme().muted_foreground).child(text)
    }

    /// one chip opening a panel of options; the chosen value is marked inside it (changer.rs shape)
    fn picker(
        &self,
        id: &'static str,
        current: &str,
        options: &[(String, SharedString)],
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, String, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let (line, picked, accent) = (cx.theme().border, cx.theme().muted, cx.theme().primary);
        let label = options
            .iter()
            .find(|(v, _)| v == current)
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| current.into());
        let open = self.open == Some(id);
        let head = div()
            .id(SharedString::from(format!("lv-{id}-head")))
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(line)
            .cursor_pointer()
            .text_sm()
            .when(open, |d| d.bg(picked).text_color(accent))
            .child(label)
            .on_click(cx.listener(move |page, _, _, cx| {
                page.open = if page.open == Some(id) { None } else { Some(id) };
                cx.notify();
            }));
        let pick = std::rc::Rc::new(pick);
        let panel = open.then(|| {
            let mut rows: Vec<AnyElement> = Vec::new();
            for (value, label) in options {
                let chosen = *value == current;
                let take = value.clone();
                let pick = pick.clone();
                rows.push(
                    div()
                        .id(SharedString::from(format!("lv-{id}-{value}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(chosen, |d| d.bg(picked).text_color(accent))
                        .child(label.clone())
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.open = None;
                            pick(page, take.clone(), cx);
                        }))
                        .into_any_element(),
                );
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(rows)
        });
        div().flex().flex_col().gap_1().child(head).children(panel).into_any_element()
    }
}

impl Render for LivePage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let back = self.seen.is_none_or(|t| t.elapsed() > HIDDEN);
        self.seen = Some(Instant::now());
        if back {
            self.load_prefs(cx);
            self.load_engine(cx);
            if self.setup_check_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                self.check_setup(cx);
            }
            if self.prefs_loaded && self.setup_ready {
                self.warm(cx);
            }
        }
        let (muted, line) = (cx.theme().muted_foreground, cx.theme().border);
        let refine = self.common.as_ref().map(|c| c.refine.clone()).unwrap_or_default();
        let provider = PROVIDERS
            .iter()
            .find(|(p, _)| *p == refine)
            .map(|(_, l)| tx(cx, l).to_string())
            .unwrap_or_else(|| refine.clone());
        let ai_arg = if refine.is_empty() { String::new() } else { format!(" ({provider})") };

        let from_opts: Vec<(String, SharedString)> =
            vec![("mic".into(), "Micro".into()), ("computer".into(), tx(cx, "COMPUTER_SOUND"))];
        let src_opts: Vec<(String, SharedString)> = std::iter::once((String::new(), tx(cx, "AUTO_DETECT")))
            .chain(LANGS.iter().map(|(code, label)| (code.to_string(), label.show(cx))))
            .collect();
        let tgt_opts: Vec<(String, SharedString)> =
            LANGS.iter().map(|(code, label)| (code.to_string(), label.show(cx))).collect();
        let model_opts: Vec<(String, SharedString)> = vec![
            ("tiny".into(), tx(cx, "TINY_FASTEST")),
            ("base".into(), "base".into()),
            ("small".into(), tx(cx, "SMALL_MORE_ACCURATE_SLOWER")),
        ];
        let level_opts: Vec<(String, SharedString)> = vec![
            ("0.006".into(), tx(cx, "HIGH_QUIET_ROOM")),
            ("0.015".into(), tx(cx, "MEDIUM")),
            ("0.04".into(), tx(cx, "LOW_NOISY")),
        ];
        let micvoice_opts: Vec<(String, SharedString)> = std::iter::once((String::new(), tx(cx, "WINDOWS_VOICE")))
            .chain(
                self.engine
                    .as_ref()
                    .map(|i| changer::voice_options(i).into_iter().map(|(v, l)| (v, l.into())).collect::<Vec<_>>())
                    .unwrap_or_default(),
            )
            .collect();

        let settings_card = self
            .card(tx(cx, "LISTEN_AND_TRANSLATE"), cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(self.picker("from", &self.v.from, &from_opts, cx, |page, value, cx| {
                        page.v.from = value;
                        page.save_pref(cx);
                        cx.notify();
                    }))
                    .child(self.picker("src", &self.v.src, &src_opts, cx, |page, value, cx| {
                        page.v.src = value;
                        page.warm_key = None;
                        page.save_pref(cx);
                        cx.notify();
                    }))
                    .child(self.picker("tgt", &self.v.tgt, &tgt_opts, cx, |page, value, cx| {
                        page.v.tgt = value;
                        page.warm_key = None;
                        page.save_pref(cx);
                        cx.notify();
                    }))
                    .child(self.picker("model", &self.v.model, &model_opts, cx, |page, value, cx| {
                        page.v.model = value;
                        page.warm_key = None;
                        page.save_pref(cx);
                        cx.notify();
                    }))
                    .child(self.picker("level", &self.v.level, &level_opts, cx, |page, value, cx| {
                        page.v.level = value;
                        page.save_pref(cx);
                        cx.notify();
                    })),
            )
            .child(
                Checkbox::new("lv-speak")
                    .checked(self.v.speak)
                    .label(tx(cx, "READ_THE_TRANSLATION_ALOUD"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.v.speak = *on;
                        if !*on {
                            if let Some(sp) = page.speaker.as_ref() {
                                sp.stop();
                            }
                        }
                        page.save_pref(cx);
                        cx.notify();
                    })),
            )
            .when(self.engine_present(), |c| {
                c.child(
                    Checkbox::new("lv-mic")
                        .checked(self.v.mic)
                        .label(tx(cx, "SPEAK_TRANSLATION_INTO_VIRTUAL_MICROPHONE_PEOPLE"))
                        .on_click(cx.listener(|page, on: &bool, _, cx| {
                            page.v.mic = *on;
                            page.save_pref(cx);
                            cx.notify();
                        })),
                )
                .when(self.v.mic, |c| {
                    c.child(self.picker(
                        "micvoice",
                        &self.v.mic_voice,
                        &micvoice_opts,
                        cx,
                        |page, value, cx| {
                            page.v.mic_voice = value;
                            page.save_pref(cx);
                            cx.notify();
                        },
                    ))
                    .child(Self::hint(tx(cx, "PLAYS_DEVICE_CHOSEN_LIVE_VOICE_CHANGER"), cx))
                })
            })
            .child(
                Checkbox::new("lv-ai")
                    .checked(self.v.ai && !refine.is_empty())
                    .label(tx_with(cx, "USE_EXTERNAL_AI_BETTER_WORDING", &[&ai_arg]))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.v.ai = *on;
                        page.save_pref(cx);
                        cx.notify();
                    })),
            )
            .child(Self::hint(tx(cx, "SPEECH_RECOGNITION_TRANSLATION_RUN_COMPUTER_SENTENCE"), cx))
            .child(
                div().flex().items_center().gap_2().when(!self.running, |d| {
                    d.child(
                        Button::new("lv-start")
                            .primary()
                            .label(tx(cx, "START_LISTENING"))
                            .disabled(!self.setup_ready || self.starting)
                            .on_click(cx.listener(|page, _, _, cx| page.start(cx))),
                    )
                }).when(self.running, |d| {
                    d.child(
                        Button::new("lv-stop").label(tx(cx, "STOP")).on_click(cx.listener(|page, _, _, cx| page.stop(cx))),
                    )
                }),
            )
            .children(self.status.clone().map(|s| div().text_sm().text_color(muted).child(s)));

        let shown: Vec<&(String, String)> = self.lines.iter().rev().collect();
        let out_body = if shown.is_empty() {
            Self::hint(tx(cx, if self.running { "LISTENING" } else { "NOTHING_YET" }), cx).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(shown.into_iter().map(|(text, source)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .pb_2()
                        .border_b_1()
                        .border_color(line)
                        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(text.clone()))
                        .child(div().text_xs().text_color(muted).child(source.clone()))
                }))
                .into_any_element()
        };
        let out_card = self.card(tx(cx, "TRANSLATION"), cx).child(out_body);

        div().flex().flex_col().gap_4().child(settings_card).child(out_card).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_keeps_the_fields_changed_elsewhere() {
        let seen = LivePrefs::default();
        let mine = LivePrefs { speak: true, ..LivePrefs::default() };
        // the web switched the target language meanwhile
        let merged = live_over(r#"{"tgt": "ja", "speak": false}"#, &seen, &mine);
        assert_eq!(merged["tgt"], "ja");
        assert_eq!(merged["speak"], true);
        assert_eq!(parse_live(&live_over("{oops", &seen, &mine).to_string()), mine, "damaged storage: what is shown here");
    }

    #[test]
    fn preferences_default_merge_and_round_trip() {
        let d = parse_live("");
        assert_eq!(d, LivePrefs::default());
        assert!(d.caption && !d.speak && d.from == "mic" && d.tgt == "vi");
        // the auto choice survives as the empty string, exactly like the web merge
        let saved = r#"{"src": "", "speak": true, "level": "0.04", "micVoice": "{\"ai\":\"melo\",\"params\":{}}"}"#;
        let v = parse_live(saved);
        assert_eq!(v.src, "");
        assert!(v.speak);
        assert_eq!(v.model, "base", "untouched keys keep their default");
        let json = live_pref_json(&v);
        assert_eq!(json["micVoice"].as_str().unwrap(), r#"{"ai":"melo","params":{}}"#);
        assert_eq!(json["caption"], json!(true), "the schema the web page reads stays whole");
        assert_eq!(parse_live(&json.to_string()), v);
        // damaged storage falls back, like the try/catch of load()
        assert_eq!(parse_live("{oops"), LivePrefs::default());
    }

    #[test]
    fn the_live_request_is_the_sentence_record_of_the_controller() {
        let v = LivePrefs { from: "mic".into(), src: "".into(), tgt: "vi".into(), model: "small".into(), ..Default::default() };
        let plain = live_body("QUJD", &v, None);
        assert_eq!(plain, json!({"audio": "QUJD", "src": "", "tgt": "vi", "size": "small"}));
        // field by field: the struct has a private field, so `..Default::default()` is not allowed here
        let mut common = CommonSettings::default();
        (common.refine, common.rmodel, common.rurl, common.rkey) = ("ollama".into(), "qwen".into(), "http://[::1]:11434".into(), "k".into());
        // the tick box alone is not enough: refine must be chosen
        let off = live_body("QUJD", &v, Some(&common));
        assert_eq!(off["refine"], serde_json::Value::Null);
        let ai = LivePrefs { ai: true, ..v };
        let on = live_body("", &ai, Some(&common));
        assert_eq!(
            on,
            json!({"audio": "", "src": "", "tgt": "vi", "size": "small",
                   "refine": "ollama", "model": "qwen", "url": "http://[::1]:11434", "key": "k"})
        );
        let empty = LivePrefs { ai: true, ..ai };
        assert_eq!(live_body("", &empty, Some(&CommonSettings::default()))["refine"], serde_json::Value::Null);
    }

    #[test]
    fn answers_split_into_error_nothing_and_a_sentence() {
        assert_eq!(parse_live_answer(r#"{"source":"xin chào","text":"hello"}"#.as_bytes()), Ok(Some(("xin chào".into(), "hello".into()))));
        assert_eq!(parse_live_answer(br#"{"source":"","text":""}"#), Ok(None));
        assert_eq!(parse_live_answer(r#"{"error":"Thiếu model"}"#.as_bytes()), Err("Thiếu model".to_string()));
        assert_eq!(parse_live_answer(b"not json"), Ok(None));
        assert_eq!(parse_live_answer(br#"{"source":"a"}"#), Ok(Some(("a".into(), String::new()))));
    }

    #[test]
    fn the_say_limits_mirror_the_server_record() {
        assert_eq!(cut_chars("abcd", 2), "ab");
        assert_eq!(cut_chars("àọé", 2), "àọ", "cut by characters, like JavaScript");
        assert_eq!(cut_chars("x", 2000), "x");
        assert_eq!(mic_voice_json(""), json!({}));
        assert_eq!(mic_voice_json("{\"params\":{\"gain\":2}}"), json!({"params": {"gain": 2}}));
        assert_eq!(mic_voice_json("broken"), json!({}));
    }
}
