//! Post stats page (mirroring frontend/src/modules/share/StatsPage.jsx, server SocialStats.cs): the numbers of
//! the posts this app published, a platform filter, totals, the auto-read switch, "update now", and the posting
//! hours that did best on this machine. Read when the page is opened and after each action (the web also polls
//! every 30 s); newest post first, as the server sends them.
use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    ActiveTheme, Disableable as _,
};
use serde_json::{json, Value};

use super::calendar::{platform_name, show_local, utc_minutes};
use super::post::PLATFORMS;
use crate::kit::{self, from_server, request, text, tx, tx_with, Method};

const FIELDS: [&str; 4] = ["views", "likes", "comments", "shares"];
/// `DayOfWeek` order of the server's best slots: 0 = Sunday.
const DAYS: [&str; 7] = ["STATS_SUN", "STATS_MON", "STATS_TUE", "STATS_WED", "STATS_THU", "STATS_FRI", "STATS_SAT"];

/// The last reading, and how much the views grew since the reading at least 24 h before it (JSX `summary`).
fn summary(snaps: &[Value]) -> (Option<&Value>, Option<i64>) {
    let Some(last) = snaps.last() else { return (None, None) };
    let at = |s: &Value| utc_minutes(s["t"].as_str().unwrap_or_default());
    let before = at(last).and_then(|t| snaps.iter().rev().find(|s| at(s).is_some_and(|b| t - b >= 1440)));
    let d24 = before.and_then(|b| Some(last["views"].as_i64()? - b["views"].as_i64()?));
    (Some(last), d24)
}

/// Title, else the first line of the description, else the id.
fn post_name(p: &Value) -> String {
    [p["title"].as_str().unwrap_or_default(), p["description"].as_str().unwrap_or_default().lines().next().unwrap_or_default(), p["id"].as_str().unwrap_or_default()]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// The sum of the known values; `None` when none is known (never a made-up 0).
fn total(values: impl Iterator<Item = Option<i64>>) -> Option<i64> {
    values.flatten().fold(None, |sum, v| Some(sum.unwrap_or(0) + v))
}

fn num(v: Option<i64>) -> String {
    v.map_or("—".into(), |n| n.to_string())
}

/// A number of the answer (`everyHours`, `avg`) as written, `6` rather than `6.0`.
fn plain(v: &Value) -> String {
    match v.as_f64() {
        Some(f) => format!("{f}"),
        None => String::new(),
    }
}

struct StatsPage {
    visit: u64,
    data: Option<Value>,
    platform: &'static str,
    busy: bool,
    msg: Option<(bool, String)>,
}

pub fn new(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_: &mut Context<StatsPage>| StatsPage { visit: 0, data: None, platform: "", busy: false, msg: None }).into()
}

impl StatsPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/social/stats", |page, answer, _| match answer {
            Ok(v) => page.data = Some(v),
            Err(e) => page.msg = Some((false, e)),
        });
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.msg = None;
        request(cx, Method::Post(json!({})), "/api/social/stats/refresh", |page, answer, cx| {
            page.busy = false;
            page.msg = Some(match answer {
                Ok(r) => (true, tx_with(cx, "STATS_UPDATED", &[r["read"].to_string().as_str()]).to_string()),
                Err(e) => (false, e),
            });
            page.load(cx);
        });
        cx.notify();
    }

    fn toggle(&mut self, on: bool, cx: &mut Context<Self>) {
        request(cx, Method::Post(json!({ "enabled": on })), "/api/social/stats/settings", |page, answer, cx| match answer {
            Ok(_) => page.load(cx),
            Err(e) => page.msg = Some((false, e)),
        });
    }

    fn card(title: SharedString, cx: &App) -> gpui::Div {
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

    fn hint(t: SharedString, cx: &App) -> gpui::Div {
        div().text_xs().text_color(cx.theme().muted_foreground).child(t)
    }

    fn row(cells: Vec<AnyElement>) -> gpui::Div {
        div().flex().items_start().gap_2().py_1().children(cells)
    }

    fn cell(content: impl IntoElement, w: f32) -> AnyElement {
        div().w(px(w)).flex_none().min_w_0().child(content).into_any_element()
    }

    fn stats_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, accent, danger) = (theme.border, theme.primary, theme.danger);
        let mut card = Self::card(tx(cx, "POST_STATS"), cx).child(Self::hint(tx(cx, "STATS_UNTESTED_NOTE"), cx));
        let empty = Vec::new();
        let posts = self.data.as_ref().and_then(|d| d["posts"].as_array()).unwrap_or(&empty);
        let rows: Vec<&Value> = posts.iter().filter(|p| self.platform.is_empty() || p["platform"].as_str() == Some(self.platform)).collect();
        if let Some(d) = &self.data {
            let enabled = d["enabled"].as_bool().unwrap_or(false);
            let connected = d["connected"].as_array().is_some_and(|a| !a.is_empty());
            let (every, days) = (plain(&d["everyHours"]), plain(&d["days"]));
            let label = tx_with(cx, "STATS_AUTO_READ", &[every.as_str(), days.as_str()]);
            card = card
                .child(Checkbox::new("st-auto").checked(enabled).label(label).on_click(cx.listener(|page, on: &bool, _, cx| page.toggle(*on, cx))))
                .when(!enabled, |c| c.child(Self::hint(tx(cx, "STATS_OFF"), cx)))
                .when(!connected, |c| c.child(Self::hint(tx(cx, "STATS_NO_PLATFORM_CONNECTED"), cx)));
            for (p, until) in d["paused"].as_object().into_iter().flatten() {
                let when = show_local(until.as_str().unwrap_or_default());
                card = card.child(div().text_sm().text_color(danger).child(tx_with(cx, "STATS_PAUSED", &[platform_name(p), when.as_str()])));
            }
            card = card.child(
                Button::new("st-refresh")
                    .primary()
                    .label(tx(cx, if self.busy { "STATS_UPDATING" } else { "STATS_UPDATE_NOW" }))
                    .disabled(self.busy || !enabled || !connected)
                    .on_click(cx.listener(|page, _, _, cx| page.refresh(cx))),
            );
        }
        card = card.children(self.msg.clone().map(|(ok, m)| div().text_sm().text_color(if ok { accent } else { danger }).child(m)));
        let chips = std::iter::once(("", tx(cx, "STATS_ALL_PLATFORMS"))).chain(PLATFORMS.iter().map(|(id, name)| (*id, SharedString::from(*name)))).map(|(id, name)| {
            let on = self.platform == id;
            div()
                .id(SharedString::from(format!("st-plat-{id}")))
                .px_3()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(if on { accent } else { line })
                .cursor_pointer()
                .text_sm()
                .when(on, |d| d.text_color(accent))
                .child(name)
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.platform = id;
                    cx.notify();
                }))
        });
        card = card.child(Self::hint(tx(cx, "POSTING_DESTINATION"), cx)).child(div().flex().flex_wrap().gap_2().children(chips));
        if rows.is_empty() {
            if self.data.is_some() {
                card = card.child(Self::hint(tx(cx, "STATS_NO_POSTS"), cx));
            }
            return card.into_any_element();
        }
        let widths = [120., 240., 130., 80., 80., 80., 80., 90.];
        let heads = ["POSTING_DESTINATION", "TITLE", "POST_TIME", "STATS_VIEWS", "STATS_LIKES", "STATS_COMMENTS", "STATS_SHARES", "STATS_CHANGE_24H"];
        let head = Self::row(heads.iter().zip(widths).map(|(code, w)| Self::cell(div().text_xs().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, code)), w)).collect())
            .border_b_1()
            .border_color(line);
        let mut sums: [Vec<Option<i64>>; 5] = Default::default();
        let body: Vec<AnyElement> = rows
            .iter()
            .map(|p| {
                let snaps = p["snaps"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                let (last, d24) = summary(snaps);
                let err = from_server(cx, p["errorCode"].as_str(), p["errorArgs"].as_array().map(Vec::as_slice), &text(p, "error"));
                let name = post_name(p);
                let link = text(p, "link").to_string();
                let title = if link.is_empty() {
                    div().child(name).into_any_element()
                } else {
                    div()
                        .id(SharedString::from(format!("st-link-{}", text(p, "id"))))
                        .text_color(accent)
                        .cursor_pointer()
                        .child(name)
                        .on_click(move |_, _, cx| cx.open_url(&link))
                        .into_any_element()
                };
                let missing = text(p, "missing");
                let notes = div()
                    .flex()
                    .flex_col()
                    .child(title)
                    .when(last.is_none() && err.is_empty(), |d| d.child(Self::hint(tx(cx, "STATS_NOT_READ_YET"), cx)))
                    .when(!missing.is_empty(), |d| d.child(Self::hint(tx_with(cx, "STATS_PARTIAL", &[missing.as_ref()]), cx)))
                    .when(!err.is_empty(), |d| d.child(div().text_xs().text_color(danger).child(err.clone())));
                let mut cells = vec![Self::cell(platform_name(&text(p, "platform")).to_string(), widths[0]), Self::cell(notes, widths[1]), Self::cell(show_local(&text(p, "publishAt")), widths[2])];
                for (i, k) in FIELDS.iter().enumerate() {
                    let v = last.and_then(|s| s[*k].as_i64());
                    sums[i].push(v);
                    cells.push(Self::cell(num(v), widths[3 + i]));
                }
                sums[4].push(d24);
                cells.push(Self::cell(d24.map_or("—".into(), |n| format!("{}{n}", if n >= 0 { "+" } else { "" })), widths[7]));
                Self::row(cells).border_b_1().border_color(line).into_any_element()
            })
            .collect();
        let mut foot = vec![Self::cell(div().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "STATS_TOTAL")), widths[0] + widths[1] + widths[2] + 16.)];
        for (i, s) in sums.iter().enumerate() {
            foot.push(Self::cell(div().font_weight(gpui::FontWeight::SEMIBOLD).child(num(total(s.iter().copied()))), widths[3 + i]));
        }
        card.child(head).children(body).child(Self::row(foot)).into_any_element()
    }

    fn best_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut card = Self::card(tx(cx, "STATS_BEST_HOURS"), cx);
        let Some(d) = &self.data else { return card.into_any_element() };
        let (min_slot, min_posts) = (plain(&d["minPerSlot"]), d["minPosts"].as_i64().unwrap_or(0));
        let min_text = min_posts.to_string();
        card = card.child(Self::hint(tx_with(cx, "STATS_BEST_HOURS_HINT", &[min_slot.as_str(), min_text.as_str()]), cx));
        let best = &d["best"][if self.platform.is_empty() { "all" } else { self.platform }];
        if best.is_null() {
            return card.into_any_element();
        }
        let posts = best["posts"].as_i64().unwrap_or(0);
        let slots = best["slots"].as_array().cloned().unwrap_or_default();
        let lines: Vec<SharedString> = if posts < min_posts {
            vec![tx_with(cx, "STATS_NOT_ENOUGH_DATA", &[posts.to_string().as_str(), min_text.as_str()])]
        } else if slots.is_empty() {
            vec![tx_with(cx, "STATS_NO_SLOT", &[min_slot.as_str()])]
        } else {
            slots
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let day = tx(cx, DAYS[s["weekday"].as_u64().unwrap_or(0) as usize % 7]);
                    let hour = format!("{:02}", s["hour"].as_u64().unwrap_or(0));
                    let (avg, n) = (plain(&s["avg"]), plain(&s["n"]));
                    format!("{}. {}", i + 1, tx_with(cx, "STATS_SLOT", &[day.as_ref(), hour.as_str(), avg.as_str(), n.as_str()])).into()
                })
                .collect()
        };
        card.children(lines.into_iter().map(|l| div().text_sm().child(l))).into_any_element()
    }

    fn help_card(cx: &App) -> AnyElement {
        let lines = [
            tx(cx, "STATS_HELP_YOUTUBE"),
            tx_with(cx, "STATS_HELP_FACEBOOK", &["pages_read_engagement", "read_insights"]),
            tx_with(cx, "STATS_HELP_INSTAGRAM", &["instagram_basic", "instagram_manage_insights"]),
            tx_with(cx, "STATS_HELP_THREADS", &["threads_manage_insights"]),
            tx(cx, "STATS_TIKTOK_NOT_POSTED"),
            tx_with(cx, "STATS_NO_API_PLATFORM", &["Shopee Video"]),
        ];
        Self::card(tx(cx, "STATS_WHAT_EACH_PLATFORM_GIVES"), cx).children(lines.map(|l| Self::hint(format!("• {l}").into(), cx))).into_any_element()
    }
}

impl Render for StatsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if kit::shown_again(&mut self.visit, cx) {
            self.load(cx);
        }
        let stats = self.stats_card(cx);
        let best = self.best_card(cx);
        div().flex().flex_col().gap_4().pb_6().child(stats).child(best).child(Self::help_card(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_24h_change_counts_from_a_reading_a_day_older() {
        let snaps = [
            json!({ "t": "2026-12-20T08:00:00+07:00", "views": 100 }),
            json!({ "t": "2026-12-20T20:00:00+07:00", "views": 150 }),
            json!({ "t": "2026-12-21T08:00:00+07:00", "views": 400 }),
        ];
        let (last, d24) = summary(&snaps);
        assert_eq!(last.unwrap()["views"], json!(400));
        assert_eq!(d24, Some(300), "the 20:00 reading is only 12 h older");
        assert_eq!(summary(&snaps[1..]).1, None, "no reading a day older");
        assert_eq!(summary(&[json!({ "t": "2026-12-21T08:00:00Z", "views": null }), json!({ "t": "2026-12-22T09:00:00Z", "views": 5 })]).1, None, "a missing number stays unknown");
        assert_eq!(summary(&[]), (None, None));
    }

    #[test]
    fn totals_skip_unknowns_and_stay_unknown_without_any() {
        assert_eq!(total([Some(3), None, Some(4)].into_iter()), Some(7));
        assert_eq!(total([None, None].into_iter()), None);
        assert_eq!(num(None), "—");
    }

    #[test]
    fn a_post_is_named_by_title_then_description_then_id() {
        assert_eq!(post_name(&json!({ "title": "A", "description": "B", "id": "x" })), "A");
        assert_eq!(post_name(&json!({ "title": "", "description": "line 1\nline 2", "id": "x" })), "line 1");
        assert_eq!(post_name(&json!({ "id": "x" })), "x");
        assert_eq!(plain(&json!(6)), "6");
        assert_eq!(plain(&json!(6.5)), "6.5");
    }
}
