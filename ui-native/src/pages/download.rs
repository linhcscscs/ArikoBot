//! Download videos (mirroring frontend/src/modules/share/DownloadPage.jsx): links or an app's share text in, a look at
//! each link (`POST /api/downloads/probe`), one job per chosen video (`POST /api/downloads`), the list of downloads
//! (`GET /api/downloads`) followed while one runs, and the cookies.txt path (`/api/downloads/cookies`).
//! "Download" shows the file in its folder (it is already on this machine); "Post" opens the posting page, where the
//! downloaded job is in the video list.
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, encode, from_server, request, text, tx, tx_with, Handoff, Method};
use crate::need;

/// `DownloadLinks.Max` on the server.
const MAX: usize = 20;
/// Past this long without a render the page counts as hidden and the clock stops (watch.rs).
const HIDDEN: Duration = Duration::from_secs(7);

// ----------------------------------------------------------------- pure helpers

/// `clock` of the web: seconds as m:ss, empty when unknown.
fn clock(s: Option<f64>) -> String {
    let Some(s) = s else { return String::new() };
    let mut m = (s / 60.).floor() as i64;
    let mut sec = (s % 60.).round() as i64;
    if sec == 60 {
        m += 1;
        sec = 0;
    }
    format!("{m}:{sec:02}")
}

/// `mb` of the web: bytes as MB, one decimal under 10 MB.
fn mb(n: Option<f64>) -> String {
    match n {
        None => String::new(),
        Some(n) if n < 1e7 => format!("{:.1} MB", n / 1e6),
        Some(n) => format!("{:.0} MB", n / 1e6),
    }
}

/// The probe items a video can be downloaded from: those without an error, ticked by default.
fn downloadable(items: &[Value]) -> Vec<String> {
    items.iter().filter(|x| x["errorCode"].as_str().unwrap_or("").is_empty() && x["error"].as_str().unwrap_or("").is_empty()).map(|x| text(x, "url").to_string()).collect()
}

/// The line under a found or downloaded video: site, length and (for a probe) "found on the page", joined by ` · `.
fn facts(x: &Value, on_page: &str) -> String {
    let via = (x["via"].as_str() == Some("page")).then_some(on_page);
    [x["site"].as_str(), Some(clock(x["duration"].as_f64())).as_deref(), via].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn live(x: &Value) -> bool {
    matches!(x["status"].as_str(), Some("queued" | "running"))
}

struct DownloadPage {
    text: String,
    found: Option<Vec<Value>>,
    chosen: Vec<String>,
    busy: bool,
    msg: Option<String>,
    list: Vec<Value>,
    cookies: String,
    cmsg: Option<(bool, String)>,
    text_in: Entity<TextareaState>,
    cookies_in: Entity<InputState>,
    _subs: Vec<Subscription>,
    visit: u64,
    seen: Option<Instant>,
    polling: bool,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<DownloadPage>| {
        let text_in = cx.new(|cx| TextareaState::new(window, cx).placeholder("https://www.bilibili.com/video/BV…\n7.94 复制打开抖音，看看【…】 https://v.douyin.com/…/"));
        let cookies_in = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Users\…\cookies.txt"));
        let subs = vec![
            cx.subscribe(&text_in, |page: &mut DownloadPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.text = input.read(cx).value().to_string();
                    page.found = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&cookies_in, |page: &mut DownloadPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.cookies = input.read(cx).value().to_string();
                }
            }),
        ];
        DownloadPage {
            text: String::new(),
            found: None,
            chosen: Vec::new(),
            busy: false,
            msg: None,
            list: Vec::new(),
            cookies: String::new(),
            cmsg: None,
            text_in,
            cookies_in,
            _subs: subs,
            visit: 0,
            seen: None,
            polling: false,
        }
    })
    .into()
}

impl DownloadPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        kit::poll(cx, "/api/downloads", |page, answer, cx| match answer {
            Ok(list) => {
                page.list = list.as_array().cloned().unwrap_or_default();
                page.follow(cx);
            }
            Err(e) => page.msg = Some(e),
        });
    }

    /// While a download runs and the page is shown, the list is read again every 1.5 s.
    fn follow(&mut self, cx: &mut Context<Self>) {
        if self.polling || !self.list.iter().any(live) {
            return;
        }
        self.polling = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) || !page.list.iter().any(live) {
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

    fn probe(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.msg = None;
        self.found = None;
        cx.notify();
        request(cx, Method::Post(json!({ "text": self.text })), "/api/downloads/probe", |page, answer, _| {
            page.busy = false;
            match answer {
                Ok(r) => {
                    let items = r["items"].as_array().cloned().unwrap_or_default();
                    page.chosen = downloadable(&items);
                    page.found = Some(items);
                }
                Err(e) => page.msg = Some(e),
            }
        });
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.chosen.is_empty() {
            self.msg = Some(tx(cx, "NO_VIDEO_SELECTED").to_string());
            return cx.notify();
        }
        self.busy = true;
        self.msg = None;
        cx.notify();
        request(cx, Method::Post(json!({ "urls": self.chosen })), "/api/downloads", |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(_) => {
                    page.found = None;
                    page.load(cx);
                }
                Err(e) => page.msg = Some(e),
            }
        });
    }

    fn save_cookies(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Put(json!({ "path": self.cookies.trim() })), "/api/downloads/cookies", |page, answer, cx| {
            page.cmsg = Some(match answer {
                Ok(_) => (true, tx(cx, "COOKIES_PATH_SAVED").to_string()),
                Err(e) => (false, e),
            });
        });
    }

    /// Cancels a running download, deletes a finished or failed one — always after asking: the list is up to 5 s
    /// old, and the same DELETE on a job that has just finished removes its files (JobsController.Remove).
    fn remove(&mut self, x: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let id = text(x, "id").to_string();
        let was_live = live(x);
        let name = x["title"].as_str().filter(|t| !t.is_empty()).or(x["url"].as_str()).unwrap_or_default();
        let question = format!("{} {name}?", tx(cx, "DELETE"));
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let answer = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            this.update(cx, |_, cx| {
                let path = if was_live { kit::cancel_path(&id) } else { format!("/api/jobs/{}", encode(&id)) };
                request(cx, Method::Delete, path, |page, answer, cx| {
                    if let Err(e) = answer {
                        page.msg = Some(e);
                    }
                    page.load(cx);
                })
            })
            .ok();
        })
        .detach();
    }

    fn found_list(&self, found: &[Value], cx: &mut Context<Self>) -> gpui::Div {
        let (muted, danger) = (cx.theme().muted_foreground, cx.theme().danger);
        let on_page = tx(cx, "FOUND_ON_THE_PAGE");
        let rows: Vec<AnyElement> = found
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let err = from_server(cx, x["errorCode"].as_str(), x["errorArgs"].as_array().map(Vec::as_slice), x["error"].as_str().unwrap_or_default());
                if !err.is_empty() {
                    return div().flex().flex_col().child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(text(x, "link"))).child(div().text_sm().text_color(danger).child(err)).into_any_element();
                }
                let url = text(x, "url").to_string();
                let title = x["title"].as_str().filter(|t| !t.is_empty()).map(str::to_string).unwrap_or_else(|| url.clone());
                let playlist = x["playlist"].as_bool().unwrap_or(false);
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Checkbox::new(SharedString::from(format!("dl-found-{i}")))
                            .checked(self.chosen.contains(&url))
                            .label(title)
                            .on_click(cx.listener(move |page, on: &bool, _, cx| {
                                page.chosen.retain(|u| *u != url);
                                if *on {
                                    page.chosen.push(url.clone());
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().pl_6().text_xs().text_color(muted).child(facts(x, &on_page)))
                    .when(playlist, |d| d.child(div().pl_6().text_xs().text_color(muted).child(tx(cx, "PLAYLIST_ONLY_FIRST_VIDEO"))))
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(rows)
            .child(
                div().flex().child(
                    Button::new("dl-go")
                        .primary()
                        .label(tx_with(cx, "DOWNLOAD_SELECTED_VIDEOS", &[&self.chosen.len().to_string()]))
                        .disabled(self.busy || self.chosen.is_empty())
                        .on_click(cx.listener(|page, _, _, cx| page.start(cx))),
                ),
            )
    }

    fn row(&self, x: &Value, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, muted, danger, accent) = (theme.border, theme.muted_foreground, theme.danger, theme.primary);
        let id = text(x, "id").to_string();
        let done = x["status"].as_str() == Some("done");
        let err = from_server(cx, x["errorCode"].as_str(), x["errorArgs"].as_array().map(Vec::as_slice), x["error"].as_str().unwrap_or_default());
        let link = x["page"].as_str().filter(|p| !p.is_empty()).or(x["url"].as_str()).unwrap_or_default().to_string();
        let title = x["title"].as_str().filter(|t| !t.is_empty()).map(str::to_string).unwrap_or_else(|| text(x, "url").to_string());
        let status: AnyElement = if done {
            div().child(tx(cx, "DONE_2")).into_any_element()
        } else if !err.is_empty() {
            div().text_color(danger).child(err).into_any_element()
        } else {
            let step = from_server(cx, x["stepCode"].as_str(), x["stepArgs"].as_array().map(Vec::as_slice), x["step"].as_str().unwrap_or_default());
            let step = if step.is_empty() { tx(cx, if x["status"].as_str() == Some("queued") { "WAITING" } else { "RUNNING" }) } else { step };
            div().text_color(muted).child(step).into_any_element()
        };
        let path = x["path"].as_str().map(std::path::PathBuf::from);
        let mut acts: Vec<AnyElement> = Vec::new();
        if done {
            if let Some(path) = path {
                let shown = path.clone();
                acts.push(Button::new(SharedString::from(format!("dl-file-{id}"))).small().label(tx(cx, "DOWNLOAD")).on_click(move |_, _, cx| cx.reveal_path(&shown)).into_any_element());
                acts.push(
                    Button::new(SharedString::from(format!("dl-tr-{id}")))
                        .small()
                        .label(tx(cx, "TRANSLATE_THIS_VIDEO"))
                        .on_click(move |_, _, cx| kit::hand_to_video(Handoff::Files(vec![path.clone()]), cx))
                        .into_any_element(),
                );
            }
            let title = title.replace(['<', '>'], "").chars().take(100).collect::<String>();
            acts.push(
                Button::new(SharedString::from(format!("dl-post-{id}")))
                    .small()
                    .label(tx(cx, "POST"))
                    .on_click(move |_, _, cx| {
                        kit::copy(&title, cx); // no shared draft here (crawl.rs): the title waits on the clipboard
                        kit::goto("POSTING_SCHEDULE", cx);
                    })
                    .into_any_element(),
            );
        }
        let x2 = x.clone();
        acts.push(
            Button::new(SharedString::from(format!("dl-rm-{id}")))
                .small()
                .label(tx(cx, if done || x["status"].as_str() == Some("error") { "DELETE" } else { "CANCEL" }))
                .on_click(cx.listener(move |page, _, window, cx| page.remove(&x2, window, cx)))
                .into_any_element(),
        );
        div()
            .flex()
            .items_center()
            .gap_3()
            .py_1()
            .border_b_1()
            .border_color(line)
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.))
                    .flex()
                    .flex_col()
                    .child(Button::new(SharedString::from(format!("dl-link-{id}"))).link().label(title).on_click(move |_, _, cx| cx.open_url(&link)))
                    .child(div().text_xs().text_color(muted).child(facts(x, ""))),
            )
            .child(div().w(px(80.)).text_sm().child(mb(x["size"].as_f64())))
            .child(div().w(px(160.)).text_sm().when(done, |d| d.text_color(accent)).child(status))
            .child(div().flex().flex_wrap().gap_1().children(acts))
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

impl Render for DownloadPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        if kit::shown_again(&mut self.visit, cx) {
            request(cx, Method::Get, "/api/downloads/cookies", |page, answer, _| {
                if let Ok(r) = answer {
                    page.cookies = text(&r, "path").to_string();
                }
            });
            self.load(cx);
        }
        if self.cookies_in.read(cx).value().as_ref() != self.cookies {
            let want = self.cookies.clone();
            self.cookies_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        let (muted, danger, accent) = (cx.theme().muted_foreground, cx.theme().danger, cx.theme().primary);
        let youtube = regex::Regex::new(r"(?i)youtu\.?be").unwrap().is_match(&self.text);
        let found = self.found.clone().map(|f| self.found_list(&f, cx));
        let checking = self.busy && self.found.is_none();
        let top = card(cx, tx(cx, "DOWNLOAD_VIDEOS"))
            .child(div().text_xs().text_color(muted).child(tx(cx, "DOWNLOAD_LINKS_LABEL")))
            .child(div().h(px(110.)).w_full().child(Textarea::new(&self.text_in).h(px(110.))))
            .children(youtube.then(|| need::note("youtube", cx)).flatten())
            .child(div().text_xs().text_color(muted).child(tx_with(cx, "DOWNLOAD_LINKS_HINT", &[&MAX.to_string()])))
            .child(
                div().flex().child(
                    Button::new("dl-probe")
                        .primary()
                        .label(tx(cx, if checking { "CHECKING" } else { "CHECK" }))
                        .disabled(self.busy || self.text.trim().is_empty())
                        .on_click(cx.listener(|page, _, _, cx| page.probe(cx))),
                ),
            )
            .children(found)
            .children(self.msg.clone().map(|m| div().text_sm().text_color(danger).child(m)))
            .child(div().text_xs().text_color(muted).child(tx(cx, "DOWNLOAD_RIGHTS_NOTE")))
            .child(div().pt_2().text_sm().child(tx(cx, "COOKIES_FILE_LABEL")))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.cookies_in).small().w_full()))
                    .child(Button::new("dl-cookies-save").small().label(tx(cx, "SAVE")).on_click(cx.listener(|page, _, _, cx| page.save_cookies(cx)))),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "COOKIES_FILE_HINT")))
            .children(self.cmsg.clone().map(|(ok, m)| div().text_sm().text_color(if ok { accent } else { danger }).child(m)));
        let rows: Vec<AnyElement> = self.list.clone().iter().map(|x| self.row(x, cx)).collect();
        let empty = rows.is_empty();
        let list = card(cx, tx(cx, "DOWNLOADED_VIDEOS"))
            .when(empty, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "NONE_YET_2"))))
            .when(!empty, |d| {
                d.child(
                    div()
                        .flex()
                        .gap_3()
                        .text_xs()
                        .text_color(muted)
                        .child(div().flex_1().min_w(px(200.)).child(tx(cx, "TITLE")))
                        .child(div().w(px(80.)).child(tx(cx, "SIZE")))
                        .child(div().w(px(160.)).child(tx(cx, "STATUS")))
                        .child(div().w(px(120.))),
                )
            })
            .children(rows);
        div().flex().flex_col().gap_4().pb_6().child(top).child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_and_size_read_like_the_web() {
        assert_eq!(clock(None), "");
        assert_eq!(clock(Some(65.)), "1:05");
        assert_eq!(clock(Some(59.6)), "1:00", "a rounded 60 s carries into the minute");
        assert_eq!(mb(None), "");
        assert_eq!(mb(Some(2_500_000.)), "2.5 MB");
        assert_eq!(mb(Some(123_456_789.)), "123 MB");
    }

    #[test]
    fn only_items_without_an_error_are_ticked() {
        let items = vec![json!({"url": "a"}), json!({"url": "b", "errorCode": "X"}), json!({"url": "c", "error": "bad"}), json!({"url": "d", "error": ""})];
        assert_eq!(downloadable(&items), ["a", "d"]);
    }

    #[test]
    fn the_facts_line_skips_what_is_missing() {
        assert_eq!(facts(&json!({"site": "bilibili", "duration": 125.0, "via": "page"}), "on page"), "bilibili · 2:05 · on page");
        assert_eq!(facts(&json!({"duration": null}), "on page"), "");
        assert!(live(&json!({"status": "queued"})) && !live(&json!({"status": "done"})));
    }
}
