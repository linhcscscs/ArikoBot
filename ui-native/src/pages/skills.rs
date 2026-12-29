//! Skill AI page (mirroring frontend/src/modules/ai/SkillsPage.jsx): the default skill of each position,
//! the add/edit form for my own instruction packs, their import and export as `.json`, and the list of
//! everything available. There is no server endpoint for skills — the whole page reads and writes the one
//! `vt-skills` preference (`GET`/`PUT /api/prefs`), a JSON string `{"mine":[…],"def":{…}}` shared with the
//! web interface; the built-ins and the cleaning rules come from `source.rs`, which already needs them.
use std::path::PathBuf;

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PathPromptOptions, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, request, tx, tx_with, Method};
use crate::pages::agent::file_url;
use crate::pages::source::{clean_skills, now_id, BUILTIN_SKILLS, ROLE_ORDER, SKILL_MAX, UserSkill};

#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenMenu {
    /// which position's default picker is open (`ROLE_ORDER` index)
    Def(usize),
}

/// The add/edit form: an empty `id` means a skill not saved yet.
#[derive(Clone, Debug, Default, PartialEq)]
struct Form {
    id: String,
    name: String,
    role: String,
    text: String,
}

struct SkillsPage {
    load_started: bool,
    loaded: bool,
    saving: bool,
    msg: Option<(bool, String)>,
    error: Option<String>,
    mine: Vec<UserSkill>,
    def: Vec<(String, String)>, // (role, skill id) in ROLE_ORDER order
    open: Option<OpenMenu>,
    form: Form,
    name_in: Entity<InputState>,
    text_in: Entity<TextareaState>,
    inputs_dirty: bool,
    /// the visit (kit::shown_again) the list was read for
    visit: u64,
    /// counts the saves: a prefs answer asked for before a save is older than the list in memory
    saves: u64,
    /// changes whose write failed: shown here and sent again with the next save, never dropped by it
    unsaved: Vec<std::rc::Rc<dyn Fn(&mut Vec<UserSkill>, &mut Vec<(String, String)>)>>,
    _subs: Vec<Subscription>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut subs: Vec<Subscription> = Vec::new();
        let name_in = cx.new(|cx| InputState::new(window, cx));
        subs.push(cx.subscribe(&name_in, |page: &mut SkillsPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let (kept, was_cut) = kit::cut(&input.read(cx).value(), 60);
                page.form.name = kept;
                page.inputs_dirty |= was_cut; // the box must not keep showing what is not sent
                cx.notify();
            }
        }));
        let text_in = cx.new(|cx| TextareaState::new(window, cx));
        subs.push(cx.subscribe(&text_in, |page: &mut SkillsPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.form.text = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        let def = ROLE_ORDER.iter().map(|(role, _)| (role.to_string(), String::new())).collect();
        SkillsPage {
            load_started: false,
            loaded: false,
            saving: false,
            msg: None,
            error: None,
            mine: Vec::new(),
            def,
            open: None,
            form: Form { role: "subtitle".into(), ..Default::default() },
            visit: 0,
            saves: 0,
            unsaved: Vec::new(),
            name_in,
            text_in,
            inputs_dirty: false,
            _subs: subs,
        }
    })
    .into()
}

// ----------------------------------------------------------------- pure helpers

/// The exact shape of the `vt-skills` preference the web writes: cleaned `mine` plus a `def` id per role (the
/// page itself writes through `skills_over`, over what is stored).
#[cfg(test)]
fn skills_pref_body(mine: &[UserSkill], def: &[(String, String)]) -> String {
    let list: Vec<Value> = mine.iter().map(skill_json).collect();
    let mut defaults = serde_json::Map::new();
    for (role, id) in def {
        defaults.insert(role.clone(), json!(id));
    }
    json!({ "mine": list, "def": Value::Object(defaults) }).to_string()
}

/// `vt-skills` as stored now (`raw`) with one change of this page applied: every other skill, default and field of
/// the stored object stays. Gives the text to write and the list and defaults (in `ROLE_ORDER`) to show.
fn skills_over(raw: &str, change: &dyn Fn(&mut Vec<UserSkill>, &mut Vec<(String, String)>)) -> (String, Vec<UserSkill>, Vec<(String, String)>) {
    let mut root: Value = serde_json::from_str::<Value>(raw).ok().filter(Value::is_object).unwrap_or_else(|| json!({}));
    let mut mine = clean_skills(&root["mine"]);
    let mut def: Vec<(String, String)> =
        ROLE_ORDER.iter().map(|(role, _)| (role.to_string(), root["def"].get(*role).and_then(Value::as_str).unwrap_or_default().to_string())).collect();
    change(&mut mine, &mut def);
    root["mine"] = Value::Array(mine.iter().map(skill_json).collect());
    if !root["def"].is_object() {
        root["def"] = json!({});
    }
    for (role, id) in &def {
        root["def"][role] = json!(id);
    }
    (root.to_string(), mine, def)
}

/// A deleted skill also stops being the default of any position.
fn remove_skill(mine: &mut Vec<UserSkill>, def: &mut [(String, String)], id: &str) {
    mine.retain(|s| s.id != id);
    for (_, def_id) in def.iter_mut().filter(|(_, d)| d == id) {
        def_id.clear();
    }
}

pub(crate) fn skill_json(s: &UserSkill) -> Value {
    json!({ "id": s.id, "role": s.role, "name": s.name, "text": s.text })
}

/// `JSON.stringify(mine, null, 1)` from the web's export button: the plain list, one-space indent.
pub(crate) fn export_body(mine: &[UserSkill]) -> String {
    if mine.is_empty() {
        return "[]".into();
    }
    let rows: Vec<String> = mine
        .iter()
        .map(|s| {
            let fields: Vec<String> = [("id", &s.id), ("role", &s.role), ("name", &s.name), ("text", &s.text)]
                .into_iter()
                .map(|(k, v)| format!("  \"{k}\": {}", Value::String(v.clone())))
                .collect();
            format!(" {{\n{}\n }}", fields.join(",\n"))
        })
        .collect();
    format!("[\n{}\n]", rows.join(",\n"))
}

/// The name a skill shows in a picker or a row: its built-in label, its own name, or `NO_SKILL`.
pub(crate) fn skill_name(id: &str, mine: &[UserSkill], cx: &App) -> SharedString {
    if id.is_empty() {
        return tx(cx, "NO_SKILL");
    }
    if let Some(&(_, _, name_code, _)) = BUILTIN_SKILLS.iter().find(|&&(bid, _, _, _)| bid == id) {
        return tx(cx, name_code);
    }
    mine.iter().find(|s| s.id == id).map(|s| SharedString::from(s.name.clone())).unwrap_or_else(|| tx(cx, "NO_SKILL"))
}

// ----------------------------------------------------------------- server calls

impl SkillsPage {
    fn apply_raw(&mut self, raw: &str) {
        (_, self.mine, self.def) = skills_over(raw, &|_: &mut Vec<UserSkill>, _: &mut Vec<(String, String)>| {});
    }

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        self.load_started = true;
        let saves = self.saves;
        request(cx, Method::Get, "/api/prefs", move |page, answer, cx| match answer {
            Ok(_) if page.saves != saves => {}
            Ok(prefs) => {
                page.apply_raw(prefs["values"]["vt-skills"].as_str().unwrap_or("{}"));
                page.loaded = true;
                page.error = None;
            }
            Err(e) => {
                page.error = Some(e);
                // try again in two seconds, not at the very next frame: this answer redraws the page
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                    this.update(cx, |page, cx| {
                        page.load_started = false;
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
        });
    }

    /// Any change goes straight into the preference, as the web's prefs layer does: shown here at once, then applied
    /// to `vt-skills` as stored now, so a skill the Skill Store or the web added meanwhile is not erased.
    fn save(&mut self, change: impl Fn(&mut Vec<UserSkill>, &mut Vec<(String, String)>) + 'static, cx: &mut Context<Self>) {
        change(&mut self.mine, &mut self.def);
        self.saving = true;
        self.saves += 1;
        let change: std::rc::Rc<dyn Fn(&mut Vec<UserSkill>, &mut Vec<(String, String)>)> = std::rc::Rc::new(change);
        let failed = change.clone();
        kit::put_prefs_fresh(
            cx,
            move |page: &mut Self, prefs, _| {
                let all: Vec<_> = page.unsaved.iter().cloned().chain([change]).collect();
                let (text, mine, def) = skills_over(prefs["values"]["vt-skills"].as_str().unwrap_or("{}"), &|m, d| all.iter().for_each(|c| c(m, d)));
                (page.mine, page.def) = (mine, def);
                Some(json!({ "values": { "vt-skills": text } }))
            },
            move |page, answer, _| {
                page.saving = false;
                match answer {
                    Ok(_) => page.unsaved.clear(),
                    Err(_) => page.unsaved.push(failed),
                }
                page.error = answer.err();
            },
        );
    }

    fn set_def(&mut self, role_index: usize, id: String, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
        self.save(
            move |_, def| {
                if let Some((_, current)) = def.get_mut(role_index) {
                    current.clone_from(&id);
                }
            },
            cx,
        );
    }

    fn toggle_panel(&mut self, which: OpenMenu, cx: &mut Context<Self>) {
        self.open = if self.open == Some(which) { None } else { Some(which) };
        cx.notify();
    }

    fn save_skill(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let text = self.form.text.trim().to_string();
        let len = text.chars().count();
        if len > SKILL_MAX {
            self.msg = Some((false, tx_with(cx, "CHARACTERS_LONG_MAX_PLEASE_SHORTEN", &[&len.to_string(), &SKILL_MAX.to_string()]).to_string()));
            return;
        }
        let id = if self.form.id.is_empty() { now_id() } else { self.form.id.clone() };
        let draft = json!([{ "id": id, "role": self.form.role, "name": self.form.name.trim(), "text": text }]);
        let cleaned = match clean_skills(&draft).into_iter().next() {
            Some(skill) if !skill.name.is_empty() => skill,
            _ => {
                self.msg = Some((false, tx(cx, "ENTER_A_NAME_AND_CONTENT").to_string()));
                return;
            }
        };
        self.form = Form { role: cleaned.role.clone(), ..Default::default() };
        self.inputs_dirty = true;
        self.msg = Some((true, tx(cx, "SAVED").to_string()));
        cx.notify();
        self.save(
            move |mine, _| {
                mine.retain(|s| s.id != cleaned.id);
                mine.push(cleaned.clone());
            },
            cx,
        );
    }

    fn edit(&mut self, skill: Form, cx: &mut Context<Self>) {
        self.form = skill;
        self.msg = None;
        self.inputs_dirty = true;
        cx.notify();
    }

    fn copy_builtin(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(&(_, brole, name_code, text_code)) = BUILTIN_SKILLS.iter().find(|&&(bid, _, _, _)| bid == id) else { return };
        let name = format!("{} {}", tx(cx, name_code), tx(cx, "MY_COPY"));
        let text = tx(cx, text_code).to_string();
        self.edit(Form { id: String::new(), name, role: brole.into(), text }, cx);
    }

    fn remove(&mut self, id: String, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let question: SharedString = format!("{} {}?", tx(cx, "DELETE_SKILL"), name).into();
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                page.msg = None;
                if page.form.id == id {
                    page.form = Form { role: page.form.role.clone(), ..Default::default() };
                    page.inputs_dirty = true;
                }
                cx.notify();
                page.save(move |mine, def| remove_skill(mine, def, &id), cx);
            })
            .ok();
        })
        .detach();
    }

    fn import_pick(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let chosen = match prompt.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = chosen else { return };
            let read = cx
                .background_spawn(async move {
                    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                    serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |page, cx| match read {
                Ok(parsed) => page.merge_import(parsed, cx),
                Err(e) => page.msg = Some((false, format!("{} {e}", tx(cx, "CANNOT_READ_FILE")))),
            })
            .ok();
        })
        .detach();
    }

    fn merge_import(&mut self, parsed: Value, cx: &mut Context<Self>) {
        let add = clean_skills(&parsed);
        if add.is_empty() {
            self.msg = Some((false, format!("{} {}", tx(cx, "CANNOT_READ_FILE"), tx(cx, "NO_VALID_SKILL"))));
            return;
        }
        let count = add.len();
        self.msg = Some((true, tx_with(cx, "IMPORTED_SKILLS_READ_THEIR_CONTENT_BEFORE", &[&count.to_string()]).to_string()));
        cx.notify();
        self.save(
            move |mine, _| {
                // the web drops current entries whose id an imported one carries, then appends the pack
                mine.retain(|s| !add.iter().any(|a| a.id == s.id));
                mine.extend(add.iter().cloned());
            },
            cx,
        );
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        // the web hands a blob to the browser; here: a temp file the browser can open, like agent.rs exports
        let path: PathBuf = std::env::temp_dir().join("skills.json");
        let written = std::fs::write(&path, export_body(&self.mine)).map_err(|e| e.to_string());
        match written {
            Ok(()) => cx.open_url(&file_url(&path)),
            Err(e) => self.msg = Some((false, format!("{} {e}", tx(cx, "CANNOT_READ_FILE")))),
        }
        cx.notify();
    }
}

// ----------------------------------------------------------------- render

impl SkillsPage {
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

    /// One picker option inside a default panel; empty `id` means "no skill". Whatever its group, choosing an
    /// option sets the position that is being picked for — the groups only order the list, as in the web.
    fn def_option(id: String, label: SharedString, on: bool, position: usize, group: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        div()
            .id(SharedString::from(format!("sk-def-{position}-{group}-{id}")))
            .px_3()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .when(on, |d| d.bg(theme.muted).text_color(theme.primary))
            .child(label)
            .on_click(cx.listener(move |page, _, _, cx| page.set_def(position, id.clone(), cx)))
            .into_any_element()
    }

    fn def_panel(&self, position: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, line) = (theme.muted_foreground, theme.border);
        let cur = self.def.get(position).map(|(_, id)| id.clone()).unwrap_or_default();
        let mut rows: Vec<AnyElement> = Vec::new();
        rows.push(Self::def_option(String::new(), tx(cx, "NO_SKILL"), cur.is_empty(), position, "-", cx));
        // the position being picked first, then the other groups, as the web SkillSelect orders them
        let mut order: Vec<(usize, &str)> = ROLE_ORDER.iter().enumerate().map(|(i, (role, _))| (i, *role)).collect();
        order.sort_by_key(|(i, _)| *i != position);
        for (group_index, role) in order {
            let builtins: Vec<_> = BUILTIN_SKILLS
                .iter()
                .filter(|(_, brole, _, _)| *brole == role)
                .map(|&(bid, _, name_code, _)| (bid.to_string(), tx(cx, name_code)))
                .collect();
            let users: Vec<_> = self.mine.iter().filter(|u| u.role == role).map(|u| (u.id.clone(), SharedString::from(u.name.clone()))).collect();
            if builtins.is_empty() && users.is_empty() {
                continue;
            }
            rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pt_1()
                    .child(div().text_xs().text_color(muted).child(tx(cx, ROLE_ORDER[group_index].1)))
                    .child({
                        let mut opts: Vec<AnyElement> = builtins
                            .into_iter()
                            .map(|(bid, label)| {
                                let on = cur == bid;
                                Self::def_option(bid, label, on, position, role, cx)
                            })
                            .collect();
                        opts.extend(users.into_iter().map(|(uid, label)| Self::def_option(uid.clone(), label, cur == uid, position, role, cx)));
                        div().flex().flex_wrap().gap_1().children(opts)
                    })
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(line)
            .children(rows)
            .into_any_element()
    }

    fn default_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        let mut out = self
            .card(tx(cx, "DEFAULT_SKILL_PER_POSITION"), cx)
            .child(div().text_xs().text_color(muted).child(tx(cx, "SKILL_SET_INSTRUCTIONS_SENT_ALONG_THIRD")));
        for (index, (role, role_code)) in ROLE_ORDER.iter().enumerate() {
            let current = self.def.get(index).map(|(_, id)| id.clone()).unwrap_or_default();
            let open = self.open == Some(OpenMenu::Def(index));
            let panel = open.then(|| self.def_panel(index, cx));
            out = out
                .child(div().text_xs().text_color(muted).child(tx(cx, role_code)))
                .child(
                    div().flex().child(
                        Self::chip(SharedString::from(format!("sk-def-{role}")), skill_name(&current, &self.mine, cx), open, cx)
                            .on_click(cx.listener(move |page, _, _, cx| page.toggle_panel(OpenMenu::Def(index), cx))),
                    ),
                )
                .children(panel);
        }
        out
    }

    fn message(&self, cx: &App) -> Option<gpui::Div> {
        let theme = cx.theme();
        self.msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(theme.primary)).when(!ok, |d| d.text_color(theme.danger)).child(m))
    }

    fn form_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        let role_chips: Vec<_> = ROLE_ORDER
            .iter()
            .map(|(role, code)| {
                let on = self.form.role == *role;
                let pick = role.to_string();
                Self::chip(SharedString::from(format!("sk-role-{role}")), tx(cx, code), on, cx).on_click(cx.listener(move |page, _, _, cx| {
                    page.form.role = pick.clone();
                    cx.notify();
                }))
            })
            .collect();
        self.card(tx(cx, "ADD_EDIT_SKILL"), cx)
            .child(div().text_xs().text_color(muted).child(tx(cx, "NAME")))
            .child(div().max_w(px(340.)).child(Input::new(&self.name_in).small().w_full()))
            .child(div().text_xs().text_color(muted).child(tx(cx, "POSITION")))
            .child(div().flex().flex_wrap().gap_2().children(role_chips))
            .child(div().text_xs().text_color(muted).child(tx_with(cx, "INSTRUCTION_CONTENT_MAX_CHARACTERS", &[&SKILL_MAX.to_string()])))
            .child(div().h(px(160.)).w_full().child(Textarea::new(&self.text_in).h(px(160.))))
            .child(
                Button::new("sk-save")
                    .primary()
                    .label(tx(cx, "SAVE_SKILL"))
                    .disabled(self.saving)
                    .on_click(cx.listener(|page, _, _, cx| page.save_skill(cx))),
            )
            .children(self.message(cx))
            .child(div().text_xs().text_color(muted).child(tx(cx, "IMPORT_SKILL_PACK_JSON")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("sk-import")
                            .label(tx(cx, "IMPORT_SKILL_PACK_JSON"))
                            .disabled(self.saving)
                            .on_click(cx.listener(|page, _, _, cx| page.import_pick(cx))),
                    )
                    .child(
                        Button::new("sk-export").label(tx(cx, "EXPORT_MY_SKILLS")).on_click(cx.listener(|page, _, _, cx| page.export(cx))),
                    ),
            )
            .children(self.error.clone().map(|e| div().text_sm().text_color(cx.theme().danger).child(e)))
    }

    fn list_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, line) = (theme.muted_foreground, theme.border);
        let mut rows: Vec<AnyElement> = Vec::new();
        for &(bid, brole, name_code, text_code) in BUILTIN_SKILLS {
            let hint: SharedString = format!("{} {}", tx(cx, ROLE_ORDER.iter().find(|(r, _)| *r == brole).map(|(_, c)| *c).unwrap_or(brole)), tx(cx, "BUILT_IN")).into();
            rows.push(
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
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, name_code)))
                            .child(div().text_xs().text_color(muted).child(hint))
                            .child(div().text_sm().text_color(muted).child(tx(cx, text_code))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("sk-copy-{bid}")))
                            .label(tx(cx, "COPY_TO_EDIT"))
                            .on_click(cx.listener(move |page, _, _, cx| page.copy_builtin(bid, cx))),
                    )
                    .into_any_element(),
            );
        }
        for u in self.mine.clone() {
            let hint: SharedString = tx(cx, ROLE_ORDER.iter().find(|(r, _)| *r == u.role).map(|(_, c)| *c).unwrap_or(u.role.as_str())).into();
            let edit = Form { id: u.id.clone(), name: u.name.clone(), role: u.role.clone(), text: u.text.clone() };
            let (del_id, del_name) = (u.id.clone(), SharedString::from(u.name.clone()));
            rows.push(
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
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(u.name.clone()))
                            .child(div().text_xs().text_color(muted).child(hint))
                            .child(div().text_sm().text_color(muted).child(u.text.clone())),
                    )
                    .child(
                        Button::new(SharedString::from(format!("sk-edit-{del_id}")))
                            .label(tx(cx, "EDIT"))
                            .on_click(cx.listener(move |page, _, _, cx| page.edit(edit.clone(), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("sk-del-{del_id}")))
                            .label(tx(cx, "DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.remove(del_id.clone(), del_name.clone(), window, cx))),
                    )
                    .into_any_element(),
            );
        }
        self.card(tx(cx, "SKILL_LIST"), cx).children(rows)
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.inputs_dirty {
            return;
        }
        self.inputs_dirty = false;
        if self.name_in.read(cx).value().as_ref() != self.form.name {
            let want = self.form.name.clone();
            self.name_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        if self.text_in.read(cx).value().as_ref() != self.form.text {
            let want = self.form.text.clone();
            self.text_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
    }
}

impl Render for SkillsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // back on the page: the Skill Store or the web may have added a skill; saving the old list would erase it
        let back = kit::shown_again(&mut self.visit, cx);
        if (!self.loaded && !self.load_started) || (back && self.loaded && !self.saving) {
            self.load_prefs(cx);
        }
        self.sync_inputs(window, cx);
        let theme = cx.theme();
        if !self.loaded {
            return div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    self.card(tx(cx, "SKILL_LIST"), cx)
                        .children(self.error.clone().map(|e| div().text_sm().text_color(theme.danger).child(e)))
                        .child(div().text_sm().text_color(theme.muted_foreground).child(tx(cx, "DOWNLOADING"))),
                )
                .into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.default_card(cx))
            .child(self.form_card(cx))
            .child(self.list_card(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preference_round_trips_the_web_shape() {
        let mine = vec![
            UserSkill { id: "u-a1".into(), role: "subtitle".into(), name: "Kiểm".into(), text: "Làm A".into() },
            UserSkill { id: "u-b2".into(), role: "agent".into(), name: "Editor".into(), text: "Do B".into() },
        ];
        let def = vec![("subtitle".to_string(), "u-a1".to_string()), ("crawl".to_string(), String::new()), ("agent".to_string(), "b-agent-editor".to_string())];
        let body = skills_pref_body(&mine, &def);
        let back: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(clean_skills(&back), mine);
        assert_eq!(back["def"]["subtitle"], json!("u-a1"));
        assert_eq!(back["def"]["crawl"], json!(""));
        assert_eq!(back["def"]["agent"], json!("b-agent-editor"));
        assert_eq!(back["mine"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_loaded_web_preference_cleans_back_to_the_same_list() {
        let raw = r#"{"mine":[{"id":"u-xyz","role":"crawl","name":"Sales","text":" viết caption "},{"role":"bogus","name":"x","text":"y"},{"id":"weird id!!","role":"agent","name":"","text":"keep"}],"def":{"subtitle":"b-sub-natural","crawl":"u-xyz","agent":"u-keep"}}"#;
        let val: Value = serde_json::from_str(raw).unwrap();
        let list = clean_skills(&val["mine"]);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "u-xyz");
        assert_eq!(list[1].id, "u-weirdid", "characters outside [\\w-] drop");
        assert_eq!(clean_skills(&val), list, "an object answers through its mine list");
        // writing what was read keeps both defaults of the other positions
        let def: Vec<(String, String)> =
            ROLE_ORDER.iter().map(|(role, _)| (role.to_string(), val["def"][role].as_str().unwrap_or_default().to_string())).collect();
        let body = skills_pref_body(&list, &def);
        let again: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(again["def"]["subtitle"], json!("b-sub-natural"));
        assert_eq!(again["def"]["agent"], json!("u-keep"));
        assert_eq!(clean_skills(&again["mine"]), list);
    }

    #[test]
    fn a_change_goes_over_the_stored_skills_not_the_page_copy() {
        // stored now: a skill the Skill Store added after this page read the list, and a field this page does not know
        let raw = r#"{"mine":[{"id":"u-a","role":"subtitle","name":"A","text":"a"},{"id":"u-store","role":"agent","name":"S","text":"s"}],"def":{"subtitle":"u-a","agent":"u-store"},"extra":1}"#;
        let (text, mine, def) = skills_over(raw, &|mine, def| remove_skill(mine, def, "u-a"));
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(mine.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["u-store"]);
        assert_eq!((&back["def"]["subtitle"], &back["def"]["agent"], &back["extra"]), (&json!(""), &json!("u-store"), &json!(1)));
        assert_eq!(def.iter().find(|(r, _)| r == "agent").map(|(_, id)| id.as_str()), Some("u-store"));
        let (text, mine, _) = skills_over("not json", &|_, _| {});
        assert!(mine.is_empty() && serde_json::from_str::<Value>(&text).unwrap()["mine"] == json!([]));
    }

    #[test]
    fn the_export_reads_like_json_stringify_with_one_space() {
        assert_eq!(export_body(&[]), "[]");
        let mine = vec![UserSkill { id: "u-1".into(), role: "subtitle".into(), name: "a\"b".into(), text: "dòng 1\ndòng 2".into() }];
        let body = export_body(&mine);
        assert_eq!(
            body,
            "[\n {\n  \"id\": \"u-1\",\n  \"role\": \"subtitle\",\n  \"name\": \"a\\\"b\",\n  \"text\": \"dòng 1\\ndòng 2\"\n }\n]"
        );
        let back: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(clean_skills(&back), mine);
    }

    #[test]
    fn ids_look_like_the_web_base36() {
        let id = now_id();
        assert!(!id.starts_with("u-"), "clean_skills adds the prefix");
        assert!(id.len() >= 8 && id.chars().all(|c| c.is_ascii_digit() || ('a'..='z').contains(&c)), "base36 millis: {id}");
        // an id the web made (already prefixed) survives cleaning unchanged
        let one = clean_skills(&json!([{ "id": format!("u-{id}"), "role": "agent", "name": "n", "text": "t" }]));
        assert_eq!(one[0].id, format!("u-{id}"));
    }
}
