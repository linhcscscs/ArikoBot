//! Agent page (mirroring AgentPage.jsx + agent/ChatWindow.jsx): pick, create, rename and delete the built-in
//! agents, chat with one right in the page — there is no streaming: `POST agents/{id}/ask` blocks until the tool
//! loop ends, then the history is read back with `GET agents/{id}` — set what each agent may read and spend,
//! the global limits and the cost line, watch and clear its memory, edit its skills, and take its data in and
//! out as JSON.
//! The agent may propose one app action at a time (`AgentActions.cs`): a card with Do / Skip in the chat, and a short log of
//! the last proposals. An approved `open` goes to that page; only the Video page takes a prefill here (the link, `kit::Handoff`).
//! The Telegram/Discord bots are a list of their own (`bots.rs`) with an editor per bot (`bot_editor.rs`).
//! Left out for the first version (docs/specs/gpui-12.md §6): the chat bubble that follows you across every tab (it needs a Global and a main.rs change), and a
//! restore path — `/api/agent/import` does not expose one.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PathPromptOptions, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, encode, from_server, request, text, tx, tx_with, Handoff, Method};

const HIDDEN: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_secs(5);
/// The chat log draws the last turns only, as in ChatWindow.jsx.
const CHAT_ROWS: usize = 60;
/// The parts of the app an agent may read — the same keys and order as `Agent.Sections` on the server.
pub(super) const SECTIONS: [(&'static str, Option<&'static str>); 5] = [
    ("jobs", Some("JOB_HISTORY")),
    ("voices", Some("VOICE_LIBRARY")),
    ("schedule", Some("POSTING_SCHEDULE")),
    ("affiliate", None), // the web module shows this label untranslated
    ("watch", Some("WATCHED_FOLDER")),
];

/// The three free-text fields of one agent; their labels are drawn separately, with hints around them.
const AGENT_TEXT_KEYS: [&'static str; 3] = ["name", "model", "strongModel"];
/// The five number fields of one agent (`AgentConfig`).
const AGENT_NUMBER_FIELDS: [(&'static str, &'static str); 5] = [
    ("maxSteps", "MAX_STEPS_PER_QUESTION"),
    ("maxTokens", "MAX_TOKENS_PER_REPLY"),
    ("history", "PAST_TURNS_SENT_ALONG"),
    ("dailyCalls", "AI_CALLS_PER_DAY"),
    ("dailyTokens", "TOKENS_PER_DAY_0_USE_GLOBAL"),
];
/// The five global limits (`AgentLimits`).
const LIMIT_FIELDS: [(&'static str, &'static str); 5] = [
    ("maxAgents", "MAXIMUM_NUMBER_OF_AGENTS"),
    ("dailyTokens", "TOKENS_PER_DAY_ALL_AGENTS"),
    ("priceIn", "PRICE_PER_1M_INPUT_TOKENS"),
    ("priceOut", "PRICE_PER_1M_OUTPUT_TOKENS"),
    ("dailyBudget", "DAILY_BUDGET_0_NOT_SET"),
];
/// Every `AgentConfig` key the form mirrors; the server clamps what is out of range when it saves, we clamp the
/// same way in the body so the note and the form show what will land.
const FORM_KEYS: [&'static str; 13] = [
    "name", "model", "strongModel", "maxSteps", "maxTokens", "history", "dailyCalls", "dailyTokens", "enabled", "canRemember", "canSearch", "autoModel",
    "canAct",
];
/// The groups of `AgentActions.Catalogue` (server), in its order: which kinds of app actions the agent may propose.
const ACT_GROUPS: [(&'static str, &'static str); 5] = [
    ("open", "AGENT_ACT_GROUP_OPEN"),
    ("translate", "AGENT_ACT_GROUP_TRANSLATE"),
    ("voice", "AGENT_ACT_GROUP_VOICE"),
    ("crawl", "AGENT_ACT_GROUP_CRAWL"),
    ("workflow", "AGENT_ACT_GROUP_WORKFLOW"),
];

/// One `AgentProposal` of `GET agents/{id}/actions`, the fields this page draws.
#[derive(Clone, Debug, PartialEq)]
struct Proposal {
    id: String,
    status: String,
    summary: String,
    code: Option<String>,
    args: Vec<Value>,
    expires: String,
    result: Value,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Form,
    Limits,
}

#[derive(Clone, Default)]
struct Skill {
    id: String,
    name: String,
    text: String,
}

struct AgentPage {
    /// `GET /api/agent`: {limits, agents, usage, tokens, cost}
    overview: Option<Value>,
    id: String,
    /// `GET /api/agent/agents/{id}`: {agent, skills, memory, chat}
    bundle: Option<Value>,
    limits: HashMap<&'static str, String>,
    form: HashMap<&'static str, String>,
    sections: Vec<String>,
    act_groups: Vec<String>,
    skill: Skill,

    /// `GET agents/{id}/actions`, newest first
    actions: Vec<Proposal>,
    /// The proposal whose button was pressed and has not answered yet.
    deciding: Option<String>,
    /// Send the page along with a question: off until the user ticks it, as in the web.
    tell: bool,
    act_log_open: bool,

    chat_open: bool,
    chat: Vec<(String, String, String)>, // role, text, who
    chat_loading: bool,
    draft_in: Entity<InputState>,
    draft: String,
    waiting: Option<String>,
    ask_token: usize,

    prefs: Option<Value>,
    msg: Option<(bool, String)>,
    error: Option<String>,
    busy: bool,
    /// Set when a newly created agent must become the picked one once the overview lands.
    select: Option<String>,
    pending_import: Option<(String, Value)>,

    form_in: HashMap<&'static str, Entity<InputState>>,
    limits_in: HashMap<&'static str, Entity<InputState>>,
    skill_name_in: Entity<InputState>,
    skill_text_in: Entity<TextareaState>,
    inputs_dirty: bool,

    poll_active: bool,
    /// When the page was last drawn: a page the menu has left is not drawn, and then its timers stop.
    seen: Option<Instant>,
    bots: AnyView,
    _subs: Vec<Subscription>,
}

fn blank(keys: &[&'static str]) -> HashMap<&'static str, String> {
    keys.iter().copied().map(|key| (key, String::new())).collect()
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<AgentPage>| {
        let mut subs: Vec<Subscription> = Vec::new();
        let mut form_in: HashMap<&'static str, Entity<InputState>> = HashMap::new();
        let mut limits_in: HashMap<&'static str, Entity<InputState>> = HashMap::new();
        for key in AGENT_TEXT_KEYS.into_iter().chain(AGENT_NUMBER_FIELDS.map(|(k, _)| k)) {
            add_input(Slot::Form, key, &mut form_in, &mut subs, window, cx);
        }
        for key in LIMIT_FIELDS.map(|(k, _)| k) {
            add_input(Slot::Limits, key, &mut limits_in, &mut subs, window, cx);
        }
        let skill_name_in = cx.new(|cx| InputState::new(window, cx));
        subs.push(cx.subscribe(&skill_name_in, |page: &mut AgentPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let (kept, was_cut) = kit::cut(&input.read(cx).value(), 60);
                page.skill.name = kept;
                page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                cx.notify();
            }
        }));
        let skill_text_in = cx.new(|cx| TextareaState::new(window, cx));
        subs.push(cx.subscribe(&skill_text_in, |page: &mut AgentPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let (kept, was_cut) = kit::cut(&input.read(cx).value(), 4000);
                page.skill.text = kept;
                page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                cx.notify();
            }
        }));
        let draft_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "TYPE_MESSAGE_PRESS_ENTER_SEND")));
        subs.push(cx.subscribe(&draft_in, |page: &mut AgentPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let (kept, was_cut) = kit::cut(&input.read(cx).value(), 4000);
                page.draft = kept;
                page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                cx.notify();
            }
            if matches!(ev, InputEvent::PressEnter { .. }) {
                page.ask(cx);
            }
        }));

        let mut form = blank(&FORM_KEYS);
        for (key, value) in [("enabled", "true"), ("canRemember", "true"), ("canSearch", "true"), ("autoModel", "false"), ("canAct", "false")] {
            form.insert(key, value.to_string());
        }
        AgentPage {
            overview: None,
            id: String::new(),
            bundle: None,
            limits: blank(&LIMIT_FIELDS.map(|(k, _)| k)),
            form,
            sections: Vec::new(),
            act_groups: Vec::new(),
            skill: Skill::default(),

            actions: Vec::new(),
            deciding: None,
            tell: false,
            act_log_open: false,

            chat_open: kit::shot("chat").is_some(), // screenshots cannot click: `VT_SHOT=AGENT,chat=1`
            chat: Vec::new(),
            chat_loading: false,
            draft_in,
            draft: String::new(),
            waiting: None,
            ask_token: 0,

            prefs: None,
            msg: None,
            error: None,
            busy: false,
            select: None,
            pending_import: None,

            form_in,
            limits_in,
            skill_name_in,
            skill_text_in,
            inputs_dirty: true,

            poll_active: false,
            seen: None,
            bots: super::bots::new(window, cx),
            _subs: subs,
        }
    })
    .into()
}

/// One text box whose typing lands in the form or the limits map under `key`.
fn add_input(
    slot: Slot,
    key: &'static str,
    map: &mut HashMap<&'static str, Entity<InputState>>,
    subs: &mut Vec<Subscription>,
    window: &mut Window,
    cx: &mut Context<AgentPage>,
) {
    let input = cx.new(|cx| InputState::new(window, cx));
    subs.push(cx.subscribe(&input, move |page: &mut AgentPage, inp, ev: &InputEvent, cx| {
        if matches!(ev, InputEvent::Change) {
            let value = inp.read(cx).value().to_string();
            match slot {
                Slot::Form => page.form.insert(key, value),
                Slot::Limits => page.limits.insert(key, value),
            };
            cx.notify();
        }
    }));
    map.insert(key, input);
}

// ----------------------------------------------------------------- pure helpers

/// `Number(x) || 0` from the web page, then `Math.round` for the fields the server keeps as integers.
fn num_i64(value: &str) -> i64 {
    value.trim().parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n.round() as i64).unwrap_or(0)
}

fn num_f64(value: &str) -> f64 {
    value.trim().parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(0.0)
}

fn clamp_i(map: &HashMap<&'static str, String>, key: &str, min: i64, max: i64) -> i64 {
    num_i64(map.get(key).map(String::as_str).unwrap_or_default()).clamp(min, max)
}

fn clamp_f(map: &HashMap<&'static str, String>, key: &str, min: f64, max: f64) -> f64 {
    num_f64(map.get(key).map(String::as_str).unwrap_or_default()).clamp(min, max)
}

fn map_text(map: &HashMap<&'static str, String>, key: &str) -> String {
    map.get(key).cloned().unwrap_or_default()
}

/// `Cut(s, max)` on the server: trim, then keep at most that many characters.
fn cut(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect()
}

/// The server saves `Agent.Sections ∩ given`, in its own order.
fn filter_sections(list: &[String]) -> Vec<String> {
    SECTIONS.iter().map(|(key, _)| key.to_string()).filter(|k| list.iter().any(|s| s == k)).collect()
}

/// The server saves `AgentActions.Groups ∩ given`, in its own order.
fn filter_act_groups(list: &[String]) -> Vec<String> {
    ACT_GROUPS.iter().map(|(key, _)| key.to_string()).filter(|k| list.iter().any(|s| s == k)).collect()
}

/// The body of `POST /api/agent/agents`: one full `AgentConfig`, cut and clamped the way the server will. `canAct` and
/// `actGroups` must go along: the server replaces the whole record, a save without them would take the right away.
fn agent_body(id: &str, form: &HashMap<&'static str, String>, sections: &[String], act_groups: &[String]) -> Value {
    json!({
        "canAct": map_text(form, "canAct") == "true",
        "actGroups": filter_act_groups(act_groups),
        "id": id,
        "name": cut(&map_text(form, "name"), 40),
        "model": cut(&map_text(form, "model"), 80),
        "strongModel": cut(&map_text(form, "strongModel"), 80),
        "canRemember": map_text(form, "canRemember") == "true",
        "canSearch": map_text(form, "canSearch") == "true",
        "autoModel": map_text(form, "autoModel") == "true",
        "enabled": map_text(form, "enabled") == "true",
        "maxSteps": clamp_i(form, "maxSteps", 1, 10),
        "maxTokens": clamp_i(form, "maxTokens", 100, 8000),
        "history": clamp_i(form, "history", 0, 30),
        "dailyCalls": clamp_i(form, "dailyCalls", 1, 10_000),
        "dailyTokens": clamp_i(form, "dailyTokens", 0, 100_000_000),
        "sections": filter_sections(sections),
    })
}

/// The strings of a JSON list (anything else is skipped).
fn strings(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

/// The `POST /api/agent/agents` body for Save: the agent as stored now (`fresh`) with only the fields this form
/// changed since it read `seen` — a daily budget, `canAct` or the sections changed elsewhere are not put back.
fn agent_write(fresh: &Value, seen: &Value, mine: &Value) -> Value {
    let id = seen["id"].as_str().unwrap_or_default();
    let before = agent_body(id, &bundle_form(seen), &strings(&seen["sections"]), &strings(&seen["actGroups"]));
    kit::changed_over(fresh, &before, mine)
}

/// The server refused a save made from an old copy (Stamp.cs) or of an agent deleted elsewhere: reload it, never retry.
fn stale_refusal(code: Option<&str>) -> bool {
    matches!(code, Some("RECORD_CHANGED_ELSEWHERE" | "NO_SUCH_AGENT"))
}

/// The five limits of `GET /api/agent` as the boxes hold them.
fn limits_of(limits: &Value) -> HashMap<&'static str, String> {
    LIMIT_FIELDS.iter().map(|(key, _)| (*key, scalar_text(&limits[key]))).collect()
}

/// The body of `PUT /api/agent/limits`; prices and the budget go out as numbers, not strings.
fn limits_body(limits: &HashMap<&'static str, String>) -> Value {
    json!({
        "maxAgents": clamp_i(limits, "maxAgents", 1, 50),
        "dailyTokens": clamp_i(limits, "dailyTokens", 1000, 1_000_000_000),
        "priceIn": clamp_f(limits, "priceIn", 0.0, 1_000_000.0),
        "priceOut": clamp_f(limits, "priceOut", 0.0, 1_000_000.0),
        "dailyBudget": clamp_f(limits, "dailyBudget", 0.0, 1_000_000.0),
    })
}

/// The body of `POST agents/{id}/ask`; inside the server the agent's own model wins over `model` here.
/// `page` (the web page id) goes along only when the user ticked "tell the agent which page I am on".
fn ask_body(question: &str, provider: &str, model: &str, url: &str, key: &str, page: Option<&str>) -> Value {
    let mut body = json!({ "text": question, "provider": provider, "model": model, "url": url, "key": key });
    if let Some(page) = page {
        body["context"] = json!({ "page": page });
    }
    body
}

/// The body of `POST agents/{id}/actions/{pid}`.
fn decide_body(yes: bool) -> Value {
    json!({ "do": yes })
}

/// The proposals of `GET agents/{id}/actions` in server order (newest first); a row without an id is dropped.
fn parse_proposals(list: &Value) -> Vec<Proposal> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|p| !text(p, "id").is_empty())
        .map(|p| Proposal {
            id: text(p, "id").to_string(),
            status: text(p, "status").to_string(),
            summary: text(p, "summary").to_string(),
            code: p["summaryCode"].as_str().map(str::to_string),
            args: p["summaryArgs"].as_array().cloned().unwrap_or_default(),
            expires: text(p, "expires").to_string(),
            result: p["result"].clone(),
        })
        .collect()
}

/// The language code of a proposal's state, as ChatWindow.jsx `STATES` (anything unknown reads as running).
fn status_code(status: &str) -> &'static str {
    match status {
        "done" => "AGENT_ACT_STATUS_DONE",
        "failed" => "AGENT_ACT_STATUS_FAILED",
        "dropped" => "AGENT_ACT_STATUS_DROPPED",
        "expired" => "AGENT_ACT_STATUS_EXPIRED",
        _ => "AGENT_ACT_STATUS_RUNNING",
    }
}

/// The menu title code of a web page id (`AgentActions.Pages`), when this window has that page.
fn page_code(page: &str, codes: &[&'static str]) -> Option<&'static str> {
    codes.iter().copied().find(|c| kit::feature_id(c) == page)
}

/// Where an approved `{open:{page, video?, draft?}}` goes here, and the link the Video page can take over.
/// The target language and the Post draft (title, description) have no way into their pages in this window.
fn open_plan(open: &Value, codes: &[&'static str]) -> (Option<&'static str>, Option<String>) {
    let page = open["page"].as_str().unwrap_or_default();
    let link = open["video"]["url"].as_str().filter(|u| page == "video" && !u.is_empty()).map(str::to_string);
    (page_code(page, codes), link)
}

/// The fields of a server instant in UTC (`2026-12-22T10:05:00.1234567Z`); `None` for anything else.
fn utc_fields(raw: &str) -> Option<(u16, u16, u16, u16, u16, u16)> {
    let s = raw.trim();
    if !s.is_ascii() || s.len() < 20 || !s.ends_with('Z') {
        return None;
    }
    let n = |a: usize, b: usize| s.get(a..b).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse::<u16>().ok());
    Some((n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?))
}

/// `HH:MM:SS` on this machine's clock, as `toLocaleTimeString()` in the web; any other text shows its own time part.
fn local_clock(raw: &str) -> String {
    use windows::Win32::Foundation::SYSTEMTIME;
    let Some((y, mo, d, h, mi, s)) = utc_fields(raw) else { return raw.get(11..19).unwrap_or(raw).to_string() };
    let utc = SYSTEMTIME { wYear: y, wMonth: mo, wDay: d, wHour: h, wMinute: mi, wSecond: s, ..Default::default() };
    let mut local = SYSTEMTIME::default();
    if unsafe { windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime(None, &utc, &mut local) }.is_err() {
        return format!("{h:02}:{mi:02}:{s:02}");
    }
    format!("{:02}:{:02}:{:02}", local.wHour, local.wMinute, local.wSecond)
}

/// The body of `POST agents/{id}/skills` (an empty id asks the server to make one).
fn skill_body(skill: &Skill) -> Value {
    json!({ "id": skill.id, "name": skill.name, "text": skill.text })
}

/// A skill package from the Skill AI tab is a plain list; `/api/agent/import` wants `{skills: […]}`.
fn wrap_import(parsed: Value) -> Value {
    if parsed.is_array() {
        json!({ "skills": parsed })
    } else {
        parsed
    }
}

fn agent_path(id: &str) -> String {
    format!("/api/agent/agents/{}", encode(id))
}

fn export_url(one: bool, id: &str) -> String {
    if one {
        format!("/api/agent/export?id={}", encode(id))
    } else {
        "/api/agent/export".to_string()
    }
}

/// A `file:` address `cx.open_url` can hand to the browser.
pub(crate) fn file_url(path: &Path) -> String {
    format!("file:///{}", path.display().to_string().replace('\\', "/"))
}

/// Thousands separated every three digits, as the web page formats the token count.
fn group(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

fn scalar_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// The twelve form keys of one saved `AgentConfig`.
fn bundle_form(agent: &Value) -> HashMap<&'static str, String> {
    FORM_KEYS.iter().map(|key| (*key, scalar_text(&agent[key]))).collect()
}

/// The chat rows `{role, text, who}` in their server order.
fn parse_chat(bundle: &Value) -> Vec<(String, String, String)> {
    bundle["chat"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| (text(t, "role").to_string(), text(t, "text").to_string(), text(t, "who").to_string()))
        .collect()
}

/// The log draws the last `CHAT_ROWS` turns.
fn recent(chat: &[(String, String, String)]) -> &[(String, String, String)] {
    let skip = chat.len().saturating_sub(CHAT_ROWS);
    &chat[skip..]
}

/// The provider four fields of the general settings, exactly as settings.rs reads them.
fn prefs_ai(prefs: &Value) -> (String, String, String, String) {
    let raw = prefs["values"]["vt-settings"].as_str().unwrap_or_default();
    let settings: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    let provider = settings["refine"].as_str().unwrap_or_default().to_string();
    let model = settings["rmodel"].as_str().unwrap_or_default().to_string();
    let url = settings["rurl"].as_str().unwrap_or_default().to_string();
    let slot = format!("{provider}|{url}");
    let key = prefs["keys"][&slot].as_str().unwrap_or_default().to_string();
    (provider, model, url, key)
}

// ----------------------------------------------------------------- server calls

impl AgentPage {
    fn tick(&self, key: &str) -> bool {
        map_text(&self.form, key) == "true"
    }

    fn agent_name(&self) -> SharedString {
        self.overview
            .as_ref()
            .and_then(|o| o["agents"].as_array())
            .into_iter()
            .flatten()
            .find(|a| text(a, "id").as_ref() == self.id)
            .map(|a| text(a, "name"))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Agent".into())
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.overview(cx);
        self.load(cx);
    }

    fn overview(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/agent", |page, answer, cx| match answer {
            Ok(val) => page.apply_overview(&val, cx),
            Err(e) => page.error = Some(e),
        });
    }

    fn apply_overview(&mut self, val: &Value, cx: &mut Context<Self>) {
        let agents: Vec<Value> = val["agents"].as_array().cloned().unwrap_or_default();
        self.overview = Some(val.clone());
        self.limits = limits_of(&val["limits"]);
        self.inputs_dirty = true;
        let wanted = self.select.take().filter(|id| agents.iter().any(|a| text(a, "id").as_ref() == id));
        let next = wanted
            .or_else(|| {
                if agents.iter().any(|a| text(a, "id").as_ref() == self.id) {
                    Some(self.id.clone())
                } else {
                    agents.first().map(|a| text(a, "id").to_string())
                }
            })
            .unwrap_or_default();
        if next != self.id {
            self.ask_token += 1; // answers for the agent being left behind are dropped
            self.waiting = None; // …so nobody else would ever clear "is thinking"
            self.id = next;
            self.bundle = None;
            self.chat.clear();
            self.actions.clear();
            self.pending_import = None;
            self.msg = None;
            self.error = None;
        }
        if self.bundle.is_none() && !self.id.is_empty() {
            self.load(cx);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.id.is_empty() {
            return;
        }
        let want = self.id.clone();
        request(cx, Method::Get, agent_path(&want), move |page, answer, _| {
            if page.id != want {
                return; // the agent was switched while the call was out
            }
            match answer {
                Ok(val) => {
                    page.apply_bundle(&val);
                    page.error = None;
                }
                Err(e) => page.error = Some(e),
            }
        });
        self.load_actions(cx);
    }

    fn load_actions(&mut self, cx: &mut Context<Self>) {
        if self.id.is_empty() {
            return;
        }
        let want = self.id.clone();
        kit::poll(cx, format!("{}/actions", agent_path(&want)), move |page, answer, _| {
            if page.id != want {
                return;
            }
            if let Ok(list) = answer {
                page.actions = parse_proposals(&list);
            }
        });
    }

    fn apply_bundle(&mut self, val: &Value) {
        self.bundle = Some(val.clone());
        self.chat = parse_chat(val);
        self.apply_agent(&val["agent"]);
    }

    /// One saved `AgentConfig` into the form; it is also the copy the next save compares the form with.
    fn apply_agent(&mut self, agent: &Value) {
        if let Some(bundle) = self.bundle.as_mut() {
            bundle["agent"] = agent.clone();
        }
        self.form = bundle_form(agent);
        self.sections = filter_sections(&strings(&agent["sections"]));
        self.act_groups = filter_act_groups(&strings(&agent["actGroups"]));
        self.inputs_dirty = true;
    }

    fn poll_chat(&mut self, cx: &mut Context<Self>) {
        if self.chat_loading || self.id.is_empty() {
            return;
        }
        self.chat_loading = true;
        let want = self.id.clone();
        request(cx, Method::Get, agent_path(&want), move |page, answer, _| {
            page.chat_loading = false;
            if page.id != want {
                return;
            }
            if let Ok(val) = answer {
                page.chat = parse_chat(&val);
            }
        });
        self.load_actions(cx);
    }

    fn start_poll(&mut self, cx: &mut Context<Self>) {
        if self.poll_active {
            return;
        }
        self.poll_active = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.poll_active = false;
                    return false;
                }
                if page.chat_open {
                    page.poll_chat(cx);
                }
                if page.prefs.is_none() {
                    page.load_prefs(cx); // a failed read must not leave questions going out with no AI provider
                }
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        kit::poll(cx, "/api/prefs", |page, answer, _| {
            if let Ok(prefs) = answer {
                page.prefs = Some(prefs);
            }
        });
    }

    fn pick(&mut self, id: String, cx: &mut Context<Self>) {
        if id.is_empty() || id == self.id {
            return;
        }
        self.ask_token += 1;
        self.waiting = None; // the dropped answer cannot clear it: Send must not stay locked
        self.id = id;
        self.bundle = None;
        self.chat.clear();
        self.actions.clear();
        self.pending_import = None;
        self.msg = None;
        self.error = None;
        cx.notify();
        self.load(cx);
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let count = self.overview.as_ref().and_then(|o| o["agents"].as_array().map(|a| a.len())).unwrap_or(0);
        self.busy = true;
        self.error = None;
        let body = json!({ "id": "", "name": format!("Agent {}", count + 1) });
        request(cx, Method::Post(body), "/api/agent/agents", |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(saved) => {
                    page.select = Some(text(&saved, "id").to_string());
                    page.overview(cx);
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn delete_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let name = self.agent_name().to_string();
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx_with(cx, "DELETE_AGENT_ALONG_SKILLS_MEMORY_HISTORY", &[&name]),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        let id = self.id.clone();
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                page.busy = true;
                request(cx, Method::Delete, agent_path(&id), |page, answer, cx| {
                    page.busy = false;
                    match answer {
                        Ok(val) => page.apply_overview(&val, cx),
                        Err(e) => page.msg = Some((false, e)),
                    }
                });
            })
            .ok();
        })
        .detach();
    }

    /// Reads the agent again first: the server replaces the whole record, so only the fields changed here go over
    /// what is stored now; an agent deleted meanwhile answers `NO_SUCH_AGENT` and is not made again under a new id.
    fn save_config(&mut self, cx: &mut Context<Self>) {
        let Some(seen) = self.bundle.as_ref().map(|b| b["agent"].clone()) else { return }; // nothing read yet
        if self.busy {
            return;
        }
        self.busy = true;
        self.msg = None;
        let id = self.id.clone();
        let mine = agent_body(&id, &self.form, &self.sections, &self.act_groups);
        request(cx, Method::Get, agent_path(&id), move |page, answer, cx| {
            let fresh = match answer {
                Ok(bundle) => bundle["agent"].clone(),
                Err(e) => {
                    page.busy = false;
                    page.msg = Some((false, e));
                    page.overview(cx); // deleted elsewhere (NO_SUCH_AGENT): it drops out of the list
                    return;
                }
            };
            // `fresh` carries its `seen` stamp: a change made elsewhere after this read is refused, not overwritten
            kit::request_coded(cx, Method::Post(agent_write(&fresh, &seen, &mine)), "/api/agent/agents", move |page, answer, cx| {
                page.busy = false;
                match answer {
                    Ok(saved) => {
                        if page.id == id {
                            page.apply_agent(&saved);
                        }
                        page.msg = Some((true, tx(cx, "SAVED").to_string()));
                        page.overview(cx);
                    }
                    Err((code, e)) => {
                        page.msg = Some((false, e));
                        if stale_refusal(code.as_deref()) && page.id == id {
                            page.overview(cx); // a deleted agent drops out of the list
                            page.load(cx); // the stored copy back into the form
                        }
                    }
                }
            });
        });
    }

    /// The limits as stored now with only the ones changed here (a budget set elsewhere stays).
    fn save_limits(&mut self, cx: &mut Context<Self>) {
        let Some(seen) = self.overview.as_ref().map(|o| limits_body(&limits_of(&o["limits"]))) else { return };
        if self.busy {
            return;
        }
        self.busy = true;
        self.msg = None;
        let mine = limits_body(&self.limits);
        request(cx, Method::Get, "/api/agent", move |page, answer, cx| {
            let fresh = match answer {
                Ok(overview) => overview["limits"].clone(),
                Err(e) => {
                    page.busy = false;
                    page.msg = Some((false, e));
                    return;
                }
            };
            kit::request_coded(cx, Method::Put(kit::changed_over(&fresh, &seen, &mine)), "/api/agent/limits", |page, answer, cx| {
                page.busy = false;
                match answer {
                    Ok(val) => {
                        page.apply_overview(&val, cx);
                        page.msg = Some((true, tx(cx, "SAVED").to_string()));
                    }
                    Err((code, e)) => {
                        page.msg = Some((false, e));
                        if stale_refusal(code.as_deref()) {
                            page.overview(cx); // the stored limits back into the boxes
                        }
                    }
                }
            });
        });
    }

    fn toggle_field(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let on = !self.tick(key);
        self.form.insert(key, on.to_string());
        cx.notify();
    }

    fn set_auto_model(&mut self, on: bool, cx: &mut Context<Self>) {
        self.form.insert("autoModel", on.to_string());
        cx.notify();
    }

    fn toggle_section(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(at) = self.sections.iter().position(|s| s == key) {
            self.sections.remove(at);
        } else {
            self.sections.push(key.to_string());
        }
        cx.notify();
    }

    fn toggle_act_group(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(at) = self.act_groups.iter().position(|s| s == key) {
            self.act_groups.remove(at);
        } else {
            self.act_groups.push(key.to_string());
        }
        cx.notify();
    }

    fn save_skill(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.skill.name.trim().is_empty() || self.skill.text.trim().is_empty() {
            return;
        }
        let id = self.id.clone();
        self.busy = true;
        self.msg = None;
        let body = skill_body(&self.skill);
        request(cx, Method::Post(body), format!("{}/skills", agent_path(&id)), move |page, answer, _| {
            page.busy = false;
            match answer {
                Ok(bundle) if page.id == id => {
                    page.apply_bundle(&bundle);
                    page.skill = Skill::default();
                    page.inputs_dirty = true;
                }
                Ok(_) => {}
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn edit_skill(&mut self, skill: Skill, cx: &mut Context<Self>) {
        self.skill = skill;
        self.inputs_dirty = true;
        cx.notify();
    }

    fn remove_row(&mut self, what: &'static str, row: String, question: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        let id = self.id.clone();
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |_page, cx| {
                let path = format!("{}/{what}/{}", agent_path(&id), encode(&row));
                request(cx, Method::Delete, path, move |page, answer, _| match answer {
                    Ok(bundle) if page.id == id => page.apply_bundle(&bundle),
                    Ok(_) => {}
                    Err(e) => page.msg = Some((false, e)),
                });
            })
            .ok();
        })
        .detach();
    }

    // ----------------------------------------------------------------- chat

    fn toggle_chat(&mut self, cx: &mut Context<Self>) {
        self.chat_open = !self.chat_open;
        if self.chat_open {
            self.poll_chat(cx);
        }
        cx.notify();
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let question = self.draft.trim().to_string();
        if question.is_empty() || self.waiting.is_some() || self.id.is_empty() {
            return;
        }
        let (provider, model, url, key) = self.prefs.as_ref().map(prefs_ai).unwrap_or_default();
        self.ask_token += 1;
        let token = self.ask_token;
        let id = self.id.clone();
        self.waiting = Some(question.clone());
        self.draft.clear();
        self.inputs_dirty = true;
        self.msg = None;
        cx.notify();
        // the chat lives on this page here, so the page the user is on is always the Agent page
        let body = ask_body(&question, &provider, &model, &url, &key, self.tell.then_some("agent"));
        request(cx, Method::Post(body), format!("{}/ask", agent_path(&id)), move |page, answer, cx| {
            if page.ask_token != token || page.id != id {
                return; // the agent changed while the question was being answered
            }
            page.waiting = None;
            match answer {
                Ok(val) => {
                    // both lines are already in the server's history: re-read it; the code only labels an error answer
                    let note = from_server(cx, val["answerCode"].as_str(), val["answerArgs"].as_array().map(Vec::as_slice), "");
                    if !note.is_empty() {
                        page.msg = Some((false, note.to_string()));
                    }
                    let refused: Vec<String> = val["refused"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|r| from_server(cx, r["code"].as_str(), r["args"].as_array().map(Vec::as_slice), r["text"].as_str().unwrap_or_default()).to_string())
                        .collect();
                    if !refused.is_empty() {
                        page.msg = Some((false, tx_with(cx, "AGENT_ACT_REFUSED", &[&refused.join("; ")]).to_string()));
                    }
                    page.refresh(cx);
                }
                Err(e) => {
                    page.msg = Some((false, e));
                    if page.draft.is_empty() {
                        page.draft = question.clone();
                        page.inputs_dirty = true;
                    }
                }
            }
        });
    }

    /// The user's answer to a proposal; an approved `open` goes to that page, a started run says so with its id.
    fn decide(&mut self, pid: String, yes: bool, cx: &mut Context<Self>) {
        if self.deciding.is_some() || self.id.is_empty() {
            return;
        }
        self.deciding = Some(pid.clone());
        self.msg = None;
        cx.notify();
        let id = self.id.clone();
        let path = format!("{}/actions/{}", agent_path(&id), encode(&pid));
        request(cx, Method::Post(decide_body(yes)), path, move |page, answer, cx| {
            page.deciding = None;
            if page.id != id {
                return;
            }
            match answer {
                Ok(done) => page.apply_result(&done["result"], cx),
                Err(e) => page.msg = Some((false, e)),
            }
            page.refresh(cx); // the chat got an `action` row, the proposal a new status
        });
    }

    fn apply_result(&mut self, result: &Value, cx: &mut Context<Self>) {
        if result["open"].is_object() {
            let codes: Vec<&'static str> = super::PAGES.iter().map(|(code, _)| *code).collect();
            match open_plan(&result["open"], &codes) {
                (_, Some(link)) => kit::hand_to_video(Handoff::Link(link), cx),
                (Some(code), None) => kit::goto(code, cx),
                (None, None) => {} // a page this window does not have
            }
        } else if result["ok"].as_bool() == Some(true) {
            self.msg = Some((true, format!("{} ({})", tx(cx, "AGENT_ACT_STATUS_DONE"), text(result, "id"))));
        } else if result.is_object() {
            let why = from_server(cx, result["code"].as_str(), result["args"].as_array().map(Vec::as_slice), result["text"].as_str().unwrap_or_default());
            self.msg = Some((false, tx_with(cx, "AGENT_ACT_STATUS_FAILED", &[why.as_ref()]).to_string()));
        }
    }

    // ----------------------------------------------------------------- import / export

    fn export_agent(&self, one: bool, cx: &mut Context<Self>) {
        cx.open_url(&kit::url(&export_url(one, &self.id)));
    }

    fn export_skills(&mut self, cx: &mut Context<Self>) {
        let skills = self.bundle.as_ref().map(|b| b["skills"].clone()).unwrap_or_else(|| json!([]));
        let path: PathBuf = std::env::temp_dir().join("vt-agent-skills.json");
        let written = serde_json::to_string_pretty(&skills)
            .map_err(|e| e.to_string())
            .and_then(|text| std::fs::write(&path, text).map_err(|e| e.to_string()));
        match written {
            Ok(()) => cx.open_url(&file_url(&path)),
            Err(e) => self.msg = Some((false, e)),
        }
    }

    fn import_pick(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let chosen = match prompt.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = chosen else { return };
            let shown = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let read = cx
                .background_spawn(async move {
                    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                    serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |page, cx| match read {
                Ok(parsed) => {
                    page.pending_import = Some((shown, wrap_import(parsed)));
                    page.msg = None;
                }
                Err(e) => page.msg = Some((false, format!("{} ({e})", tx(cx, "WRONG_FILE_FORMAT")))),
            })
            .ok();
        })
        .detach();
    }

    fn import_run(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some((_, body)) = self.pending_import.take() else { return };
        self.busy = true;
        self.msg = None;
        let id = self.id.clone();
        let path = format!("/api/agent/import?into={}", encode(&id));
        request(cx, Method::Post(body), path, |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(val) => {
                    let skipped = val["skipped"].as_i64().unwrap_or(0);
                    page.msg = Some((
                        true,
                        if skipped > 0 {
                            tx_with(cx, "IMPORTED_AGENTS_SKIPPED_BECAUSE_LIMIT_REACHED", &[&skipped.to_string()]).to_string()
                        } else {
                            tx(cx, "IMPORTED").to_string()
                        },
                    ));
                    page.refresh(cx);
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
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

    /// A tick chip like the settings page: `✓` when on, `☐` when off.
    fn tick_chip(id: &str, label: SharedString, on: bool, cx: &App) -> gpui::Stateful<gpui::Div> {
        let theme = cx.theme();
        let shown: SharedString = format!("{} {}", if on { "✓" } else { "☐" }, label).into();
        div()
            .id(SharedString::from(id))
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .cursor_pointer()
            .text_sm()
            .when(on, |d| d.text_color(theme.primary))
            .child(shown)
    }

    /// One label above its number box.
    fn number_field(label: SharedString, input: &Entity<InputState>, cx: &App) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(190.))
            .child(div().text_xs().text_color(muted).child(label))
            .child(Input::new(input).small().w_full())
    }

    fn message_bubble(user: bool, label: SharedString, body: String, cx: &App) -> gpui::Div {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .when(user, |d| d.items_end())
            .child(div().text_xs().text_color(theme.muted_foreground).child(label))
            .child(
                div()
                    .max_w(px(560.))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .text_sm()
                    .when(user, |d| d.bg(theme.muted))
                    .when(!user, |d| d.border_1().border_color(theme.border))
                    .child(body),
            )
    }

    fn pick_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, accent, danger) = (theme.muted_foreground, theme.primary, theme.danger);
        let overview = self.overview.clone().unwrap_or(Value::Null);
        let agents: Vec<Value> = overview["agents"].as_array().cloned().unwrap_or_default();
        let max_agents = overview["limits"]["maxAgents"].as_i64().unwrap_or(0);
        let chips: Vec<_> = agents
            .iter()
            .map(|a| {
                let aid = text(a, "id").to_string();
                let name = text(a, "name");
                let label: SharedString = if a["enabled"].as_bool().unwrap_or(true) { name } else { format!("{name} {}", tx(cx, "OFF")).into() };
                let on = aid == self.id;
                let pick = aid.clone();
                Self::chip(SharedString::from(format!("ag-agent-{aid}")), label, on, cx).on_click(cx.listener(move |page, _, _, cx| page.pick(pick.clone(), cx)))
            })
            .collect();
        let mine = overview["usage"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|u| text(u, "agent").as_ref() == self.id)
            .cloned()
            .unwrap_or(Value::Null);
        let tokens = overview["tokens"].as_i64().unwrap_or(0);
        let price_in = overview["limits"]["priceIn"].as_f64().unwrap_or(0.0);
        let price_out = overview["limits"]["priceOut"].as_f64().unwrap_or(0.0);
        let cost = overview["cost"].as_f64().unwrap_or(0.0);
        let estimate = if price_in + price_out > 0.0 { format!(" {}", tx_with(cx, "ESTIMATED", &[&format!("{cost:.4}")])) } else { String::new() };
        let hint = tx_with(
            cx,
            "TODAY_TOKENS_AGENT_HAS_CALLED_AI",
            &[&group(tokens), &estimate, &mine["calls"].as_i64().unwrap_or(0).to_string(), &map_text(&self.form, "dailyCalls")],
        );
        self.card("Agent".into(), cx)
            .child(div().text_xs().text_color(muted).child(tx(cx, "IN_USE")))
            .child(div().flex().flex_wrap().gap_2().children(chips))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("ag-create")
                            .label(tx(cx, "ADD_AGENT"))
                            .disabled(self.busy || (agents.len() as i64) >= max_agents)
                            .on_click(cx.listener(|page, _, _, cx| page.create(cx))),
                    )
                    .when(agents.len() > 1, |d| {
                        d.child(
                            Button::new("ag-delete")
                                .label(tx(cx, "DELETE_THIS_AGENT"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|page, _, window, cx| page.delete_agent(window, cx))),
                        )
                    }),
            )
            .child(div().text_sm().text_color(muted).child(hint))
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
    }

    fn chat_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, danger, line) = (theme.muted_foreground, theme.danger, theme.border);
        let name = self.agent_name().to_string();
        let rows: Vec<gpui::Div> = recent(&self.chat)
            .iter()
            .filter(|(role, _, _)| role != "action") // the server's note of a decided proposal: the log below shows it
            .map(|(role, body, who)| {
                let user = role == "user";
                let label: SharedString = if user {
                    if who.is_empty() { tx(cx, "YOU") } else { who.clone().into() }
                } else {
                    name.clone().into()
                };
                Self::message_bubble(user, label, body.clone(), cx)
            })
            .collect();
        let waiting = self.waiting.clone().map(|q| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(Self::message_bubble(true, tx(cx, "YOU"), q, cx))
                .child(div().text_sm().text_color(muted).child(tx_with(cx, "IS_THINKING", &[&name])))
                .into_any_element()
        });
        let empty = self.chat.is_empty() && self.waiting.is_none();
        let cards = self.proposal_cards(cx);
        let log = self.chat_open.then(|| {
            div()
                .id("ag-chat-log")
                .flex()
                .flex_col()
                .gap_2()
                .max_h(px(420.))
                .overflow_y_scroll()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(line)
                .when(empty, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "NO_MESSAGES_YET_USES_AI_CHOSEN"))))
                .children(rows)
                .children(waiting)
                .children(cards)
                .into_any_element()
        });
        let act_log = if self.chat_open { self.action_log(cx) } else { None };
        self.card(tx(cx, "CHAT"), cx)
            .child(div().text_sm().text_color(muted).child(tx_with(cx, "MESSAGES_HISTORY_CHAT_WINDOW_CAN_OPENED", &[&self.chat.len().to_string()])))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("ag-chat-toggle")
                            .primary()
                            .label(tx(cx, if self.chat_open { "CLOSE_CHAT_WINDOW" } else { "OPEN_CHAT_WINDOW" }))
                            .on_click(cx.listener(|page, _, _, cx| page.toggle_chat(cx))),
                    )
                    .when(!self.chat.is_empty(), |d| {
                        d.child(
                            Button::new("ag-chat-clear")
                                .label(tx(cx, "CLEAR_HISTORY"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|page, _, window, cx| {
                                    let question = tx(cx, "DELETE_ENTIRE_Q_HISTORY");
                                    page.remove_row("chat", "all".into(), question, window, cx);
                                })),
                        )
                    }),
            )
            .children(log)
            .when(self.chat_open, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w(px(220.)).child(Input::new(&self.draft_in).small().w_full()))
                        .child(
                            Button::new("ag-chat-send")
                                .primary()
                                .label(tx(cx, "SEND"))
                                .disabled(self.waiting.is_some() || self.draft.trim().is_empty())
                                .on_click(cx.listener(|page, _, _, cx| page.ask(cx))),
                        ),
                )
                .child(div().flex().child(Self::tick_chip("ag-chat-tell", tx(cx, "AGENT_ACT_TELL_PAGE"), self.tell, cx).on_click(cx.listener(|page, _, _, cx| {
                    page.tell = !page.tell;
                    cx.notify();
                }))))
            })
            .children(act_log)
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
    }

    /// The pending proposals (and the one being decided), oldest first, each with Do / Skip and its expiry.
    fn proposal_cards(&self, cx: &mut Context<Self>) -> Vec<gpui::Div> {
        let theme = cx.theme();
        let (muted, accent) = (theme.muted_foreground, theme.primary);
        let busy = self.deciding.is_some();
        self.actions
            .iter()
            .filter(|p| p.status == "pending" || self.deciding.as_deref() == Some(p.id.as_str()))
            .rev()
            .map(|p| {
                let said = from_server(cx, p.code.as_deref(), Some(p.args.as_slice()), &p.summary);
                let running = self.deciding.as_deref() == Some(p.id.as_str());
                let (yes, no) = (p.id.clone(), p.id.clone());
                let foot = if running {
                    div().text_sm().text_color(muted).child(tx(cx, "AGENT_ACT_STATUS_RUNNING"))
                } else {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new(SharedString::from(format!("ag-act-do-{}", p.id)))
                                .primary()
                                .small()
                                .label(tx(cx, "AGENT_ACT_DO"))
                                .disabled(busy)
                                .on_click(cx.listener(move |page, _, _, cx| page.decide(yes.clone(), true, cx))),
                        )
                        .child(
                            Button::new(SharedString::from(format!("ag-act-skip-{}", p.id)))
                                .small()
                                .label(tx(cx, "AGENT_ACT_SKIP"))
                                .disabled(busy)
                                .on_click(cx.listener(move |page, _, _, cx| page.decide(no.clone(), false, cx))),
                        )
                        .child(div().text_xs().text_color(muted).child(tx_with(cx, "AGENT_ACT_EXPIRES", &[&local_clock(&p.expires)])))
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(accent)
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "AGENT_ACT_PROPOSES")))
                    .child(div().text_sm().child(said))
                    .child(foot)
            })
            .collect()
    }

    /// The decided proposals, folded like the web's `<details>`: summary, state, and a way to the page of a started run.
    fn action_log(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let muted = cx.theme().muted_foreground;
        let codes: Vec<&'static str> = super::PAGES.iter().map(|(code, _)| *code).collect();
        let done: Vec<&Proposal> = self.actions.iter().filter(|p| p.status != "pending").collect();
        if done.is_empty() {
            return None;
        }
        let rows: Vec<gpui::Div> = if self.act_log_open {
            done.iter()
                .map(|p| {
                    let said = from_server(cx, p.code.as_deref(), Some(p.args.as_slice()), &p.summary);
                    let state: SharedString = if p.status == "failed" {
                        let r = &p.result;
                        let why = from_server(cx, r["code"].as_str(), r["args"].as_array().map(Vec::as_slice), r["text"].as_str().unwrap_or_default());
                        tx_with(cx, "AGENT_ACT_STATUS_FAILED", &[why.as_ref()])
                    } else {
                        tx(cx, status_code(&p.status))
                    };
                    let see = (p.status == "done" && !text(&p.result, "id").is_empty()).then(|| page_code(p.result["page"].as_str().unwrap_or_default(), &codes)).flatten();
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .text_color(muted)
                        .child(format!("{said} — {state}"))
                        .children(see.map(|code| {
                            Button::new(SharedString::from(format!("ag-act-see-{}", p.id)))
                                .small()
                                .label(tx(cx, "AGENT_ACT_SEE_RESULT"))
                                .on_click(move |_, _, cx| kit::goto(code, cx))
                        }))
                })
                .collect()
        } else {
            Vec::new()
        };
        let label: SharedString = format!("{} {}", if self.act_log_open { "▾" } else { "▸" }, tx_with(cx, "AGENT_ACT_LOG", &[&done.len().to_string()])).into();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .id("ag-act-log")
                        .cursor_pointer()
                        .text_sm()
                        .text_color(muted)
                        .child(label)
                        .on_click(cx.listener(|page, _, _, cx| {
                            page.act_log_open = !page.act_log_open;
                            cx.notify();
                        })),
                )
                .children(rows),
        )
    }

    fn config_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let auto = self.tick("autoModel");
        let can_act = self.tick("canAct");
        let cheap = tx(cx, "REGULAR_CHEAP_MODEL");
        let model_hint: SharedString = tx_with(cx, "LEAVE_EMPTY_FOLLOW_GENERAL_SETTINGS", &[if auto { cheap.as_ref() } else { "Model" }]);
        let number_fields: Vec<_> =
            AGENT_NUMBER_FIELDS.into_iter().map(|(key, code)| Self::number_field(tx(cx, code), self.form_in.get(key).expect(key), cx)).collect();
        self.card(tx(cx, "AGENT_PERMISSIONS_AND_LIMITS"), cx)
            .child(div().text_xs().text_color(muted).child(tx(cx, "NAME")))
            .child(div().max_w(px(340.)).child(Input::new(&self.form_in["name"]).small().w_full()))
            .child(div().text_xs().text_color(muted).child(tx(cx, "CHOOSE_MODEL")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Self::chip("ag-mode-manual".into(), tx(cx, "MANUAL_ALWAYS_USE_ONE_MODEL"), !auto, cx)
                            .on_click(cx.listener(|page, _, _, cx| page.set_auto_model(false, cx))),
                    )
                    .child(
                        Self::chip("ag-mode-auto".into(), tx(cx, "AUTOMATIC_AGENT_SWITCHES_STRONG_MODEL_HARD"), auto, cx)
                            .on_click(cx.listener(|page, _, _, cx| page.set_auto_model(true, cx))),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(model_hint))
            .child(div().max_w(px(340.)).child(Input::new(&self.form_in["model"]).small().w_full()))
            .when(auto, |d| {
                d.child(div().text_xs().text_color(muted).child(tx(cx, "STRONG_MODEL_SAME_PROVIDER_REQUIRED_AUTO")))
                    .child(div().max_w(px(340.)).child(Input::new(&self.form_in["strongModel"]).small().w_full()))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Self::tick_chip("ag-t-enabled", tx(cx, "ON"), self.tick("enabled"), cx)
                            .on_click(cx.listener(|page, _, _, cx| page.toggle_field("enabled", cx))),
                    )
                    .child(
                        Self::tick_chip("ag-t-remember", tx(cx, "CAN_WRITE_MEMORY"), self.tick("canRemember"), cx)
                            .on_click(cx.listener(|page, _, _, cx| page.toggle_field("canRemember", cx))),
                    )
                    .child(
                        Self::tick_chip("ag-t-search", tx(cx, "CAN_SEARCH_MEMORY"), self.tick("canSearch"), cx)
                            .on_click(cx.listener(|page, _, _, cx| page.toggle_field("canSearch", cx))),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "APP_ITEMS_AGENT_MAY_READ")))
            .child(
                div().flex().flex_wrap().gap_2().children(SECTIONS.iter().map(|(key, code)| {
                    let label: SharedString = match code {
                        Some(code) => tx(cx, code),
                        None => "Link affiliate".into(),
                    };
                    let on = self.sections.iter().any(|s| s == key);
                    let pick = key.to_string();
                    Self::chip(SharedString::from(format!("ag-section-{key}")), label, on, cx)
                        .on_click(cx.listener(move |page, _, _, cx| page.toggle_section(&pick, cx)))
                })),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "AGENT_CAN_ONLY_READ_THESE_ITEMS")))
            .child(
                div().flex().child(
                    Self::tick_chip("ag-t-act", tx(cx, "AGENT_ACT_CAN_PROPOSE"), can_act, cx).on_click(cx.listener(|page, _, _, cx| page.toggle_field("canAct", cx))),
                ),
            )
            .when(can_act, |d| {
                d.child(div().flex().flex_wrap().gap_2().children(ACT_GROUPS.iter().map(|(key, code)| {
                    let on = self.act_groups.iter().any(|s| s == key);
                    let pick = key.to_string();
                    Self::chip(SharedString::from(format!("ag-act-group-{key}")), tx(cx, code), on, cx)
                        .on_click(cx.listener(move |page, _, _, cx| page.toggle_act_group(&pick, cx)))
                })))
            })
            .child(div().text_sm().text_color(muted).child(tx(cx, "AGENT_ACT_CAN_PROPOSE_HINT")))
            .child(div().flex().flex_wrap().gap_3().children(number_fields))
            .child(
                Button::new("ag-config-save")
                    .label(tx(cx, "SAVE"))
                    .primary()
                    .disabled(self.busy)
                    .on_click(cx.listener(|page, _, _, cx| page.save_config(cx))),
            )
    }

    fn limits_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        let fields: Vec<_> = LIMIT_FIELDS.into_iter().map(|(key, code)| Self::number_field(tx(cx, code), self.limits_in.get(key).expect(key), cx)).collect();
        self.card(tx(cx, "GLOBAL_LIMITS_AND_COSTS"), cx)
            .child(div().flex().flex_wrap().gap_3().children(fields))
            .child(
                Button::new("ag-limits-save")
                    .label(tx(cx, "SAVE"))
                    .primary()
                    .disabled(self.busy)
                    .on_click(cx.listener(|page, _, _, cx| page.save_limits(cx))),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "ONCE_LIMIT_REACHED_AGENT_STOPS_CALLING")))
    }

    fn memory_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, line) = (theme.muted_foreground, theme.border);
        let notes: Vec<Value> = self.bundle.as_ref().and_then(|b| b["memory"].as_array().cloned()).unwrap_or_default();
        let rows: Vec<_> = notes
            .iter()
            .map(|n| {
                let id = n["id"].as_i64().map(|i| i.to_string()).unwrap_or_else(|| text(n, "id").to_string());
                let shown = text(n, "text");
                let row = id.clone();
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(div().flex_1().min_w(px(220.)).text_sm().child(shown))
                    .child(
                        Button::new(SharedString::from(format!("ag-memory-del-{id}")))
                            .label(tx(cx, "DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| {
                                let question = tx(cx, "DELETE_THIS_MEMORY");
                                page.remove_row("memory", row.clone(), question, window, cx);
                            })),
                    )
            })
            .collect();
        self.card(tx(cx, "MEMORY"), cx)
            .when(rows.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "NOTHING_YET"))))
            .children(rows)
    }

    fn skills_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, line) = (theme.muted_foreground, theme.border);
        let skills: Vec<Value> = self.bundle.as_ref().and_then(|b| b["skills"].as_array().cloned()).unwrap_or_default();
        let rows: Vec<_> = skills
            .iter()
            .map(|k| {
                let (id, name, body) = (text(k, "id").to_string(), text(k, "name"), text(k, "text"));
                let edit = Skill { id: id.clone(), name: name.to_string(), text: body.to_string() };
                let row = id.clone();
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(220.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(name.clone()))
                            .child(div().text_sm().text_color(muted).child(body)),
                    )
                    .child(
                        Button::new(SharedString::from(format!("ag-skill-edit-{id}")))
                            .label(tx(cx, "EDIT"))
                            .on_click(cx.listener(move |page, _, _, cx| page.edit_skill(edit.clone(), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("ag-skill-del-{id}")))
                            .label(tx(cx, "DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| {
                                let question: SharedString = format!("{} {}?", tx(cx, "DELETE_SKILL"), name).into();
                                page.remove_row("skill", row.clone(), question, window, cx);
                            })),
                    )
            })
            .collect();
        self.card(tx(cx, "AGENT_SKILLS"), cx)
            .children(rows)
            .child(div().text_xs().text_color(muted).child(tx(cx, "SKILL_NAME")))
            .child(div().max_w(px(340.)).child(Input::new(&self.skill_name_in).small().w_full()))
            .child(div().text_xs().text_color(muted).child(tx(cx, "CONTENT")))
            .child(div().h(px(110.)).w_full().child(Textarea::new(&self.skill_text_in).h(px(110.))))
            .child(
                Button::new("ag-skill-save")
                    .label(tx(cx, "SAVE_SKILL"))
                    .primary()
                    .disabled(self.busy || self.skill.name.trim().is_empty() || self.skill.text.trim().is_empty())
                    .on_click(cx.listener(|page, _, _, cx| page.save_skill(cx))),
            )
    }

    fn io_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, accent) = (theme.muted_foreground, theme.primary);
        let pending = self.pending_import.clone();
        self.card(tx(cx, "IMPORT_EXPORT"), cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("ag-export-one")
                            .label(tx(cx, "EXPORT_THIS_AGENT"))
                            .on_click(cx.listener(|page, _, _, cx| page.export_agent(true, cx))),
                    )
                    .child(
                        Button::new("ag-export-all")
                            .label(tx(cx, "EXPORT_ALL"))
                            .on_click(cx.listener(|page, _, _, cx| page.export_agent(false, cx))),
                    )
                    .child(
                        Button::new("ag-export-skills")
                            .label(tx(cx, "EXPORT_SKILLS_ONLY"))
                            .on_click(cx.listener(|page, _, _, cx| page.export_skills(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().text_color(muted).child(tx(cx, "IMPORT_JSON")))
                    .child(
                        Button::new("ag-import-pick")
                            .label(tx(cx, "CHOOSE"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|page, _, _, cx| page.import_pick(cx))),
                    ),
            )
            .when_some(pending.map(|(name, _)| name), |d, name| {
                d.child(div().text_sm().text_color(muted).child(tx(cx, "SKILL_FILE_INSTRUCTIONS_AGENT_WILL_FOLLOW")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().child(name))
                            .child(
                                Button::new("ag-import-run")
                                    .primary()
                                    .label(tx(cx, "IMPORT"))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|page, _, _, cx| page.import_run(cx))),
                            )
                            .child(
                                Button::new("ag-import-cancel")
                                    .label(tx(cx, "CANCEL"))
                                    .on_click(cx.listener(|page, _, _, cx| {
                                        page.pending_import = None;
                                        cx.notify();
                                    })),
                            ),
                    )
            })
            .child(div().text_sm().text_color(muted).child(tx(cx, "EXPORT_CONTAINS_SKILLS_MEMORY_HISTORY_NO")))
            .children(self.busy.then(|| div().text_sm().text_color(accent).child(tx(cx, "WAITING"))))
            .into_any_element()
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.inputs_dirty {
            return;
        }
        self.inputs_dirty = false;
        let sync_map = |map: &HashMap<&'static str, Entity<InputState>>, data: &HashMap<&'static str, String>, window: &mut Window, cx: &mut Context<AgentPage>| {
            for (key, input) in map {
                let want = data.get(key).cloned().unwrap_or_default();
                if input.read(cx).value().as_ref() != want {
                    input.update(cx, |s, cx| s.set_value(want.clone(), window, cx));
                }
            }
        };
        sync_map(&self.form_in, &self.form, window, cx);
        sync_map(&self.limits_in, &self.limits, window, cx);
        if self.skill_name_in.read(cx).value().as_ref() != self.skill.name {
            let want = self.skill.name.clone();
            self.skill_name_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        if self.skill_text_in.read(cx).value().as_ref() != self.skill.text {
            let want = self.skill.text.clone();
            self.skill_text_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        if self.draft_in.read(cx).value().as_ref() != self.draft {
            let want = self.draft.clone();
            self.draft_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
    }
}

impl Render for AgentPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stale = self.seen.map_or(true, |t: Instant| t.elapsed() > HIDDEN);
        self.seen = Some(Instant::now());
        if stale {
            self.refresh(cx);
            self.load_prefs(cx); // again on every return: the AI provider and key may have changed in Settings
        }
        if !self.poll_active {
            self.start_poll(cx);
        }
        self.sync_inputs(window, cx);
        if self.overview.is_none() || self.bundle.is_none() {
            let th = cx.theme();
            let waiting = self
                .card("Agent".into(), cx)
                .children(self.error.clone().map(|e| div().text_sm().text_color(th.danger).child(e)))
                .child(div().text_sm().text_color(th.muted_foreground).child(tx(cx, "DOWNLOADING")));
            // the bots do not need the agent: they stay reachable while it fails to load
            return div().flex().flex_col().gap_4().child(waiting).child(self.bots.clone()).into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.pick_card(cx))
            .child(self.chat_card(cx))
            .child(self.config_card(cx))
            .child(self.limits_card(cx))
            .child(self.memory_card(cx))
            .child(self.skills_card(cx))
            .child(self.io_card(cx))
            .child(self.bots.clone())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn form(pairs: &[(&'static str, &str)]) -> HashMap<&'static str, String> {
        FORM_KEYS.iter().map(|k| (*k, pairs.iter().find(|(p, _)| p == k).map(|(_, v)| v.to_string()).unwrap_or_default())).collect()
    }

    fn limits(pairs: &[(&'static str, &str)]) -> HashMap<&'static str, String> {
        LIMIT_FIELDS.map(|(k, _)| k).into_iter().map(|k| (k, pairs.iter().find(|(p, _)| *p == k).map(|(_, v)| v.to_string()).unwrap_or_default())).collect()
    }

    #[test]
    fn a_save_puts_only_the_fields_changed_here_over_the_stored_agent() {
        let seen = json!({ "id": "a1", "name": "Main", "model": "", "strongModel": "", "maxSteps": 5, "maxTokens": 1000, "history": 6,
            "dailyCalls": 100, "dailyTokens": 0, "enabled": true, "canRemember": true, "canSearch": true, "autoModel": false,
            "canAct": false, "actGroups": [], "sections": ["jobs"] });
        let mut f = bundle_form(&seen);
        f.insert("name", "Main 2".into());
        let mine = agent_body("a1", &f, &["jobs".into()], &[]);
        // elsewhere: actions allowed, a section added, a daily token cap set
        let mut fresh = seen.clone();
        fresh["canAct"] = json!(true);
        fresh["actGroups"] = json!(["open"]);
        fresh["sections"] = json!(["jobs", "watch"]);
        fresh["dailyTokens"] = json!(5000);
        fresh["seen"] = json!("s2");
        let body = agent_write(&fresh, &seen, &mine);
        assert_eq!(body["name"], "Main 2");
        assert_eq!(body["seen"], "s2", "the stamp of the copy written over goes along");
        assert_eq!((&body["canAct"], &body["actGroups"], &body["sections"], &body["dailyTokens"]), (&json!(true), &json!(["open"]), &json!(["jobs", "watch"]), &json!(5000)));
    }

    #[test]
    fn a_limits_save_keeps_a_budget_set_elsewhere() {
        let seen_raw = json!({ "maxAgents": 5, "dailyTokens": 200000, "priceIn": 0, "priceOut": 0, "dailyBudget": 0 });
        let seen = limits_body(&limits_of(&seen_raw));
        let mut mine = limits_of(&seen_raw);
        mine.insert("maxAgents", "8".into());
        let mut fresh = seen_raw.clone();
        fresh["dailyBudget"] = json!(3.5);
        fresh["seen"] = json!("s2");
        let body = kit::changed_over(&fresh, &seen, &limits_body(&mine));
        assert_eq!((&body["maxAgents"], &body["dailyBudget"], &body["seen"]), (&json!(8), &json!(3.5), &json!("s2")));
        assert!(stale_refusal(Some("RECORD_CHANGED_ELSEWHERE")) && stale_refusal(Some("NO_SUCH_AGENT")) && !stale_refusal(None));
    }

    #[test]
    fn numbers_parse_like_the_web_and_clamp_like_the_server() {
        assert_eq!(num_i64(""), 0);
        assert_eq!(num_i64("abc"), 0);
        assert_eq!(num_i64(" 5 "), 5);
        assert_eq!(num_i64("2.7"), 3);
        assert_eq!(num_i64("1e3"), 1000);
        assert_eq!(num_f64("0.4"), 0.4);
        assert_eq!(num_f64("inf"), 0.0);
    }

    #[test]
    fn agent_body_cuts_and_clamps() {
        let long = format!("tên {}", "x".repeat(60));
        let f = form(&[
            ("name", &long),
            ("maxSteps", "0"),
            ("maxTokens", "99999"),
            ("history", "50"),
            ("dailyCalls", ""),
            ("dailyTokens", "999999999"),
            ("enabled", "true"),
            ("canRemember", "false"),
            ("canSearch", "true"),
            ("autoModel", "false"),
        ]);
        let body = agent_body("abc", &f, &["watch".into(), "bogus".into(), "jobs".into()], &[]);
        assert_eq!(body["id"], json!("abc"));
        assert_eq!(body["name"].as_str().unwrap().chars().count(), 40);
        assert!(body["name"].as_str().unwrap().starts_with("tên"));
        assert_eq!(body["maxSteps"], json!(1));
        assert_eq!(body["maxTokens"], json!(8000));
        assert_eq!(body["history"], json!(30));
        assert_eq!(body["dailyCalls"], json!(1));
        assert_eq!(body["dailyTokens"], json!(100_000_000));
        assert_eq!(body["canRemember"], json!(false));
        assert_eq!(body["enabled"], json!(true));
        assert_eq!(body["sections"], json!(["jobs", "watch"]));
    }

    #[test]
    fn agent_body_cuts_models_and_keeps_defaults() {
        let body = agent_body("x", &form(&[("autoModel", "true"), ("strongModel", "  deep  "), ("model", &"m".repeat(90))]), &[], &[]);
        assert_eq!(body["strongModel"], json!("deep"));
        assert_eq!(body["model"].as_str().unwrap().len(), 80);
        assert_eq!(body["autoModel"], json!(true));
        assert_eq!(body["sections"], json!(Vec::<String>::new()));
        assert_eq!(body["maxSteps"], json!(1));
    }

    #[test]
    fn limits_body_sends_ints_and_doubles() {
        let l = limits(&[("maxAgents", "900"), ("dailyTokens", "5"), ("priceIn", "0.5"), ("priceOut", ""), ("dailyBudget", "2000000")]);
        let body = limits_body(&l);
        assert_eq!(body["maxAgents"], json!(50));
        assert_eq!(body["dailyTokens"], json!(1000));
        assert_eq!(body["priceIn"], json!(0.5));
        assert_eq!(body["priceOut"], json!(0.0));
        assert_eq!(body["dailyBudget"], json!(1_000_000.0));
        assert!(body["priceIn"].is_number());
        assert_eq!(limits_body(&limits(&[]))["maxAgents"], json!(1));
    }

    #[test]
    fn section_filter_keeps_server_order() {
        assert_eq!(
            filter_sections(&["watch".into(), "affiliate".into(), "nope".into(), "jobs".into()]),
            vec!["jobs".to_string(), "affiliate".to_string(), "watch".to_string()]
        );
        assert_eq!(filter_sections(&[]), Vec::<String>::new());
    }

    #[test]
    fn tokens_group_every_three_digits() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(1234), "1,234");
        assert_eq!(group(1234567), "1,234,567");
        assert_eq!(group(-4500), "-4,500");
    }

    #[test]
    fn ask_and_skill_bodies_use_the_server_names() {
        let body = ask_body("sao", "ollama", "qwen", "http://127.0.0.1:11434", "", None);
        assert!(body.get("context").is_none()); // the page goes along only when ticked
        assert_eq!(ask_body("a", "", "", "", "", Some("agent"))["context"], json!({ "page": "agent" }));
        assert_eq!(body["text"], json!("sao"));
        assert_eq!(body["provider"], json!("ollama"));
        assert_eq!(body["model"], json!("qwen"));
        assert_eq!(body["url"], json!("http://127.0.0.1:11434"));
        assert_eq!(body["key"], json!(""));
        let skill = Skill { id: "s1".into(), name: "ky-nang".into(), text: "lam A".into() };
        assert_eq!(skill_body(&skill), json!({ "id": "s1", "name": "ky-nang", "text": "lam A" }));
    }

    #[test]
    fn a_plain_skill_list_is_wrapped_for_import() {
        let list = json!([{ "id": "", "name": "a", "text": "b" }]);
        assert_eq!(wrap_import(list.clone()), json!({ "skills": list }));
        let bundle = json!({ "agents": [], "format": 1 });
        assert_eq!(wrap_import(bundle.clone()), bundle);
    }

    #[test]
    fn chat_and_export_paths_read_like_the_server() {
        let turns: Vec<(String, String, String)> = (0..70).map(|i| (format!("r{i}"), String::new(), String::new())).collect();
        let rows = recent(&turns);
        assert_eq!(rows.len(), CHAT_ROWS);
        assert_eq!(rows[0].0, "r10");
        assert_eq!(recent(&[]).len(), 0);
        assert_eq!(agent_path("a b"), "/api/agent/agents/a%20b");
        assert_eq!(export_url(true, "x y"), "/api/agent/export?id=x%20y");
        assert_eq!(export_url(false, "x"), "/api/agent/export");
        assert_eq!(file_url(Path::new(r"C:\Users\me\AppData\Local\Temp\vt-agent-skills.json")), "file:///C:/Users/me/AppData/Local/Temp/vt-agent-skills.json");
    }

    #[test]
    fn parses_chat_rows() {
        let bundle = json!({ "chat": [{ "role": "user", "text": "chao", "who": "telegram:42" }, { "role": "agent", "text": "xin", "who": "" }, { "role": "user" }] });
        let chat = parse_chat(&bundle);
        assert_eq!(chat.len(), 3);
        assert_eq!(chat[0], ("user".into(), "chao".into(), "telegram:42".into()));
        assert_eq!(chat[2].1, "");
        assert_eq!(parse_chat(&json!({})), Vec::new());
    }

    #[test]
    fn form_mirrors_every_agent_config_key() {
        let agent = json!({
            "id": "abc", "name": "Tro ly", "model": "", "canRemember": false, "canSearch": true,
            "maxSteps": 4, "maxTokens": 1000, "history": 10, "dailyCalls": 50, "dailyTokens": 0,
            "enabled": true, "autoModel": false, "strongModel": "big", "sections": ["jobs"]
        });
        let f = bundle_form(&agent);
        assert_eq!(f.len(), FORM_KEYS.len());
        assert_eq!(f["name"], "Tro ly");
        assert_eq!(f["maxSteps"], "4");
        assert_eq!(f["dailyTokens"], "0");
        assert_eq!(f["canRemember"], "false");
        assert_eq!(f["autoModel"], "false");
        assert_eq!(f["strongModel"], "big");
        assert_eq!(f["history"], "10");
        assert!(!f.contains_key("sections"));
    }

    #[test]
    fn act_rights_go_out_with_every_save() {
        let body = agent_body("a", &form(&[("canAct", "true")]), &[], &["workflow".into(), "bogus".into(), "open".into()]);
        assert_eq!(body["canAct"], json!(true));
        assert_eq!(body["actGroups"], json!(["open", "workflow"]));
        let off = agent_body("a", &form(&[]), &[], &[]);
        assert_eq!(off["canAct"], json!(false));
        assert_eq!(off["actGroups"], json!(Vec::<String>::new()));
        assert_eq!(bundle_form(&json!({ "canAct": true }))["canAct"], "true");
    }

    #[test]
    fn proposals_parse_and_decide() {
        let list = json!([
            { "id": "p2", "action": "open_video", "status": "pending", "summary": "Mở trang Video", "summaryCode": "AGENT_ACT_SUM_OPEN_VIDEO",
              "summaryArgs": ["https://x.test/v", "en"], "expires": "2026-12-22T10:05:00.1234567Z", "result": null },
            { "id": "p1", "status": "failed", "summary": "s", "summaryCode": null, "result": { "ok": false, "code": "AGENT_ACT_WORKFLOW_NOT_FOUND", "text": "t", "args": ["f"] } },
            { "status": "done" }
        ]);
        let got = parse_proposals(&list);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].id, "p2");
        assert_eq!(got[0].code.as_deref(), Some("AGENT_ACT_SUM_OPEN_VIDEO"));
        assert_eq!(got[0].args, vec![json!("https://x.test/v"), json!("en")]);
        assert_eq!(got[0].expires, "2026-12-22T10:05:00.1234567Z");
        assert!(got[0].result.is_null());
        assert_eq!(got[1].code, None);
        assert_eq!(got[1].result["code"], json!("AGENT_ACT_WORKFLOW_NOT_FOUND"));
        assert_eq!(parse_proposals(&json!({})), Vec::new());
        assert_eq!(decide_body(true), json!({ "do": true }));
        assert_eq!(decide_body(false), json!({ "do": false }));
    }

    #[test]
    fn status_codes_match_the_web() {
        assert_eq!(status_code("done"), "AGENT_ACT_STATUS_DONE");
        assert_eq!(status_code("failed"), "AGENT_ACT_STATUS_FAILED");
        assert_eq!(status_code("dropped"), "AGENT_ACT_STATUS_DROPPED");
        assert_eq!(status_code("expired"), "AGENT_ACT_STATUS_EXPIRED");
        assert_eq!(status_code("running"), "AGENT_ACT_STATUS_RUNNING");
        assert_eq!(status_code("pending"), "AGENT_ACT_STATUS_RUNNING");
    }

    #[test]
    fn an_open_result_finds_its_page_here() {
        let codes = ["OVERVIEW", "VIDEO", "POSTING_SCHEDULE", "HISTORY", "SKILL_STORE"];
        let video = json!({ "page": "video", "video": { "srcMode": "link", "url": "https://x.test/v", "tgt": "en" } });
        assert_eq!(open_plan(&video, &codes), (Some("VIDEO"), Some("https://x.test/v".to_string())));
        let post = json!({ "page": "post", "draft": { "title": "t", "description": "d" } });
        assert_eq!(open_plan(&post, &codes), (Some("POSTING_SCHEDULE"), None));
        assert_eq!(open_plan(&json!({ "page": "home" }), &codes), (Some("OVERVIEW"), None));
        assert_eq!(open_plan(&json!({ "page": "market" }), &codes), (Some("SKILL_STORE"), None));
        assert_eq!(open_plan(&json!({ "page": "thumbnail" }), &codes), (None, None)); // no such page in this window
        assert_eq!(page_code("history", &codes), Some("HISTORY"));
        assert_eq!(page_code("", &codes), None);
    }

    #[test]
    fn expiry_reads_a_utc_instant_only() {
        assert_eq!(utc_fields("2026-12-22T10:05:09.1234567Z"), Some((2026, 12, 22, 10, 5, 9)));
        assert_eq!(utc_fields("2026-12-22T10:05:09Z"), Some((2026, 12, 22, 10, 5, 9)));
        assert_eq!(utc_fields("2026-12-22T10:05:09+07:00"), None);
        assert_eq!(utc_fields("soon"), None);
        assert_eq!(local_clock("2026-12-22T10:05:09+07:00"), "10:05:09");
        assert_eq!(local_clock(""), "");
        assert_eq!(local_clock("2026-12-22T10:05:09Z").len(), 8);
    }

    #[test]
    fn ask_reads_the_provider_from_the_general_settings() {
        let prefs = json!({
            "values": { "vt-settings": r#"{"refine":"gemini","rmodel":"gemini-2.5-flash","rurl":"https://generativelanguage.googleapis.com"}"# },
            "keys": { "gemini|https://generativelanguage.googleapis.com": "secret" }
        });
        assert_eq!(prefs_ai(&prefs), ("gemini".into(), "gemini-2.5-flash".into(), "https://generativelanguage.googleapis.com".into(), "secret".into()));
        assert_eq!(prefs_ai(&json!({})), (String::new(), String::new(), String::new(), String::new()));
        let broken = json!({ "values": { "vt-settings": "not json" }, "keys": {} });
        assert_eq!(prefs_ai(&broken).0, "");
    }
}
