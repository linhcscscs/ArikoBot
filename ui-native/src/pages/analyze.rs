//! Analyze page (mirroring frontend/src/modules/auto/AnalyzePage.jsx, API in AnalyzeController.cs): pick a video,
//! ffmpeg detects its scenes on this machine, the page lists one row per shot with its frame, timing and (with AI
//! on) a classification + remake plan. The frames come as `.scene-NNNN.png` from `GET /api/analyze/frame/{i}`.
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, img, prelude::*, px, AnyView, App, Context, Entity, Image, ImageFormat, PathPromptOptions, SharedString, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, from_server, request, request_bytes, tx, tx_with, Method};

// ----------------------------------------------------------------- pure helpers

/// `fmt(s)` of AnalyzePage.jsx: one decimal, or `0` when the value is not a finite number.
fn fmt(secs: Option<f64>) -> String {
    secs.filter(|s| s.is_finite()).map(|s| format!("{s:.1}")).unwrap_or_else(|| "0".to_string())
}

fn num(v: &Value, name: &str) -> Option<f64> {
    v[name].as_f64()
}

/// The scenes array of the answer (missing or malformed → empty).
fn scenes_of(answer: &Value) -> Vec<Value> {
    answer["scenes"].as_array().cloned().unwrap_or_default()
}

/// The server stores PNG only for a scene frame; anything else is not drawn.
fn png_format(bytes: &[u8]) -> Option<ImageFormat> {
    bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]).then_some(ImageFormat::Png)
}

fn scene_time(s: &Value) -> String {
    format!("{}–{} s", fmt(num(s, "startSec")), fmt(num(s, "endSec")))
}

fn scene_index(s: &Value, i: usize) -> String {
    format!("#{}", s["index"].as_i64().map(|n| n as usize + 1).unwrap_or(i + 1))
}

fn field_or_dash(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("—").to_string()
}

fn can_breakdown(setup_ready: bool, file: &str, running: bool) -> bool {
    setup_ready && !file.trim().is_empty() && !running
}

fn run_matches(current: u64, expected: u64) -> bool {
    current == expected
}

// ----------------------------------------------------------------- page

struct AnalyzePage {
    file: String,
    use_ai: bool,
    scenes: Vec<Value>,
    frames: Vec<Option<Arc<Image>>>,
    /// frame indexes whose image would not load (or was not PNG)
    failed: HashSet<usize>,
    running: bool,
    msg: Option<(bool, String)>,
    /// increments per breakdown/cancel so answers of an older run are dropped
    run: u64,
    setup_ready: bool,
    setup_message: String,
    setup_polling: bool,
    init_started: bool,
    visit: u64,
    file_in: Entity<InputState>,
    _sub: Subscription,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<AnalyzePage>| {
        let file_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "ANALYZE_FILE_PH")));
        let sub = cx.subscribe(&file_in, |page: &mut AnalyzePage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.file = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        AnalyzePage {
            file: String::new(),
            use_ai: false,
            scenes: Vec::new(),
            frames: Vec::new(),
            failed: HashSet::new(),
            running: false,
            msg: None,
            run: 0,
            setup_ready: true,
            setup_message: String::new(),
            setup_polling: false,
            init_started: false,
            visit: 0,
            file_in,
            _sub: sub,
        }
    })
    .into()
}

impl AnalyzePage {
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

    fn pick_file(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.file = path.to_string_lossy().into_owned();
                        cx.notify();
                    })
                    .ok();
                }
            }
            _ => {}
        })
        .detach();
    }

    fn cancel_breakdown(&mut self, cx: &mut Context<Self>) {
        if !self.running {
            return;
        }
        self.run = self.run.wrapping_add(1);
        self.running = false;
        self.msg = Some((true, tx(cx, "ANALYZE_BREAKDOWN_CANCELLED").to_string()));
        cx.notify();
    }

    fn breakdown(&mut self, cx: &mut Context<Self>) {
        if !can_breakdown(self.setup_ready, &self.file, self.running) {
            return;
        }
        self.running = true;
        self.msg = None;
        self.scenes.clear();
        self.frames.clear();
        self.failed.clear();
        self.run = self.run.wrapping_add(1);
        let run = self.run;
        let body = json!({ "file": self.file, "useAi": self.use_ai });
        cx.notify();
        request(cx, Method::Post(body), "/api/analyze/breakdown", move |page, answer, cx| {
            if !run_matches(page.run, run) {
                return;
            }
            page.running = false;
            match answer {
                Ok(d) => {
                    let scenes = scenes_of(&d);
                    let n = scenes.len();
                    page.scenes = scenes;
                    page.frames = vec![None; n];
                    page.msg = Some((true, tx_with(cx, "ANALYZE_DONE", &[&n.to_string()]).to_string()));
                    for i in 0..n {
                        page.load_frame(i, run, cx);
                    }
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn load_frame(&mut self, i: usize, run: u64, cx: &mut Context<Self>) {
        request_bytes(cx, format!("/api/analyze/frame/{i}"), move |page, answer, _| {
            if !run_matches(page.run, run) || i >= page.frames.len() {
                return;
            }
            match answer {
                Ok(bytes) => match png_format(&bytes) {
                    Some(f) => page.frames[i] = Some(Arc::new(Image::from_bytes(f, bytes))),
                    None => {
                        page.failed.insert(i);
                    }
                },
                Err(_) => {
                    page.failed.insert(i);
                }
            }
        });
    }

    fn scenes_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, accent, danger) = (theme.muted_foreground, theme.primary, theme.danger);
        let head = |label: SharedString, w: f32| div().w(px(w)).flex_none().text_xs().text_color(muted).child(label);
        let rows: Vec<_> = self
            .scenes
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let frame = if self.failed.contains(&i) {
                    div().w(px(120.)).flex_none().child(div().text_sm().text_color(muted).child("—"))
                } else {
                    div()
                        .w(px(120.))
                        .flex_none()
                        .children(self.frames.get(i).and_then(|f| f.clone()).map(|im| img(im).w(px(120.)).rounded(px(6.))))
                };
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(frame)
                    .child(div().w(px(44.)).flex_none().text_sm().child(scene_index(s, i)))
                    .child(div().w(px(96.)).flex_none().text_sm().child(scene_time(s)))
                    .child(div().w(px(64.)).flex_none().text_sm().child(field_or_dash(s.get("type"))))
                    .child(div().flex_1().min_w(px(120.)).text_sm().child(field_or_dash(s.get("description"))))
                    .child(div().flex_1().min_w(px(120.)).text_sm().child(field_or_dash(s.get("remakePlan"))))
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "ANALYZE_RESULT_CARD")))
            .when(self.running, |d| d.child(div().text_sm().text_color(accent).child(tx(cx, "ANALYZE_BREAKDOWNING"))))
            .when(!self.running && self.scenes.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "ANALYZE_EMPTY"))))
            .when(!self.scenes.is_empty(), |d| {
                d.child(div().text_sm().text_color(muted).child(tx_with(cx, "ANALYZE_SCENE_COUNT", &[&self.scenes.len().to_string()])))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .pb_1()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(head(tx(cx, "ANALYZE_COL_FRAME"), 120.))
                            .child(head(tx(cx, "ANALYZE_COL_SCENE"), 44.))
                            .child(head(tx(cx, "ANALYZE_TIME"), 96.))
                            .child(head(tx(cx, "ANALYZE_COL_TYPE"), 64.))
                            .child(div().flex_1().min_w(px(120.)).text_xs().text_color(muted).child(tx(cx, "ANALYZE_COL_DESCRIPTION")))
                            .child(div().flex_1().min_w(px(120.)).text_xs().text_color(muted).child(tx(cx, "ANALYZE_COL_PLAN"))),
                    )
                    .children(rows)
                    .child(div().text_sm().text_color(muted).child(tx(cx, "ANALYZE_FILES_FOLDER_HINT")))
            })
            .children(self.msg.clone().filter(|_| self.scenes.is_empty()).map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
    }
}

impl Render for AnalyzePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.init_started {
            self.init_started = true;
            self.start_setup_poll(cx);
        } else if kit::shown_again(&mut self.visit, cx) && !self.setup_ready {
            self.start_setup_poll(cx);
        }
        if self.file_in.read(cx).value().as_ref() != self.file {
            let want = self.file.clone();
            self.file_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        let theme = cx.theme();
        let (muted, accent, danger, line) = (theme.muted_foreground, theme.primary, theme.danger, theme.border);
        let can_send = can_breakdown(self.setup_ready, &self.file, self.running);
        let setup_banner = (!self.setup_ready && !self.setup_message.is_empty()).then(|| {
            div()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(line)
                .text_sm()
                .text_color(muted)
                .child(self.setup_message.clone())
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .children(setup_banner)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "ANALYZE")))
                    .child(div().text_xs().text_color(muted).child(tx(cx, "ANALYZE_FILE_LABEL")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w(px(160.)).child(Input::new(&self.file_in).small().w_full()))
                            .child(Button::new("an-pick").label(tx(cx, "CHOOSE")).on_click(cx.listener(|page, _, _, cx| page.pick_file(cx)))),
                    )
                    .child(
                        Checkbox::new("an-ai")
                            .checked(self.use_ai)
                            .label(tx(cx, "ANALYZE_USE_AI"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.use_ai = *on;
                                cx.notify();
                            })),
                    )
                    .child(div().text_xs().text_color(muted).child(tx(cx, "ANALYZE_USE_AI_HINT")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("an-breakdown")
                                    .primary()
                                    .label(tx(cx, if self.running { "ANALYZE_BREAKDOWNING" } else { "ANALYZE_BREAKDOWN_BTN" }))
                                    .disabled(!can_send)
                                    .on_click(cx.listener(|page, _, _, cx| page.breakdown(cx))),
                            )
                            .when(self.running, |d| {
                                d.child(
                                    Button::new("an-cancel")
                                        .label(tx(cx, "CANCEL"))
                                        .on_click(cx.listener(|page, _, _, cx| page.cancel_breakdown(cx))),
                                )
                            }),
                    )
                    .when(!self.setup_ready, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "ANALYZE_SETUP_WAIT"))))
                    .children(self.msg.clone().filter(|_| !self.scenes.is_empty()).map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m))),
            )
            .child(self.scenes_card(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_rows_read_the_controller_answer() {
        let answer = json!({"scenes": [
            {"index": 0, "framePng": ".scene-0000.png", "startSec": 0.0, "endSec": 12.34, "type": null, "description": null, "remakePlan": ""},
            {"index": 1, "startSec": 12.34, "endSec": 30.0, "type": "talking", "description": "A nói", "remakePlan": "Giữ khung"}
        ]});
        let scenes = scenes_of(&answer);
        assert_eq!(scenes.len(), 2);
        assert_eq!(scene_index(&scenes[0], 0), "#1");
        assert_eq!(scene_index(&scenes[1], 1), "#2");
        assert_eq!(scene_time(&scenes[0]), "0.0–12.3 s");
        assert_eq!(scene_time(&scenes[1]), "12.3–30.0 s");
        assert_eq!(field_or_dash(scenes[0].get("type")), "—");
        assert_eq!(field_or_dash(scenes[0].get("remakePlan")), "—");
        assert_eq!(field_or_dash(scenes[1].get("description")), "A nói");
        assert_eq!(scenes_of(&json!({"error": "x"})).len(), 0);
        assert_eq!(fmt(None), "0");
        assert_eq!(fmt(Some(f64::NAN)), "0");
        assert_eq!(fmt(Some(2.0)), "2.0");
    }

    #[test]
    fn frames_are_png_by_content() {
        assert_eq!(png_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0]), Some(ImageFormat::Png));
        assert_eq!(png_format(b"<html>"), None);
        assert_eq!(png_format(&[]), None);
    }

    #[test]
    fn setup_ready_and_run_token_guard_breakdown() {
        assert!(!can_breakdown(false, "a.mp4", false));
        assert!(!can_breakdown(true, "   ", false));
        assert!(!can_breakdown(true, "a.mp4", true));
        assert!(can_breakdown(true, "a.mp4", false));
        assert!(run_matches(2, 2));
        assert!(!run_matches(3, 2));
    }
}
