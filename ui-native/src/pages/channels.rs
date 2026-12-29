//! Channel watch (mirroring frontend/src/modules/auto/ChannelsPage.jsx, API in ChannelsController.cs): channels and
//! playlists checked on a schedule, their new videos listed, an action for each new one if chosen. The page reads
//! `GET /api/channels` again every 5 s while it is shown, as the web page does.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, encode, from_server, request, text, tx, tx_with, Handoff, Method};

/// The web page's `setInterval(load, 5000)`.
const POLL: Duration = Duration::from_millis(5000);
/// Past this long without a render the page counts as hidden and the clock stops (watch.rs).
const HIDDEN: Duration = Duration::from_secs(7);

// ----------------------------------------------------------------- pure helpers

/// The `GET /api/channels` answer; the web page's defaults when a field is missing.
#[derive(Debug, PartialEq)]
struct Data {
    channels: Vec<Value>,
    videos: Vec<Value>,
    /// (id, name) of each workflow
    flows: Vec<(String, String)>,
    per_check: i64,
    // `minMinutes` is only the `min` of the web's number boxes; the server clamps the interval itself
}

impl Default for Data {
    fn default() -> Self {
        Data { channels: Vec::new(), videos: Vec::new(), flows: Vec::new(), per_check: 3 }
    }
}

fn parse_data(v: &Value) -> Data {
    let list = |name: &str| v[name].as_array().cloned().unwrap_or_default();
    Data {
        channels: list("channels"),
        videos: list("videos"),
        flows: list("flows").iter().map(|f| (text(f, "id").to_string(), text(f, "name").to_string())).collect(),
        per_check: v["perCheck"].as_i64().unwrap_or(3),
    }
}

/// The choices of "with new videos": (value, language code, argument of the code).
fn actions(flows: &[(String, String)]) -> Vec<(String, &'static str, String)> {
    let mut out = vec![(String::new(), "ONLY_LIST_NEW_VIDEOS", String::new()), ("download".to_string(), "DOWNLOAD_AUTOMATICALLY", String::new())];
    out.extend(flows.iter().map(|(id, name)| (format!("workflow:{id}"), "RUN_WORKFLOW_NAMED", if name.is_empty() { id.clone() } else { name.clone() })));
    out
}

/// `Number(every) || 60` of the web page.
fn minutes(typed: &str, fallback: i64) -> i64 {
    typed.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n != 0.).map(|n| n as i64).unwrap_or(fallback)
}

fn add_body(url: &str, every: &str, action: &str) -> Value {
    json!({ "url": url, "everyMinutes": minutes(every, 60), "action": action, "enabled": true })
}

/// The `PUT` of a changed interval, `None` when it did not change (the web's `onBlur` check).
fn interval_patch(typed: &str, current: i64) -> Option<Value> {
    let n = minutes(typed, current);
    (n != current).then(|| json!({ "everyMinutes": n }))
}

/// `name || url`.
fn label(c: &Value) -> String {
    c["name"].as_str().filter(|n| !n.is_empty()).or(c["url"].as_str()).unwrap_or_default().to_string()
}

/// `2026-12-21T08:05:09.123+07:00` → `2026-12-21 08:05:09`: the server writes its own clock (`DateTimeOffset.Now`),
/// on this machine (bot_editor.rs).
fn when(at: &str) -> String {
    at.chars().take(19).collect::<String>().replace('T', " ")
}

fn has_error(x: &Value) -> bool {
    !x["errorCode"].as_str().unwrap_or("").is_empty() || !x["error"].as_str().unwrap_or("").is_empty()
}

/// What the state column of a found video shows, in the order of `state()` on the web page.
#[derive(Debug, PartialEq)]
enum VideoState {
    Error,
    JobDone,
    JobError,
    JobRunning,
    Workflow,
    New,
}

fn video_state(v: &Value) -> VideoState {
    let job = &v["job"];
    if has_error(v) {
        VideoState::Error
    } else if job.is_object() {
        if job["status"].as_str() == Some("done") {
            VideoState::JobDone
        } else if has_error(job) {
            VideoState::JobError
        } else {
            VideoState::JobRunning
        }
    } else if v["run"].as_str().is_some_and(|r| !r.is_empty()) {
        VideoState::Workflow
    } else {
        VideoState::New
    }
}

/// "Translate this video": the downloaded file when its job is done, else the link.
fn handoff_for(v: &Value) -> Handoff {
    let job = &v["job"];
    match job["path"].as_str().filter(|p| job["status"].as_str() == Some("done") && !p.is_empty()) {
        Some(path) => Handoff::Files(vec![std::path::PathBuf::from(path)]),
        None => Handoff::Link(text(v, "url").to_string()),
    }
}

// ----------------------------------------------------------------- page

struct ChannelsPage {
    data: Data,
    url: String,
    every: String,
    action: String,
    busy: bool,
    msg: Option<(bool, String)>,
    url_in: Entity<InputState>,
    every_in: Entity<InputState>,
    /// per channel: its interval box and the server value the box was last filled with
    boxes: HashMap<String, (Entity<InputState>, i64)>,
    _subs: Vec<Subscription>,
    visit: u64,
    seen: Option<Instant>,
    polling: bool,
    /// `msg` holds a failed read: the next good read clears it (an action's own message stays)
    read_failed: bool,
    excel: Entity<super::excel::ExcelBar>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<ChannelsPage>| {
        let url_in = cx.new(|cx| InputState::new(window, cx).placeholder("https://www.youtube.com/@…/videos · https://space.bilibili.com/…/video"));
        let every_in = cx.new(|cx| InputState::new(window, cx).placeholder("60"));
        let page = cx.weak_entity();
        let excel = super::excel::bar("channels", move |cx| page.update(cx, |p, cx| p.reload(cx)).unwrap_or_default(), cx);
        let subs = vec![
            cx.subscribe(&url_in, |page: &mut ChannelsPage, input, ev: &InputEvent, cx| match ev {
                InputEvent::Change => {
                    page.url = input.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => page.add(cx),
                _ => {}
            }),
            cx.subscribe(&every_in, |page: &mut ChannelsPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.every = input.read(cx).value().to_string();
                }
            }),
        ];
        ChannelsPage {
            data: Data::default(),
            url: String::new(),
            every: "60".into(),
            action: String::new(),
            busy: false,
            msg: None,
            url_in,
            every_in,
            boxes: HashMap::new(),
            _subs: subs,
            visit: 0,
            seen: None,
            polling: false,
            read_failed: false,
            excel,
        }
    })
    .into()
}

impl ChannelsPage {
    /// For the clock: skipped while the last read has not answered (kit::poll).
    fn load(&mut self, cx: &mut Context<Self>) {
        kit::poll(cx, "/api/channels", Self::loaded);
    }

    /// After a change: read at once, whatever the clock is doing.
    fn reload(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/channels", Self::loaded);
    }

    fn loaded(page: &mut Self, answer: Result<Value, String>, _: &mut Context<Self>) {
        match answer {
            Ok(v) => {
                page.data = parse_data(&v);
                if std::mem::take(&mut page.read_failed) {
                    page.msg = None;
                }
            }
            Err(e) => {
                page.msg = Some((false, e));
                page.read_failed = true;
            }
        }
    }

    /// Render never comes back by itself, so a clock reads the list while the page is shown (watch.rs).
    fn start_polling(&mut self, cx: &mut Context<Self>) {
        if self.polling {
            return;
        }
        self.polling = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL).await;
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

    /// `run()` of the web page: busy while the call runs, its error shown, the list read again after it.
    /// `found` turns the answer of a check into "found {0} new videos".
    fn send(&mut self, method: Method, path: String, found: bool, cx: &mut Context<Self>) {
        self.busy = true;
        self.msg = None;
        cx.notify();
        request(cx, method, path, move |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(r) => {
                    if found {
                        let n = r["found"].as_i64().unwrap_or(0).to_string();
                        page.msg = Some((true, tx_with(cx, "FOUND_NEW_VIDEOS", &[&n]).to_string()));
                    }
                    page.reload(cx);
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.url.trim().is_empty() {
            return;
        }
        let body = add_body(&self.url, &self.every, &self.action);
        self.busy = true;
        self.msg = None;
        cx.notify();
        request(cx, Method::Post(body), "/api/channels", |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(_) => {
                    page.url.clear();
                    page.reload(cx);
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn edit(&mut self, id: String, patch: Value, cx: &mut Context<Self>) {
        self.send(Method::Put(patch), format!("/api/channels/{}", encode(&id)), false, cx);
    }

    fn save_interval(&mut self, id: String, cx: &mut Context<Self>) {
        let Some((input, _)) = self.boxes.get(&id) else { return };
        let typed = input.read(cx).value().to_string();
        let current = self.data.channels.iter().find(|c| c["id"].as_str() == Some(id.as_str())).and_then(|c| c["everyMinutes"].as_i64());
        if let Some(patch) = current.and_then(|now| interval_patch(&typed, now)) {
            self.edit(id, patch, cx);
        }
    }

    fn remove(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let question = format!("{} {name}?", tx(cx, "DELETE"));
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| page.send(Method::Delete, format!("/api/channels/{}", encode(&id)), false, cx)).ok();
        })
        .detach();
    }

    /// One interval box per channel, refilled when the server's value changes (the web's `key={c.everyMinutes}`).
    /// shortcut: boxes of deleted channels stay until the page closes, a few small entities at most (50 channels max).
    fn sync_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let want: Vec<(String, i64)> = self.data.channels.iter().map(|c| (text(c, "id").to_string(), c["everyMinutes"].as_i64().unwrap_or(60))).collect();
        for (id, every) in want {
            if let Some((input, shown)) = self.boxes.get_mut(&id) {
                if *shown != every {
                    *shown = every;
                    let input = input.clone();
                    input.update(cx, |s, cx| s.set_value(every.to_string(), window, cx));
                }
                continue;
            }
            let input = cx.new(|cx| InputState::new(window, cx));
            input.update(cx, |s, cx| s.set_value(every.to_string(), window, cx));
            let for_enter = id.clone();
            let sub = cx.subscribe(&input, move |page: &mut ChannelsPage, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    page.save_interval(for_enter.clone(), cx);
                }
            });
            self._subs.push(sub);
            self.boxes.insert(id, (input, every));
        }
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

    fn action_label(code: &str, arg: &str, cx: &App) -> SharedString {
        if arg.is_empty() { tx(cx, code) } else { tx_with(cx, code, &[arg]) }
    }

    /// The add form's choice of what happens with new videos.
    fn add_actions(&self, cx: &mut Context<Self>) -> gpui::Div {
        let chips: Vec<AnyElement> = actions(&self.data.flows)
            .into_iter()
            .enumerate()
            .map(|(i, (value, code, arg))| {
                let on = self.action == value;
                Self::chip(SharedString::from(format!("ch-action-{i}")), Self::action_label(code, &arg, cx), on, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.action = value.clone();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        div().flex().flex_wrap().gap_1().children(chips)
    }

    fn channel_row(&self, c: &Value, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, muted, danger) = (theme.border, theme.muted_foreground, theme.danger);
        let id = text(c, "id").to_string();
        let name = label(c);
        let link = text(c, "url").to_string();
        let checking = c["checking"].as_bool().unwrap_or(false);
        let status = if checking {
            tx(cx, "CHECKING")
        } else if let Some(at) = c["lastChecked"].as_str().filter(|t| !t.is_empty()) {
            tx_with(cx, "LAST_CHECKED_AT", &[&when(at)])
        } else {
            tx(cx, "NOT_CHECKED_YET")
        };
        let err = from_server(cx, c["errorCode"].as_str(), c["errorArgs"].as_array().map(Vec::as_slice), c["error"].as_str().unwrap_or_default());
        let current = c["action"].as_str().unwrap_or_default().to_string();
        let chips: Vec<AnyElement> = actions(&self.data.flows)
            .into_iter()
            .enumerate()
            .map(|(i, (value, code, arg))| {
                let on = current == value;
                let cid = id.clone();
                Self::chip(SharedString::from(format!("ch-{id}-act-{i}")), Self::action_label(code, &arg, cx), on, cx)
                    .on_click(cx.listener(move |page, _, _, cx| page.edit(cid.clone(), json!({ "action": value.clone() }), cx)))
                    .into_any_element()
            })
            .collect();
        let every_box = self.boxes.get(&id).map(|(input, _)| input.clone());
        let (for_save, for_on, for_check, for_drop, drop_name) = (id.clone(), id.clone(), id.clone(), id.clone(), name.clone());
        div()
            .flex()
            .flex_col()
            .gap_1()
            .py_2()
            .border_b_1()
            .border_color(line)
            .child(Button::new(SharedString::from(format!("ch-{id}-link"))).link().label(name).on_click(move |_, _, cx| cx.open_url(&link)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().text_color(muted).child(tx(cx, "CHECK_EVERY_MINUTES")))
                    .children(every_box.map(|input| div().w(px(80.)).child(Input::new(&input).small())))
                    .child(
                        Button::new(SharedString::from(format!("ch-{id}-save")))
                            .small()
                            .label(tx(cx, "SAVE"))
                            .on_click(cx.listener(move |page, _, _, cx| page.save_interval(for_save.clone(), cx))),
                    )
                    .child(
                        Checkbox::new(SharedString::from(format!("ch-{id}-on")))
                            .checked(c["enabled"].as_bool().unwrap_or(false))
                            .label(tx(cx, "ON"))
                            .on_click(cx.listener(move |page, on: &bool, _, cx| page.edit(for_on.clone(), json!({ "enabled": *on }), cx))),
                    )
                    .child(div().text_xs().text_color(muted).child(status)),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "WITH_NEW_VIDEOS")))
            .child(div().flex().flex_wrap().gap_1().children(chips))
            .when(!err.is_empty(), |d| d.child(div().text_sm().text_color(danger).child(err)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new(SharedString::from(format!("ch-{id}-check")))
                            .small()
                            .label(tx(cx, "CHECK_NOW"))
                            .disabled(self.busy || checking)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.send(Method::Post(json!({})), format!("/api/channels/{}/check", encode(&for_check)), true, cx)
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("ch-{id}-del")))
                            .small()
                            .label(tx(cx, "DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.remove(for_drop.clone(), drop_name.clone(), window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn video_row(&self, v: &Value, names: &HashMap<String, String>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, muted, danger, accent) = (theme.border, theme.muted_foreground, theme.danger, theme.primary);
        let id = text(v, "id").to_string();
        let link = text(v, "url").to_string();
        let title = v["title"].as_str().filter(|t| !t.is_empty()).map(str::to_string).unwrap_or_else(|| link.clone());
        let job = &v["job"];
        let state: AnyElement = match video_state(v) {
            VideoState::Error => {
                div().text_color(danger).child(from_server(cx, v["errorCode"].as_str(), v["errorArgs"].as_array().map(Vec::as_slice), v["error"].as_str().unwrap_or_default())).into_any_element()
            }
            VideoState::JobDone => div().child(tx(cx, "DONE_2")).into_any_element(),
            VideoState::JobError => {
                div().text_color(danger).child(from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), job["error"].as_str().unwrap_or_default())).into_any_element()
            }
            VideoState::JobRunning => {
                // shortcut: the step line instead of the web's progress bar (download.rs does the same)
                let step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), job["step"].as_str().unwrap_or_default());
                let step = if step.is_empty() { tx(cx, if job["status"].as_str() == Some("queued") { "WAITING" } else { "RUNNING" }) } else { step };
                div().text_color(muted).child(step).into_any_element()
            }
            VideoState::Workflow => {
                let run = v["runStatus"].as_str().filter(|s| !s.is_empty()).map(|s| format!(" · {s}")).unwrap_or_default();
                div().child(format!("{}{run}", tx(cx, "WORKFLOW_STARTED"))).into_any_element()
            }
            VideoState::New => div().text_color(accent).font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "NEW_VIDEO_BADGE")).into_any_element(),
        };
        let channel = names.get(v["channel"].as_str().unwrap_or_default()).cloned().unwrap_or_default();
        let found = when(v["found"].as_str().unwrap_or_default());
        let has_job = job.is_object();
        let for_tr = v.clone();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .py_1()
            .border_b_1()
            .border_color(line)
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.))
                    .flex()
                    .flex_col()
                    .child(Button::new(SharedString::from(format!("chv-{id}-link"))).link().label(title).on_click(move |_, _, cx| cx.open_url(&link)))
                    .child(div().text_xs().text_color(muted).child(found)),
            )
            .child(div().w(px(160.)).min_w_0().text_sm().child(channel))
            .child(div().w(px(180.)).text_sm().child(state))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .when(!has_job, |d| {
                        let vid = id.clone();
                        d.child(
                            Button::new(SharedString::from(format!("chv-{id}-dl")))
                                .small()
                                .label(tx(cx, "DOWNLOAD"))
                                .disabled(self.busy)
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    page.send(Method::Post(json!({})), format!("/api/channels/videos/{}/download", encode(&vid)), false, cx)
                                })),
                        )
                    })
                    .child(
                        Button::new(SharedString::from(format!("chv-{id}-tr")))
                            .small()
                            .label(tx(cx, "TRANSLATE_THIS_VIDEO"))
                            .on_click(move |_, _, cx| kit::hand_to_video(handoff_for(&for_tr), cx)),
                    ),
            )
            .into_any_element()
    }
}

fn card(cx: &App, title: SharedString) -> gpui::Div {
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

impl Render for ChannelsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        if kit::shown_again(&mut self.visit, cx) {
            self.reload(cx);
        }
        self.start_polling(cx);
        if self.url_in.read(cx).value().as_ref() != self.url {
            let want = self.url.clone();
            self.url_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        if self.every_in.read(cx).value().as_ref() != self.every {
            let want = self.every.clone();
            self.every_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        self.sync_boxes(window, cx);
        let (muted, danger, accent) = (cx.theme().muted_foreground, cx.theme().danger, cx.theme().primary);

        let add_actions = self.add_actions(cx);
        let channels = self.data.channels.clone();
        let channel_rows: Vec<AnyElement> = channels.iter().map(|c| self.channel_row(c, cx)).collect();
        let top = card(cx, tx(cx, "CHANNEL_WATCH"))
            .child(div().text_xs().text_color(muted).child(tx(cx, "CHANNEL_LINK_LABEL")))
            .child(Input::new(&self.url_in).small().w_full())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().text_color(muted).child(tx(cx, "CHECK_EVERY_MINUTES")))
                    .child(div().w(px(90.)).child(Input::new(&self.every_in).small())),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "WITH_NEW_VIDEOS")))
            .child(add_actions)
            .child(
                div().flex().child(
                    Button::new("ch-add")
                        .primary()
                        .label(tx(cx, "ADD_CHANNEL"))
                        .disabled(self.busy || self.url.trim().is_empty())
                        .on_click(cx.listener(|page, _, _, cx| page.add(cx))),
                ),
            )
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().text_color(if ok { accent } else { danger }).child(m)))
            .child(div().text_xs().text_color(muted).child(tx_with(cx, "CHANNEL_WATCH_HINT", &[&self.data.per_check.to_string()])))
            .child(div().text_xs().text_color(muted).child(tx(cx, "DOWNLOAD_RIGHTS_NOTE")))
            .child(self.excel.clone())
            .when(channel_rows.is_empty(), |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "NO_CHANNELS_YET"))))
            .children(channel_rows);

        let names: HashMap<String, String> = channels.iter().map(|c| (text(c, "id").to_string(), label(c))).collect();
        let videos = self.data.videos.clone();
        let video_rows: Vec<AnyElement> = videos.iter().map(|v| self.video_row(v, &names, cx)).collect();
        let empty = video_rows.is_empty();
        let list = card(cx, tx(cx, "NEW_CHANNEL_VIDEOS"))
            .when(empty, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "NONE_YET_2"))))
            .when(!empty, |d| {
                d.child(
                    div()
                        .flex()
                        .gap_3()
                        .text_xs()
                        .text_color(muted)
                        .child(div().flex_1().min_w(px(220.)).child(tx(cx, "TITLE")))
                        .child(div().w(px(160.)).child(tx(cx, "CHANNEL")))
                        .child(div().w(px(180.)).child(tx(cx, "STATUS")))
                        .child(div().w(px(160.))),
                )
            })
            .children(video_rows);
        div().flex().flex_col().gap_4().pb_6().child(top).child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_parses_with_the_web_defaults() {
        let d = parse_data(&json!({
            "channels": [{"id": "c1", "url": "https://x/videos", "name": ""}],
            "videos": [],
            "flows": [{"id": "f1", "name": "Dịch"}, {"id": "f2", "name": ""}],
            "perCheck": 5, "minMinutes": 45
        }));
        assert_eq!(d.channels.len(), 1);
        assert_eq!(d.flows, [("f1".to_string(), "Dịch".to_string()), ("f2".to_string(), String::new())]);
        assert_eq!(d.per_check, 5);
        assert_eq!(parse_data(&Value::Null), Data::default());
    }

    #[test]
    fn actions_list_the_two_fixed_ones_then_each_workflow() {
        let a = actions(&[("f1".into(), "Dịch".into()), ("f2".into(), String::new())]);
        let values: Vec<&str> = a.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(values, ["", "download", "workflow:f1", "workflow:f2"]);
        assert_eq!(a[2].1, "RUN_WORKFLOW_NAMED");
        assert_eq!(a[3].2, "f2", "a workflow without a name shows its id");
    }

    #[test]
    fn bodies_follow_the_web_page() {
        assert_eq!(add_body("https://x", "90", "download"), json!({"url": "https://x", "everyMinutes": 90, "action": "download", "enabled": true}));
        assert_eq!(add_body("https://x", "", "")["everyMinutes"], json!(60), "Number('') || 60");
        assert_eq!(add_body("https://x", "abc", "")["everyMinutes"], json!(60));
        assert_eq!(add_body("https://x", "0", "")["everyMinutes"], json!(60), "0 is falsy on the web too");
        assert_eq!(interval_patch("120", 60), Some(json!({"everyMinutes": 120})));
        assert_eq!(interval_patch("60", 60), None);
        assert_eq!(interval_patch("", 60), None, "an empty box keeps the value");
    }

    #[test]
    fn labels_and_times() {
        assert_eq!(label(&json!({"name": "", "url": "https://x"})), "https://x");
        assert_eq!(label(&json!({"name": "Kênh A", "url": "https://x"})), "Kênh A");
        assert_eq!(when("2026-12-21T08:05:09.123+07:00"), "2026-12-21 08:05:09");
        assert_eq!(when(""), "");
    }

    #[test]
    fn the_state_of_a_video_follows_the_web_order() {
        assert_eq!(video_state(&json!({"error": "x", "job": {"status": "done"}})), VideoState::Error);
        assert_eq!(video_state(&json!({"job": {"status": "done"}})), VideoState::JobDone);
        assert_eq!(video_state(&json!({"job": {"status": "error", "errorCode": "E"}})), VideoState::JobError);
        assert_eq!(video_state(&json!({"job": {"status": "running"}})), VideoState::JobRunning);
        assert_eq!(video_state(&json!({"job": null, "run": "r1"})), VideoState::Workflow);
        assert_eq!(video_state(&json!({"job": null, "run": null, "error": null})), VideoState::New);
    }

    #[test]
    fn translate_hands_the_file_once_downloaded_else_the_link() {
        let done = json!({"url": "https://v", "job": {"status": "done", "path": "C:\\data\\j\\out\\a.mp4"}});
        assert!(matches!(handoff_for(&done), Handoff::Files(f) if f[0] == std::path::PathBuf::from("C:\\data\\j\\out\\a.mp4")));
        let running = json!({"url": "https://v", "job": {"status": "running", "path": "C:\\x.mp4"}});
        assert!(matches!(handoff_for(&running), Handoff::Link(l) if l == "https://v"));
        assert!(matches!(handoff_for(&json!({"url": "https://v", "job": null})), Handoff::Link(l) if l == "https://v"));
    }
}
