//! Short clips (mirroring frontend/src/modules/translate/ShortsPage.jsx): a finished job's timed lines give clip
//! proposals (`GET /api/shorts/{id}`), the user ticks and moves them a sentence at a time or types start and end, an
//! AI may re-order them (`POST /api/shorts/{id}/rank`), then the server cuts them as a job (`POST /api/shorts/{id}/make`).
//! No player in this window: the web's "Play" and "Add at the player" are left out.
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    progress::Progress,
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use super::comic::{parse_common, Common};
use super::crawl::{job_error_text, job_step_summary};
use crate::kit::{self, encode, file_label, request, text, tx, tx_with, Method};

const LENGTHS: [(&str, &str); 3] = [("15-30", "15–30"), ("30-60", "30–60"), ("60-90", "60–90")];
const FRAMES: [(&str, &str); 3] = [("", "SHORTS_FRAME_KEEP"), ("crop", "SHORTS_FRAME_CROP"), ("blur", "SHORTS_FRAME_BLUR")];

// ----------------------------------------------------------------- pure helpers

#[derive(Clone, Debug, PartialEq)]
struct Clip {
    start: f64,
    end: f64,
    /// `None` once the clip was moved by hand.
    score: Option<f64>,
    text: String,
    on: bool,
    rank: Option<usize>,
}

fn round(x: f64) -> f64 {
    (x * 10.).round() / 10.
}

/// `clock` of lib/highlights.js: m:ss.s
fn clock(s: f64) -> String {
    format!("{}:{:04.1}", (s / 60.).floor() as i64, s % 60.)
}

/// Finished jobs with subtitles, the ones clips can be cut from.
fn ready(jobs: &[Value]) -> Vec<Value> {
    jobs.iter().filter(|j| j["status"] == "done" && j["files"]["srt"].is_string()).cloned().collect()
}

/// The pinned job when it is still finished with subtitles; None when unpinned or gone.
fn pinned_job(jobs: &[Value], id: &str) -> Option<String> {
    (!id.is_empty() && ready(jobs).iter().any(|j| j["id"] == id)).then(|| id.to_string())
}

fn proposals_path(id: &str, length: &str, keywords: &str) -> String {
    let (min, max) = length.split_once('-').unwrap_or(("30", "60"));
    format!("/api/shorts/{}?min={min}&max={max}&keywords={}", encode(id), encode(keywords))
}

fn parse_clips(found: &Value) -> Vec<Clip> {
    found["clips"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| Clip { start: c["start"].as_f64().unwrap_or(0.), end: c["end"].as_f64().unwrap_or(0.), score: c["score"].as_f64(), text: text(c, "text").to_string(), on: true, rank: None })
        .collect()
}

/// One sentence earlier or later: the nearest line start (for a start) or line end (for an end) past the value.
fn snap(lines: &[(f64, f64)], value: f64, start: bool, dir: i32) -> f64 {
    let marks: Vec<f64> = lines.iter().map(|l| if start { l.0 } else { l.1 }).filter(|&t| if dir < 0 { t < value - 0.05 } else { t > value + 0.05 }).collect();
    (if dir < 0 { marks.last() } else { marks.first() }).copied().unwrap_or(value)
}

fn lines_of(found: &Value) -> Vec<(f64, f64, String)> {
    found["lines"].as_array().into_iter().flatten().map(|l| (l["start"].as_f64().unwrap_or(0.), l["end"].as_f64().unwrap_or(0.), text(l, "text").to_string())).collect()
}

/// The AI's order applied: the clips in that order, each with its place.
fn ranked(clips: &[Clip], order: &[Value]) -> Vec<Clip> {
    order.iter().filter_map(|n| clips.get(n.as_u64()? as usize)).enumerate().map(|(i, c)| Clip { rank: Some(i + 1), ..c.clone() }).collect()
}

fn rank_body(common: &Common, clips: &[Clip]) -> Value {
    json!({ "provider": common.refine, "url": common.rurl, "model": common.rmodel, "key": common.rkey,
            "clips": clips.iter().map(|c| json!({ "start": c.start, "end": c.end })).collect::<Vec<_>>() })
}

fn make_body(clips: &[Clip], frame: &str, captions: bool, source: &str, export_dir: &str) -> Value {
    json!({ "clips": clips.iter().filter(|c| c.on).map(|c| json!({ "start": c.start, "end": c.end })).collect::<Vec<_>>(),
            "frame": frame, "captions": captions, "source": source, "exportDir": export_dir })
}

struct ShortsPage {
    jobs: Option<Vec<Value>>,
    id: String,
    length: &'static str,
    keywords: String,
    found: Option<Value>,
    clips: Vec<Clip>,
    error: Option<String>,
    busy: bool,
    frame: &'static str,
    captions: bool,
    source: String,
    common: Common,
    /// the clip boxes are refilled from `clips` at the next render (after a proposal, a snap or a ranking)
    sync: bool,
    keywords_in: Entity<InputState>,
    /// (start box, end box) per clip, with their subscriptions
    boxes: Vec<(Entity<InputState>, Entity<InputState>)>,
    box_subs: Vec<Subscription>,
    _subs: Vec<Subscription>,
    make: Option<Value>,
    sending: bool,
    poll_token: u64,
    visit: u64,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<ShortsPage>| {
        let keywords_in = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![cx.subscribe(&keywords_in, |page: &mut ShortsPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.keywords = input.read(cx).value().to_string();
            }
        })];
        ShortsPage {
            jobs: None,
            id: String::new(),
            length: "30-60",
            keywords: String::new(),
            found: None,
            clips: Vec::new(),
            error: None,
            busy: false,
            frame: "blur",
            captions: true,
            source: String::new(),
            common: Common::default(),
            sync: false,
            keywords_in,
            boxes: Vec::new(),
            box_subs: Vec::new(),
            _subs: subs,
            make: None,
            sending: false,
            poll_token: 0,
            visit: 0,
        }
    })
    .into()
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

fn card(cx: &App) -> gpui::Div {
    let theme = cx.theme();
    div().flex().flex_col().gap_2().p_3().rounded_md().bg(theme.secondary).border_1().border_color(theme.border)
}

fn label(t: SharedString, cx: &App) -> gpui::Div {
    div().text_xs().text_color(cx.theme().muted_foreground).child(t)
}

impl ShortsPage {
    /// The job picked, else the newest finished one.
    fn chosen(&self) -> String {
        let ready = ready(self.jobs.as_deref().unwrap_or_default());
        if ready.iter().any(|j| text(j, "id") == self.id.as_str()) {
            return self.id.clone();
        }
        ready.first().map(|j| text(j, "id").to_string()).unwrap_or_default()
    }

    /// The job the clips came from, while it is still a finished job; rank and make never fall back to another one.
    fn pinned(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let ok = pinned_job(self.jobs.as_deref().unwrap_or_default(), &self.id);
        if ok.is_none() {
            self.found = None;
            self.clips.clear();
            self.error = Some(tx(cx, "SHORTS_JOB_NOT_FOUND").to_string());
            cx.notify();
        }
        ok
    }

    fn pick_job(&mut self, id: String, cx: &mut Context<Self>) {
        self.id = id;
        self.found = None;
        self.clips.clear();
        self.error = None;
        cx.notify();
    }

    fn propose(&mut self, cx: &mut Context<Self>) {
        // pinned: another job finishing must not swap the job under the clips being edited (ShortsPage.jsx:38)
        self.id = self.chosen();
        self.error = None;
        self.busy = true;
        cx.notify();
        request(cx, Method::Get, proposals_path(&self.chosen(), self.length, &self.keywords), |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(f) => {
                    page.source = f["sources"][0].as_str().unwrap_or_default().to_string();
                    page.clips = parse_clips(&f);
                    page.sync = true;
                    if page.clips.is_empty() {
                        page.error = Some(tx(cx, "SHORTS_NONE_FOUND").to_string());
                    }
                    page.found = Some(f);
                }
                Err(e) => page.error = Some(e),
            }
        });
    }

    fn rank(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.pinned(cx) else { return };
        self.error = None;
        self.busy = true;
        cx.notify();
        let path = format!("/api/shorts/{}/rank", encode(&job));
        request(cx, Method::Post(rank_body(&self.common, &self.clips)), path, |page, answer, _| {
            page.busy = false;
            match answer {
                Ok(r) => {
                    page.clips = ranked(&page.clips, r["order"].as_array().map(Vec::as_slice).unwrap_or_default());
                    page.sync = true;
                }
                Err(e) => page.error = Some(e),
            }
        });
    }

    fn edit(&mut self, i: usize, start: bool, value: f64, cx: &mut Context<Self>) {
        if let Some(c) = self.clips.get_mut(i) {
            if start { c.start = value } else { c.end = value }
            c.score = None; // a moved clip has no score
        }
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.pinned(cx) else { return };
        let body = make_body(&self.clips, self.frame, self.captions, &self.source, &self.common.exp);
        self.sending = true;
        self.make = None;
        self.poll_token += 1;
        cx.notify();
        let path = format!("/api/shorts/{}/make", encode(&job));
        request(cx, Method::Post(body), path, |page, answer, cx| {
            page.sending = false;
            match answer {
                Ok(v) => {
                    let id = text(&v, "id").to_string();
                    page.make = Some(json!({ "id": id, "status": "queued" }));
                    page.follow(id, cx);
                }
                Err(e) => page.make = Some(json!({ "status": "error", "error": e })),
            }
        });
    }

    /// Reads the cutting job every 1.5 s until it ends (crawl.rs).
    fn follow(&mut self, id: String, cx: &mut Context<Self>) {
        let token = self.poll_token;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                let live = page.make.as_ref().is_some_and(|j| matches!(j["status"].as_str(), Some("queued" | "running")));
                if page.poll_token != token || !live {
                    return false;
                }
                kit::poll(cx, format!("/api/jobs/{}", encode(&id)), move |page, answer, _| {
                    if page.poll_token == token {
                        if let Ok(job) = answer {
                            page.make = Some(job);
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

    /// One pair of boxes per clip; their typing edits the clip, a snap or a new proposal refills them.
    fn sync_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.boxes.len() != self.clips.len() {
            self.box_subs.clear();
            self.boxes = (0..self.clips.len())
                .map(|i| {
                    let pair = (cx.new(|cx| InputState::new(window, cx)), cx.new(|cx| InputState::new(window, cx)));
                    for (input, start) in [(&pair.0, true), (&pair.1, false)] {
                        self.box_subs.push(cx.subscribe(input, move |page: &mut ShortsPage, input, ev: &InputEvent, cx| {
                            if matches!(ev, InputEvent::Change) {
                                if let Ok(v) = input.read(cx).value().trim().parse::<f64>() {
                                    page.edit(i, start, round(v), cx);
                                }
                            }
                        }));
                    }
                    pair
                })
                .collect();
            self.sync = true;
        }
        if std::mem::take(&mut self.sync) {
            for (c, (a, b)) in self.clips.iter().zip(&self.boxes) {
                let (s, e) = (c.start.to_string(), c.end.to_string());
                a.update(cx, |st, cx| st.set_value(s, window, cx));
                b.update(cx, |st, cx| st.set_value(e, window, cx));
            }
        }
    }

    fn clips_card(&self, found: &Value, cx: &mut Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        let lines = lines_of(found);
        let marks: Vec<(f64, f64)> = lines.iter().map(|l| (l.0, l.1)).collect();
        let rows: Vec<AnyElement> = self
            .clips
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let ends: Vec<AnyElement> = [(true, c.start), (false, c.end)]
                    .into_iter()
                    .filter_map(|(start, value)| {
                        let input = if start { &self.boxes.get(i)?.0 } else { &self.boxes.get(i)?.1 };
                        let step = |dir: i32, code: &str, glyph: &'static str| {
                            let marks = marks.clone();
                            Button::new(SharedString::from(format!("shorts-{i}-{start}-{dir}")))
                                .small()
                                .label(glyph)
                                .tooltip(tx(cx, code))
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    page.edit(i, start, snap(&marks, value, start, dir), cx);
                                    page.sync = true;
                                }))
                        };
                        Some(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(step(-1, "SHORTS_EARLIER", "‹"))
                                .child(div().w(px(80.)).child(Input::new(input).small()))
                                .child(step(1, "SHORTS_LATER", "›"))
                                .into_any_element(),
                        )
                    })
                    .collect();
                let mut facts = format!("{} – {} · {}", clock(c.start), clock(c.end), tx_with(cx, "SHORTS_N_SECONDS", &[&round(c.end - c.start).to_string()]));
                if let Some(s) = c.score {
                    facts += &format!(" · {}", tx_with(cx, "SHORTS_SCORE", &[&s.to_string()]));
                }
                if let Some(r) = c.rank {
                    facts += &format!(" · {}", tx_with(cx, "SHORTS_AI_RANK", &[&r.to_string()]));
                }
                let said: String = lines.iter().find(|l| (l.0 - c.start).abs() < 0.05).map(|l| l.2.as_str()).unwrap_or(&c.text).chars().take(120).collect();
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .child(Checkbox::new(SharedString::from(format!("shorts-on-{i}"))).checked(c.on).on_click(cx.listener(move |page, on: &bool, _, cx| {
                        if let Some(c) = page.clips.get_mut(i) {
                            c.on = *on;
                        }
                        cx.notify();
                    })))
                    .children(ends)
                    .child(div().flex_1().min_w(px(220.)).flex().flex_col().child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(facts)).child(div().text_xs().text_color(muted).child(said)))
                    .into_any_element()
            })
            .collect();
        let no_video = found["sources"].as_array().is_none_or(|s| s.is_empty());
        card(cx)
            .when(no_video, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "SHORTS_NO_VIDEO"))))
            .child(div().flex().gap_3().text_xs().text_color(muted).child(div().w(px(20.))).child(div().w(px(150.)).child(tx(cx, "START"))).child(div().w(px(150.)).child(tx(cx, "END"))))
            .children(rows)
    }

    fn make_card(&self, found: &Value, cx: &mut Context<Self>) -> gpui::Div {
        let (muted, danger, accent) = (cx.theme().muted_foreground, cx.theme().danger, cx.theme().primary);
        let sources: Vec<String> = found["sources"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect();
        let picked = self.clips.iter().filter(|c| c.on).count();
        let frames: Vec<_> = FRAMES
            .iter()
            .map(|&(v, code)| chip(SharedString::from(format!("shorts-frame-{v}")), tx(cx, code), self.frame == v, cx).on_click(cx.listener(move |page, _, _, cx| {
                page.frame = v;
                cx.notify();
            })))
            .collect();
        let source_chips: Vec<_> = sources
            .iter()
            .map(|s| {
                let s = s.clone();
                let code = if s == "result" { "SHORTS_SOURCE_RESULT" } else { "SHORTS_SOURCE_ORIGINAL" };
                chip(SharedString::from(format!("shorts-src-{s}")), tx(cx, code), self.source == s, cx).on_click(cx.listener(move |page, _, _, cx| {
                    page.source = s.clone();
                    cx.notify();
                }))
            })
            .collect();
        let live = self.sending || self.make.as_ref().is_some_and(|j| matches!(j["status"].as_str(), Some("queued" | "running")));
        let status = self.make.as_ref().map(|job| {
            let id = text(job, "id").to_string();
            let err = (job["status"] == "error").then(|| job_error_text(job, cx)).flatten();
            let files: Vec<_> = job["files"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(kind, name)| {
                    let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&id), encode(name.as_str()?)));
                    Some(Button::new(SharedString::from(format!("shorts-file-{kind}"))).link().label(file_label(cx, kind)).on_click(move |_, _, cx| cx.open_url(&link)))
                })
                .collect();
            let bar = matches!(job["status"].as_str(), Some("queued" | "running")).then(|| {
                let bar = Progress::new("shorts-progress");
                match job["percent"].as_f64() {
                    Some(p) => bar.value(p.clamp(0., 100.) as f32),
                    None => bar.loading(true),
                }
            });
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().when(job["status"] == "done", |d| d.text_color(accent)).child(job_step_summary(job, cx)))
                .children(bar)
                .children(err.map(|e| div().text_sm().text_color(danger).child(e)))
                .child(div().flex().flex_wrap().gap_2().children(files))
        });
        card(cx)
            .child(label(tx(cx, "SHORTS_FRAME"), cx))
            .child(div().flex().flex_wrap().gap_2().children(frames))
            .when(sources.len() > 1, |d| d.child(label(tx(cx, "SHORTS_SOURCE"), cx)).child(div().flex().flex_wrap().gap_2().children(source_chips)))
            .child(Checkbox::new("shorts-captions").checked(self.captions).label(tx(cx, "SHORTS_CAPTIONS")).on_click(cx.listener(|page, on: &bool, _, cx| {
                page.captions = *on;
                cx.notify();
            })))
            .when(self.captions && self.source == "result", |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "SHORTS_RESULT_MAY_HAVE_SUBTITLES"))))
            .child(
                div().flex().child(
                    Button::new("shorts-make")
                        .primary()
                        .label(tx_with(cx, "SHORTS_MAKE", &[&picked.to_string()]))
                        .disabled(picked == 0 || live)
                        .on_click(cx.listener(|page, _, _, cx| page.submit(cx))),
                ),
            )
            .children(status)
    }
}

impl Render for ShortsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if kit::shown_again(&mut self.visit, cx) {
            request(cx, Method::Get, "/api/jobs", |page, answer, cx| {
                if let Ok(list) = answer {
                    page.jobs = Some(list.as_array().cloned().unwrap_or_default());
                    // screenshots cannot click: `VT_SHOT=SHORTS,propose=1` asks for clips of the first job
                    if kit::shot("propose").is_some() && page.clips.is_empty() {
                        page.propose(cx);
                    }
                }
            });
            request(cx, Method::Get, "/api/prefs", |page, answer, _| {
                if let Ok(prefs) = answer {
                    page.common = parse_common(&prefs);
                }
            });
        }
        self.sync_boxes(window, cx);
        let (muted, danger) = (cx.theme().muted_foreground, cx.theme().danger);
        let ready = ready(self.jobs.as_deref().unwrap_or_default());
        if self.jobs.is_some() && ready.is_empty() {
            return div().child(card(cx).child(div().text_sm().text_color(muted).child(tx(cx, "SHORTS_NEED_JOB"))));
        }
        let chosen = self.chosen();
        let jobs: Vec<_> = ready
            .iter()
            .map(|j| {
                let id = text(j, "id").to_string();
                let stem = j["stem"].as_str().filter(|s| !s.is_empty()).unwrap_or(&id).to_string();
                let name = format!("{stem} ({})", text(j, "tgt"));
                chip(SharedString::from(format!("shorts-job-{id}")), name.into(), id == chosen, cx).on_click(cx.listener(move |page, _, _, cx| page.pick_job(id.clone(), cx)))
            })
            .collect();
        let lengths: Vec<_> = LENGTHS
            .iter()
            .map(|&(v, t)| chip(SharedString::from(format!("shorts-len-{v}")), tx_with(cx, "SHORTS_N_SECONDS", &[t]), self.length == v, cx).on_click(cx.listener(move |page, _, _, cx| {
                page.length = v;
                cx.notify();
            })))
            .collect();
        let top = card(cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "SHORTS_ABOUT")))
            .child(label(tx(cx, "SHORTS_FINISHED_JOB"), cx))
            .child(div().flex().flex_wrap().gap_2().children(jobs))
            .child(label(tx(cx, "SHORTS_LENGTH"), cx))
            .child(div().flex().flex_wrap().gap_2().children(lengths))
            .child(label(tx(cx, "SHORTS_KEYWORDS"), cx))
            .child(Input::new(&self.keywords_in).small())
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("shorts-propose").primary().label(tx(cx, "SHORTS_PROPOSE")).disabled(chosen.is_empty() || self.busy).on_click(cx.listener(|page, _, _, cx| page.propose(cx))))
                    .when(!self.common.refine.is_empty() && self.clips.len() > 1, |d| {
                        d.child(Button::new("shorts-ai").label(tx(cx, "SHORTS_AI_PICK")).disabled(self.busy).on_click(cx.listener(|page, _, _, cx| page.rank(cx))))
                    }),
            )
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(div().text_xs().text_color(muted).child(tx(cx, "SHORTS_SCORE_RULE")));
        let found = self.found.clone();
        let has_video = found.as_ref().is_some_and(|f| f["sources"].as_array().is_some_and(|s| !s.is_empty()));
        let clips = found.as_ref().map(|f| self.clips_card(f, cx));
        let make = found.as_ref().filter(|_| has_video && !self.clips.is_empty()).map(|f| self.make_card(f, cx));
        div().flex().flex_col().gap_4().pb_6().child(top).children(clips).children(make)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_and_make_use_only_the_pinned_job() {
        let done = |id: &str| json!({"id": id, "status": "done", "files": {"srt": "a.srt"}});
        let jobs = [done("new"), done("old")];
        assert_eq!(pinned_job(&jobs, "old").as_deref(), Some("old"));
        assert_eq!(pinned_job(&jobs, "gone"), None, "never the newest instead");
        assert_eq!(pinned_job(&jobs, ""), None);
    }

    fn clip(start: f64, end: f64) -> Clip {
        Clip { start, end, score: Some(50.), text: String::new(), on: true, rank: None }
    }

    #[test]
    fn only_finished_jobs_with_subtitles_are_offered() {
        let jobs = [json!({"id": "a", "status": "done", "files": {"srt": "a.srt"}}), json!({"id": "b", "status": "done", "files": {}}), json!({"id": "c", "status": "running", "files": {"srt": "c.srt"}})];
        assert_eq!(ready(&jobs).len(), 1);
        assert_eq!(proposals_path("a b", "15-30", "x, y"), "/api/shorts/a%20b?min=15&max=30&keywords=x%2C%20y");
    }

    #[test]
    fn a_snap_moves_to_the_next_sentence_edge_or_stays() {
        let lines = [(0., 4.), (5., 9.), (10., 14.)];
        assert_eq!(snap(&lines, 5., true, 1), 10.);
        assert_eq!(snap(&lines, 5., true, -1), 0.);
        assert_eq!(snap(&lines, 9., false, -1), 4.);
        assert_eq!(snap(&lines, 14., false, 1), 14., "nothing later: it stays");
        assert_eq!(clock(65.25), "1:05.2");
        assert_eq!(round(1.26), 1.3);
    }

    #[test]
    fn proposals_parse_ticked_and_the_ai_order_ranks_them() {
        let clips = parse_clips(&json!({"clips": [{"start": 1.0, "end": 31.0, "score": 80, "text": "a"}, {"start": 40.0, "end": 70.0, "score": 60, "text": "b"}]}));
        assert_eq!(clips.len(), 2);
        assert!(clips.iter().all(|c| c.on));
        let order = ranked(&clips, &[json!(1), json!(0), json!(7)]);
        assert_eq!(order.iter().map(|c| (c.text.as_str(), c.rank)).collect::<Vec<_>>(), [("b", Some(1)), ("a", Some(2))]);
    }

    #[test]
    fn the_make_body_sends_only_ticked_clips() {
        let mut clips = vec![clip(1., 31.), clip(40., 70.)];
        clips[1].on = false;
        assert_eq!(make_body(&clips, "blur", true, "result", "D:\\out"), json!({"clips": [{"start": 1.0, "end": 31.0}], "frame": "blur", "captions": true, "source": "result", "exportDir": "D:\\out"}));
        let common = Common { refine: "gemini".into(), ..Common::default() };
        assert_eq!(rank_body(&common, &clips)["clips"].as_array().unwrap().len(), 2, "the AI orders every proposal");
    }
}
