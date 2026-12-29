//! Tổng quan, the start page (frontend/src/modules/home/overview/OverviewPage.jsx): choose or drop files, or paste a
//! link, for the Video page; the five latest jobs with one action each; the facts of this machine.
//! Left out: the "other functions" list and the job time (the jobs page has both).
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyView, App, Context, Entity, ExternalPaths, FontWeight, PathPromptOptions, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    ActiveTheme, Sizable as _,
};
use serde_json::Value;

use crate::kit::{self, file_label, from_server, request, text, tx, tx_with, Handoff, Method};

struct Overview {
    jobs: Option<Vec<Value>>,
    jobs_error: Option<String>,
    modules: Option<Value>,
    update: Option<Value>,
    /// The external AI provider of the common settings (`vt-settings.refine`), empty when none.
    refine: String,
    facts_read: bool,
    link: String,
    bad_link: bool,
    link_in: Entity<InputState>,
    visit: u64,
    seen: Option<Instant>,
    polling: bool,
    _sub: gpui::Subscription,
}

const HIDDEN: Duration = Duration::from_secs(7);

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Overview>| {
        let link_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "HM_LINK_PLACEHOLDER")));
        let _sub = cx.subscribe(&link_in, |page: &mut Overview, input, ev: &InputEvent, cx| match ev {
            InputEvent::Change => {
                page.link = input.read(cx).value().to_string();
                page.bad_link = false;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => page.send_link(cx),
            _ => {}
        });
        Overview { jobs: None, jobs_error: None, modules: None, update: None, refine: String::new(), facts_read: false, link: String::new(), bad_link: false, link_in, visit: 0, seen: None, polling: false, _sub }
    })
    .into()
}

/// A link the Video page can fetch (the web's `/^https?:\/\/\S+$/i`).
fn link_ok(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty() && !r.chars().any(char::is_whitespace))
}

/// The place of a waiting job in the queue, 1 for the next to run: the list is newest first, the queue runs oldest first.
fn queue_place(list: &[Value], id: &str) -> usize {
    list.iter().rev().filter(|j| j["status"] == "queued").position(|j| j["id"] == id).map_or(1, |i| i + 1)
}

/// The one action of a job row: the page it opens and its label (OverviewPage.jsx `action`).
fn action(job: &Value) -> (&'static str, &'static str) {
    let done = job["status"] == "done";
    if job["status"] == "error" {
        // kind: the page of a comic, script or crawl job; absent = video (OverviewPage.jsx `j.kind || 'video'`)
        let page = match job["kind"].as_str() {
            Some("comic") => "IMAGE_TRANSLATION",
            Some("script") => "READ_SCRIPT",
            Some("crawl") => "DATA_COLLECTION",
            _ => "VIDEO",
        };
        (page, "RETRY")
    } else if done && job["review"].as_bool().unwrap_or(!job["review"].is_null()) {
        ("HISTORY", "KEEP_EDITING")
    } else if done && job["files"]["video"].is_string() {
        ("HISTORY", "CONTINUE")
    } else {
        ("HISTORY", "OPEN")
    }
}

fn live(job: &Value) -> bool {
    job["status"] == "running" || job["status"] == "queued"
}

impl Overview {
    fn load(&mut self, cx: &mut Context<Self>) {
        kit::poll(cx, "/api/jobs", |page, answer, _| match answer {
            Ok(list) => {
                page.jobs = Some(list.as_array().cloned().unwrap_or_default());
                page.jobs_error = None;
            }
            Err(e) => page.jobs_error = Some(e),
        });
    }

    fn read_facts(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/modules", |page, answer, _| {
            page.modules = answer.ok();
            page.facts_read = true;
        });
        request(cx, Method::Get, "/api/update", |page, answer, _| page.update = answer.ok());
        request(cx, Method::Get, "/api/prefs", |page, answer, _| {
            let settings = answer.ok().and_then(|p| p["values"]["vt-settings"].as_str().and_then(|s| serde_json::from_str::<Value>(s).ok()));
            page.refine = settings.map(|s| text(&s, "refine").to_string()).unwrap_or_default();
        });
    }

    /// While the page is drawn: the jobs every 3 s, as the jobs page reads them.
    fn keep_reading(&mut self, cx: &mut Context<Self>) {
        if self.polling {
            return;
        }
        self.polling = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.polling = false;
                    return false;
                }
                page.load(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn send_link(&mut self, cx: &mut Context<Self>) {
        let url = self.link.trim().to_string();
        if !link_ok(&url) {
            self.bad_link = true;
            return cx.notify();
        }
        self.bad_link = false;
        kit::hand_to_video(Handoff::Link(url), cx);
    }

    fn choose_files(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = prompt.await {
                if !paths.is_empty() {
                    cx.update(|cx| kit::hand_to_video(Handoff::Files(paths), cx));
                }
            }
        })
        .detach();
    }

    fn row(&self, job: &Value, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, danger, accent) = (theme.border, theme.muted_foreground, theme.danger, theme.primary);
        let id = text(job, "id");
        let stem = text(job, "stem");
        let tgt = text(job, "tgt");
        let name: SharedString = format!("{}{}", if stem.is_empty() { &id } else { &stem }, if tgt.is_empty() { String::new() } else { format!(" → {tgt}") }).into();
        let codes = |kind: &str| (job[format!("{kind}Code")].as_str(), job[format!("{kind}Args")].as_array().map(Vec::as_slice));
        let err = from_server(cx, codes("error").0, codes("error").1, job["error"].as_str().unwrap_or_default());
        let sub: SharedString = if !err.is_empty() {
            err.chars().take(120).collect::<String>().into()
        } else if live(job) {
            let step = from_server(cx, codes("step").0, codes("step").1, &text(job, "step"));
            match job["percent"].as_f64() {
                Some(p) => format!("{step} {}%", p.round()).into(),
                // a waiting job: its place in the queue (JobPill.jsx), not an empty line or the chip's word again
                None if job["status"] == "queued" && (step.is_empty() || job["stepCode"] == "WAITING") => {
                    tx_with(cx, "QUEUE_NTH", &[&queue_place(self.jobs.as_deref().unwrap_or_default(), &id).to_string()])
                }
                None => step,
            }
        } else {
            let outs: Vec<String> = job["files"].as_object().into_iter().flatten().map(|(k, _)| file_label(cx, k).to_string()).collect();
            if !outs.is_empty() {
                outs.join(", ").into()
            } else {
                tx(cx, if job["files"]["cbz"].is_string() { "HM_KIND_IMAGES" } else { "HM_KIND_VIDEO" })
            }
        };
        let status = match job["status"].as_str().unwrap_or_default() {
            "queued" => tx(cx, "WAITING"),
            "running" => tx(cx, "RUNNING"),
            "done" => tx(cx, "HM_DONE"),
            "error" => tx(cx, "ERROR_2"),
            other => other.to_string().into(),
        };
        let (to, label) = action(job);
        div()
            .flex()
            .items_center()
            .gap_3()
            .py_2()
            .border_b_1()
            .border_color(line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(name))
                    .child(div().text_xs().truncate().text_color(if err.is_empty() { muted } else { danger }).child(sub)),
            )
            .child(div().flex_none().px_2().rounded_md().border_1().border_color(line).text_xs().text_color(accent).child(status))
            .child(Button::new(SharedString::from(format!("hm-act-{id}"))).small().label(tx(cx, label)).on_click(move |_, _, cx| kit::goto(to, cx)))
    }

    fn facts(&self, cx: &mut Context<Self>) -> Vec<(SharedString, gpui::AnyElement)> {
        let dash = || "—".into_any_element();
        let module = |id: &str| self.modules.as_ref().and_then(|m| m.as_array()?.iter().find(|x| x["id"] == id).cloned());
        let installed = |m: &Value| m["installed"].as_bool().unwrap_or(false);
        let gpu = module("gpu");
        let xtts = module("xtts");
        let proc = if !self.facts_read { dash() } else { tx(cx, if gpu.as_ref().is_some_and(installed) { "HM_F_GPU_ON" } else { "HM_F_CPU" }).into_any_element() };
        let voice = match xtts {
            None => dash(),
            Some(x) if installed(&x) => tx(cx, "HM_F_XTTS_ON").into_any_element(),
            Some(_) => Button::new("hm-xtts").link().label(tx(cx, "HM_F_XTTS_OFF")).on_click(|_, _, cx| kit::goto("SY_MACHINE", cx)).into_any_element(),
        };
        let ai: SharedString = if self.refine.is_empty() { tx(cx, "HM_F_AI_OFF") } else { self.refine.clone().into() };
        let version = match &self.update {
            None => dash(),
            Some(up) => {
                let current = up["current"].as_str().filter(|s| !s.is_empty()).map(SharedString::from).unwrap_or_else(|| tx(cx, "RUNNING_FROM_SOURCE"));
                let state = up["state"].as_str().unwrap_or_default();
                let tail = match up["latest"].as_str() {
                    _ if state == "current" => format!(", {}", tx(cx, "HM_F_LATEST")),
                    Some(latest) if matches!(state, "available" | "ready" | "downloading") => format!(", {}", tx_with(cx, "HM_F_NEW", &[latest])),
                    _ => String::new(),
                };
                format!("{current}{tail}").into_any_element()
            }
        };
        vec![(tx(cx, "HM_F_PROC"), proc), (tx(cx, "HM_F_XTTS"), voice), (tx(cx, "HM_F_AI"), ai.into_any_element()), (tx(cx, "HM_F_VER"), version)]
    }
}

impl Render for Overview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        if kit::shown_again(&mut self.visit, cx) {
            self.load(cx);
            self.read_facts(cx);
        }
        self.keep_reading(cx);
        let theme = cx.theme();
        let (line, muted, danger, panel) = (theme.border, theme.muted_foreground, theme.danger, theme.secondary);
        let card = |title: SharedString| {
            div().flex().flex_col().gap_2().p_4().rounded_lg().border_1().border_color(line).bg(panel).child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(title))
        };

        let drop = card(tx(cx, "HM_DROP_TITLE"))
            .id("hm-drop")
            .border_dashed()
            .drag_over::<ExternalPaths>(|d, _, _, cx| d.border_color(cx.theme().primary))
            .on_drop(cx.listener(|_, paths: &ExternalPaths, _, cx| {
                let files = paths.paths().to_vec();
                if !files.is_empty() {
                    kit::hand_to_video(Handoff::Files(files), cx);
                }
            }))
            .child(div().text_sm().text_color(muted).child(tx(cx, "HM_DROP_HINT")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(Button::new("hm-choose").primary().label(tx(cx, "HM_CHOOSE_FILES")).on_click(cx.listener(|page, _, _, cx| page.choose_files(cx))))
                    .child(div().flex_1().min_w(px(220.)).child(Input::new(&self.link_in).w_full()))
                    .child(Button::new("hm-go-link").label(tx(cx, "HM_TRANSLATE_LINK")).on_click(cx.listener(|page, _, _, cx| page.send_link(cx)))),
            )
            .when(self.bad_link, |d| d.child(div().text_sm().text_color(danger).child(tx(cx, "HM_LINK_BAD"))));

        let mut jobs = card(tx(cx, "HM_CONTINUE_H"));
        if let Some(e) = self.jobs_error.clone() {
            jobs = jobs.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(danger)
                    .child(tx_with(cx, "HM_LOAD_FAILED", &[&e]))
                    .child(Button::new("hm-retry").link().label(tx(cx, "RETRY")).on_click(cx.listener(|page, _, _, cx| page.load(cx)))),
            );
        }
        jobs = match self.jobs.clone() {
            None if self.jobs_error.is_none() => jobs.child(div().text_sm().text_color(muted).child(tx(cx, "HM_LOADING"))),
            Some(list) if !list.is_empty() => {
                let rows: Vec<_> = list.iter().take(5).map(|j| self.row(j, cx)).collect();
                jobs.children(rows).child(div().flex().child(Button::new("hm-all").ghost().small().label(tx(cx, "HM_ALL_JOBS")).on_click(|_, _, cx| kit::goto("HISTORY", cx))))
            }
            Some(_) => jobs.child(div().text_sm().text_color(muted).child(tx(cx, "HM_EMPTY"))),
            None => jobs,
        };

        let facts: Vec<_> = self
            .facts(cx)
            .into_iter()
            .map(|(k, v)| div().flex().gap_3().text_sm().child(div().w(px(140.)).flex_none().text_color(muted).child(k)).child(div().flex_1().flex().child(v)))
            .collect();
        let facts = card(tx(cx, "HM_FACTS_H")).children(facts).child(div().text_xs().text_color(muted).child(tx(cx, "HM_LOCAL")));

        div().flex().flex_col().gap_4().child(drop).child(jobs).child(facts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_waiting_job_says_its_place_in_the_queue() {
        let list = [json!({ "id": "c", "status": "queued" }), json!({ "id": "b", "status": "running" }), json!({ "id": "a", "status": "queued" })];
        assert_eq!(queue_place(&list, "a"), 1, "the oldest waits first");
        assert_eq!(queue_place(&list, "c"), 2);
    }

    #[test]
    fn a_link_must_be_http_and_whole() {
        assert!(link_ok("https://youtu.be/x"));
        assert!(link_ok("HTTP://a.b/c?d=1"));
        assert!(!link_ok("youtu.be/x"));
        assert!(!link_ok("https://"));
        assert!(!link_ok("https://a b"));
    }

    #[test]
    fn each_job_has_the_web_action() {
        assert_eq!(action(&json!({ "status": "error" })), ("VIDEO", "RETRY"));
        assert_eq!(action(&json!({ "status": "error", "kind": "comic" })), ("IMAGE_TRANSLATION", "RETRY"));
        assert_eq!(action(&json!({ "status": "error", "kind": "script" })), ("READ_SCRIPT", "RETRY"));
        assert_eq!(action(&json!({ "status": "error", "kind": "crawl" })), ("DATA_COLLECTION", "RETRY"));
        assert_eq!(action(&json!({ "status": "done", "review": true, "files": { "video": "a.mp4" } })), ("HISTORY", "KEEP_EDITING"));
        assert_eq!(action(&json!({ "status": "done", "files": { "video": "a.mp4" } })), ("HISTORY", "CONTINUE"));
        assert_eq!(action(&json!({ "status": "done", "files": { "srt": "a.srt" } })), ("HISTORY", "OPEN"));
        assert_eq!(action(&json!({ "status": "running" })), ("HISTORY", "OPEN"));
    }
}
