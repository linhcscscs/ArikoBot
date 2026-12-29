//! The Telegram and Discord bots of the Agent page, as a list (frontend/src/modules/ai/agent/bots/BotsCard.jsx):
//! name, platform, state, on/off, delete after asking, and adding one. A click on a name opens its editor below
//! (`bot_editor.rs`); the Telegram manager stays in the web interface for now.
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyView, App, Context, Entity, PromptLevel, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    ActiveTheme, Sizable as _,
};
use serde_json::{json, Value};

use super::bot_editor::{self, BotEditor, Done};
use crate::kit::{self, encode, from_server, request, tx, tx_with, Method};

const PLATFORMS: [(&str, &str); 2] = [("telegram", "Telegram"), ("discord", "Discord")];
const HIDDEN: Duration = Duration::from_secs(5);

/// One row of `GET /api/bots/list` → `{bots: [{bot, hasToken, state, stateCode, stateArgs}]}`.
#[derive(Debug, PartialEq)]
struct Row {
    id: String,
    name: String,
    platform: &'static str,
    enabled: bool,
    has_token: bool,
    state: Value,
    /// The whole row, for the editor.
    entry: Value,
}

fn rows(answer: &Value) -> Vec<Row> {
    answer["bots"].as_array().into_iter().flatten().filter_map(row).collect()
}

fn row(entry: &Value) -> Option<Row> {
    let bot = &entry["bot"];
    Some(Row {
        id: bot["id"].as_str().filter(|s| !s.is_empty())?.to_string(),
        name: bot["name"].as_str().unwrap_or_default().to_string(),
        platform: if bot["platform"] == "discord" { "Discord" } else { "Telegram" },
        enabled: bot["enabled"].as_bool().unwrap_or(false),
        has_token: entry["hasToken"].as_bool().unwrap_or(false),
        state: json!({ "code": entry["stateCode"], "args": entry["stateArgs"], "text": entry["state"] }),
        entry: entry.clone(),
    })
}

/// The body of `PUT /api/bots/{id}` that only switches the bot: empty secrets keep the stored ones.
/// `seen`: the stamp of the row read just before; a bot changed since is refused (409), not overwritten.
fn switch_body(bot: &Value, on: bool, seen: &Value) -> Value {
    let mut bot = bot.clone();
    bot["enabled"] = json!(on);
    json!({ "bot": bot, "token": null, "key": null, "seen": seen })
}

/// The row of bot `id` in a fresh `GET /api/bots/list`; `None` once it was deleted elsewhere.
pub(super) fn entry_of(answer: &Value, id: &str) -> Option<Value> {
    answer["bots"].as_array()?.iter().find(|e| e["bot"]["id"] == id).cloned()
}

/// Reads the list again right before a write: the web or another window may have changed the bot (a user removed,
/// the bot switched off) since this window read it, and the whole bot goes back with every `PUT`. `then` gets the
/// bot's fresh row, `Ok(None)` when it is gone (it must not be written back), or the read's error.
pub(super) fn fresh_entry<T: 'static>(cx: &mut Context<T>, id: String, then: impl FnOnce(&mut T, Result<Option<Value>, String>, &mut Context<T>) + 'static) {
    request(cx, Method::Get, "/api/bots/list", move |page, answer, cx| then(page, answer.map(|v| entry_of(&v, &id)), cx));
}

pub struct Bots {
    list: Option<Vec<Row>>,
    error: Option<String>,
    platform: &'static str,
    name: String,
    name_in: Entity<InputState>,
    seen: Option<Instant>,
    /// The newest list read: an older answer may predate a write and is dropped.
    asked: u64,
    /// The name box is emptied at the next frame (it needs the window).
    clear_name: bool,
    /// The bot being edited, and the list listening to it.
    editor: Option<(Entity<BotEditor>, gpui::Subscription)>,
    _sub: gpui::Subscription,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Bots>| {
        let name_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "BOT_NAME")));
        let _sub = cx.subscribe(&name_in, |page: &mut Bots, input, ev: &InputEvent, cx| match ev {
            InputEvent::Change => page.name = kit::cut(&input.read(cx).value(), 40).0,
            InputEvent::PressEnter { .. } => page.add(cx),
            _ => {}
        });
        Bots { list: None, error: None, platform: "telegram", name: String::new(), name_in, seen: None, asked: 0, clear_name: false, editor: None, _sub }
    })
    .into()
}

impl Bots {
    fn load(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let mine = self.asked;
        request(cx, Method::Get, "/api/bots/list", move |page, answer, cx| match answer {
            _ if mine != page.asked => {}
            Ok(v) => {
                let list = rows(&v);
                let gone = page.editor.as_ref().is_some_and(|(editor, _)| {
                    let id = editor.read(cx).id();
                    let found = list.iter().find(|r| r.id == id);
                    if let Some(r) = found {
                        editor.update(cx, |e, cx| e.fresh(r.entry.clone(), cx));
                    }
                    found.is_none() // deleted elsewhere
                });
                if gone {
                    page.editor = None;
                }
                page.list = Some(list);
                page.error = None;
            }
            Err(e) => page.error = Some(e),
        });
    }

    /// Opens a bot's editor below the list; a click on the open one closes it.
    fn open(&mut self, entry: Value, window: &mut Window, cx: &mut Context<Self>) {
        let id = entry["bot"]["id"].as_str().unwrap_or_default().to_string();
        if self.editor.take().is_some_and(|(e, _)| e.read(cx).id() == id) {
            return cx.notify();
        }
        let editor = bot_editor::new(entry, window, cx);
        let sub = cx.subscribe(&editor, |page: &mut Bots, _, done: &Done, cx| {
            if matches!(done, Done::Gone) {
                page.editor = None;
            }
            page.load(cx);
        });
        self.editor = Some((editor, sub));
        cx.notify();
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let body = json!({ "platform": self.platform, "name": self.name.trim() });
        request(cx, Method::Post(body), "/api/bots/list", |page, answer, cx| match answer {
            Ok(_) => {
                page.error = None;
                page.name.clear();
                page.clear_name = true; // a second Enter must not add the same bot again
                page.load(cx);
            }
            Err(e) => page.error = Some(e),
        });
    }

    fn switch(&mut self, id: String, on: bool, cx: &mut Context<Self>) {
        let path = format!("/api/bots/{}", encode(&id));
        fresh_entry(cx, id.clone(), move |page, fresh, cx| match fresh {
            Ok(Some(entry)) => request(cx, Method::Put(switch_body(&entry["bot"], on, &entry["seen"])), path, |page, answer, cx| match answer {
                Ok(_) => page.load(cx),
                Err(e) => {
                    // refused (changed or deleted elsewhere): the list shows what is stored, under the server's sentence
                    page.error = Some(e);
                    page.asked += 1; // an older list on its way must not land after this one
                    request(cx, Method::Get, "/api/bots/list", |page: &mut Self, answer, _| {
                        if let Ok(v) = answer {
                            page.list = Some(rows(&v));
                        }
                    });
                }
            }),
            Ok(None) => {
                // deleted elsewhere: said and taken off the list, never written back (a reload would clear the line)
                page.error = Some(tx(cx, "NO_SUCH_BOT").to_string());
                if let Some(list) = page.list.as_mut() {
                    list.retain(|r| r.id != id);
                }
            }
            Err(e) => page.error = Some(e),
        });
    }

    fn remove(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let question = tx_with(cx, "DELETE_BOT_FORGET_ITS_TOKEN", &[&name]);
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |_, cx| {
                request(cx, Method::Delete, format!("/api/bots/{}", encode(&id)), |page, answer, cx| match answer {
                    Ok(_) => page.load(cx),
                    Err(e) => page.error = Some(e),
                });
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Bots {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.clear_name {
            self.clear_name = false;
            self.name_in.update(cx, |i, cx| i.set_value("", window, cx));
        }
        if self.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
            self.load(cx);
        }
        self.seen = Some(Instant::now());
        // screenshots only (`VT_SHOT=AGENT,bot=2`): the first bot's editor, on that tab
        let first = self.list.as_ref().and_then(|l| l.first()).map(|r| r.entry.clone());
        if let (true, Some(tab), Some(entry)) = (self.editor.is_none(), kit::shot("bot"), first) {
            self.open(entry, window, cx);
            if let Some((editor, _)) = &self.editor {
                editor.update(cx, |e, _| e.show_tab(tab.parse().unwrap_or(0)));
            }
        }
        let open_id = self.editor.as_ref().map(|(e, _)| e.read(cx).id());
        let theme = cx.theme();
        let (line, muted, danger, accent) = (theme.border, theme.muted_foreground, theme.danger, theme.primary);
        let list: Vec<_> = self
            .list
            .iter()
            .flatten()
            .map(|r| {
                let state: SharedString = if !r.enabled {
                    tx(cx, "OFF")
                } else if !r.has_token {
                    tx(cx, "NO_TOKEN_YET")
                } else {
                    let said = from_server(cx, r.state["code"].as_str(), r.state["args"].as_array().map(Vec::as_slice), r.state["text"].as_str().unwrap_or_default());
                    if said.is_empty() { tx(cx, "STARTING") } else { said }
                };
                let (on, id, name, entry) = (r.enabled, r.id.clone(), r.name.clone(), r.entry.clone());
                let switch_id = id.clone();
                let open = open_id.as_deref() == Some(r.id.as_str());
                let switch_label = tx(cx, if r.platform == "Discord" { "ENABLE_DISCORD" } else { "ENABLE_TELEGRAM" });
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .id(SharedString::from(format!("bot-open-{}", r.id)))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .cursor_pointer()
                            .when(open, |d| d.text_color(accent))
                            .child(format!("{} {} · {} · {state}", if open { "▾" } else { "▸" }, r.name, r.platform))
                            .on_click(cx.listener(move |page, _, window, cx| page.open(entry.clone(), window, cx))),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("bot-on-{}", r.id)))
                            .px_2()
                            .rounded_md()
                            .border_1()
                            .border_color(line)
                            .text_sm()
                            .cursor_pointer()
                            .when(on, |d| d.text_color(accent))
                            .when(!on, |d| d.text_color(muted))
                            .child(format!("{} {switch_label}", if on { "☑" } else { "☐" }))
                            .on_click(cx.listener(move |page, _, _, cx| page.switch(switch_id.clone(), !on, cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("bot-del-{}", r.id)))
                            .small()
                            .danger()
                            .label(tx(cx, "DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.remove(id.clone(), name.clone(), window, cx))),
                    )
            })
            .collect();
        let platforms: Vec<_> = PLATFORMS
            .iter()
            .map(|&(id, name)| {
                Button::new(SharedString::from(format!("bot-new-{id}")))
                    .small()
                    .when(self.platform == id, |b| b.primary())
                    .label(name)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.platform = id;
                        cx.notify();
                    }))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().text_color(muted).child("Telegram / Discord"))
            .child(div().text_xs().text_color(muted).child(tx(cx, "RUNS_ONLY_WHILE_APP_OPEN_ONLY")))
            .children(match &self.list {
                None if self.error.is_none() => Some(div().text_sm().text_color(muted).child(tx(cx, "DOWNLOADING"))),
                Some(l) if l.is_empty() => Some(div().text_sm().text_color(muted).child(tx(cx, "NO_BOT_YET_ADD_ONE_BELOW"))),
                _ => None,
            })
            .children(list)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().text_color(muted).child(tx(cx, "PLATFORM")))
                    .children(platforms)
                    .child(div().w(px(200.)).child(Input::new(&self.name_in).small().w_full()))
                    .child(Button::new("bot-add").small().label(tx(cx, "ADD_BOT")).on_click(cx.listener(|page, _, _, cx| page.add(cx)))),
            )
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(self.editor.as_ref().map(|(e, _)| e.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_bot_list_and_skips_rows_without_an_id() {
        let answer = json!({ "bots": [
            { "bot": { "id": "b1", "name": "Shop", "platform": "discord", "enabled": true }, "hasToken": true, "stateCode": "X", "state": "up" },
            { "bot": { "id": "b2", "name": "Tele" } },
            { "bot": { "name": "no id" } },
        ] });
        let list = rows(&answer);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].id.as_str(), list[0].platform, list[0].enabled, list[0].has_token), ("b1", "Discord", true, true));
        assert_eq!((list[1].platform, list[1].enabled, list[1].has_token), ("Telegram", false, false));
        assert_eq!(list[0].state["code"], "X");
        assert!(rows(&json!({})).is_empty());
    }

    #[test]
    fn a_switch_sends_the_whole_bot_and_keeps_the_secrets() {
        let bot = json!({ "id": "b1", "name": "Shop", "users": [1], "enabled": false });
        let body = switch_body(&bot, true, &json!("s1"));
        assert_eq!(body["seen"], "s1");
        assert_eq!(body["bot"]["enabled"], true);
        assert_eq!(body["bot"]["users"], json!([1]));
        assert!(body["token"].is_null() && body["key"].is_null());
    }

    #[test]
    fn a_switch_writes_the_fresh_bot_and_never_a_deleted_one() {
        // the window read users [1, 2]; meanwhile user 2 was removed elsewhere
        let fresh = json!({ "bots": [{ "bot": { "id": "b1", "users": [1], "enabled": true } }] });
        let entry = entry_of(&fresh, "b1").expect("still there");
        let body = switch_body(&entry["bot"], false, &entry["seen"]);
        assert_eq!((&body["bot"]["users"], &body["bot"]["enabled"]), (&json!([1]), &json!(false)));
        assert!(entry_of(&fresh, "b2").is_none(), "deleted elsewhere: nothing to write");
        assert!(entry_of(&json!({}), "b1").is_none());
    }
}
