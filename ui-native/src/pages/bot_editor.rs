//! One bot, opened from the list in `bots.rs` (frontend/src/modules/auto/agent/bots/BotEditor.jsx and its tabs):
//! name, switch, token and the check; Discord channels; people, admin and Discord roles; notices; the command log.
//! Everything but the people list is kept in the form until Save, which sends the whole bot back with the typed
//! token and the typed AI key (null keeps the stored one). The skills tab picks the agent that answers and which of
//! its skills the bot may use; the AI tab picks provider, model, address and the bot's own key (only whether one is
//! stored is shown).
//! Left for later: the Telegram manager section, the Discord member search by name, the token guide.
use gpui::{div, prelude::*, px, App, Context, Entity, EventEmitter, FontWeight, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputContentType, InputEvent, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use super::agent::SECTIONS;
use super::settings::PROVIDERS;
use crate::kit::{self, encode, from_server, request, tx, tx_with, Method};

const EVENTS: [(&str, &str); 4] = [
    ("job_done", "BOT_EVENT_JOB_DONE_LABEL"),
    ("job_failed", "BOT_EVENT_JOB_FAILED_LABEL"),
    ("post_done", "BOT_EVENT_POST_DONE_LABEL"),
    ("post_failed", "BOT_EVENT_POST_FAILED_LABEL"),
];
const COMMANDS: [(&str, &str); 7] = [
    ("!help", "BOT_CMD_HELP"),
    ("!id", "BOT_CMD_ID"),
    ("!status", "BOT_CMD_STATUS"),
    ("!jobs", "BOT_CMD_JOBS"),
    ("!stop <id>", "BOT_CMD_STOP"),
    ("!run <workflow>", "BOT_CMD_RUN"),
    ("!retry <id>", "BOT_CMD_RETRY"),
];

/// What the editor tells the list.
pub enum Done {
    Saved,
    Gone,
}

// ---- the form, as plain JSON (tested below) ----

/// A typed secret, or null: an empty box keeps what is stored.
fn typed(secret: &str) -> Value {
    let t = secret.trim();
    if t.is_empty() { Value::Null } else { json!(t) }
}

/// The body of `PUT /api/bots/{id}` for Save: the whole form, with the typed token and AI key (empty keeps the stored).
/// `seen`: the stamp of the bot row the body was built from; the server refuses (409) a bot changed since.
fn save_body(form: &Value, token: &str, key: &str, seen: &Value) -> Value {
    json!({ "bot": form, "token": typed(token), "key": typed(key), "seen": seen })
}

/// A save refused because the bot changed or was deleted elsewhere after it was read: read it again, never retry.
fn stale_bot(code: Option<&str>) -> bool {
    matches!(code, Some("RECORD_CHANGED_ELSEWHERE" | "NO_SUCH_BOT"))
}

/// Another agent answers: the skills picked for the old one mean nothing, so the bot gets every skill again.
fn pick_agent(form: &mut Value, id: &str) {
    form["agent"] = json!(id);
    form["skills"] = Value::Null;
}

/// "Use every skill" (null) on, or off with every skill of the agent ticked to start from.
fn all_skills(form: &mut Value, on: bool, ids: &[String]) {
    form["skills"] = if on { Value::Null } else { json!(ids) };
}

/// One skill ticked or unticked; nothing happens while the bot uses every skill.
fn set_skill(form: &mut Value, id: &str, on: bool) {
    if form["skills"].is_null() {
        return;
    }
    let mut mine: Vec<Value> = list(form, "skills").into_iter().filter(|x| x != id).collect();
    if on {
        mine.push(json!(id));
    }
    form["skills"] = json!(mine);
}

/// People are saved at once and on their own: the last saved bot with only its users changed.
fn users_body(saved: &Value, users: Vec<Value>, seen: &Value) -> Value {
    let mut bot = saved.clone();
    bot["users"] = json!(users);
    json!({ "bot": bot, "token": null, "key": null, "seen": seen })
}

/// The form with the server's newer bot taken for every field not changed in the form since `base`: what is being
/// edited stays, the rest (a switch from the list, what the server stored) comes in.
fn merged(form: &Value, base: &Value, newer: &Value) -> Value {
    let mut out = form.clone();
    for (key, value) in newer.as_object().into_iter().flatten() {
        if form[key] == base[key] {
            out[key] = value.clone();
        }
    }
    out
}

fn list(v: &Value, key: &str) -> Vec<Value> {
    v[key].as_array().cloned().unwrap_or_default()
}

fn s(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

#[derive(Debug, PartialEq, Clone)]
struct Chan {
    id: String,
    name: String,
    /// Missing in a channel only saved, never checked: then nothing is known against it.
    can_read: bool,
    can_send: bool,
}

#[derive(Debug, PartialEq, Clone)]
struct Guild {
    id: String,
    name: String,
    channels: Vec<Chan>,
    roles: Vec<(String, String)>,
}

/// The servers the check found, with what is saved but was not found (no check yet, or the bot lost sight of it).
fn servers(info: Option<&Value>, form: &Value, saved_earlier: &str) -> Vec<Guild> {
    let mut all: Vec<Guild> = info
        .map(|i| list(i, "guilds"))
        .unwrap_or_default()
        .iter()
        .map(|g| Guild {
            id: s(g, "id"),
            name: s(g, "name"),
            channels: list(g, "channels")
                .iter()
                .map(|c| Chan { id: s(c, "id"), name: s(c, "name"), can_read: c["canRead"] != false, can_send: c["canSend"] != false })
                .collect(),
            roles: list(g, "roles").iter().map(|r| (s(r, "id"), s(r, "name"))).collect(),
        })
        .collect();
    let of = |x: &Value, all: &mut Vec<Guild>| -> usize {
        let id = s(x, "guildId");
        if let Some(at) = all.iter().position(|g| g.id == id) {
            return at;
        }
        let name = [s(x, "guildName"), id.clone()].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| saved_earlier.to_string());
        all.push(Guild { id, name, channels: Vec::new(), roles: Vec::new() });
        all.len() - 1
    };
    for c in list(form, "channels") {
        let at = of(&c, &mut all);
        let (id, name) = (s(&c, "id"), s(&c, "name"));
        if !all[at].channels.iter().any(|x| x.id == id) {
            let name = if name.is_empty() { id.clone() } else { name };
            all[at].channels.push(Chan { id, name, can_read: true, can_send: true });
        }
    }
    for r in list(form, "roles") {
        let at = of(&r, &mut all);
        let (id, name) = (s(&r, "id"), s(&r, "name"));
        if !all[at].roles.iter().any(|x| x.0 == id) {
            let name = if name.is_empty() { id.clone() } else { name };
            all[at].roles.push((id, name));
        }
    }
    all
}

/// Ticks `push` (gets notices) or `pull` (reads and answers) of a channel; a channel with neither is dropped.
fn set_channel(form: &mut Value, guild: (&str, &str), chan: (&str, &str), key: &str, on: bool) {
    let now = list(form, "channels");
    let mut next = now.iter().find(|x| x["id"] == chan.0).cloned().unwrap_or_else(
        || json!({ "id": chan.0, "name": chan.1, "guildId": guild.0, "guildName": guild.1, "push": false, "pull": false }),
    );
    next[key] = json!(on);
    let mut out: Vec<Value> = now.into_iter().filter(|x| x["id"] != chan.0).collect();
    if next["push"] == true || next["pull"] == true {
        out.push(next);
    }
    form["channels"] = json!(out);
}

/// Gives a Discord role a level ("user" or "admin"); an empty level drops it.
fn set_role(form: &mut Value, guild: &str, role: (&str, &str), level: &str) {
    let now = list(form, "roles");
    let mut next = now
        .iter()
        .find(|x| x["id"] == role.0)
        .cloned()
        .unwrap_or_else(|| json!({ "id": role.0, "name": role.1, "guildId": guild, "level": "user" }));
    next["level"] = json!(level);
    let mut out: Vec<Value> = now.into_iter().filter(|x| x["id"] != role.0).collect();
    if !level.is_empty() {
        out.push(next);
    }
    form["roles"] = json!(out);
}

/// Where one event is told; empty = off.
fn set_event(form: &mut Value, event: &str, to: &str) {
    let mut out: Vec<Value> = list(form, "events").into_iter().filter(|e| e["event"] != event).collect();
    if !to.is_empty() {
        out.push(json!({ "event": event, "to": to }));
    }
    form["events"] = json!(out);
}

/// Where this bot may write on its own: its push channels (Discord), its admin or the people it allows (Telegram).
fn places(form: &Value) -> Vec<(String, String)> {
    if form["platform"] == "discord" {
        return list(form, "channels")
            .iter()
            .filter(|c| c["push"] == true)
            .map(|c| {
                let name = s(c, "name");
                (s(c, "id"), format!("#{}", if name.is_empty() { s(c, "id") } else { name }))
            })
            .collect();
    }
    let admin = s(form, "admin");
    let mut out: Vec<(String, String)> = if admin.is_empty() { Vec::new() } else { vec![(admin.clone(), format!("Admin ({admin})"))] };
    for u in list(form, "users").iter().filter(|u| u["id"] != admin.as_str()) {
        let (id, name) = (s(u, "id"), s(u, "name"));
        out.push((id.clone(), if name.is_empty() { id } else { format!("{name} ({id})") }));
    }
    out
}

#[derive(Clone, Copy)]
enum Right {
    Notes,
    Strong,
    Section(&'static str),
}

/// One right switched on a person or a role.
fn toggled(value: &Value, right: Right) -> Value {
    let mut v = value.clone();
    match right {
        Right::Notes => v["readNotes"] = json!(v["readNotes"] != true),
        Right::Strong => v["strongModel"] = json!(v["strongModel"] != true),
        Right::Section(key) => {
            let mut all = list(&v, "sections");
            match all.iter().position(|x| x == key) {
                Some(at) => {
                    all.remove(at);
                }
                None => all.push(json!(key)),
            }
            v["sections"] = json!(all);
        }
    }
    v
}

/// The users with one added or replaced (by id).
fn with_user(users: &[Value], one: Value) -> Vec<Value> {
    if users.iter().any(|u| u["id"] == one["id"]) {
        users.iter().map(|u| if u["id"] == one["id"] { one.clone() } else { u.clone() }).collect()
    } else {
        users.iter().cloned().chain([one]).collect()
    }
}

// ---- the view ----

#[derive(Clone)]
enum Target {
    User(String),
    Role(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Overview,
    Channels,
    People,
    Skills,
    Ai,
    Notify,
    Log,
}

pub struct BotEditor {
    /// The bot's row of the list as the server last sent it: `{bot, hasToken, state…, stranger}`.
    entry: Value,
    form: Value,
    token: String,
    who_id: String,
    who_name: String,
    /// What the last check found.
    info: Option<Value>,
    /// The agent that answers: which rights a person may be given (`canSearch`, `autoModel`, `sections`).
    agent: Value,
    /// `GET /api/agent` → `agents`: who may answer ({id, name}); and the skills of the bot's agent ({id, name}).
    agents: Vec<Value>,
    skills: Vec<Value>,
    /// A typed AI key, sent with Save; empty keeps the stored one.
    key: String,
    log: Option<Vec<Value>>,
    tab: Tab,
    leave: bool,
    msg: Option<(bool, SharedString)>,
    refill: bool,
    clear_who: bool,
    /// A people save is out: the next one waits, or it would be built without this one's change.
    saving_users: bool,
    name_in: Entity<InputState>,
    token_in: Entity<InputState>,
    admin_in: Entity<InputState>,
    who_id_in: Entity<InputState>,
    who_name_in: Entity<InputState>,
    model_in: Entity<InputState>,
    url_in: Entity<InputState>,
    key_in: Entity<InputState>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<Done> for BotEditor {}

pub fn new(entry: Value, window: &mut Window, cx: &mut App) -> Entity<BotEditor> {
    cx.new(|cx: &mut Context<BotEditor>| {
        let mut subs = Vec::new();
        let mut input = |placeholder: Option<&str>, put: fn(&mut BotEditor, String), max: usize, secret: bool, cx: &mut Context<BotEditor>| {
            let state = cx.new(|cx| {
                let s = InputState::new(window, cx).masked(secret);
                match placeholder {
                    Some(code) => s.placeholder(tx(cx, code)),
                    None => s,
                }
            });
            subs.push(cx.subscribe(&state, move |page: &mut BotEditor, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let (kept, was_cut) = kit::cut(&input.read(cx).value(), max);
                    put(page, kept);
                    page.refill |= was_cut; // the box must not keep showing what is not sent
                    cx.notify();
                }
            }));
            state
        };
        let name_in = input(None, |p, v| p.form["name"] = json!(v), 40, false, cx);
        let token_in = input(None, |p, v| p.token = v, 200, true, cx);
        let admin_in = input(Some("YOUR_ID_DIGITS"), |p, v| p.form["admin"] = json!(v), 25, false, cx);
        let who_id_in = input(Some("ID_DIGITS"), |p, v| p.who_id = v, 25, false, cx);
        let who_name_in = input(Some("FRIENDLY_NAME"), |p, v| p.who_name = v, 40, false, cx);
        let model_in = input(None, |p, v| p.form["model"] = json!(v), 100, false, cx);
        let url_in = input(None, |p, v| p.form["url"] = json!(v), 300, false, cx);
        let key_in = input(None, |p, v| p.key = v, 300, true, cx);
        request(cx, Method::Get, "/api/agent", |page: &mut BotEditor, answer, _| {
            page.agents = answer.map(|v| list(&v, "agents")).unwrap_or_default();
        });
        let mut page = BotEditor {
            form: entry["bot"].clone(),
            entry,
            token: String::new(),
            who_id: String::new(),
            who_name: String::new(),
            info: None,
            agent: Value::Null,
            agents: Vec::new(),
            skills: Vec::new(),
            key: String::new(),
            log: None,
            tab: Tab::Overview,
            leave: false,
            msg: None,
            refill: true,
            clear_who: false,
            saving_users: false,
            name_in,
            token_in,
            admin_in,
            who_id_in,
            who_name_in,
            model_in,
            url_in,
            key_in,
            _subs: subs,
        };
        page.load_agent(cx);
        page
    })
}

impl BotEditor {
    /// For screenshots: the tab by its place, 0 the first.
    pub fn show_tab(&mut self, at: usize) {
        self.tab = [Tab::Overview, Tab::Channels, Tab::People, Tab::Skills, Tab::Ai, Tab::Notify, Tab::Log][at.min(6)];
    }

    pub fn id(&self) -> String {
        s(&self.entry["bot"], "id")
    }

    /// A newer row from the list: its state line, refused id and saved bot. What is being edited in the form stays.
    pub fn fresh(&mut self, entry: Value, cx: &mut Context<Self>) {
        self.take(&self.entry["bot"].clone(), entry);
        cx.notify();
    }

    /// Takes a newer row (`{bot, hasToken, state…}`) over the bot the form was last based on.
    fn take(&mut self, base: &Value, entry: Value) {
        let form = merged(&self.form, base, &entry["bot"]);
        self.refill |= ["name", "admin", "model", "url"].iter().any(|k| form[k] != self.form[k]);
        self.form = form;
        self.entry = entry;
    }

    fn url(&self) -> String {
        format!("/api/bots/{}", encode(&self.id()))
    }

    fn discord(&self) -> bool {
        self.form["platform"] == "discord"
    }

    fn fail(&mut self, e: String) {
        self.msg = Some((false, e.into()));
    }

    /// After a stale refusal: the stored row comes in under the server's sentence; fields typed here stay (`fresh`).
    fn reload_after(&mut self, code: Option<&str>, cx: &mut Context<Self>) {
        if !stale_bot(code) {
            return;
        }
        super::bots::fresh_entry(cx, self.id(), |page, fresh, cx| {
            if let Ok(Some(entry)) = fresh {
                page.fresh(entry, cx);
            }
        });
    }

    /// The bot's agent: the rights it can give (`agent`) and the skills the bot may be limited to (`skills`).
    fn load_agent(&mut self, cx: &mut Context<Self>) {
        let asked = s(&self.form, "agent");
        request(cx, Method::Get, format!("/api/agent/agents/{}", encode(&asked)), move |page: &mut BotEditor, answer, _| {
            if s(&page.form, "agent") != asked {
                return; // the agent was changed again while this was on its way
            }
            page.agent = answer.as_ref().map(|v| v["agent"].clone()).unwrap_or(Value::Null);
            page.skills = answer.map(|v| list(&v, "skills")).unwrap_or_default();
        });
    }

    /// Save: the bot as stored now, with only the fields changed in the form since it was based on it (a user removed
    /// or the bot switched off elsewhere stays so); a bot deleted elsewhere is not written back.
    fn save(&mut self, cx: &mut Context<Self>) {
        let (sent, token, key, base, url) = (self.form.clone(), self.token.clone(), self.key.clone(), self.entry["bot"].clone(), self.url());
        super::bots::fresh_entry(cx, self.id(), move |page, fresh, cx| match fresh {
            Ok(Some(entry)) => {
                let body = save_body(&kit::changed_over(&entry["bot"], &base, &sent), &token, &key, &entry["seen"]);
                kit::request_coded(cx, Method::Put(body), url, move |page, answer, cx| match answer {
                    Ok(x) => {
                        page.take(&sent, x); // edits made while waiting stay
                        if page.token == token {
                            page.token.clear();
                            page.refill = true;
                        }
                        if page.key == key {
                            page.key.clear();
                            page.refill = true;
                        }
                        page.msg = Some((true, tx(cx, "SAVED")));
                        cx.emit(Done::Saved);
                    }
                    Err((code, e)) => {
                        page.fail(e);
                        page.reload_after(code.as_deref(), cx);
                    }
                });
            }
            Ok(None) => page.fail(tx(cx, "NO_SUCH_BOT").to_string()),
            Err(e) => page.fail(e),
        });
    }

    /// People are saved at once: `change` is applied to the users stored now, not to the list this window holds.
    fn save_users(&mut self, change: impl FnOnce(Vec<Value>) -> Vec<Value> + 'static, cx: &mut Context<Self>) {
        if self.saving_users {
            return;
        }
        self.saving_users = true;
        let url = self.url();
        super::bots::fresh_entry(cx, self.id(), move |page, fresh, cx| {
            let entry = match fresh {
                Ok(Some(entry)) => entry,
                Ok(None) => {
                    page.saving_users = false;
                    return page.fail(tx(cx, "NO_SUCH_BOT").to_string());
                }
                Err(e) => {
                    page.saving_users = false;
                    return page.fail(e);
                }
            };
            let users = change(list(&entry["bot"], "users"));
            kit::request_coded(cx, Method::Put(users_body(&entry["bot"], users, &entry["seen"])), url, |page, answer, cx| {
                page.saving_users = false;
                match answer {
                    Ok(x) => {
                        page.form["users"] = x["bot"]["users"].clone();
                        page.entry = x;
                        page.msg = None;
                        page.clear_who = true;
                        // set_value sends no Change: without this Add stayed live on the id just added, under empty boxes
                        page.who_id.clear();
                        page.who_name.clear();
                        cx.emit(Done::Saved);
                    }
                    Err((code, e)) => {
                        page.fail(e);
                        page.reload_after(code.as_deref(), cx);
                    }
                }
            });
        });
    }

    /// A typed token that Discord or Telegram accepts is kept, so the next steps can use it.
    fn check(&mut self, cx: &mut Context<Self>) {
        let body = json!({ "token": typed(&self.token) });
        request(cx, Method::Post(body), format!("{}/check", self.url()), |page, answer, cx| match answer {
            Ok(x) => {
                page.info = Some(x);
                if page.token.trim().is_empty() {
                    page.msg = None;
                } else {
                    page.save(cx);
                }
            }
            Err(e) => {
                page.info = None;
                page.fail(e);
            }
        });
    }

    fn test(&mut self, channel: String, cx: &mut Context<Self>) {
        request(cx, Method::Post(json!({ "channel": channel })), format!("{}/test", self.url()), |page, answer, cx| match answer {
            Ok(_) => page.msg = Some((true, tx(cx, "TEST_MESSAGE_SENT"))),
            Err(e) => page.fail(e),
        });
    }

    fn load_log(&mut self, cx: &mut Context<Self>) {
        kit::poll(cx, format!("{}/log", self.url()), |page, answer, _| match answer {
            Ok(x) => page.log = Some(x.as_array().cloned().unwrap_or_default()),
            Err(e) => {
                page.log = Some(Vec::new()); // not None: the next frame would ask again, and again
                page.fail(e);
            }
        });
    }

    /// Asks first, then runs `then`.
    fn confirm(&mut self, question: SharedString, yes: &str, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        let buttons = [tx(cx, yes), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await == Ok(0) {
                this.update(cx, then).ok();
            }
        })
        .detach();
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let leave = self.leave && self.discord();
        let question = tx_with(cx, if leave { "DELETE_BOT_LEAVE_ALL_SERVERS" } else { "DELETE_BOT_FORGET_ITS_TOKEN" }, &[&s(&self.form, "name")]);
        let path = format!("{}{}", self.url(), if leave { "?leave=true" } else { "" });
        self.confirm(question, "DELETE", window, cx, move |_, cx| {
            request(cx, Method::Delete, path, |page, answer, cx| match answer {
                Ok(_) => cx.emit(Done::Gone),
                Err(e) => page.fail(e),
            });
        });
    }

    fn toggle_right(&mut self, target: Target, right: Right, cx: &mut Context<Self>) {
        match target {
            Target::User(id) => self.save_users(
                move |users| match users.iter().find(|u| u["id"] == id.as_str()) {
                    Some(u) => with_user(&users, toggled(u, right)),
                    None => users, // removed elsewhere: stays removed
                },
                cx,
            ),
            Target::Role(id) => {
                let roles: Vec<Value> = list(&self.form, "roles").iter().map(|r| if r["id"] == id.as_str() { toggled(r, right) } else { r.clone() }).collect();
                self.form["roles"] = json!(roles);
                cx.notify();
            }
        }
    }

    fn add_user(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        let platform = self.form["platform"].clone();
        self.save_users(
            move |users| {
                let one = match users.iter().find(|u| u["id"] == id.as_str()) {
                    Some(u) => {
                        let mut u = u.clone();
                        u["name"] = json!(name);
                        u
                    }
                    None => json!({ "platform": platform, "id": id, "name": name }),
                };
                with_user(&users, one)
            },
            cx,
        );
    }

    // ---- drawing ----

    fn hint(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
        div().text_sm().text_color(cx.theme().muted_foreground).child(text.into())
    }

    fn heading(text: impl Into<SharedString>) -> gpui::Div {
        div().pt_2().font_weight(FontWeight::SEMIBOLD).child(text.into())
    }

    fn alert(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
        div().text_sm().text_color(cx.theme().danger).child(text.into())
    }

    /// A tick box; a disabled one that is off cannot be ticked.
    fn tick(id: String, label: impl Into<SharedString>, on: bool, off: bool, cx: &App) -> gpui::Stateful<gpui::Div> {
        let theme = cx.theme();
        div()
            .id(SharedString::from(id))
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .text_sm()
            .when(on, |d| d.text_color(theme.primary))
            .when(!on, |d| d.text_color(theme.muted_foreground))
            .when(off && !on, |d| d.opacity(0.5))
            .when(!(off && !on), |d| d.cursor_pointer())
            .child(format!("{} {}", if on { "☑" } else { "☐" }, label.into()))
    }

    fn rights(&self, prefix: &str, value: &Value, target: Target, cx: &mut Context<Self>) -> gpui::Div {
        let agent = &self.agent;
        let mut boxes: Vec<(String, SharedString, Right, bool, bool)> = vec![
            ("notes".into(), tx(cx, "READ_MEMORY"), Right::Notes, value["readNotes"] == true, agent["canSearch"] != true),
            ("strong".into(), tx(cx, "STRONG_MODEL"), Right::Strong, value["strongModel"] == true, agent["autoModel"] != true),
        ];
        let mine = list(value, "sections");
        let allowed = list(agent, "sections");
        for (key, code) in SECTIONS {
            let label: SharedString = code.map_or_else(|| "Link affiliate".into(), |c| tx(cx, c));
            boxes.push((key.into(), label, Right::Section(key), mine.iter().any(|x| x == key), !allowed.iter().any(|x| x == key)));
        }
        div().flex().flex_wrap().gap_1().children(boxes.into_iter().map(|(key, label, right, on, off)| {
            let target = target.clone();
            let tick = Self::tick(format!("{prefix}-{key}"), label, on, off, cx);
            if off && !on {
                tick.into_any_element()
            } else {
                tick.on_click(cx.listener(move |page, _, _, cx| page.toggle_right(target.clone(), right, cx))).into_any_element()
            }
        }))
    }

    fn overview(&self, cx: &mut Context<Self>) -> gpui::Div {
        let discord = self.discord();
        let has_token = self.entry["hasToken"] == true;
        let enabled = self.form["enabled"] == true;
        let leave = self.leave;
        let mut token_label = "Bot token".to_string();
        if has_token {
            token_label = format!("{token_label} {}", tx(cx, "SAVED_2"));
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::hint(tx(cx, "BOT_NAME"), cx))
            .child(div().w(px(260.)).child(Input::new(&self.name_in).small().w_full()))
            .child(
                Self::tick("bot-ed-enabled".into(), tx(cx, if discord { "ENABLE_DISCORD" } else { "ENABLE_TELEGRAM" }), enabled, false, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.form["enabled"] = json!(!enabled);
                        cx.notify();
                    })),
            )
            .when(discord, |d| d.child(Self::hint(format!("{} {}", tx_with(cx, "STEP", &["1"]), tx(cx, "PASTE_BOT_TOKEN_THEN_CLICK_CHECK")), cx)))
            .child(Self::hint(token_label, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(320.)).child(Input::new(&self.token_in).small().w_full().content_type(InputContentType::Password)))
                    .child(
                        Button::new("bot-ed-check")
                            .small()
                            .label(tx(cx, "CHECK"))
                            .disabled(!has_token && self.token.trim().is_empty())
                            .on_click(cx.listener(|page, _, _, cx| page.check(cx))),
                    ),
            )
            .children(self.info.as_ref().map(|i| {
                div().text_sm().text_color(cx.theme().success).child(tx_with(cx, "TOKEN_WORKS_BOT", &[&s(&i["bot"], "name")]))
            }))
            .when(discord && self.info.is_some(), |d| d.child(Self::hint(tx(cx, "BOT_NEXT_CHANNELS_TAB"), cx)))
            .child(
                div().flex().items_center().gap_2().pt_2().child(
                    Button::new("bot-ed-delete")
                        .small()
                        .danger()
                        .label(tx(cx, "DELETE_THIS_BOT"))
                        .on_click(cx.listener(|page, _, window, cx| page.remove(window, cx))),
                ),
            )
            .when(discord, |d| {
                d.child(Self::tick("bot-ed-leave".into(), tx(cx, "WHEN_DELETING_LEAVE_EVERY_SERVER_FIRST"), leave, false, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.leave = !leave;
                        cx.notify();
                    },
                )))
            })
    }

    fn channels(&self, cx: &mut Context<Self>) -> gpui::Div {
        let all = servers(self.info.as_ref(), &self.form, &tx(cx, "SAVED_EARLIER"));
        let saved = list(&self.form, "channels");
        let can_test = self.entry["hasToken"] == true;
        let mut out = div().flex().flex_col().gap_2();
        if let Some(info) = &self.info {
            if info["intentOff"] == true {
                out = out.child(Self::alert(
                    tx_with(cx, "MESSAGE_CONTENT_INTENT_OFF_SWITCH_ON", &["discord.com/developers/applications", "Bot", "Message Content Intent"]),
                    cx,
                ));
            }
            if list(info, "guilds").is_empty() {
                out = out.child(Self::alert(tx(cx, "BOT_IN_NO_SERVER_YET_OPEN_INVITE"), cx));
            }
            let invite = s(info, "invite");
            // only Discord's own page: the address came from the server, but a browser is about to open it
            if invite.starts_with("https://discord.com/") {
                out = out.child(
                    div().child(
                        Button::new("bot-ed-invite")
                            .small()
                            .label(tx(cx, "OPEN_INVITE_LINK_ADD_BOT_SERVER"))
                            .on_click(move |_, _, cx| cx.open_url(&invite)),
                    ),
                );
            }
        }
        out = out
            .child(Self::heading(tx(cx, "CHANNELS")))
            .child(Self::hint(format!("{} {}", tx_with(cx, "STEP", &["2"]), tx(cx, "TICK_CHANNELS_BOT_SENDS_AND_READS")), cx));
        if all.iter().all(|g| g.channels.is_empty()) {
            out = out.child(Self::hint(tx(cx, "CLICK_CHECK_STEP_1_SEE_CHANNELS"), cx));
        }
        let (gets, reads) = (tx(cx, "GETS_NOTIFICATIONS"), tx(cx, "READS_AND_ANSWERS"));
        for g in all.iter().filter(|g| !g.channels.is_empty()) {
            out = out.child(Self::heading(g.name.clone()));
            for c in &g.channels {
                let now = saved.iter().find(|x| x["id"] == c.id.as_str());
                let mut row = div().flex().flex_wrap().items_center().gap_2().child(div().w(px(220.)).truncate().child(format!("#{}", c.name)));
                for (key, label, off) in [("push", gets.clone(), !c.can_send), ("pull", reads.clone(), !c.can_send || !c.can_read)] {
                    let on = now.is_some_and(|x| x[key] == true);
                    let tick = Self::tick(format!("bot-ed-{key}-{}", c.id), label, on, off, cx);
                    let (gid, gname, cid, cname) = (g.id.clone(), g.name.clone(), c.id.clone(), c.name.clone());
                    row = row.child(if off && !on {
                        tick
                    } else {
                        tick.on_click(cx.listener(move |page, _, _, cx| {
                            set_channel(&mut page.form, (gid.as_str(), gname.as_str()), (cid.as_str(), cname.as_str()), key, !on);
                            cx.notify();
                        }))
                    });
                }
                if can_test && c.can_send {
                    let id = c.id.clone();
                    row = row.child(
                        Button::new(SharedString::from(format!("bot-ed-test-{}", c.id)))
                            .small()
                            .label(tx(cx, "SEND_TEST"))
                            .on_click(cx.listener(move |page, _, _, cx| page.test(id.clone(), cx))),
                    );
                }
                if !c.can_send {
                    row = row.child(Self::hint(tx(cx, if c.can_read { "BOT_CANNOT_WRITE_THIS_CHANNEL" } else { "BOT_CANNOT_SEE_THIS_CHANNEL" }), cx));
                }
                out = out.child(row);
            }
        }
        if !saved.is_empty() && !saved.iter().any(|c| c["pull"] == true) {
            out = out.child(Self::hint(tx(cx, "NO_CHANNEL_READ_BOT_ONLY_SENDS"), cx));
        }
        out
    }

    fn people(&self, cx: &mut Context<Self>) -> gpui::Div {
        let discord = self.discord();
        let label = if discord { "Discord" } else { "Telegram" };
        let users = list(&self.entry["bot"], "users");
        let admin = s(&self.form, "admin");
        let stranger = s(&self.entry, "stranger");
        let stranger = (!stranger.is_empty() && stranger != admin && !users.iter().any(|u| u["id"] == stranger.as_str())).then_some(stranger);
        let mut out = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::heading(tx(cx, "OTHERS_ALLOWED_CHAT_AGENT")))
            .child(Self::hint(format!("ID Admin {label}"), cx))
            .child(div().w(px(260.)).child(Input::new(&self.admin_in).small().w_full()));
        if let Some(id) = stranger {
            let mut row = div().flex().flex_wrap().gap_2();
            if admin.is_empty() {
                let pick = id.clone();
                row = row.child(Button::new("bot-ed-stranger-admin").small().label(tx_with(cx, "ID_ME_SET_AS_ADMIN", &[&id])).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.form["admin"] = json!(pick);
                        page.refill = true;
                        page.msg = Some((true, tx(cx, "ADMIN_ID_FILLED_CLICK_SAVE_APPLY")));
                        cx.notify();
                    },
                )));
            }
            row = row.child(Button::new("bot-ed-stranger-allow").small().label(tx_with(cx, "ALLOW_ID_ON", &[&id, label])).on_click(cx.listener(
                move |page, _, window, cx| {
                    let id = id.clone();
                    let question = tx_with(cx, "ALLOW_ID_CHAT_AGENT_ONLY_AGREE", &[&id]);
                    page.confirm(question, "ADD", window, cx, move |page, cx| page.add_user(id, String::new(), cx));
                },
            )));
            out = out.child(row);
        }
        out = out.child(Self::hint(format!("{} {}", tx(cx, "ONLY_ADMIN_IDS_ABOVE_HAVE_AGENTS"), tx_with(cx, "ANYONE_CAN_SEND_ID_TO_GET_THEIR_ID", &["!id"])), cx));
        if users.is_empty() {
            out = out.child(Self::hint(tx(cx, "NO_ONE_YET"), cx));
        }
        for u in &users {
            let (id, name) = (s(u, "id"), s(u, "name"));
            let who = if name.is_empty() { id.clone() } else { name.clone() };
            out = out.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(div().w(px(220.)).truncate().child(if name.is_empty() { id.clone() } else { format!("{name} · {id}") }))
                    .child(self.rights(&format!("bot-ed-u-{id}"), u, Target::User(id.clone()), cx))
                    .child(Button::new(SharedString::from(format!("bot-ed-u-del-{id}"))).small().label(tx(cx, "DELETE")).on_click(cx.listener(
                        move |page, _, window, cx| {
                            let gone = id.clone();
                            let question = tx_with(cx, "REVOKE_PERMISSIONS_OF", &[&who]);
                            page.confirm(question, "DELETE", window, cx, move |page, cx| {
                                page.save_users(move |users| users.into_iter().filter(|u| u["id"] != gone.as_str()).collect(), cx);
                            });
                        },
                    ))),
            );
        }
        out = out.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w(px(180.)).child(Input::new(&self.who_id_in).small().w_full()))
                .child(div().w(px(200.)).child(Input::new(&self.who_name_in).small().w_full()))
                .child(Button::new("bot-ed-who-add").small().label(tx(cx, "ADD")).disabled(self.who_id.trim().is_empty()).on_click(cx.listener(
                    |page, _, _, cx| {
                        let (id, name) = (page.who_id.trim().to_string(), page.who_name.clone());
                        page.add_user(id, name, cx);
                    },
                ))),
        );
        if discord {
            out = out.child(self.roles(cx));
        }
        out
    }

    fn roles(&self, cx: &mut Context<Self>) -> gpui::Div {
        let all = servers(self.info.as_ref(), &self.form, &tx(cx, "SAVED_EARLIER"));
        let saved = list(&self.form, "roles");
        let mut out = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::heading(tx(cx, "ROLES")))
            .child(Self::hint(format!("{} {}", tx_with(cx, "STEP", &["3"]), tx(cx, "GIVE_DISCORD_ROLES_A_LEVEL_OPTIONAL")), cx));
        if saved.iter().any(|r| r["level"] == "admin") {
            out = out.child(Self::alert(tx(cx, "WARNING_ROLE_ADMIN_ANYONE_WHO_GRANTS"), cx));
        }
        for g in all.iter().filter(|g| !g.roles.is_empty()) {
            out = out.child(Self::heading(g.name.clone()));
            for (rid, rname) in &g.roles {
                let now = saved.iter().find(|x| x["id"] == rid.as_str()).cloned();
                let level = now.as_ref().map(|r| s(r, "level")).unwrap_or_default();
                let mut row = div().flex().flex_wrap().items_center().gap_2().child(div().w(px(180.)).truncate().child(rname.clone()));
                for (want, label) in [("", tx(cx, "NONE")), ("user", tx(cx, "USER_LEVEL")), ("admin", "Admin".into())] {
                    let (gid, rid2, rname2) = (g.id.clone(), rid.clone(), rname.clone());
                    row = row.child(
                        Button::new(SharedString::from(format!("bot-ed-role-{rid}-{want}")))
                            .small()
                            .when(level == want, |b| b.primary())
                            .label(label)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                set_role(&mut page.form, &gid, (rid2.as_str(), rname2.as_str()), want);
                                cx.notify();
                            })),
                    );
                }
                if let Some(r) = now.filter(|_| level == "user") {
                    row = row.child(self.rights(&format!("bot-ed-r-{rid}"), &r, Target::Role(rid.clone()), cx));
                }
                out = out.child(row);
            }
        }
        out
    }

    fn skills_tab(&self, cx: &mut Context<Self>) -> gpui::Div {
        let now = s(&self.form, "agent");
        let every = self.form["skills"].is_null();
        let mine = list(&self.form, "skills");
        let mut choices: Vec<(String, String)> = self.agents.iter().map(|a| (s(a, "id"), s(a, "name"))).collect();
        if !choices.iter().any(|c| c.0 == now) {
            choices.push((now.clone(), now.clone())); // the agent is not in the list (yet)
        }
        let mut out = div().flex().flex_col().gap_2().child(Self::heading(tx(cx, "SKILLS"))).child(Self::hint(tx(cx, "AGENT_REPLY"), cx)).child(
            div().flex().flex_wrap().gap_1().children(choices.into_iter().map(|(id, name)| {
                Button::new(SharedString::from(format!("bot-ed-agent-{id}")))
                    .small()
                    .when(id == now, |b| b.primary())
                    .label(name)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if s(&page.form, "agent") != id {
                            pick_agent(&mut page.form, &id);
                            page.skills.clear();
                            page.load_agent(cx);
                            cx.notify();
                        }
                    }))
            })),
        );
        out = out.child(Self::tick("bot-ed-skills-all".into(), tx(cx, "USE_EVERY_SKILL_OF_THE_AGENT"), every, false, cx).on_click(cx.listener(
            move |page, _, _, cx| {
                let ids: Vec<String> = page.skills.iter().map(|k| s(k, "id")).collect();
                all_skills(&mut page.form, !every, &ids);
                cx.notify();
            },
        )));
        if !every {
            if self.skills.is_empty() {
                out = out.child(Self::hint(tx(cx, "NOTHING_YET"), cx));
            }
            out = out.child(div().flex().flex_wrap().gap_1().children(self.skills.iter().map(|k| {
                let (id, name) = (s(k, "id"), s(k, "name"));
                let on = mine.iter().any(|x| x == id.as_str());
                Self::tick(format!("bot-ed-skill-{id}"), name, on, false, cx).on_click(cx.listener(move |page, _, _, cx| {
                    set_skill(&mut page.form, &id, !on);
                    cx.notify();
                }))
            })));
        }
        out.child(Self::hint(tx(cx, "A_BOT_NEVER_GETS_MORE_THAN_ITS_AGENT"), cx))
    }

    fn ai_tab(&self, cx: &mut Context<Self>) -> gpui::Div {
        let now = s(&self.form, "provider");
        let has_key = self.entry["hasKey"] == true;
        let mut key_label = tx(cx, "API_KEY_BOT_STORED_ENCRYPTED_MACHINE").to_string();
        if has_key {
            key_label = format!("{key_label} {}", tx(cx, "SAVED_2"));
        }
        let mut out = div().flex().flex_col().gap_2().child(Self::heading("AI")).child(Self::hint(tx(cx, "AI_PROVIDER"), cx)).child(
            div().flex().flex_wrap().gap_1().children(PROVIDERS.iter().map(|(id, label)| {
                Button::new(SharedString::from(format!("bot-ed-provider-{id}")))
                    .small()
                    .when(*id == now, |b| b.primary())
                    .label(tx(cx, label))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.form["provider"] = json!(id);
                        cx.notify();
                    }))
            })),
        );
        out = out
            .child(Self::hint(tx(cx, "MODEL_EMPTY_DEFAULT"), cx))
            .child(div().w(px(320.)).child(Input::new(&self.model_in).small().w_full()))
            .child(Self::hint(tx(cx, "BASE_URL_OPTIONAL"), cx))
            .child(div().w(px(320.)).child(Input::new(&self.url_in).small().w_full()));
        if now != "ollama" {
            out = out
                .child(Self::hint(key_label, cx))
                .child(div().w(px(320.)).child(Input::new(&self.key_in).small().w_full().content_type(InputContentType::Password)));
        }
        out
    }

    fn notify_tab(&self, cx: &mut Context<Self>) -> gpui::Div {
        let discord = self.discord();
        let to = places(&self.form);
        let events = list(&self.form, "events");
        let mut out = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::heading(tx(cx, "BOT_NOTICES")))
            .child(Self::hint(tx(cx, if discord { "BOT_NOTICES_GO_TO_DISCORD" } else { "BOT_NOTICES_GO_TO_TELEGRAM" }), cx));
        if to.is_empty() {
            out = out.child(Self::hint(tx(cx, if discord { "BOT_NO_PUSH_CHANNEL_YET" } else { "BOT_NO_ADMIN_YET" }), cx));
        } else {
            out = out.child(Self::hint(format!("{} → {}", tx(cx, "BOT_WHEN_THIS_HAPPENS"), tx(cx, "BOT_TELL")), cx));
            for (event, code) in EVENTS {
                let now = events.iter().find(|e| e["event"] == event).map(|e| s(e, "to")).unwrap_or_default();
                let mut choices: Vec<(String, SharedString)> = vec![(String::new(), tx(cx, "OFF"))];
                choices.extend(to.iter().map(|(id, name)| (id.clone(), name.clone().into())));
                if !now.is_empty() && !to.iter().any(|x| x.0 == now) {
                    choices.push((now.clone(), now.clone().into()));
                }
                let mut row = div().flex().flex_wrap().items_center().gap_2().child(div().w(px(220.)).child(tx(cx, code)));
                for (i, (id, name)) in choices.into_iter().enumerate() {
                    let chosen = id == now;
                    row = row.child(
                        Button::new(SharedString::from(format!("bot-ed-ev-{event}-{i}")))
                            .small()
                            .when(chosen, |b| b.primary())
                            .label(name)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                set_event(&mut page.form, event, &id);
                                cx.notify();
                            })),
                    );
                }
                out = out.child(row);
            }
        }
        out = out.child(Self::hint(tx(cx, "BOT_NOTICES_SHORT_NO_PATHS"), cx)).child(Self::heading(tx(cx, "BOT_COMMANDS")));
        for (command, code) in COMMANDS {
            out = out.child(div().flex().gap_3().text_sm().child(div().w(px(140.)).font_family("monospace").child(command)).child(tx(cx, code)));
        }
        out.child(Self::hint(tx(cx, "BOT_ADMIN_COMMANDS_SAME_LIMITS"), cx))
    }

    fn log_tab(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut out = div().flex().flex_col().gap_1().child(Self::heading(tx(cx, "BOT_COMMAND_LOG"))).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(Self::hint(tx_with(cx, "BOT_LOG_ONLY_COMMANDS", &["500"]), cx))
                .child(Button::new("bot-ed-log-reload").small().label(tx(cx, "BOT_RELOAD")).on_click(cx.listener(|page, _, _, cx| page.load_log(cx)))),
        );
        match &self.log {
            None => out = out.child(Self::hint(tx(cx, "DOWNLOADING"), cx)),
            Some(rows) if rows.is_empty() => out = out.child(Self::hint(tx(cx, "NOTHING_YET"), cx)),
            Some(rows) => {
                out = out.child(
                    div()
                        .flex()
                        .gap_2()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(div().w(px(140.)).child(tx(cx, "BOT_AT")))
                        .child(div().w(px(180.)).child(tx(cx, "BOT_WHO")))
                        .child(div().w(px(80.)).child(tx(cx, "LEVEL")))
                        .child(div().flex_1().child(tx(cx, "BOT_COMMAND")))
                        .child(div().w(px(100.)).child(tx(cx, "RESULT"))),
                );
                for r in rows {
                    let (name, who) = (s(r, "name"), s(r, "who"));
                    let level: SharedString = match r["level"].as_str().unwrap_or_default() {
                        "admin" => "Admin".into(),
                        "user" => tx(cx, "USER_LEVEL"),
                        "stranger" => tx(cx, "BOT_STRANGER"),
                        other => other.to_string().into(),
                    };
                    let result: SharedString = match r["result"].as_str().unwrap_or_default() {
                        "ok" => tx(cx, "BOT_RESULT_OK"),
                        "refused" => tx(cx, "BOT_RESULT_REFUSED"),
                        "failed" => tx(cx, "BOT_RESULT_FAILED"),
                        "unknown" => tx(cx, "BOT_RESULT_UNKNOWN"),
                        other => other.to_string().into(),
                    };
                    let what = s(r, "what");
                    out = out.child(
                        div()
                            .flex()
                            .gap_2()
                            .text_sm()
                            .child(div().w(px(140.)).child(when(&s(r, "at"))))
                            .child(div().w(px(180.)).truncate().child(if name.is_empty() { who } else { format!("{name} · {who}") }))
                            .child(div().w(px(80.)).child(level))
                            .child(div().flex_1().min_w_0().truncate().child(if what.is_empty() { tx(cx, "BOT_A_MESSAGE_NOT_KEPT") } else { what.into() }))
                            .child(div().w(px(100.)).child(result)),
                    );
                }
            }
        }
        out
    }
}

/// `2026-12-21T08:05:09.123+07:00` → `2026-12-21 08:05:09`: the server's own clock, as it wrote it.
fn when(at: &str) -> String {
    at.chars().take(19).collect::<String>().replace('T', " ")
}

impl Render for BotEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.refill {
            self.refill = false;
            let (name, admin) = (s(&self.form, "name"), s(&self.form, "admin"));
            let (model, url) = (s(&self.form, "model"), s(&self.form, "url"));
            let key = self.key.clone();
            let has_token = self.entry["hasToken"] == true;
            let has_key = self.entry["hasKey"] == true;
            let replace = tx(cx, "ENTER_TO_REPLACE");
            self.model_in.update(cx, |i, cx| i.set_value(model, window, cx));
            self.url_in.update(cx, |i, cx| i.set_value(url, window, cx));
            let for_key = replace.clone();
            self.key_in.update(cx, |i, cx| {
                i.set_value(key, window, cx);
                i.set_placeholder(if has_key { for_key } else { SharedString::default() }, window, cx);
            });
            self.name_in.update(cx, |i, cx| i.set_value(name, window, cx));
            self.admin_in.update(cx, |i, cx| i.set_value(admin, window, cx));
            let token = self.token.clone();
            self.token_in.update(cx, |i, cx| {
                i.set_value(token, window, cx);
                i.set_placeholder(if has_token { replace } else { SharedString::default() }, window, cx);
            });
        }
        if self.clear_who {
            self.clear_who = false;
            self.who_id_in.update(cx, |i, cx| i.set_value("", window, cx));
            self.who_name_in.update(cx, |i, cx| i.set_value("", window, cx));
        }
        if self.tab == Tab::Log && self.log.is_none() {
            self.load_log(cx);
        }
        let discord = self.discord();
        let state = from_server(cx, self.entry["stateCode"].as_str(), self.entry["stateArgs"].as_array().map(Vec::as_slice), &s(&self.entry, "state"));
        let mut tabs = vec![(Tab::Overview, tx(cx, "OVERVIEW"))];
        if discord {
            tabs.push((Tab::Channels, tx(cx, "BOT_TAB_CHANNELS")));
        }
        tabs.extend([
            (Tab::People, tx(cx, "BOT_TAB_PEOPLE")),
            (Tab::Skills, tx(cx, "BOT_TAB_SKILLS")),
            (Tab::Ai, "AI".into()),
            (Tab::Notify, tx(cx, "BOT_TAB_NOTIFY")),
            (Tab::Log, tx(cx, "BOT_TAB_LOG")),
        ]);
        let tab = if self.tab == Tab::Channels && !discord { Tab::Overview } else { self.tab };
        let body = match tab {
            Tab::Overview => self.overview(cx),
            Tab::Channels => self.channels(cx),
            Tab::People => self.people(cx),
            Tab::Skills => self.skills_tab(cx),
            Tab::Ai => self.ai_tab(cx),
            Tab::Notify => self.notify_tab(cx),
            Tab::Log => self.log_tab(cx),
        };
        let theme = cx.theme();
        let (line, danger, success) = (theme.border, theme.danger, theme.success);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .mt_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if state.is_empty() { s(&self.form, "name") } else { format!("{} · {state}", s(&self.form, "name")) }),
            )
            .child(div().flex().flex_wrap().gap_1().children(tabs.into_iter().map(|(t, label)| {
                Button::new(SharedString::from(format!("bot-ed-tab-{}", t as u8)))
                    .small()
                    .when(t == tab, |b| b.primary())
                    .label(label)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.tab = t;
                        if t == Tab::Log {
                            page.log = None; // read again each time the tab is opened
                        }
                        cx.notify();
                    }))
            })))
            .child(body)
            .when(tab != Tab::Log, |d| {
                d.child(div().pt_2().child(Button::new("bot-ed-save").primary().label(tx(cx, "SAVE")).on_click(cx.listener(|page, _, _, cx| page.save(cx)))))
            })
            .children(self.msg.clone().map(|(ok, text)| div().text_sm().text_color(if ok { success } else { danger }).child(text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_sends_the_whole_form_and_a_token_only_when_typed() {
        let form = json!({ "id": "b1", "platform": "discord", "name": "Shop", "events": [{ "event": "job_done", "to": "c1" }], "manager": false });
        let body = save_body(&form, "   ", "", &json!("s1"));
        assert_eq!(body["seen"], "s1", "the stamp of the row read goes back");
        assert!(stale_bot(Some("RECORD_CHANGED_ELSEWHERE")) && stale_bot(Some("NO_SUCH_BOT")) && !stale_bot(Some("AT_MOST_BOTS")));
        assert_eq!(body["bot"], form);
        assert!(body["token"].is_null() && body["key"].is_null());
        let body = save_body(&form, " 123:abc ", "  sk-1 ", &Value::Null);
        assert_eq!(body["token"], "123:abc");
        assert_eq!(body["key"], "sk-1", "a typed AI key is sent, trimmed");
    }

    #[test]
    fn a_save_sends_the_fresh_bot_with_only_the_fields_edited_here() {
        let base = json!({ "id": "b1", "name": "Shop", "enabled": true, "users": [{ "id": "1" }, { "id": "2" }], "model": "" });
        let mut form = base.clone();
        form["model"] = json!("gpt");
        // elsewhere: user 2 removed and the bot switched off
        let fresh = json!({ "id": "b1", "name": "Shop", "enabled": false, "users": [{ "id": "1" }], "model": "" });
        let body = save_body(&kit::changed_over(&fresh, &base, &form), "", "", &Value::Null);
        assert_eq!(body["bot"], json!({ "id": "b1", "name": "Shop", "enabled": false, "users": [{ "id": "1" }], "model": "gpt" }));
    }

    #[test]
    fn picking_an_agent_resets_the_skills_and_skills_are_ticked_one_by_one() {
        let mut form = json!({ "agent": "a1", "skills": ["x"] });
        pick_agent(&mut form, "a2");
        assert_eq!((&form["agent"], &form["skills"]), (&json!("a2"), &Value::Null));
        set_skill(&mut form, "s1", true);
        assert!(form["skills"].is_null(), "while every skill is used a tick changes nothing");
        all_skills(&mut form, false, &["s1".to_string(), "s2".to_string()]);
        assert_eq!(form["skills"], json!(["s1", "s2"]));
        set_skill(&mut form, "s1", false);
        set_skill(&mut form, "s3", true);
        set_skill(&mut form, "s3", true);
        assert_eq!(form["skills"], json!(["s2", "s3"]));
        set_skill(&mut form, "s2", false);
        set_skill(&mut form, "s3", false);
        assert_eq!(form["skills"], json!([]), "no skill ticked is not the same as every skill");
        all_skills(&mut form, true, &[]);
        assert!(form["skills"].is_null());
    }

    #[test]
    fn a_newer_bot_keeps_the_ai_and_skills_edits_of_the_form() {
        let base = json!({ "provider": "ollama", "model": "", "url": "", "agent": "a1", "skills": null });
        let form = json!({ "provider": "openai", "model": "gpt", "url": "", "agent": "a1", "skills": ["s1"] });
        let newer = json!({ "provider": "ollama", "model": "", "url": "http://localhost:11434", "agent": "a1", "skills": null });
        let got = merged(&form, &base, &newer);
        assert_eq!((&got["provider"], &got["model"], &got["skills"]), (&json!("openai"), &json!("gpt"), &json!(["s1"])));
        assert_eq!(got["url"], "http://localhost:11434");
    }

    #[test]
    fn people_are_saved_on_the_last_saved_bot_not_the_form() {
        let saved = json!({ "id": "b1", "name": "Old", "users": [] });
        let body = users_body(&saved, vec![json!({ "id": "123", "name": "An" })], &json!("s2"));
        assert_eq!(body["seen"], "s2");
        assert_eq!(body["bot"]["name"], "Old");
        assert_eq!(body["bot"]["users"], json!([{ "id": "123", "name": "An" }]));
        assert!(body["token"].is_null() && body["key"].is_null());
    }

    #[test]
    fn a_newer_bot_fills_only_what_the_form_has_not_changed() {
        let base = json!({ "name": "Shop", "enabled": false, "channels": [] });
        let form = json!({ "name": "Shop 2", "enabled": false, "channels": [] });
        // switched on from the list, and the server stored a channel, while the name was being typed
        let newer = json!({ "name": "Shop", "enabled": true, "channels": [{ "id": "c1" }], "users": [] });
        let got = merged(&form, &base, &newer);
        assert_eq!(got, json!({ "name": "Shop 2", "enabled": true, "channels": [{ "id": "c1" }], "users": [] }));
        assert_eq!(merged(&form, &form, &newer), newer, "nothing edited since: the server's bot is taken whole");
    }

    #[test]
    fn the_check_and_the_saved_channels_make_one_server_list() {
        let info = json!({ "bot": { "name": "Bot" }, "intentOff": false, "invite": "https://discord.com/x", "guilds": [
            { "id": "g1", "name": "Guild", "channels": [
                { "id": "c1", "name": "general", "canRead": true, "canSend": true },
                { "id": "c2", "name": "news", "canRead": true, "canSend": false },
            ], "roles": [{ "id": "r1", "name": "Mod" }] },
        ] });
        let form = json!({ "channels": [
            { "id": "c1", "name": "general", "guildId": "g1", "push": true },
            { "id": "c9", "name": "", "guildId": "g2", "guildName": "Gone", "pull": true },
        ], "roles": [{ "id": "r7", "guildId": "" }] });
        let all = servers(Some(&info), &form, "saved earlier");
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].channels.len(), 2, "a saved channel the check found is not listed twice");
        assert_eq!((all[0].channels[1].can_send, all[0].channels[1].can_read), (false, true));
        assert_eq!(all[0].roles, vec![("r1".to_string(), "Mod".to_string())]);
        assert_eq!((all[1].name.as_str(), all[1].channels[0].name.as_str()), ("Gone", "c9"));
        assert_eq!((all[2].name.as_str(), all[2].roles[0].1.as_str()), ("saved earlier", "r7"));
        assert!(servers(None, &json!({}), "x").is_empty());
    }

    #[test]
    fn a_channel_with_no_tick_and_a_role_with_no_level_are_dropped() {
        let mut form = json!({});
        set_channel(&mut form, ("g1", "Guild"), ("c1", "general"), "push", true);
        assert_eq!(form["channels"], json!([{ "id": "c1", "name": "general", "guildId": "g1", "guildName": "Guild", "push": true, "pull": false }]));
        set_channel(&mut form, ("g1", "Guild"), ("c1", "general"), "pull", true);
        set_channel(&mut form, ("g1", "Guild"), ("c1", "general"), "push", false);
        assert_eq!(form["channels"][0]["pull"], true);
        set_channel(&mut form, ("g1", "Guild"), ("c1", "general"), "pull", false);
        assert_eq!(form["channels"], json!([]));

        set_role(&mut form, "g1", ("r1", "Mod"), "admin");
        assert_eq!(form["roles"], json!([{ "id": "r1", "name": "Mod", "guildId": "g1", "level": "admin" }]));
        set_role(&mut form, "g1", ("r1", "Mod"), "");
        assert_eq!(form["roles"], json!([]));
    }

    #[test]
    fn notices_go_to_push_channels_or_to_the_admin_and_people() {
        let discord = json!({ "platform": "discord", "channels": [{ "id": "c1", "name": "", "push": true }, { "id": "c2", "name": "x", "pull": true }] });
        assert_eq!(places(&discord), vec![("c1".to_string(), "#c1".to_string())]);
        let telegram = json!({ "platform": "telegram", "admin": "111", "users": [{ "id": "111" }, { "id": "222", "name": "An" }, { "id": "333" }] });
        let got: Vec<String> = places(&telegram).into_iter().map(|p| p.1).collect();
        assert_eq!(got, ["Admin (111)", "An (222)", "333"]);

        let mut form = json!({ "events": [{ "event": "job_done", "to": "a" }] });
        set_event(&mut form, "job_done", "b");
        set_event(&mut form, "post_done", "c");
        assert_eq!(form["events"], json!([{ "event": "job_done", "to": "b" }, { "event": "post_done", "to": "c" }]));
        set_event(&mut form, "job_done", "");
        assert_eq!(form["events"], json!([{ "event": "post_done", "to": "c" }]));
    }

    #[test]
    fn rights_switch_one_at_a_time_and_people_are_replaced_by_id() {
        let u = json!({ "id": "1", "sections": ["jobs"] });
        let u = toggled(&toggled(&u, Right::Notes), Right::Section("watch"));
        assert_eq!((&u["readNotes"], &u["sections"]), (&json!(true), &json!(["jobs", "watch"])));
        assert_eq!(toggled(&u, Right::Section("jobs"))["sections"], json!(["watch"]));
        assert_eq!(toggled(&u, Right::Strong)["strongModel"], true);

        let users = [json!({ "id": "1", "name": "A" }), json!({ "id": "2" })];
        assert_eq!(with_user(&users, json!({ "id": "1", "name": "B" }))[0]["name"], "B");
        assert_eq!(with_user(&users, json!({ "id": "3" })).len(), 3);
    }

    #[test]
    fn a_log_time_is_shown_to_the_second() {
        assert_eq!(when("2026-12-21T08:05:09.123+07:00"), "2026-12-21 08:05:09");
        assert_eq!(when(""), "");
    }
}
