//! Content calendar page (mirroring frontend/src/modules/share/CalendarPage.jsx, date logic of lib/calendar.js):
//! the posts of every connected account on a month grid starting Monday, the list of a picked day, and a new
//! time for a scheduled post (time box + save; no drag and drop). Times are this machine's local time.
//! Read when the page is opened, after a move and when the month changes (the web also polls every 10 s).
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use super::post::{risk_code, PLATFORMS};
use crate::kit::{self, encode, request, text, tx, tx_with, Method};

/// A local calendar day.
pub(super) type Day = (i64, u32, u32);

/// Short marks of the platforms in a grid cell (JSX `MARK`).
const MARK: [(&str, &str); 4] = [("youtube", "YT"), ("facebook", "FB"), ("instagram", "IG"), ("threads", "TH")];
/// Entries a month cell shows before "+n more".
const CAP: usize = 3;

// ----------------------------------------------------------------- pure helpers (shared with stats.rs, products.rs)

/// The fixed label of a platform, as the web chip row shows it.
pub(super) fn platform_name(platform: &str) -> &str {
    PLATFORMS.iter().find(|(id, _)| *id == platform).map(|(_, name)| *name).unwrap_or(platform)
}

fn mark(platform: &str) -> &str {
    MARK.iter().find(|(id, _)| *id == platform).map(|(_, m)| *m).unwrap_or(platform)
}

/// Days since 1970-01-01 of a civil date, and back (Howard Hinnant's algorithms, as in post.rs).
pub(super) fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(super) fn civil_from_days(z: i64) -> Day {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// 0 = Monday … 6 = Sunday (1970-01-01 was a Thursday).
fn weekday_mon(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

/// The days a month view shows: whole weeks from the Monday on or before the 1st to the Sunday on or after the last day.
pub(super) fn month_grid(year: i64, month: u32) -> Vec<Day> {
    let first = days_from_civil(year, month, 1);
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let last = days_from_civil(ny, nm, 1) - 1;
    let (from, to) = (first - weekday_mon(first), last - weekday_mon(last) + 6);
    (from..=to).map(civil_from_days).collect()
}

/// The month `n` steps from (year, month).
fn step_month(year: i64, month: u32, n: i64) -> (i64, u32) {
    let i = year * 12 + month as i64 - 1 + n;
    (i.div_euclid(12), (i.rem_euclid(12) + 1) as u32)
}

/// An ISO instant with its offset (`…Z`, `…+07:00`, seconds and fractions optional) as minutes since 1970 UTC;
/// `None` without an offset.
pub(super) fn utc_minutes(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if !s.is_ascii() || s.len() < 17 || !matches!(s.as_bytes()[10], b'T' | b' ') {
        return None;
    }
    let num = |a: usize, b: usize| s.get(a..b).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse::<u32>().ok());
    let (y, mo, d, h, mi) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?);
    let rest = s[16..].trim_start_matches(|c: char| c == ':' || c == '.' || c.is_ascii_digit());
    let offset: i64 = match rest.as_bytes() {
        [b'Z'] | [b'z'] => 0,
        [sign @ (b'+' | b'-'), ..] if rest.len() == 6 && rest.as_bytes()[3] == b':' => {
            let (oh, om) = (rest[1..3].parse::<i64>().ok()?, rest[4..6].parse::<i64>().ok()?);
            if *sign == b'-' { -(oh * 60 + om) } else { oh * 60 + om }
        }
        _ => return None,
    };
    Some(days_from_civil(y as i64, mo, d) * 1440 + (h * 60 + mi) as i64 - offset)
}

/// Minutes since 1970 UTC on this machine's clock: (day, hour, minute), asked from the OS (summer time included).
pub(super) fn to_local(minutes: i64) -> Option<(Day, u32, u32)> {
    use windows::Win32::Foundation::SYSTEMTIME;
    let (y, mo, d) = civil_from_days(minutes.div_euclid(1440));
    let m = minutes.rem_euclid(1440);
    let utc = SYSTEMTIME { wYear: y as u16, wMonth: mo as u16, wDay: d as u16, wHour: (m / 60) as u16, wMinute: (m % 60) as u16, ..Default::default() };
    let mut local = SYSTEMTIME::default();
    unsafe { windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime(None, &utc, &mut local) }.ok()?;
    Some(((local.wYear as i64, local.wMonth as u32, local.wDay as u32), local.wHour as u32, local.wMinute as u32))
}

/// A stored instant as `2026-12-21 08:30` on this machine's clock; the raw text cut when it has no offset.
pub(super) fn show_local(raw: &str) -> String {
    match utc_minutes(raw).and_then(to_local) {
        Some(((y, mo, d), h, mi)) => format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}"),
        None => raw.chars().take(16).collect::<String>().replace('T', " "),
    }
}

fn today() -> Day {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    to_local(secs.div_euclid(60)).map(|(day, _, _)| day).unwrap_or_else(|| civil_from_days(secs.div_euclid(86_400)))
}

fn day_text((y, m, d): Day) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

/// `GET /api/calendar/posts` for the grid: local midnights without an offset, which the server (same machine) reads as local.
fn posts_path(first: Day, last: Day) -> String {
    let after = civil_from_days(days_from_civil(last.0, last.1, last.2) + 1);
    format!("/api/calendar/posts?from={}&to={}", encode(&format!("{}T00:00:00", day_text(first))), encode(&format!("{}T00:00:00", day_text(after))))
}

/// The typed new time `YYYY-MM-DD HH:MM` (or with `T`) as the move body; `None` when it is not a real date and time.
/// No offset: the server binds it as this machine's local time, the one typed.
fn move_body(input: &str) -> Option<Value> {
    let s = input.trim();
    if !s.is_ascii() || s.len() != 16 || !matches!(s.as_bytes()[10], b'T' | b' ') || &s[4..5] != "-" || &s[7..8] != "-" || &s[13..14] != ":" {
        return None;
    }
    let num = |a: usize, b: usize| s.get(a..b).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse::<u32>().ok());
    let (y, mo, d, h, mi) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?);
    // 31 February does not come back the same
    if !(1..=12).contains(&mo) || h > 23 || mi > 59 || civil_from_days(days_from_civil(y as i64, mo, d)) != (y as i64, mo, d) {
        return None;
    }
    Some(json!({ "publishAt": format!("{}T{}:00", &s[..10], &s[11..16]) }))
}

/// The posts of the answer by their local day, in the server's time order.
fn group_by_day(posts: &[Value], platform: &str) -> HashMap<Day, Vec<Value>> {
    let mut out: HashMap<Day, Vec<Value>> = HashMap::new();
    for p in posts.iter().filter(|p| platform.is_empty() || p["platform"].as_str() == Some(platform)) {
        if let Some((day, _, _)) = utc_minutes(&text(p, "publishAt")).and_then(to_local) {
            out.entry(day).or_default().push(p.clone());
        }
    }
    out
}

fn status_label(status: &str, cx: &App) -> SharedString {
    match status {
        "scheduled" => tx(cx, "SCHEDULED_2"),
        "uploading" => tx(cx, "POSTING"),
        "done" => tx(cx, "POSTED"),
        "error" => tx(cx, "ERROR_2"),
        "missed" => tx(cx, "OVERDUE_APP_WAS_OFF"),
        other => other.to_string().into(),
    }
}

fn icon(status: &str) -> &'static str {
    match status {
        "scheduled" => "⏰",
        "uploading" => "⇧",
        "done" => "✓",
        "error" => "✕",
        "missed" => "!",
        _ => "",
    }
}

/// `08:30` of a post on this machine's clock.
fn hhmm(p: &Value) -> String {
    show_local(&text(p, "publishAt")).get(11..16).unwrap_or_default().to_string()
}

// ----------------------------------------------------------------- page

/// The web page reads the month again every 10 s (CalendarPage.jsx:49); a page not drawn for longer stops (channels.rs).
const POLL: Duration = Duration::from_secs(10);
const HIDDEN: Duration = Duration::from_secs(12);

struct CalendarPage {
    visit: u64,
    /// the last time the page was drawn, and whether the clock runs
    seen: Option<Instant>,
    polling: bool,
    month: (i64, u32),
    picked: Option<Day>,
    posts: Vec<Value>,
    platform: &'static str,
    /// the post whose time box is open
    editing: Option<String>,
    /// a value for the time box, set where no window is at hand
    pending_when: Option<String>,
    busy: bool,
    msg: Option<(bool, String)>,
    when_in: Entity<InputState>,
    excel: Entity<super::excel::ExcelBar>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<CalendarPage>| {
        let (y, m, _) = today();
        let page = cx.weak_entity();
        let excel = super::excel::bar("posts", move |cx| page.update(cx, |p, cx| p.load(cx)).unwrap_or_default(), cx);
        CalendarPage {
            visit: 0,
            month: (y, m),
            // screenshots cannot click a day: `VT_SHOT=CAL_TITLE,day=2026-12-24` (kit::shot)
            picked: kit::shot("day").and_then(|s| {
                let mut p = s.split('-').map(str::parse::<i64>);
                Some((p.next()?.ok()?, p.next()?.ok()? as u32, p.next()?.ok()? as u32))
            }),
            posts: Vec::new(),
            seen: None,
            polling: false,
            platform: "",
            editing: None,
            pending_when: None,
            busy: false,
            msg: None,
            when_in: cx.new(|cx| InputState::new(window, cx).placeholder("2026-12-31 20:00")),
            excel,
        }
    })
    .into()
}

impl CalendarPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        let grid = month_grid(self.month.0, self.month.1);
        let (Some(first), Some(last)) = (grid.first().copied(), grid.last().copied()) else { return };
        request(cx, Method::Get, posts_path(first, last), |page, answer, _| match answer {
            Ok(list) => page.posts = list.as_array().cloned().unwrap_or_default(),
            Err(e) => page.msg = Some((false, e)),
        });
    }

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

    fn step(&mut self, n: i64, cx: &mut Context<Self>) {
        self.month = step_month(self.month.0, self.month.1, n);
        self.load(cx);
        cx.notify();
    }

    fn go_today(&mut self, cx: &mut Context<Self>) {
        let t = today();
        self.month = (t.0, t.1);
        self.picked = Some(t);
        self.editing = None;
        self.load(cx);
        cx.notify();
    }

    fn move_post(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(body) = move_body(&self.when_in.read(cx).value()) else {
            self.msg = Some((false, tx(cx, "CAL_ENTER_TIME").to_string()));
            cx.notify();
            return;
        };
        self.busy = true;
        self.msg = None;
        request(cx, Method::Post(body), format!("/api/calendar/posts/{}/move", encode(&id)), |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(_) => {
                    page.msg = Some((true, tx(cx, "CAL_MOVED").to_string()));
                    page.editing = None;
                    page.load(cx);
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
        cx.notify();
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

    fn grid_card(&self, by_day: &HashMap<Day, Vec<Value>>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, bg, accent, muted, picked_bg) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.muted);
        let now = today();
        let (y, m) = self.month;
        let heads = ["STATS_MON", "STATS_TUE", "STATS_WED", "STATS_THU", "STATS_FRI", "STATS_SAT", "STATS_SUN"]
            .map(|code| div().flex_1().min_w_0().text_xs().text_color(muted).child(tx(cx, code)));
        let grid = month_grid(y, m);
        let weeks: Vec<AnyElement> = grid
            .chunks(7)
            .map(|week| {
                let cells = week.iter().map(|&day| {
                    let list = by_day.get(&day).map(Vec::as_slice).unwrap_or(&[]);
                    let entries = list.iter().take(CAP).map(|p| {
                        div()
                            .text_xs()
                            .truncate()
                            .child(format!("{} {} {}{} {}", hhmm(p), mark(&text(p, "platform")), icon(&text(p, "status")), if risk_code(p).is_some() { " ⚠" } else { "" }, text(p, "title")))
                    });
                    let more = (list.len() > CAP).then(|| {
                        let n = (list.len() - CAP).to_string();
                        div().text_xs().text_color(muted).child(tx_with(cx, "CAL_MORE", &[n.as_str()]))
                    });
                    let out = day.1 != m;
                    div()
                        .id(SharedString::from(format!("cal-d-{}", day_text(day))))
                        .flex_1()
                        .min_w_0()
                        .min_h(px(84.))
                        .p_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .border_1()
                        .border_color(if day == now { accent } else { line })
                        .rounded_md()
                        .cursor_pointer()
                        .when(self.picked == Some(day), |d| d.bg(picked_bg))
                        .when(out, |d| d.text_color(muted))
                        .child(div().text_sm().child(day.2.to_string()))
                        .children(entries)
                        .children(more)
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.picked = Some(day);
                            page.editing = None;
                            page.msg = None;
                            cx.notify();
                        }))
                });
                div().flex().gap_1().children(cells).into_any_element()
            })
            .collect();
        let platforms = std::iter::once(("", tx(cx, "ALL_PLATFORMS")))
            .chain(PLATFORMS.iter().map(|(id, name)| (*id, SharedString::from(*name))))
            .map(|(id, name)| {
                Self::chip(SharedString::from(format!("cal-plat-{id}")), name, self.platform == id, cx).on_click(cx.listener(move |page, _, _, cx| {
                    page.platform = id;
                    cx.notify();
                }))
            });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(bg)
            .border_1()
            .border_color(line)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "CAL_TITLE")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(Button::new("cal-prev").label(tx(cx, "CAL_PREV")).on_click(cx.listener(|page, _, _, cx| page.step(-1, cx))))
                    .child(Button::new("cal-today").label(tx(cx, "CAL_TODAY")).on_click(cx.listener(|page, _, _, cx| page.go_today(cx))))
                    .child(Button::new("cal-next").label(tx(cx, "CAL_NEXT")).on_click(cx.listener(|page, _, _, cx| page.step(1, cx))))
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(format!("{m:02}/{y}"))),
            )
            .child(div().flex().flex_wrap().gap_2().children(platforms))
            .child(div().flex().gap_1().children(heads))
            .children(weeks)
            .child(self.excel.clone())
            .into_any_element()
    }

    fn day_card(&self, day: Day, by_day: &HashMap<Day, Vec<Value>>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, bg, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let list = by_day.get(&day).cloned().unwrap_or_default();
        let rows: Vec<AnyElement> = list
            .iter()
            .map(|p| {
                let id = text(p, "id").to_string();
                let status = text(p, "status");
                let link = text(p, "link").to_string();
                let editing = self.editing.as_deref() == Some(id.as_str());
                let head = format!("{} {} · {} {}", hhmm(p), platform_name(&text(p, "platform")), icon(&status), status_label(&status, cx));
                let mut actions = div().flex().flex_wrap().items_center().gap_2();
                if editing {
                    let save_id = id.clone();
                    actions = actions
                        .child(div().w(px(180.)).child(Input::new(&self.when_in).small().w_full()))
                        .child(Button::new("cal-save").primary().label(tx(cx, "SAVE")).disabled(self.busy).on_click(cx.listener(move |page, _, _, cx| page.move_post(save_id.clone(), cx))))
                        .child(Button::new("cal-cancel").label(tx(cx, "CANCEL")).on_click(cx.listener(|page, _, _, cx| {
                            page.editing = None;
                            cx.notify();
                        })));
                } else {
                    if &*status == "scheduled" {
                        let (edit_id, when) = (id.clone(), show_local(&text(p, "publishAt")));
                        actions = actions.child(Button::new(SharedString::from(format!("cal-edit-{id}"))).label(tx(cx, "CAL_CHANGE_TIME")).on_click(cx.listener(move |page, _, _, cx| {
                            page.editing = Some(edit_id.clone());
                            page.pending_when = Some(when.clone());
                            page.msg = None;
                            cx.notify();
                        })));
                    } else {
                        actions = actions.child(div().text_xs().text_color(muted).child(tx(cx, "CAL_CANNOT_MOVE")));
                    }
                    actions = actions.child(Button::new(SharedString::from(format!("cal-open-{id}"))).label(tx(cx, "CAL_OPEN_IN_SCHEDULE")).on_click(|_, _, cx| kit::goto("POSTING_SCHEDULE", cx)));
                }
                let risk = risk_code(p);
                if !link.is_empty() {
                    actions = actions.child(Button::new(SharedString::from(format!("cal-link-{id}"))).label(tx(cx, "OPEN_POST")).on_click(move |_, _, cx| cx.open_url(&link)));
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(div().text_sm().when(&*status == "error", |d| d.text_color(danger)).child(head))
                    .child(div().text_sm().child(text(p, "title")))
                    .when_some(risk, |d, code| {
                        d.child(div().flex().flex_wrap().items_center().gap_2().child(div().text_sm().text_color(danger).child(tx(cx, code))).child(
                            Button::new(SharedString::from(format!("cal-reconnect-{id}"))).small().label(tx(cx, "CONNECT_ACCOUNT")).on_click(|_, _, cx| kit::goto("CONNECT_ACCOUNT", cx)),
                        ))
                    })
                    .child(actions)
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(bg)
            .border_1()
            .border_color(line)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(day_text(day)))
            .when(rows.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "CAL_NO_POSTS_DAY"))))
            .children(rows)
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().text_color(if ok { accent } else { danger }).child(m)))
            .into_any_element()
    }
}

impl Render for CalendarPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        if kit::shown_again(&mut self.visit, cx) {
            self.load(cx);
        }
        self.start_polling(cx);
        if let Some(when) = self.pending_when.take() {
            self.when_in.update(cx, |s, cx| s.set_value(when, window, cx));
        }
        let by_day = group_by_day(&self.posts, self.platform);
        let grid = self.grid_card(&by_day, cx);
        let day = self.picked.map(|d| self.day_card(d, &by_day, cx));
        let theme = cx.theme();
        let (accent, danger) = (theme.primary, theme.danger);
        // without a picked day the message has no card of its own (JSX: `!picked && <Msg>`)
        let loose = self.picked.is_none().then(|| self.msg.clone()).flatten().map(|(ok, m)| div().text_sm().text_color(if ok { accent } else { danger }).child(m));
        div().flex().flex_col().gap_4().pb_6().child(grid).children(day).children(loose)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_grid_runs_monday_to_sunday_in_whole_weeks() {
        let dec = month_grid(2026, 12); // 1 December 2026 is a Tuesday, the 31st a Thursday
        assert_eq!(dec.first(), Some(&(2026, 11, 30)));
        assert_eq!(dec.last(), Some(&(2027, 1, 3)));
        assert_eq!(dec.len(), 35);
        let june = month_grid(2026, 6); // starts on a Monday: no day of May
        assert_eq!(june[0], (2026, 6, 1));
        assert_eq!(june.len() % 7, 0);
        assert_eq!(month_grid(2024, 2).iter().filter(|d| d.1 == 2).count(), 29, "leap February");
        assert!(month_grid(2026, 1).chunks(7).all(|w| weekday_mon(days_from_civil(w[0].0, w[0].1, w[0].2)) == 0));
    }

    #[test]
    fn months_step_across_years() {
        assert_eq!(step_month(2026, 12, 1), (2027, 1));
        assert_eq!(step_month(2026, 1, -1), (2025, 12));
        assert_eq!(step_month(2026, 5, 0), (2026, 5));
    }

    #[test]
    fn instants_with_an_offset_become_utc_minutes() {
        let a = utc_minutes("2026-12-21T08:30:00+07:00").unwrap();
        assert_eq!(utc_minutes("2026-12-21T01:30:00Z"), Some(a));
        assert_eq!(utc_minutes("2026-12-21T01:30:00.1234567+00:00"), Some(a));
        assert_eq!(utc_minutes("2026-12-21T08:30:00"), None, "no offset");
        assert_eq!(utc_minutes("21 giờ 30"), None);
    }

    #[test]
    fn the_move_body_takes_a_real_local_time_only() {
        assert_eq!(move_body("2026-12-31 20:05"), Some(json!({ "publishAt": "2026-12-31T20:05:00" })));
        assert_eq!(move_body(" 2026-12-31T20:05 "), Some(json!({ "publishAt": "2026-12-31T20:05:00" })));
        assert_eq!(move_body("2026-02-31 10:00"), None, "31 February");
        assert_eq!(move_body("2026-12-31 24:00"), None);
        assert_eq!(move_body("2026-12-31"), None);
        assert_eq!(move_body("31 giờ 12 phút ab"), None);
    }

    #[test]
    fn the_range_ends_the_day_after_the_grid() {
        let path = posts_path((2026, 11, 30), (2027, 1, 3));
        assert_eq!(path, "/api/calendar/posts?from=2026-11-30T00%3A00%3A00&to=2027-01-04T00%3A00%3A00");
    }

    #[test]
    fn platforms_keep_their_labels_and_marks() {
        assert_eq!(platform_name("facebook"), "Facebook Page");
        assert_eq!(platform_name("tiktok"), "tiktok");
        assert_eq!(mark("threads"), "TH");
    }
}
