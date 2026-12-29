//! Sounds and shortcuts (mirroring SoundPage.jsx): changing the voice of a file, a soundboard played through
//! the same shared engine as the live changer, and the system-wide shortcuts voice.exe registers. Both this
//! page and `changer.rs` keep their state in the one `vt-changer` preference, so a soundboard row added here
//! shows up there (and its hotkeys are re-sent with it). This page never polls `/status` — the web does not
//! either — and never plays a file with a local decoder: sounds must go through the engine so they ride the
//! chosen output alongside a live change (docs/specs/gpui-16.md §2). The per-sound `volume` field is kept in
//! the preference but has no control here, exactly as on the web (spec §4).
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PathPromptOptions, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use super::agent::file_url;
use super::changer::{changer_over, changer_pref_body, hotkey_list, parse_changer, voice_options, PREF_KEY};
use crate::kit::{self, request, tx, tx_with, Method};

/// One soundboard edit made here, replayed over the list as stored now: `at` is the row's place here and `was`
/// the row as it was here, so a row added or removed elsewhere meanwhile is neither erased nor hit by mistake.
enum SoundEdit {
    Add(Value),
    Remove { at: usize, was: Value },
    Set { at: usize, was: Value, fields: Value },
    /// the shortcut of one preset
    Key(String, String),
}

/// `v` with one edit applied. shortcut: a row changed elsewhere at the same moment is no longer found and this
/// edit is dropped (the box then shows the stored row); rows would need ids to do better.
fn sound_edit(v: &Value, edit: &SoundEdit) -> Value {
    let mut out = if v.is_object() { v.clone() } else { json!({}) };
    if let SoundEdit::Key(name, key) = edit {
        let mut keys = out["presetKeys"].as_object().cloned().unwrap_or_default();
        keys.insert(name.clone(), json!(key));
        out["presetKeys"] = Value::Object(keys);
        return out;
    }
    let mut list = out["sounds"].as_array().cloned().unwrap_or_default();
    let find = |list: &[Value], at: usize, was: &Value| if list.get(at) == Some(was) { Some(at) } else { list.iter().position(|s| s == was) };
    match edit {
        SoundEdit::Add(row) => list.push(row.clone()),
        SoundEdit::Remove { at, was } => {
            if let Some(i) = find(&list, *at, was) {
                list.remove(i);
            }
        }
        SoundEdit::Set { at, was, fields } => {
            if let (Some(row), Value::Object(add)) = (find(&list, *at, was).and_then(|i| list[i].as_object_mut()), fields) {
                row.extend(add.clone());
            }
        }
        SoundEdit::Key(..) => {}
    }
    out["sounds"] = Value::Array(list);
    out
}

struct Row {
    path: Entity<InputState>,
    key: Entity<InputState>,
}

struct SoundPage {
    info: Option<Value>,
    info_loading: bool,
    prefs_loaded: bool,
    prefs_loading: bool,
    /// the shared `vt-changer` object, defaults applied
    v: Value,
    file: Entity<InputState>,
    /// the chosen voice as the JSON string the engine takes (`voice_options` values), "" = the first option
    voice: String,
    voice_open: bool,
    converting: bool,
    msg: Option<(bool, String)>,
    /// where the last convert wrote its file, so the message can offer to open it
    saved_path: Option<String>,
    rows: Vec<Row>,
    toggle: Entity<InputState>,
    preset_keys: Vec<(String, Entity<InputState>)>,
    /// bumped on every preference reload; while it differs from `synced_gen` the text boxes get refilled
    pref_gen: u64,
    synced_gen: u64,
    /// saves made here and not answered yet: only the last one may replace `v` with the stored copy
    queued: usize,
    /// edits whose write failed: kept on screen and sent again with the next save, never dropped by it
    unsaved: Vec<std::rc::Rc<dyn Fn(&Value) -> Value>>,
    synced_names: Vec<String>,
    /// `set_value` needs the window, which async callbacks lack: writes queue up for the next frame
    pending: Vec<(Entity<InputState>, String)>,
    /// when the page was last drawn: leaving it stops the reload-on-visible behaviour until it returns
    seen: Option<Instant>,
    visit: u64,
    _subs: Vec<Subscription>,
    /// the subscriptions of the boxes built by `sync_rows`: dropped with the boxes they belong to
    row_subs: Vec<Subscription>,
    key_subs: Vec<Subscription>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let file = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Videos\ghi-am.mp3"));
        let toggle = cx.new(|cx| InputState::new(window, cx).placeholder("Ctrl+Alt+0"));
        let mut subs: Vec<Subscription> = Vec::new();
        subs.push(cx.subscribe(&toggle, |page: &mut SoundPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) && page.prefs_loaded && page.synced_gen == page.pref_gen {
                let value = input.read(cx).value().to_string();
                if page.v["toggleKey"].as_str().unwrap_or_default() != value {
                    page.change(json!({ "toggleKey": value }), cx);
                }
            }
        }));
        SoundPage {
            info: None,
            info_loading: false,
            prefs_loaded: false,
            prefs_loading: false,
            v: parse_changer(""),
            file,
            voice: String::new(),
            voice_open: false,
            converting: false,
            msg: None,
            saved_path: None,
            rows: Vec::new(),
            toggle,
            preset_keys: Vec::new(),
            pref_gen: 0,
            synced_gen: 0,
            queued: 0,
            unsaved: Vec::new(),
            synced_names: Vec::new(),
            pending: Vec::new(),
            seen: None,
            visit: 0,
            _subs: subs,
            row_subs: Vec::new(),
            key_subs: Vec::new(),
        }
    })
    .into()
}

impl SoundPage {
    // ----------------------------------------------------------------- data

    fn presets(&self) -> Value {
        self.info.as_ref().map(|i| i["presets"].clone()).unwrap_or(json!([]))
    }

    fn sounds(&self) -> Vec<Value> {
        self.v["sounds"].as_array().cloned().unwrap_or_default()
    }

    fn load_info(&mut self, cx: &mut Context<Self>) {
        if self.info_loading {
            return;
        }
        self.info_loading = true;
        request(cx, Method::Get, "/api/changer/info", |page, answer, _| {
            page.info_loading = false;
            page.info = Some(match answer {
                Ok(info) => info,
                // like the web's engineInfo catch: no engine is the story, the message rides along
                Err(e) => json!({"missing": true, "message": e}),
            });
        });
    }

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        if self.prefs_loading {
            return;
        }
        self.prefs_loading = true;
        request(cx, Method::Get, "/api/prefs", |page, answer, _| match answer {
            Ok(prefs) => {
                page.v = parse_changer(prefs["values"][PREF_KEY].as_str().unwrap_or("{}"));
                page.prefs_loaded = true;
                page.prefs_loading = false;
                page.pref_gen += 1;
            }
            Err(e) => {
                page.prefs_loading = false;
                page.msg = Some((false, e));
            }
        });
    }

    /// `change()`: merge the fields, keep the hotkeys in step, save right away (spec §2: as the web's `store`
    /// does on every edit).
    fn change(&mut self, next: Value, cx: &mut Context<Self>) {
        self.save(move |v| changer_over(v, &next), cx);
    }

    /// A soundboard or preset-shortcut edit, merged per entry, never the whole list written back.
    fn edit(&mut self, edit: SoundEdit, cx: &mut Context<Self>) {
        self.save(move |v| sound_edit(v, &edit), cx);
    }

    /// Applies `edit` here, then over `vt-changer` as stored now (the Voice changer page or the web may have
    /// changed the voice, a device or a sound since this page read it) and writes that, the hotkeys recomputed.
    fn save(&mut self, edit: impl Fn(&Value) -> Value + 'static, cx: &mut Context<Self>) {
        self.v = edit(&self.v);
        cx.notify();
        if !self.prefs_loaded {
            return; // nothing was read yet: a write now would erase every saved sound and hotkey
        }
        self.queued += 1;
        let edit: std::rc::Rc<dyn Fn(&Value) -> Value> = std::rc::Rc::new(edit);
        let failed = edit.clone();
        kit::put_prefs_fresh(
            cx,
            move |page: &mut Self, prefs, _| {
                let fresh = parse_changer(prefs["values"][PREF_KEY].as_str().unwrap_or("{}"));
                let stored = page.unsaved.iter().chain([&edit]).fold(fresh, |v, e| e(&v));
                // a later edit still waiting would be undone on screen; the last one brings the stored copy in
                if page.queued == 1 {
                    if stored["sounds"] != page.v["sounds"] || stored["presetKeys"] != page.v["presetKeys"] {
                        page.pref_gen += 1; // changed elsewhere: refill the boxes
                    }
                    page.v = stored.clone();
                }
                Some(json!({"values": {PREF_KEY: changer_pref_body(&stored, &page.presets())}}))
            },
            move |page, answer, _| {
                page.queued = page.queued.saturating_sub(1);
                match answer {
                    Ok(_) => page.unsaved.clear(),
                    Err(e) => {
                        page.unsaved.push(failed);
                        page.msg = Some((false, e));
                    }
                }
            },
        );
    }

    fn engine_call(&mut self, command: String, body: Value, cx: &mut Context<Self>) {
        self.msg = None;
        cx.notify();
        request(cx, Method::Post(body), format!("/api/changer/{command}"), move |page, answer, _| {
            page.msg = answer.err().map(|e| (false, e));
        });
    }

    fn chosen_voice(&self) -> String {
        if !self.voice.is_empty() {
            return self.voice.clone();
        }
        let options = voice_options(self.info.as_ref().unwrap_or(&Value::Null));
        options.first().map(|(value, _)| value.clone()).unwrap_or_default()
    }

    fn convert(&mut self, cx: &mut Context<Self>) {
        if self.converting {
            return;
        }
        let path = self.file.read(cx).value().trim().to_string();
        let voice = self.chosen_voice();
        if path.is_empty() || voice.is_empty() {
            return;
        }
        let Ok(parsed) = serde_json::from_str::<Value>(&voice) else { return };
        self.converting = true;
        self.msg = None;
        self.saved_path = None;
        cx.notify();
        request(cx, Method::Post(json!({"path": path, "voice": parsed})), "/api/changer/convert", |page, answer, cx| {
            page.converting = false;
            match answer {
                Ok(reply) => {
                    let made = reply["path"].as_str().unwrap_or_default().to_string();
                    page.msg = Some((true, tx_with(cx, "SAVED_3", &[&made]).to_string()));
                    page.saved_path = if made.is_empty() { None } else { Some(made) };
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn register(&mut self, cx: &mut Context<Self>) {
        let list = hotkey_list(&self.v, &self.presets());
        request(cx, Method::Post(json!({"list": list})), "/api/changer/hotkeys", |page, answer, cx| {
            match answer {
                Ok(reply) => {
                    let failed: Vec<String> =
                        reply["failed"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                    page.msg = Some(if failed.is_empty() {
                        (true, tx(cx, "SHORTCUTS_SET").to_string())
                    } else {
                        (false, tx_with(cx, "COULD_NOT_REGISTER_ANOTHER_PROGRAM_HOLDS", &[&failed.join(", ")]).to_string())
                    });
                }
                Err(e) => page.msg = Some((false, e)),
            }
            // always keep the saved preference carrying these hotkeys: the server re-registers them at startup
            page.change(json!({}), cx);
        });
    }

    fn add_sound(&mut self, cx: &mut Context<Self>) {
        self.edit(SoundEdit::Add(json!({"path": "", "key": "", "change": false, "volume": 1})), cx);
    }

    fn remove_sound(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(was) = self.sounds().get(index).cloned() {
            self.edit(SoundEdit::Remove { at: index, was }, cx);
        }
    }

    fn set_sound(&mut self, index: usize, fields: Value, cx: &mut Context<Self>) {
        if let Some(was) = self.sounds().get(index).cloned() {
            self.edit(SoundEdit::Set { at: index, was, fields }, cx);
        }
    }

    fn pick_for(&mut self, target: Entity<InputState>, index: Option<usize>, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let chosen = match prompt.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = chosen else { return };
            let want = path.to_string_lossy().into_owned();
            this.update(cx, |page: &mut SoundPage, cx| {
                match index {
                    None => page.pending.push((target, want.clone())),
                    Some(i) => {
                        let box_target = target.clone();
                        page.pending.push((box_target, want.clone()));
                        page.set_sound(i, json!({"path": want}), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ----------------------------------------------------------------- input rows

    /// One soundboard row: two boxes whose typing writes straight into the preference. The index is found
    /// back through the entity id, so rows survive inserts and deletes.
    fn make_row(&mut self, sound: &Value, window: &mut Window, cx: &mut Context<Self>) -> Row {
        let path = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Sounds\vo-tay.mp3"));
        let key = cx.new(|cx| InputState::new(window, cx).placeholder("Ctrl+Alt+1"));
        let seed_path = sound["path"].as_str().unwrap_or_default().to_string();
        let seed_key = sound["key"].as_str().unwrap_or_default().to_string();
        self.synced_gen = self.pref_gen; // seeding must not look like user typing
        path.update(cx, |s, cx| s.set_value(seed_path, window, cx));
        key.update(cx, |s, cx| s.set_value(seed_key, window, cx));
        let id_path = path.entity_id();
        let id_key = key.entity_id();
        self.row_subs.push(cx.subscribe(&path, move |page: &mut SoundPage, input, ev: &InputEvent, cx| {
            if !matches!(ev, InputEvent::Change) || !page.prefs_loaded || page.synced_gen != page.pref_gen {
                return;
            }
            let value = input.read(cx).value().to_string();
            let Some(i) = page.rows.iter().position(|r| r.path.entity_id() == id_path) else { return };
            if page.sounds().get(i).and_then(|s| s["path"].as_str()) != Some(value.as_str()) {
                page.set_sound(i, json!({"path": value}), cx);
            }
        }));
        self.row_subs.push(cx.subscribe(&key, move |page: &mut SoundPage, input, ev: &InputEvent, cx| {
            if !matches!(ev, InputEvent::Change) || !page.prefs_loaded || page.synced_gen != page.pref_gen {
                return;
            }
            let value = input.read(cx).value().to_string();
            let Some(i) = page.rows.iter().position(|r| r.key.entity_id() == id_key) else { return };
            if page.sounds().get(i).and_then(|s| s["key"].as_str()) != Some(value.as_str()) {
                page.set_sound(i, json!({"key": value}), cx);
            }
        }));
        Row { path, key }
    }

    fn make_key_row(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let want = self.v["presetKeys"].get(name).and_then(Value::as_str).unwrap_or_default().to_string();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("—"));
        let owned = name.to_string();
        self.synced_gen = self.pref_gen;
        input.update(cx, |s, cx| s.set_value(want, window, cx));
        self.key_subs.push(cx.subscribe(&input, move |page: &mut SoundPage, entity, ev: &InputEvent, cx| {
            if !matches!(ev, InputEvent::Change) || !page.prefs_loaded || page.synced_gen != page.pref_gen {
                return;
            }
            let value = entity.read(cx).value().to_string();
            if page.v["presetKeys"].get(&owned).and_then(Value::as_str) == Some(value.as_str()) {
                return;
            }
            page.edit(SoundEdit::Key(owned.clone(), value), cx);
        }));
        input
    }

    /// (re)build the boxes after a reload, an added row or a changed preset list
    fn sync_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let names: Vec<String> = self.presets().as_array().into_iter().flatten().map(|p| p["name"].as_str().unwrap_or_default().to_string()).collect();
        let sounds = self.sounds();
        let rows_stale = self.synced_gen != self.pref_gen || self.rows.len() != sounds.len();
        let keys_stale = self.synced_gen != self.pref_gen || self.synced_names != names;
        if rows_stale {
            self.row_subs.clear();
            self.rows = sounds.iter().map(|s| self.make_row(s, window, cx)).collect();
        }
        if keys_stale {
            self.key_subs.clear();
            self.preset_keys = names.iter().map(|n| (n.clone(), self.make_key_row(n, window, cx))).collect();
            self.synced_names = names;
        }
        self.synced_gen = self.pref_gen;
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

    fn hint(text: impl IntoElement, cx: &App) -> gpui::Div {
        div().text_sm().text_color(cx.theme().muted_foreground).child(text)
    }

    fn message(&self, cx: &App) -> Option<AnyElement> {
        let theme = cx.theme();
        self.msg.clone().map(|(ok, m)| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .text_sm()
                .when(ok, |d| d.text_color(theme.primary))
                .when(!ok, |d| d.text_color(theme.danger))
                .child(m)
                .when(ok && self.saved_path.is_some(), |d| {
                    let link = file_url(std::path::Path::new(self.saved_path.as_deref().unwrap_or_default()));
                    d.child(Button::new("vm-open-voice").link().label(tx(cx, "WAV_AUDIO")).on_click(move |_, _, cx| cx.open_url(&link)))
                })
                .into_any_element()
        })
    }

    fn file_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let (line, picked, accent, muted) = (cx.theme().border, cx.theme().muted, cx.theme().primary, cx.theme().muted_foreground);
        let options = voice_options(self.info.as_ref().unwrap_or(&Value::Null));
        let chosen = self.chosen_voice();
        let file_ok = !self.file.read(cx).value().trim().is_empty() && !chosen.is_empty() && !self.converting;
        let label = if self.converting { tx(cx, "CHANGING_VOICE") } else { tx(cx, "CHANGE_FILE_VOICE") };
        let voice_label: SharedString = options
            .iter()
            .find(|(value, _)| *value == chosen)
            .map(|(_, name)| name.clone().into())
            .unwrap_or_else(|| tx(cx, "VOICE"));
        // the web prefixes AI voices with the AI_VOICE word; the plain preset name stands alone
        let is_ai = serde_json::from_str::<Value>(&chosen).ok().is_some_and(|p| p["ai"].is_string());
        let panel = self.voice_open.then(|| {
            let mut rows: Vec<AnyElement> = Vec::new();
            for (value, name) in &options {
                let on = *value == chosen;
                let pick = value.clone();
                let shown: SharedString = if serde_json::from_str::<Value>(value).ok().is_some_and(|p| p["ai"].is_string()) {
                    format!("{} {}", tx(cx, "AI_VOICE"), name).into()
                } else {
                    name.clone().into()
                };
                rows.push(
                    div()
                        .id(SharedString::from(format!("vm-voice-{name}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(shown)
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.voice = pick.clone();
                            page.voice_open = false;
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            if rows.is_empty() {
                rows.push(div().text_sm().text_color(muted).child(tx(cx, "NOTHING_YET")).into_any_element());
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(rows)
        });
        let chip = div()
            .id("vm-voice-head")
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(line)
            .cursor_pointer()
            .text_sm()
            .when(self.voice_open, |d| d.bg(picked).text_color(accent))
            .child(if is_ai { format!("{} {voice_label}", tx(cx, "AI_VOICE")).into() } else { voice_label })
            .on_click(cx.listener(|page, _, _, cx| {
                page.voice_open = !page.voice_open;
                cx.notify();
            }));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                self.card(tx(cx, "CHANGE_VOICE_FILE"), cx)
                    .child(Self::hint(tx(cx, "AUDIO_OR_VIDEO_FILE"), cx))
                    .child(
                        div().flex().flex_wrap().items_center().gap_2().child(div().flex_1().min_w(px(240.)).child(Input::new(&self.file).small().w_full())).child(
                            Button::new("vm-pick-file").label(tx(cx, "CHOOSE")).on_click(cx.listener(|page, _, _, cx| {
                                let target = page.file.clone();
                                page.pick_for(target, None, cx);
                            })),
                        ),
                    )
                    .child(Self::hint(tx(cx, "VOICE"), cx))
                    .child(div().flex().flex_col().gap_1().child(chip).children(panel))
                    .child(Button::new("vm-convert").primary().label(label).disabled(!file_ok).on_click(cx.listener(|page, _, _, cx| page.convert(cx))))
                    .children(self.message(cx)),
            )
            .into_any_element()
    }

    fn board_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let line = cx.theme().border;
        let rows: Vec<AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let sound = self.sounds().into_iter().nth(i).unwrap_or(json!({}));
                let change = sound["change"].as_bool().unwrap_or(false);
                let volume = sound["volume"].as_f64().unwrap_or(1.0);
                let path = sound["path"].as_str().unwrap_or_default().trim().to_string();
                let play_target = row.path.clone();
                let del_index = i;
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div().flex().flex_wrap().items_center().gap_2().child(div().flex_1().min_w(px(240.)).child(Input::new(&row.path).small().w_full())).child(
                            Button::new(SharedString::from(format!("vm-snd-pick-{i}")))
                                .label(tx(cx, "CHOOSE"))
                                .on_click(cx.listener(move |page, _, _, cx| page.pick_for(play_target.clone(), Some(i), cx))),
                        ),
                    )
                    .child(
                        div().flex().flex_wrap().items_center().gap_2().child(
                            div().w(px(180.)).child(Input::new(&row.key).small().w_full()),
                        ).child(Checkbox::new(SharedString::from(format!("vm-snd-chg-{i}"))).checked(change).label(tx(cx, "CHANGE_THIS_SOUNDS_VOICE_TOO")).on_click(
                            cx.listener(move |page, on: &bool, _, cx| page.set_sound(i, json!({"change": *on}), cx)),
                        )),
                    )
                    .child(
                        div().flex().flex_wrap().gap_2().child(
                            Button::new(SharedString::from(format!("vm-snd-play-{i}")))
                                .label(tx(cx, "PLAY"))
                                .disabled(path.is_empty())
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    let (path, volume) = (page.sounds().get(i).map(|s| s["path"].as_str().unwrap_or_default().trim().to_string()).unwrap_or_default(), page.sounds().get(i).and_then(|s| s["volume"].as_f64()).unwrap_or(volume));
                                    if !path.is_empty() {
                                        // the output and change flags are read at click time, like the web's `v.output`
                                        let out = page.v["output"].as_str().unwrap_or_default().to_string();
                                        page.engine_call("play".into(), json!({"path": path, "output": out, "change": change, "volume": volume}), cx);
                                    }
                                })),
                        ).child(
                            Button::new(SharedString::from(format!("vm-snd-del-{del_index}")))
                                .label(tx(cx, "DELETE"))
                                .on_click(cx.listener(move |page, _, _, cx| page.remove_sound(del_index, cx))),
                        ),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                self.card(tx(cx, "SOUNDBOARD"), cx)
                    .children(rows)
                    .child(
                        div().flex().flex_wrap().gap_2().child(
                            Button::new("vm-add").label(tx(cx, "ADD_SOUND")).on_click(cx.listener(|page, _, _, cx| page.add_sound(cx))),
                        ).child(
                            Button::new("vm-stop-play").label(tx(cx, "STOP_PLAYBACK")).on_click(cx.listener(|page, _, _, cx| {
                                page.engine_call("stopPlay".into(), json!({}), cx);
                            })),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn keys_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let danger = cx.theme().danger;
        let mut fields: Vec<AnyElement> = Vec::new();
        fields.push(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(Self::hint(tx(cx, "TURN_VOICE_CHANGING_OFF"), cx))
                .child(div().max_w(px(260.)).child(Input::new(&self.toggle).small().w_full()))
                .into_any_element(),
        );
        for (name, input) in &self.preset_keys {
            fields.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Self::hint(SharedString::from(name.clone()), cx))
                    .child(div().max_w(px(260.)).child(Input::new(input).small().w_full()))
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                self.card(tx(cx, "SHORTCUTS"), cx)
                    .child(Self::hint(tx(cx, "EXAMPLE_CTRL_ALT_1_F9_NUM3"), cx))
                    .child(div().flex().flex_wrap().gap_x_6().gap_y_2().children(fields))
                    .child(Button::new("vm-register").primary().label(tx(cx, "SET_SHORTCUTS")).on_click(cx.listener(|page, _, _, cx| page.register(cx))))
                    .children(self.message(cx))
                    .children(
                        self.info.as_ref().and_then(|i| i["message"].as_str()).map(|m| div().text_sm().text_color(danger).child(m.to_string())),
                    ),
            )
            .into_any_element()
    }
}

impl Render for SoundPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // the same preference the changer page writes: read it again whenever the page becomes visible
        let back = kit::shown_again(&mut self.visit, cx) || self.seen.is_none_or(|t| t.elapsed() > Duration::from_secs(7));
        self.seen = Some(Instant::now());
        if back || self.info.is_none() {
            self.load_info(cx);
            self.load_prefs(cx);
        }
        for (target, want) in self.pending.drain(..) {
            target.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        if self.info.as_ref().is_some_and(|i| i["missing"].as_bool().unwrap_or(false)) {
            return div()
                .flex()
                .flex_col()
                .gap_4()
                .child(self.card(tx(cx, "SOUNDS_AND_SHORTCUTS"), cx).child(Self::hint(tx(cx, "VOICE_CHANGER_NOT_INSTALLED_RUN_INSTALLER"), cx)))
                .into_any_element();
        }
        if self.prefs_loaded {
            self.sync_rows(window, cx);
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.file_card(cx))
            .child(self.board_card(cx))
            .child(self.keys_card(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_web_preference_keeps_sound_fields_when_this_page_saves_it_back() {
        let raw = r#"{"input":"","output":"CABLE Input","sounds":[{"path":"C:\\s.mp3","key":"Ctrl+Alt+1","change":true,"volume":0.5}],"presetKeys":{"Con gái":"F9"},"toggleKey":"Ctrl+Alt+0","params":{"semitones":2,"gain":0.8}}"#;
        let v = parse_changer(raw);
        let presets = json!([{"name": "Giọng thật", "params": {}}, {"name": "Con gái", "params": {}}]);
        let body = changer_pref_body(&v, &presets);
        let back = parse_changer(&body);
        assert_eq!(back["sounds"][0]["volume"], 0.5);
        assert_eq!(back["sounds"][0]["change"], json!(true));
        assert_eq!(back["presetKeys"]["Con gái"], "F9");
        let keys: Vec<&str> = back["hotkeys"].as_array().unwrap().iter().map(|h| h["key"].as_str().unwrap()).collect();
        assert_eq!(keys, ["Ctrl+Alt+0", "F9", "Ctrl+Alt+1"]);
    }

    #[test]
    fn each_soundboard_edit_lands_on_the_list_as_stored_now() {
        let (a, b, c) = (json!({"path": "a", "key": ""}), json!({"path": "b", "key": ""}), json!({"path": "c", "key": ""}));
        // seen here: [a, b]; meanwhile the web removed a, added c and set a preset key
        let fresh = json!({"sounds": [b.clone(), c.clone()], "presetKeys": {"Bé": "F8"}, "toggleKey": "X"});
        let set = sound_edit(&fresh, &SoundEdit::Set { at: 1, was: b.clone(), fields: json!({"key": "F1"}) });
        assert_eq!(set["sounds"], json!([{"path": "b", "key": "F1"}, c]), "edited where b is now, not at its old place");
        assert_eq!(set["toggleKey"], "X");
        assert_eq!(sound_edit(&fresh, &SoundEdit::Remove { at: 1, was: b.clone() })["sounds"], json!([c]));
        assert_eq!(sound_edit(&fresh, &SoundEdit::Remove { at: 0, was: a.clone() })["sounds"], fresh["sounds"], "gone already: nothing else removed");
        assert_eq!(sound_edit(&fresh, &SoundEdit::Add(a.clone()))["sounds"], json!([b, c, a]));
        let keyed = sound_edit(&fresh, &SoundEdit::Key("Con gái".into(), "F9".into()));
        assert_eq!(keyed["presetKeys"], json!({"Bé": "F8", "Con gái": "F9"}));
        assert_eq!(sound_edit(&json!({}), &SoundEdit::Add(a.clone()))["sounds"], json!([a]));
    }
}
