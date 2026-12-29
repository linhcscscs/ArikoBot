//! Data collection page (mirroring frontend/src/modules/share/CrawlPage.jsx): a list of links in, a job
//! with progress/cancel in the middle, and a table of what was read plus CSV/JSON downloads out
//! (`docs/specs/gpui-15.md`). The AI block reuses the provider/model/URL/key of the general settings, as
//! the web does. "→ Bài mới" has no shared draft in the native window (GPUI-15 §4, like the affiliate
//! page's ATTACH): the row becomes draft text on the clipboard and the window jumps to the posting
//! schedule, where you paste it.
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    progress::Progress,
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use super::comic::{parse_common, Common};
use super::source::{clean_skills, BUILTIN_SKILLS, UserSkill};
use crate::kit::{self, encode, file_label, from_server, request, text, tx, tx_with, Method};

/// Polling gives up after this many failed answers in a row (script.rs).
const POLL_FAILS: u32 = 5;

/// The server's `Crawler.MaxPagesLimit` — the same ceiling the client checks before sending.
const MAX_URLS: usize = 100;

/// The AI request the web caps (`instruction.length > 10000`).
const MAX_INSTRUCTION: usize = 10000;

// ----------------------------------------------------------------- pure helpers

/// The urls textarea → the list the body carries: trimmed lines, empties out (the server distincts).
fn url_list(raw: &str) -> Vec<String> {
    raw.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
}

/// `+v.max || 20`: anything that is not a nonzero number falls back to twenty.
fn max_pages(raw: &str) -> i64 {
    let n: f64 = raw.trim().parse().unwrap_or(f64::NAN);
    if n.is_finite() && n != 0.0 {
        n.trunc() as i64
    } else {
        20
    }
}

/// `[skill, ask.trim()].filter(Boolean).join('\n\n')` of the web `run()`.
fn join_instruction(skill: &str, ask: &str) -> String {
    [skill.to_string(), ask.trim().to_string()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// The chip the picker shows: `None` (untouched) keeps the saved default, `Some("")` is NO_SKILL.
fn selected_skill(skill: &Option<String>, default: &str) -> String {
    skill.clone().unwrap_or_else(|| default.to_string())
}

/// A builtin skill's instruction code (`skillText` for `b-*` ids).
fn builtin_text_code(id: &str) -> Option<&'static str> {
    BUILTIN_SKILLS.iter().find(|&&(bid, _, _, _)| bid == id).map(|&(_, _, _, code)| code)
}

/// A builtin skill's chip label code (`skillLabel` for `b-*` ids).
fn builtin_name_code(id: &str) -> Option<&'static str> {
    BUILTIN_SKILLS.iter().find(|&&(bid, _, _, _)| bid == id).map(|&(_, _, name, _)| name)
}

/// The three builtin crawl skills, in the web's order.
fn builtin_crawl_skills() -> Vec<&'static (&'static str, &'static str, &'static str, &'static str)> {
    BUILTIN_SKILLS.iter().filter(|&&(_, role, _, _)| role == "crawl").collect()
}

/// `vt-skills` out of `GET /api/prefs`: the saved default crawl skill and the user's own crawl skills
/// (`clean_skills` of source.rs already drops the malformed ones).
#[derive(Clone, Debug, Default, PartialEq)]
struct Skills {
    def_crawl: String,
    mine: Vec<UserSkill>,
}

fn parse_crawl_skills(prefs: &Value) -> Skills {
    let raw = prefs["values"]["vt-skills"].as_str().unwrap_or("{}");
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Skills::default();
    };
    Skills {
        def_crawl: val["def"]["crawl"].as_str().unwrap_or_default().to_string(),
        mine: clean_skills(&val["mine"]).into_iter().filter(|s| s.role == "crawl").collect(),
    }
}

/// `POST /api/crawl` body (`CrawlRequest`/`CrawlAi` records), camelCase; `ai` is null when unticked.
fn crawl_body(urls: &[String], follow: bool, max: i64, ai: Option<Value>) -> Value {
    json!({ "urls": urls, "follow": follow, "maxPages": max, "ai": ai.unwrap_or(Value::Null) })
}

fn ai_body(provider: &str, model: &str, url: &str, key: &str, instruction: &str) -> Value {
    json!({ "provider": provider, "model": model, "url": url, "key": key, "instruction": instruction })
}

/// The draft "→ Bài mới" hands over (the `toPost` formula, JSX:32-34): the title without `<`/`>` cut to
/// 100, then the AI text or the description plus a price line cut to 5000, then the page address.
fn draft_text(title: &str, ai: &str, description: &str, price: &str, url: &str, price_label: &str) -> String {
    let clean_title: String = title.replace(['<', '>'], "").chars().take(100).collect();
    let main = if ai.is_empty() { description } else { ai };
    let mut parts: Vec<String> = Vec::new();
    if !main.is_empty() {
        parts.push(main.to_string());
    }
    if !price.is_empty() {
        parts.push(format!("{price_label} {price}"));
    }
    let description: String = parts.join("\n").chars().take(5000).collect();
    format!("{clean_title}\n\n{description}\n\n{url}")
}

struct CrawlPage {
    ask_cut: bool,
    urls: String,
    follow: bool,
    max: String,
    ai: bool,
    skill: Option<String>,
    ask: String,
    common: Common,
    skills: Skills,
    rows: Option<Vec<Value>>,
    /// a small note under the collect button (the clipboard copy of "→ Bài mới")
    note: Option<(bool, String)>,
    urls_in: Entity<TextareaState>,
    max_in: Entity<InputState>,
    ask_in: Entity<TextareaState>,
    _subs: Vec<Subscription>,
    sending: bool,
    job: Option<Value>,
    poll_token: u64,
    poll_fails: u32,
    error: Option<String>,
    /// the visit (kit::shown_again) the preferences were read for
    visit: u64,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<CrawlPage>| {
        let urls_in = cx.new(|cx| TextareaState::new(window, cx).placeholder("https://…"));
        let max_in = cx.new(|cx| InputState::new(window, cx).default_value("20"));
        let ask_in = cx.new(|cx| TextareaState::new(window, cx).placeholder(tx(cx, "WRITE_3_SENTENCE_SALES_CAPTION_VIETNAMESE")));
        let subs = vec![
            cx.subscribe(&urls_in, |page: &mut CrawlPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.urls = input.read(cx).value().to_string();
                    page.error = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&max_in, |page: &mut CrawlPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.max = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&ask_in, |page: &mut CrawlPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), 2000);
                    page.ask = kept;
                    page.ask_cut |= was_cut; // the box must not keep showing what is not sent
                    cx.notify();
                }
            }),
        ];
        CrawlPage {
            ask_cut: false,
            urls: String::new(),
            follow: false,
            max: "20".into(),
            ai: false,
            skill: None,
            ask: String::new(),
            common: Common::default(),
            skills: Skills::default(),
            rows: None,
            note: None,
            urls_in,
            max_in,
            ask_in,
            _subs: subs,
            sending: false,
            job: None,
            poll_token: 0,
            poll_fails: 0,
            error: None,
            visit: 0,
        }
    })
    .into()
}

pub(super) fn job_step_summary(job: &Value, cx: &App) -> String {
    let step = from_server(
        cx,
        job["stepCode"].as_str(),
        job["stepArgs"].as_array().map(Vec::as_slice),
        job["step"].as_str().unwrap_or_default(),
    );
    let pct = job["percent"].as_f64();
    let step_secs = job["stepSeconds"].as_f64().unwrap_or(0.0);
    let mut parts = Vec::new();
    if !step.is_empty() {
        parts.push(step.to_string());
    }
    if let Some(p) = pct {
        parts.push(format!("{}%", p.round() as i64));
        if p >= 5.0 && p < 100.0 && step_secs > 0.0 {
            let left = step_secs * (100.0 - p) / p;
            let eta = if left < 60.0 {
                let s = left.round().max(1.0) as u64;
                tx_with(cx, "ABOUT_SECONDS_LEFT", &[&s.to_string()])
            } else {
                let m = (left / 60.0).round().max(1.0) as u64;
                tx_with(cx, "ABOUT_MINUTES_LEFT", &[&m.to_string()])
            };
            parts.push(eta.to_string());
        }
    }
    if parts.is_empty() {
        match text(job, "status").as_ref() {
            "queued" => tx(cx, "WAITING").to_string(),
            "running" => tx(cx, "RUNNING").to_string(),
            "done" => tx(cx, "DONE_2").to_string(),
            "error" => tx(cx, "ERROR_2").to_string(),
            other => other.to_string(),
        }
    } else {
        parts.join(" · ")
    }
}

pub(super) fn job_error_text(job: &Value, cx: &App) -> Option<String> {
    let msg = from_server(
        cx,
        job["errorCode"].as_str(),
        job["errorArgs"].as_array().map(Vec::as_slice),
        job["error"].as_str().unwrap_or_default(),
    );
    (!msg.is_empty()).then(|| msg.to_string())
}

impl CrawlPage {
    fn start_init(&mut self, cx: &mut Context<Self>) {
        // read on every visit: the AI settings of the general tab and the saved skills may have changed meanwhile
        request(cx, Method::Get, "/api/prefs", |page, answer, _| {
            let Ok(prefs) = answer else { return };
            page.common = parse_common(&prefs);
            page.skills = parse_crawl_skills(&prefs);
        });
    }

    fn skill_text(&self, id: &str, cx: &App) -> String {
        if id.is_empty() {
            return String::new();
        }
        if let Some(code) = builtin_text_code(id) {
            return tx(cx, code).to_string();
        }
        self.skills.mine.iter().find(|s| s.id == id).map(|s| s.text.clone()).unwrap_or_default()
    }

    fn skill_label(&self, id: &str, cx: &App) -> SharedString {
        if id.is_empty() {
            return tx(cx, "NO_SKILL");
        }
        if let Some(code) = builtin_name_code(id) {
            return tx(cx, code);
        }
        self.skills
            .mine
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.name.clone().into())
            .unwrap_or_else(|| id.to_string().into())
    }

    fn job_live(&self) -> bool {
        self.job
            .as_ref()
            .map(|j| matches!(text(j, "status").as_ref(), "queued" | "running"))
            .unwrap_or(false)
    }

    fn busy(&self) -> bool {
        self.sending || self.job_live()
    }

    fn apply_job(&mut self, job: Value, cx: &mut Context<Self>) {
        let status = text(&job, "status");
        if status == "error" {
            self.error = job_error_text(&job, cx).or_else(|| Some(tx(cx, "ERROR_2").to_string()));
        } else {
            self.error = None;
        }
        self.job = Some(job);
    }

    /// The web `run()` (JSX:17-30), with its client-side checks kept in the same order.
    fn run(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.note = None;
        let urls = url_list(&self.urls);
        if urls.is_empty() || urls.len() > MAX_URLS {
            self.error = Some(tx_with(cx, "ENTER_1_LINKS_ONE_HTTP_S", &["100"]).to_string());
            cx.notify();
            return;
        }
        let ai = if self.ai {
            if self.common.refine.is_empty() {
                self.error = Some(tx(cx, "CHOOSE_AI_PROVIDER_GENERAL_SETTINGS_TAB").to_string());
                cx.notify();
                return;
            }
            let chosen = selected_skill(&self.skill, &self.skills.def_crawl);
            let instruction = join_instruction(&self.skill_text(&chosen, cx), &self.ask);
            if instruction.is_empty() {
                self.error = Some(tx(cx, "CHOOSE_SKILL_ENTER_REQUEST_AI").to_string());
                cx.notify();
                return;
            }
            if instruction.chars().count() > MAX_INSTRUCTION {
                self.error = Some(tx(cx, "SKILL_PLUS_REQUEST_EXCEEDS_10000_CHARACTERS").to_string());
                cx.notify();
                return;
            }
            Some(ai_body(&self.common.refine, &self.common.rmodel, &self.common.rurl, &self.common.rkey, &instruction))
        } else {
            None
        };
        let body = crawl_body(&urls, self.follow, max_pages(&self.max), ai);
        self.sending = true;
        self.error = None;
        self.job = None;
        self.rows = None;
        self.poll_token += 1;
        self.poll_fails = 0;
        cx.notify();
        // `POST /api/crawl` answers `{id}` only (CrawlController) — the poll below fills in the rest
        request(cx, Method::Post(body), "/api/crawl", |page, answer, cx| {
            page.sending = false;
            match answer {
                Ok(v) => {
                    let id = text(&v, "id").to_string();
                    if id.is_empty() {
                        page.error = Some(tx(cx, "ERROR_2").to_string());
                        return;
                    }
                    page.job = Some(json!({ "id": id.clone(), "status": "queued" }));
                    page.watch_job(id, cx);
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
                if page.poll_token != token || !page.job_live() {
                    return false;
                }
                let job_path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, job_path, move |page, answer, cx| {
                    if page.poll_token != token {
                        return;
                    }
                    match answer {
                        Ok(job) => {
                            page.poll_fails = 0;
                            let done = text(&job, "status") == "done";
                            page.apply_job(job, cx);
                            if done {
                                page.load_rows(cx);
                            }
                        }
                        Err(e) => {
                            page.error = Some(e);
                            page.poll_fails += 1;
                            if page.poll_fails >= POLL_FAILS {
                                page.poll_token += 1;
                                page.job = None; // no one updates it any more: the button must not lock forever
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

    /// The finished job's `data.json` → the result table (`GET /api/jobs/{id}/files/data.json`).
    fn load_rows(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.job.clone() else { return };
        let id = text(&job, "id").to_string();
        if id.is_empty() {
            return;
        }
        let name = job["files"]["json"].as_str().unwrap_or("data.json").to_string();
        let path = format!("/api/jobs/{}/files/{}", encode(&id), encode(&name));
        request(cx, Method::Get, path, move |page, answer, _| {
            if page.job.as_ref().map(|j| text(j, "id")) != Some(id.clone().into()) {
                return; // another job was started meanwhile: these are not its rows
            }
            match answer {
                Ok(v) => page.rows = v.as_array().cloned(),
                Err(e) => page.error = Some(e),
            }
        });
    }

    fn cancel_job(&mut self, id: String, cx: &mut Context<Self>) {
        let token = self.poll_token;
        let path = format!("/api/jobs/{}", encode(&id));
        request(cx, Method::Delete, format!("{path}?cancel=true"), move |page, answer, cx| {
            if let Err(e) = answer {
                page.error = Some(e);
                return;
            }
            request(cx, Method::Get, path, move |page, answer, cx| {
                if page.poll_token != token {
                    return;
                }
                match answer {
                    Ok(job) => page.apply_job(job, cx),
                    Err(e) => page.error = Some(e),
                }
            });
        });
    }

    /// The web hands the row to the shared draft and jumps to the post page (JSX:32-35); without a shared
    /// draft the text goes to the clipboard and the window jumps there to paste it (GPUI-15 §4).
    fn copy_draft(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.as_ref().and_then(|rows| rows.get(i)) else { return };
        let draft = draft_text(
            row["title"].as_str().unwrap_or_default(),
            row["ai"].as_str().unwrap_or_default(),
            row["description"].as_str().unwrap_or_default(),
            row["price"].as_str().unwrap_or_default(),
            row["url"].as_str().unwrap_or_default(),
            tx(cx, "PRICE").as_ref(),
        );
        kit::copy(&draft, cx);
        self.note = Some((true, tx(cx, "COPIED_TO_CLIPBOARD").to_string()));
        kit::goto("POSTING_SCHEDULE", cx);
    }
}

impl CrawlPage {
    fn card(&self, cx: &App, title: Option<SharedString>) -> gpui::Div {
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
            .when_some(title, |d, t| d.child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(t)))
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

    fn label(text_label: SharedString, cx: &App) -> gpui::Div {
        div().text_xs().text_color(cx.theme().muted_foreground).child(text_label)
    }

    /// The skill chips: NO_SKILL, the three builtin crawl skills, then the user's own (web `SkillSelect`).
    fn skill_chips(&self, cx: &mut Context<Self>) -> gpui::Div {
        let selected = selected_skill(&self.skill, &self.skills.def_crawl);
        let mut ids: Vec<String> = vec![String::new()];
        ids.extend(builtin_crawl_skills().iter().map(|&&(id, _, _, _)| id.to_string()));
        ids.extend(self.skills.mine.iter().map(|s| s.id.clone()));
        let chips: Vec<AnyElement> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let id = id.clone();
                let on = selected == id;
                Self::chip(SharedString::from(format!("crawl-skill-{i}")), self.skill_label(&id, cx), on, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.skill = Some(id.clone());
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        div().flex().flex_wrap().gap_2().children(chips)
    }

    fn render_job_card(&self, job: &Value, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (line, muted, accent) = (theme.border, theme.muted_foreground, theme.primary);
        let id = text(job, "id").to_string();
        let status = text(job, "status");
        let live = status == "queued" || status == "running";
        let summary = job_step_summary(job, cx);
        let pct = job["percent"].as_f64().map(|p| p.clamp(0.0, 100.0) as f32);

        let files: Vec<_> = job["files"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(kind, name)| {
                let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&id), encode(name.as_str()?)));
                Some(
                    Button::new(SharedString::from(format!("crawl-file-{id}-{kind}")))
                        .link()
                        .label(file_label(cx, kind))
                        .on_click(move |_, _, cx| cx.open_url(&link)),
                )
            })
            .collect();

        let exported: Vec<String> = job["exported"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let exported_note = (!exported.is_empty()).then(|| {
            let joined = format!("\n{}", exported.join("\n"));
            tx_with(cx, "EXPORTED_TO_COMPUTER", &[&joined])
        });

        let cancel_id = id.clone();
        let progress_bar = live.then(|| {
            let bar = Progress::new(SharedString::from(format!("crawl-prog-{id}")));
            match pct {
                Some(v) => bar.value(v),
                None => bar.loading(true),
            }
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(theme.secondary)
            .border_1()
            .border_color(line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_sm().when(status == "done", |d| d.text_color(accent)).child(summary))
                            .children(progress_bar),
                    )
                    .when(live && !id.is_empty(), |d| {
                        d.child(
                            Button::new("crawl-cancel")
                                .label(tx(cx, "CANCEL"))
                                .on_click(cx.listener(move |page, _, _, cx| page.cancel_job(cancel_id.clone(), cx))),
                        )
                    }),
            )
            .when(!files.is_empty(), |d| d.child(div().flex().flex_wrap().gap_2().children(files)))
            .children(exported_note.map(|n| div().text_xs().text_color(muted).child(n)))
    }

    /// The done line of the web (JSX:49-50): how many pages were read and the two download buttons.
    fn done_line(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let job = self.job.as_ref().filter(|j| text(j, "status") == "done")?;
        let rows = self.rows.as_ref()?;
        let id = text(job, "id").to_string();
        let accent = cx.theme().primary;
        let mut links: Vec<AnyElement> = Vec::new();
        for (kind, label) in [("csv", tx(cx, "CSV_TABLE_OPENS_IN_EXCEL")), ("json", ".json".into())] {
            let Some(name) = job["files"][kind].as_str() else { continue };
            let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&id), encode(name)));
            links.push(
                Button::new(SharedString::from(format!("crawl-done-{kind}")))
                    .link()
                    .label(label)
                    .on_click(move |_, _, cx| cx.open_url(&link))
                    .into_any_element(),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_sm().text_color(accent).child(tx_with(cx, "FINISHED_READING_PAGES", &[&rows.len().to_string(), ""])))
                .child(div().flex().flex_wrap().gap_3().children(links)),
        )
    }

    fn collect_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, danger, accent) = (theme.muted_foreground, theme.danger, theme.primary);
        let ai = self.ai;
        let ai_block = ai.then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(Self::label("Skill".into(), cx))
                .child(self.skill_chips(cx))
                .child(Self::label(tx(cx, "AI_REQUEST_APPLIED_EACH_PAGE"), cx))
                .child(div().h(px(90.)).w_full().child(Textarea::new(&self.ask_in).h(px(90.))))
                .child(div().text_xs().text_color(muted).child(tx(cx, "USES_PROVIDER_MODEL_KEY_FROM_GENERAL")))
        });
        self.card(cx, Some(tx(cx, "COLLECT_DATA_FROM_WEB_PAGES")))
            .child(Self::label(tx(cx, "LINKS_READ_ONE_PER_LINE"), cx))
            .child(div().h(px(120.)).w_full().child(Textarea::new(&self.urls_in).h(px(120.))))
            .child(
                Checkbox::new("crawl-follow")
                    .checked(self.follow)
                    .label(tx(cx, "ALSO_READ_LINKED_PAGES_SAME_WEBSITE"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.follow = *on;
                        cx.notify();
                    })),
            )
            .child(Self::label(tx(cx, "MAX_PAGES_1_100"), cx))
            .child(div().w(px(120.)).child(Input::new(&self.max_in).small().w_full()))
            .child(
                Checkbox::new("crawl-ai")
                    .checked(self.ai)
                    .label(tx(cx, "USE_THIRD_PARTY_AI_PROCESS_RESULT"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.ai = *on;
                        cx.notify();
                    })),
            )
            .children(ai_block)
            .child(
                div().flex().child(
                    Button::new("crawl-go")
                        .primary()
                        .label(tx(cx, "COLLECT"))
                        .disabled(self.busy())
                        .on_click(cx.listener(|page, _, _, cx| page.run(cx))),
                ),
            )
            .when(self.sending, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "SENDING"))))
            .children(self.job.as_ref().map(|j| self.render_job_card(j, cx)))
            .children(self.done_line(cx))
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(self.note.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            .child(div().text_xs().text_color(muted).child(tx(cx, "GETS_PAGES_TITLE_DESCRIPTION_PRICE_IMAGES")))
    }

    fn result_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, warn) = (theme.border, theme.muted_foreground, theme.danger);
        let Some(rows) = self.rows.clone() else {
            return self.card(cx, Some(tx(cx, "RESULT"))).child(div().text_xs().text_color(muted).child(tx(cx, "NONE_YET_2")));
        };
        let head = div()
            .flex()
            .gap_3()
            .text_xs()
            .text_color(muted)
            .pb_1()
            .border_b_1()
            .border_color(line)
            .child(div().flex_1().min_w(px(200.)).child(tx(cx, "TITLE")))
            .child(div().w(px(90.)).child(tx(cx, "PRICE_2")))
            .child(div().flex_1().min_w(px(240.)).child(tx(cx, "DESCRIPTION_AI")))
            .child(div().w(px(110.)));
        let items: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let url = row["url"].as_str().unwrap_or_default().to_string();
                let title = row["title"].as_str().unwrap_or_default().to_string();
                let err = from_server(
                    cx,
                    row["errorCode"].as_str(),
                    row["errorArgs"].as_array().map(Vec::as_slice),
                    row["error"].as_str().unwrap_or_default(),
                );
                let shown: String = if err.is_empty() {
                    let main = if row["ai"].as_str().unwrap_or_default().is_empty() {
                        row["description"].as_str().unwrap_or_default()
                    } else {
                        row["ai"].as_str().unwrap_or_default()
                    };
                    main.chars().take(200).collect()
                } else {
                    err.to_string()
                };
                let link_url = url.clone();
                let label: SharedString = if title.is_empty() { url.clone().into() } else { title.clone().into() };
                let mut row_div = div()
                    .flex()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div().flex_1().min_w(px(200.)).child(
                            Button::new(SharedString::from(format!("crawl-row-{i}")))
                                .link()
                                .label(label)
                                .on_click(move |_, _, cx| {
                                    if !link_url.is_empty() {
                                        cx.open_url(&link_url);
                                    }
                                }),
                        ),
                    )
                    .child(div().w(px(90.)).text_sm().child(row["price"].as_str().unwrap_or_default().to_string()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(240.))
                            .text_sm()
                            .when(!err.is_empty(), |d| d.text_color(warn))
                            .child(shown),
                    );
                if !title.is_empty() {
                    row_div = row_div.child(
                        div().w(px(110.)).child(
                            Button::new(SharedString::from(format!("crawl-post-{i}")))
                                .label(tx(cx, "NEW_POST"))
                                .on_click(cx.listener(move |page, _, _, cx| page.copy_draft(i, cx))),
                        ),
                    );
                } else {
                    row_div = row_div.child(div().w(px(110.)));
                }
                row_div.into_any_element()
            })
            .collect();
        self.card(cx, Some(tx(cx, "RESULT"))).child(head).children(items)
    }
}

impl Render for CrawlPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.ask_cut {
            self.ask_cut = false;
            let kept = self.ask.clone();
            self.ask_in.update(cx, |s, cx| s.set_value(kept, window, cx));
        }
        if kit::shown_again(&mut self.visit, cx) {
            self.start_init(cx);
        }
        div().flex().flex_col().gap_4().pb_6().child(self.collect_card(cx)).child(self.result_card(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_url_list_trims_and_drops_empties_with_a_ceiling() {
        assert_eq!(url_list(" https://a \n\nhttps://b\n  "), ["https://a", "https://b"]);
        assert_eq!(url_list(""), Vec::<String>::new());
        let many = (0..MAX_URLS).map(|i| format!("https://x{i}")).collect::<Vec<_>>().join("\n");
        assert_eq!(url_list(&many).len(), MAX_URLS);
        assert_eq!(url_list(&format!("{many}\nhttps://one-more")).len(), MAX_URLS + 1, "the run() check stops here");
    }

    #[test]
    fn max_pages_falls_back_to_twenty_like_the_web() {
        assert_eq!(max_pages("20"), 20);
        assert_eq!(max_pages("5"), 5);
        assert_eq!(max_pages(""), 20);
        assert_eq!(max_pages("abc"), 20);
        assert_eq!(max_pages("0"), 20, "+v.max || 20: zero is falsy");
        assert_eq!(max_pages("7.9"), 7, "the server binds an int");
    }

    #[test]
    fn the_body_keeps_the_camel_case_field_names() {
        let urls = vec!["https://a".to_string()];
        assert_eq!(
            crawl_body(&urls, true, 30, None),
            json!({"urls": ["https://a"], "follow": true, "maxPages": 30, "ai": null})
        );
        let ai = ai_body("gemini", "flash", "https://gen.example", "k-1", "do it");
        assert_eq!(
            crawl_body(&urls, false, 20, Some(ai)),
            json!({"urls": ["https://a"], "follow": false, "maxPages": 20,
                   "ai": {"provider": "gemini", "model": "flash", "url": "https://gen.example", "key": "k-1", "instruction": "do it"}})
        );
    }

    #[test]
    fn the_instruction_joins_skill_and_request_dropping_empties() {
        assert_eq!(join_instruction("skill text", "  ask  "), "skill text\n\nask");
        assert_eq!(join_instruction("", "ask"), "ask");
        assert_eq!(join_instruction("skill text", "   "), "skill text");
        assert_eq!(join_instruction("", ""), "", "run() refuses this with CHOOSE_SKILL_ENTER_REQUEST_AI");
    }

    #[test]
    fn the_skill_picker_resolves_ids_three_ways() {
        assert_eq!(selected_skill(&None, "b-crawl-seo"), "b-crawl-seo", "untouched keeps the saved default");
        assert_eq!(selected_skill(&Some(String::new()), "b-crawl-seo"), "", "NO_SKILL is an empty id, not the default");
        assert_eq!(selected_skill(&Some("u-1".into()), "b"), "u-1");
        assert_eq!(builtin_text_code("b-crawl-caption"), Some("WRITE_3_4_SENTENCE_VIETNAMESE_CAPTION"));
        assert_eq!(builtin_name_code("b-crawl-summary"), Some("DATA_ANALYSIS"));
        assert_eq!(builtin_text_code("u-1"), None);
        assert_eq!(builtin_text_code(""), None);
        assert_eq!(builtin_crawl_skills().len(), 3, "caption, summary, seo — the crawl role only");
    }

    #[test]
    fn skills_parse_out_of_the_prefs_answer() {
        let prefs = json!({
            "values": {
                "vt-skills": r#"{"def":{"crawl":"b-crawl-seo"},"mine":[{"id":"x","role":"crawl","name":"Mine","text":"t"},{"id":"y","role":"subtitle","name":"Other","text":"t2"}]}"#
            }
        });
        let skills = parse_crawl_skills(&prefs);
        assert_eq!(skills.def_crawl, "b-crawl-seo");
        assert_eq!(skills.mine.len(), 1, "only the crawl role feeds this picker");
        assert_eq!(skills.mine[0].id, "u-x");
        assert_eq!(parse_crawl_skills(&json!({})), Skills::default());
        assert_eq!(parse_crawl_skills(&json!({"values": {"vt-skills": "not json"}})), Skills::default());
    }

    #[test]
    fn the_draft_text_follows_the_web_formula() {
        assert_eq!(
            draft_text("A <b>Title</b>", "ai text", "desc", "100k", "https://p", "Giá:"),
            "A bTitle/b\n\nai text\nGiá: 100k\n\nhttps://p"
        );
        assert_eq!(draft_text("T", "", "desc", "", "https://p", "Giá:"), "T\n\ndesc\n\nhttps://p", "no AI, no price line");
        assert_eq!(draft_text("T", "", "", "", "https://p", "Giá:"), "T\n\n\n\nhttps://p", "empty description stays as the blank block");
        let long: String = "x".repeat(150);
        assert_eq!(draft_text(&long, "", "", "", "u", "p").lines().next().unwrap().chars().count(), 100, "the title is cut");
        let huge: String = "y".repeat(6000);
        let draft = draft_text("T", &huge, "", "", "u", "p");
        assert_eq!(draft.split("\n\n").nth(1).unwrap().chars().count(), 5000, "the description is cut");
    }
}
