//! The top bar of the web frame (frontend/src/shell/TopBar.jsx): fold the column, where you are, the Ctrl K search over the
//! pages (CommandPalette.jsx), the job pill with its panel (JobPill.jsx), light / dark. Left out: the chat button and the
//! palette's commands (only pages are found).
use std::collections::HashSet;
use std::time::Duration;

use gpui::{div, img, prelude::*, px, AnyElement, Context, Entity, FontWeight, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Escape, Input, InputEvent, InputState, MoveDown, MoveUp},
    ActiveTheme, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, from_server, request, tx, tx_with, Method};
use crate::menu::{self, hex, icon};
use crate::{theme, Shell};

const SUN: &str = "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4";
const MOON: &str = "M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z";
const CHEV: &str = "M9 6l6 6-6 6";
const FIND: &str = "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4";

gpui::actions!(shell, [OpenPalette]);

/// The open Ctrl K palette: what is typed, and the highlighted row.
pub(crate) struct Palette {
    input: Entity<InputState>,
    at: usize,
    _sub: Subscription,
}

/// Lower case without Vietnamese marks: "giong" finds "giọng" (CommandPalette.jsx `plain`).
pub(crate) fn plain(s: &str) -> String {
    const FROM: [(&str, char); 7] = [
        ("àáảãạăằắẳẵặâầấẩẫậ", 'a'),
        ("èéẻẽẹêềếểễệ", 'e'),
        ("ìíỉĩị", 'i'),
        ("òóỏõọôồốổỗộơờớởỡợ", 'o'),
        ("ùúủũụưừứửữự", 'u'),
        ("ỳýỷỹỵ", 'y'),
        ("đ", 'd'),
    ];
    s.to_lowercase().chars().map(|c| FROM.iter().find(|(set, _)| set.contains(c)).map_or(c, |(_, to)| *to)).collect()
}

/// The rows the palette shows for what is typed: (name, group) pairs searched by both, at most 5 before typing, 8 after.
pub(crate) fn find(query: &str, items: &[(String, String)]) -> Vec<usize> {
    let want = plain(query.trim());
    let limit = if want.is_empty() { 5 } else { 8 };
    items.iter().enumerate().filter(|(_, (name, group))| plain(&format!("{name} {group}")).contains(&want)).map(|(i, _)| i).take(limit).collect()
}

/// What the pill says (JobPill.jsx `duty`).
#[derive(Debug, PartialEq)]
pub(crate) enum Duty<'a> {
    /// The running job, or the oldest waiting one, and how many wait behind it.
    Run(&'a Value, usize),
    /// Nothing runs; the newest job seen running from this window ended in an error.
    Stopped(&'a Value),
    Done(&'a Value),
    Idle,
    None,
}

pub(crate) fn live(job: &Value) -> bool {
    job["status"] == "running" || job["status"] == "queued"
}

/// The list is newest first, as `GET /api/jobs` sends it; `seen` holds the jobs that were live while this window was open.
pub(crate) fn duty<'a>(list: &'a [Value], seen: &HashSet<String>) -> Duty<'a> {
    let mut waiting: Vec<&Value> = list.iter().filter(|j| j["status"] == "queued").rev().collect();
    let run = match list.iter().find(|j| j["status"] == "running") {
        Some(r) => Some(r),
        None => (!waiting.is_empty()).then(|| waiting.remove(0)),
    };
    if let Some(run) = run {
        return Duty::Run(run, waiting.len());
    }
    match list.iter().find(|j| j["id"].as_str().is_some_and(|id| seen.contains(id))) {
        Some(j) if j["status"] == "error" => Duty::Stopped(j),
        Some(j) => Duty::Done(j),
        None if list.is_empty() => Duty::None,
        None => Duty::Idle,
    }
}

/// The percent shown on the pill, whole.
pub(crate) fn percent(job: &Value) -> Option<i64> {
    job["percent"].as_f64().map(|p| p.round() as i64)
}

impl Shell {
    /// `GET /api/jobs` every 3 s while something runs, every 15 s when idle (JobPill.jsx `useJobs`).
    pub(crate) fn watch_jobs(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            let busy = this.update(cx, |shell, cx| {
                kit::poll(cx, "/api/jobs", |shell, answer, _| {
                    if let Ok(list) = answer {
                        let list = list.as_array().cloned().unwrap_or_default();
                        shell.seen_jobs.extend(list.iter().filter(|j| live(j)).filter_map(|j| j["id"].as_str().map(str::to_string)));
                        shell.jobs = list;
                    }
                });
                shell.jobs.iter().any(live)
            });
            let Ok(busy) = busy else { break };
            cx.background_executor().timer(Duration::from_secs(if busy { 3 } else { 15 })).await;
        })
        .detach();
    }

    /// A job runs or waits: the rail marks Home, where the jobs are, when another parent is open.
    pub(crate) fn busy(&self) -> bool {
        matches!(duty(&self.jobs, &self.seen_jobs), Duty::Run(..))
    }

    pub(crate) fn top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, text, accent, danger, hover, panel) = (theme.border, theme.muted_foreground, theme.foreground, theme.primary, theme.danger, theme.muted, theme.secondary);
        let code = self.pages[self.page].0;
        // where you are, when the column that says it is folded away (TopBar.jsx `.crumb`)
        let crumb = self.mini.then(|| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_sm()
                .text_color(muted)
                .children(menu::parent_of(code).map(|p| tx(cx, p.1)))
                .child(img(icon(CHEV, hex(muted))).size(px(14.)))
                .child(div().text_color(text).font_weight(FontWeight::SEMIBOLD).child(tx(cx, menu::label(code))))
        });

        let d = duty(&self.jobs, &self.seen_jobs);
        let (lamp, main, sub, waiting) = match &d {
            Duty::Run(job, waiting) => {
                let step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), job["step"].as_str().unwrap_or_default());
                match percent(job) {
                    Some(p) => (accent, format!("{p}%").into(), Some(step), *waiting),
                    None => (accent, step, None, *waiting),
                }
            }
            Duty::Stopped(_) => (danger, tx(cx, "DUTY_STOPPED"), None, 0),
            Duty::Done(_) => (gpui::rgb(0x2e9e5b).into(), tx(cx, "DUTY_DONE"), None, 0),
            Duty::Idle => (muted, tx(cx, "DUTY_IDLE"), None, 0),
            Duty::None => (muted, tx(cx, "DUTY_NONE"), None, 0),
        };
        let bar = match &d {
            Duty::Run(job, _) => Some(
                div()
                    .w(px(56.))
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(line)
                    .child(div().h_full().rounded(px(2.)).bg(accent).w(px(56. * percent(job).unwrap_or(0).clamp(0, 100) as f32 / 100.))),
            ),
            _ => None,
        };
        let pill = div()
            .id("duty")
            .flex()
            .items_center()
            .gap_2()
            .h(px(34.))
            .px_3()
            .rounded_full()
            .border_1()
            .border_color(line)
            .bg(panel)
            .text_sm()
            .cursor_pointer()
            .hover(|s| s.bg(hover))
            .child(img(crate::welcome::mascot()).size(px(24.)))
            .child(div().size(px(8.)).rounded_full().bg(lamp))
            .child(div().font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(main))
            .children(sub.map(|s| div().max_w(px(180.)).truncate().text_color(muted).child(s)))
            .children(bar)
            .when(waiting > 0, |p| p.child(div().text_xs().text_color(muted).child(tx_with(cx, "DUTY_WAITING_N", &[&waiting.to_string()]))))
            .on_click(cx.listener(|shell, _, _, cx| {
                shell.panel = !shell.panel;
                shell.panel_error = None;
                cx.notify();
            }));

        // the search box of the web bar: a button that opens the palette
        let search = div()
            .id("find")
            .flex()
            .items_center()
            .gap_2()
            .h(px(34.))
            .px_3()
            .min_w(px(200.))
            .rounded(px(10.))
            .border_1()
            .border_color(line)
            .text_sm()
            .text_color(muted)
            .cursor_pointer()
            .hover(|s| s.bg(hover))
            .child(img(icon(FIND, hex(muted))).size(px(16.)))
            .child(div().flex_1().whitespace_nowrap().child(tx(cx, "FIND_PAGES_COMMANDS")))
            .child(div().px_1().rounded(px(4.)).border_1().border_color(line).text_xs().child("Ctrl K"))
            .on_click(cx.listener(|shell, _, window, cx| shell.open_palette(window, cx)));

        // the light / dark switch, only while one of the two is in use (Shell.jsx `useLook`)
        let look = theme::light_or_dark(cx).map(|dark| {
            div()
                .id("look")
                .flex()
                .items_center()
                .justify_center()
                .size(px(34.))
                .flex_none()
                .rounded(px(10.))
                .cursor_pointer()
                .hover(|s| s.bg(hover))
                .child(img(icon(if dark { SUN } else { MOON }, hex(muted))).size(px(18.)))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let want = if dark { "light" } else { "dark" };
                    theme::apply(want, cx);
                    request(cx, Method::Put(json!({ "values": { "vt-theme": want } })), "/api/prefs", |_, _, _| {});
                }))
        });

        div()
            .flex()
            .items_center()
            .gap_3()
            .h(px(56.))
            .flex_none()
            .px_4()
            .border_b_1()
            .border_color(line)
            .child(self.fold_button(cx))
            .children(crumb)
            .child(div().flex_1())
            .child(search)
            .child(pill)
            .children(look)
    }
}

impl Shell {
    /// The pages the palette can open, in menu order: (page position, name, parent name).
    fn palette_pages(&self, cx: &gpui::App) -> Vec<(usize, String, String)> {
        menu::PARENTS
            .iter()
            .flat_map(|p| p.4.iter().flat_map(|g| g.1.iter()).map(move |c| (p, c)))
            .filter_map(|(p, code)| self.shown(code, cx).map(|i| (i, tx(cx, menu::label(code)).to_string(), tx(cx, p.1).to_string())))
            .collect()
    }

    /// The rows for what is typed now: (page position, name, parent name).
    fn palette_found(&self, cx: &gpui::App) -> Vec<(usize, String, String)> {
        let Some(p) = &self.palette else { return Vec::new() };
        let pages = self.palette_pages(cx);
        let pairs: Vec<(String, String)> = pages.iter().map(|(_, n, g)| (n.clone(), g.clone())).collect();
        let query = p.input.read(cx).value().to_string();
        find(&query, &pairs).into_iter().map(|i| pages[i].clone()).collect()
    }

    pub(crate) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            return;
        }
        self.panel = false;
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "FIND_PAGES_COMMANDS")));
        let _sub = cx.subscribe_in(&input, window, |shell: &mut Shell, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                if let Some(p) = shell.palette.as_mut() {
                    p.at = 0;
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => shell.palette_open_row(None, window, cx),
            _ => {}
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        self.palette = Some(Palette { input, at: 0, _sub });
        cx.notify();
    }

    pub(crate) fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Opens the highlighted row (or the one clicked) and closes the palette; nothing when no page matches.
    fn palette_open_row(&mut self, row: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.palette_found(cx);
        let at = row.or(self.palette.as_ref().map(|p| p.at)).unwrap_or(0).min(found.len().saturating_sub(1));
        if let Some((page, _, _)) = found.get(at) {
            self.page = *page;
            self.close_palette(window, cx);
        }
    }

    fn palette_move(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.palette_found(cx).len() as isize;
        if let (Some(p), true) = (self.palette.as_mut(), n > 0) {
            p.at = ((p.at as isize + by).rem_euclid(n)) as usize;
            cx.notify();
        }
    }

    /// The palette over the window (CommandPalette.jsx): the box, the found pages, the keys.
    pub(crate) fn palette_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette.as_ref()?;
        let theme = cx.theme();
        let (line, muted, accent, panel, sel) = (theme.border, theme.muted_foreground, theme.primary, theme.background, theme.muted);
        let found = self.palette_found(cx);
        let at = p.at.min(found.len().saturating_sub(1));
        let query = p.input.read(cx).value().to_string();
        let mut rows: Vec<AnyElement> = Vec::new();
        if found.is_empty() {
            rows.push(div().px_3().py_2().text_sm().text_color(muted).child(tx_with(cx, "NOTHING_MATCHES", &[&query])).into_any_element());
        } else {
            rows.push(div().px_3().pt_2().pb_1().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(tx(cx, "PALETTE_PAGES")).into_any_element());
        }
        for (i, (_, name, group)) in found.iter().enumerate() {
            let on = i == at;
            rows.push(
                div()
                    .id(SharedString::from(format!("pal-{i}")))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(sel).text_color(accent))
                    .hover(|d| d.bg(sel))
                    .child(div().flex_1().truncate().child(name.clone()))
                    .child(div().text_xs().text_color(muted).child(group.clone()))
                    .on_click(cx.listener(move |shell, _, window, cx| shell.palette_open_row(Some(i), window, cx)))
                    .into_any_element(),
            );
        }
        let key = |k: &str, what: SharedString| div().flex().items_center().gap_1().child(div().px_1().rounded(px(4.)).border_1().border_color(line).child(k.to_string())).child(what);
        let foot = div()
            .flex()
            .gap_4()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(line)
            .text_xs()
            .text_color(muted)
            .child(key("↑ ↓", tx(cx, "PALETTE_PICK")))
            .child(key("Enter", tx(cx, "PALETTE_OPEN")))
            .child(key("Esc", tx(cx, "PALETTE_CLOSE")));
        let boxed = div()
            .id("palette")
            .occlude()
            .flex()
            .flex_col()
            .w(px(560.))
            .max_w_full()
            .rounded(px(12.))
            .border_1()
            .border_color(line)
            .bg(panel)
            .shadow_lg()
            .capture_action(cx.listener(|shell, _: &MoveUp, _, cx| {
                shell.palette_move(-1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|shell, _: &MoveDown, _, cx| {
                shell.palette_move(1, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|shell, _: &Escape, window, cx| {
                shell.close_palette(window, cx);
                cx.stop_propagation();
            }))
            .child(div().p_2().border_b_1().border_color(line).child(Input::new(&p.input).w_full()))
            .child(div().flex().flex_col().p_2().children(rows))
            .child(foot);
        Some(
            div()
                .id("pal-scrim")
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .pt(px(72.))
                .bg(gpui::rgba(0x0000004d))
                .occlude()
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(|shell, _, window, cx| shell.close_palette(window, cx)))
                .child(div().on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(boxed))
                .into_any_element(),
        )
    }

    /// Cancels or unqueues a job with the route the jobs page uses, then reads the list again.
    fn cancel_job(&mut self, id: String, cx: &mut Context<Self>) {
        self.panel_error = None;
        request(cx, Method::Delete, kit::cancel_path(&id), |shell, answer, cx| {
            if let Err(e) = answer {
                shell.panel_error = Some(e);
            }
            kit::poll(cx, "/api/jobs", |shell, answer, _| {
                if let Ok(list) = answer {
                    shell.jobs = list.as_array().cloned().unwrap_or_default();
                }
            });
        });
    }

    /// The panel under the pill (JobPill.jsx): what Neko does, the running job with its step, percent and Cancel, the queue.
    pub(crate) fn panel_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.panel {
            return None;
        }
        let theme = cx.theme();
        let (line, muted, accent, danger, bg) = (theme.border, theme.muted_foreground, theme.primary, theme.danger, theme.background);
        let name_of = |j: &Value| j["stem"].as_str().filter(|s| !s.is_empty()).or(j["id"].as_str()).unwrap_or_default().to_string();
        let waiting: Vec<&Value> = self.jobs.iter().filter(|j| j["status"] == "queued").rev().collect();
        let d = duty(&self.jobs, &self.seen_jobs);
        let (title, hint): (SharedString, SharedString) = match &d {
            Duty::Run(job, _) => {
                let step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), job["step"].as_str().unwrap_or_default());
                let title = match percent(job) {
                    Some(p) if !step.is_empty() => format!("{step}, {p}%").into(),
                    Some(p) => format!("{p}%").into(),
                    None => step,
                };
                (title, name_of(job).into())
            }
            Duty::Stopped(job) => {
                let err = from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), job["error"].as_str().unwrap_or_default());
                (tx(cx, "DUTY_STOPPED"), format!("{}: {err}", name_of(job)).into())
            }
            Duty::Done(job) => (tx(cx, "DUTY_DONE_TITLE"), tx_with(cx, "DUTY_DONE_HINT", &[&name_of(job)])),
            Duty::Idle => (tx(cx, "DUTY_IDLE"), tx(cx, "QUEUE_EMPTY")),
            Duty::None => (tx(cx, "DUTY_NONE_TITLE"), tx(cx, "DUTY_NONE_HINT")),
        };
        let run = match &d {
            Duty::Run(job, _) => Some(*job),
            _ => None,
        };
        // the running job, unless the pill shows the oldest waiting one (then it heads the queue below too)
        let queue: Vec<&Value> = waiting.into_iter().filter(|j| run.is_none_or(|r| r["id"] != j["id"])).collect();
        let run_row = run.map(|job| {
            let id = job["id"].as_str().unwrap_or_default().to_string();
            let pct = percent(job).unwrap_or(0).clamp(0, 100) as f32;
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().flex_1().h(px(6.)).rounded(px(3.)).bg(line).child(div().h_full().rounded(px(3.)).bg(accent).w(gpui::relative(pct / 100.))))
                .child(Button::new("duty-cancel").danger().small().label(tx(cx, "CANCEL")).on_click(cx.listener(move |shell, _, _, cx| shell.cancel_job(id.clone(), cx))))
        });
        let queue_rows: Vec<AnyElement> = queue
            .iter()
            .enumerate()
            .map(|(i, j)| {
                let id = j["id"].as_str().unwrap_or_default().to_string();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(div().flex_1().min_w_0().truncate().child(name_of(j)))
                    .child(div().text_xs().text_color(muted).child(tx_with(cx, "QUEUE_NTH", &[&(i + 1).to_string()])))
                    .child(Button::new(SharedString::from(format!("unq-{id}"))).ghost().small().label(tx(cx, "UNQUEUE")).on_click(cx.listener(move |shell, _, _, cx| shell.cancel_job(id.clone(), cx))))
                    .into_any_element()
            })
            .collect();
        let queue_view = (!queue_rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .pt_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tx(cx, "WAITING"))
                        .child(div().font_weight(FontWeight::NORMAL).text_color(muted).child(tx_with(cx, "QUEUE_N_IN_TURN", &[&queue_rows.len().to_string()]))),
                )
                .children(queue_rows)
        });
        let history = self.shown("HISTORY", cx).map(|_| {
            let words = format!("{} {}", tx(cx, "OPEN"), tx(cx, menu::label("HISTORY")));
            div().flex().pt_2().border_t_1().border_color(line).child(Button::new("duty-history").ghost().small().label(words).on_click(cx.listener(|shell, _, _, cx| {
                shell.panel = false;
                kit::goto("HISTORY", cx);
            })))
        });
        let boxed = div()
            .id("duty-panel")
            .occlude()
            .absolute()
            .top(px(54.))
            .right(px(64.))
            .w(px(360.))
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded(px(12.))
            .border_1()
            .border_color(line)
            .bg(bg)
            .shadow_lg()
            .text_sm()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(img(crate::welcome::mascot()).size(px(48.)))
                    .child(div().flex_1().min_w_0().flex().flex_col().child(div().font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_color(muted).child(hint))),
            )
            .children(run_row)
            .children(queue_view)
            .when(run.is_none() && queue.is_empty() && matches!(d, Duty::None), |d| d.child(div().text_color(muted).child(tx(cx, "QUEUE_EMPTY"))))
            .children(self.panel_error.clone().map(|e| div().text_color(danger).child(e)))
            .children(history);
        Some(
            div()
                .id("duty-scrim")
                .absolute()
                .inset_0()
                .occlude() // a press outside only closes the panel; on the pill it does not open it again
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(|shell, _, _, cx| {
                    shell.panel = false;
                    cx.notify();
                }))
                .child(boxed)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_pill_follows_the_running_job_then_the_oldest_waiting() {
        let list = vec![
            json!({ "id": "c", "status": "queued" }),
            json!({ "id": "b", "status": "running", "percent": 41.6 }),
            json!({ "id": "a", "status": "queued" }),
        ];
        let Duty::Run(job, waiting) = duty(&list, &seen(&[])) else { panic!() };
        assert_eq!((job["id"].as_str(), waiting, percent(job)), (Some("b"), 2, Some(42)));
        let queued = vec![json!({ "id": "new", "status": "queued" }), json!({ "id": "old", "status": "queued" })];
        let Duty::Run(job, waiting) = duty(&queued, &seen(&[])) else { panic!() };
        assert_eq!((job["id"].as_str(), waiting), (Some("old"), 1), "the queue runs oldest first");
    }

    #[test]
    fn the_palette_finds_pages_without_marks() {
        let items: Vec<(String, String)> = [("Tạo giọng", "Giọng"), ("Đọc kịch bản", "Giọng"), ("Video", "Dịch"), ("Dịch ảnh", "Dịch"), ("Công việc", "Trang chủ"), ("Tổng quan", "Trang chủ")]
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(plain("Đọc GIỌNG"), "doc giong");
        assert_eq!(find("giong", &items), [0, 1], "\"giong\" finds \"giọng\", in the name or the group");
        assert_eq!(find("  anh ", &items), [3]);
        assert_eq!(find("", &items).len(), 5, "five before typing");
        assert!(find("zzz", &items).is_empty());
    }

    #[test]
    fn the_pill_says_how_the_watched_job_ended() {
        let list = vec![json!({ "id": "b", "status": "error" }), json!({ "id": "a", "status": "done" })];
        assert_eq!(duty(&list, &seen(&["b"])), Duty::Stopped(&list[0]));
        assert_eq!(duty(&list, &seen(&["a"])), Duty::Done(&list[1]));
        assert_eq!(duty(&list, &seen(&[])), Duty::Idle, "jobs that ended before this window opened");
        assert_eq!(duty(&[], &seen(&[])), Duty::None);
    }
}
