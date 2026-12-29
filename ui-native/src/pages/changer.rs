//! Live voice changer (mirroring ChangerPage.jsx): microphone and output, the shared engine's presets,
//! sliders, AI (RVC) voices and the VB-CABLE virtual microphone. Every engine action goes through
//! `/api/changer/*` on the local server — the .NET `VoiceEngine` keeps the one `voice serve` process, so the
//! web page and this one watch and steer the same engine (docs/specs/gpui-16.md §0).
//!
//! Skipped on purpose (spec §4): `POST /say` (a Script/Result feature, not this page); running voice.exe
//! directly from Rust (two `serve` processes would fight over the microphone); sending `/params` and PUTting
//! prefs on every slider pixel (native commits once on release, the end state is identical); a per-sound
//! volume control (the web has none either); filtering the cable out of the microphone list (the web does
//! not); a shared `info` cache across the two pages (each fetches its own); native hotkey registration
//! (voice.exe registers them, Rust only forwards the list to `/hotkeys`).
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, relative, AnyElement, AnyView, App, Context, Entity, PathPromptOptions, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    slider::{Slider, SliderEvent, SliderState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, request, said, tx, tx_with, Method};

/// A page the menu has left is not drawn: its timers stop once this long has passed since the last frame.
const HIDDEN: Duration = Duration::from_secs(7);

/// The preference both changer pages share with the web (`frontend/src/lib/changer.js:26`).
pub(crate) const PREF_KEY: &str = "vt-changer";

/// `{semitones:0, formant:1, intonation:1, autotune:0, key:0, scale:"major", reverb:0, gain:1}`.
pub(crate) fn neutral_params() -> Value {
    json!({"semitones": 0, "formant": 1, "intonation": 1, "autotune": 0, "key": 0, "scale": "major", "reverb": 0, "gain": 1})
}

/// The `{...EMPTY, ...JSON.parse(raw)}` merge of `loadChanger`: shallow, so a saved `params` object replaces
/// the default whole; `clean_params` then fills any field an older save left out.
pub(crate) fn parse_changer(raw: &str) -> Value {
    let mut base = json!({
        "input": "", "output": "", "params": neutral_params(), "preset": "", "ai": "",
        "sounds": [], "presetKeys": {}, "toggleKey": "", "hotkeys": [],
    });
    if let Ok(Value::Object(saved)) = serde_json::from_str::<Value>(raw) {
        if let Value::Object(current) = &mut base {
            for (key, value) in saved {
                current.insert(key, value);
            }
        }
    }
    let params = base["params"].clone();
    base["params"] = clean_params(&params);
    if !base["sounds"].is_array() {
        base["sounds"] = json!([]);
    }
    if !base["presetKeys"].is_object() {
        base["presetKeys"] = json!({});
    }
    base
}

/// Every engine field with its default and type: number fields (or the `scale` string) only.
pub(crate) fn clean_params(raw: &Value) -> Value {
    let num = |name: &str, keep_as_int: bool| -> Value {
        let v = raw[name].as_f64().unwrap_or_else(|| {
            match name {
                "formant" | "intonation" | "gain" => 1.0,
                "key" | "semitones" | "scale" => 0.0,
                _ => 0.0,
            }
        });
        // whole numbers go out as integers: the engine and the web both write `1`, not `1.0`
        if keep_as_int || (v.fract() == 0.0 && v.abs() < i64::MAX as f64) { json!(v.round() as i64) } else { json!(v) }
    };
    let scale = raw["scale"].as_str().filter(|s| !s.is_empty()).unwrap_or("major");
    json!({
        "semitones": num("semitones", true),
        "formant": num("formant", false),
        "intonation": num("intonation", false),
        "autotune": num("autotune", false),
        "key": num("key", true),
        "scale": scale,
        "reverb": num("reverb", false),
        "gain": num("gain", false),
    })
}

/// `hotkeyList` (lib/changer.js:30): the toggle first, then presets that have a key, then sounds with both a
/// key and a path — sound rows carry the current output/change/volume. The engine takes at most 40.
pub(crate) fn hotkey_list(v: &Value, presets: &Value) -> Value {
    let mut list: Vec<Value> = Vec::new();
    if let Some(key) = v["toggleKey"].as_str().filter(|s| !s.is_empty()) {
        list.push(json!({"key": key, "action": "toggle"}));
    }
    for p in presets.as_array().into_iter().flatten() {
        let name = p["name"].as_str().unwrap_or_default();
        if let Some(key) = v["presetKeys"].get(name).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            list.push(json!({"key": key, "action": "preset", "params": p["params"].clone()}));
        }
    }
    let output = v["output"].as_str().unwrap_or_default();
    for s in v["sounds"].as_array().into_iter().flatten() {
        let (key, path) = (s["key"].as_str().unwrap_or_default(), s["path"].as_str().unwrap_or_default());
        if !key.is_empty() && !path.is_empty() {
            list.push(json!({
                "key": key, "action": "sound", "path": path, "output": output,
                "change": s["change"].as_bool().unwrap_or(false),
                "volume": s["volume"].as_f64().unwrap_or(1.0),
            }));
        }
    }
    Value::Array(list)
}

/// `voiceOptions` (lib/changer.js:20): presets from the second one on ("Giọng thật" is neutral, pointless in
/// a file convert), then the AI voices. Each value is the JSON string the engine takes, `{"params":…}` or
/// `{"ai":…,"params":{}}`; the label is the raw preset name (AI names get the `AI_VOICE` word at draw time).
pub(crate) fn voice_options(info: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in info["presets"].as_array().into_iter().flatten().skip(1) {
        let name = p["name"].as_str().unwrap_or_default().to_string();
        out.push((json!({"params": p["params"].clone()}).to_string(), name));
    }
    for name in info["voices"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        out.push((json!({"ai": name, "params": {}}).to_string(), name.to_string()));
    }
    out
}

/// The state with the fields of one edit (`next`) laid over it; every other field stays as it is in `v`.
pub(crate) fn changer_over(v: &Value, next: &Value) -> Value {
    let mut out = v.clone();
    if let (Value::Object(current), Value::Object(add)) = (&mut out, next) {
        for (key, value) in add {
            current.insert(key.clone(), value.clone());
        }
    }
    out
}

/// `saveChanger`: the whole state plus the hotkeys recomputed from it, so `VoiceEngine.ExecuteAsync` can
/// re-register the shortcuts when the app starts (Changer.cs:79).
pub(crate) fn changer_pref_body(v: &Value, presets: &Value) -> String {
    let mut obj = v.as_object().cloned().unwrap_or_default();
    obj.insert("hotkeys".into(), hotkey_list(v, presets));
    Value::Object(obj).to_string()
}

/// `+(+x).toFixed(2)`: two decimals with the trailing zeros trimmed.
pub(crate) fn fmt2(x: f64) -> String {
    let mut s = format!("{x:.2}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// `[['', DEFAULT(default) | DEFAULT_2], ...list]` — the empty choice means "the engine's own default".
pub(crate) fn device_options(list: &Value, default: &Value, cx: &App) -> Vec<(String, SharedString)> {
    let first = match default.as_str().filter(|s| !s.is_empty()) {
        Some(d) => tx_with(cx, "DEFAULT", &[d]),
        None => tx(cx, "DEFAULT_2"),
    };
    let mut out = vec![(String::new(), first)];
    out.extend(list.as_array().into_iter().flatten().filter_map(Value::as_str).map(|d| (d.to_string(), d.into())));
    out
}

/// (pref field, label code, min, max, step) — the six ranges of `SLIDERS` in ChangerPage.jsx. "Auto-tune" is
/// a literal there; `tx` passes an unknown code through, so it reads the same here.
const SLIDERS: [(&str, &str, f32, f32, f32); 6] = [
    ("semitones", "PITCH_SEMITONES", -12., 12., 1.),
    ("formant", "TIMBRE", 0.6, 1.6, 0.02),
    ("intonation", "INTONATION", 0., 2., 0.05),
    ("autotune", "Auto-tune", 0., 1., 0.05),
    ("reverb", "REVERB", 0., 1., 0.05),
    ("gain", "VOLUME", 0., 2., 0.05),
];
const NOTES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const SCALES: [(&str, &str); 3] = [("major", "MAJOR"), ("minor", "MINOR"), ("chromatic", "ALL_NOTES")];

struct ChangerPage {
    info: Option<Value>,
    info_loading: bool,
    prefs_loaded: bool,
    /// edits whose write failed: kept on screen and sent again with the next save, never dropped by it
    unsaved: Vec<Value>,
    /// edits whose write is queued, oldest first: the stored copy each write brings in keeps them on screen
    queued: Vec<Value>,
    prefs_loading: bool,
    /// the last `/status` reply (always 200, even when the engine says it failed)
    state: Value,
    /// the `vt-changer` preference, defaults applied
    v: Value,
    msg: Option<(bool, String)>,
    open: Option<&'static str>,
    voice_file: Entity<InputState>,
    driver: Entity<InputState>,
    sliders: Vec<Entity<SliderState>>,
    /// which slider the pointer holds: its label follows the live value, and engine sync waits
    dragging: Option<usize>,
    poll_active: bool,
    status_loading: bool,
    last_content: Option<bool>,
    import_busy: bool,
    cable_busy: bool,
    /// paths chosen in the file dialogs, written into their text box on the next frame (`set_value` needs the window)
    picked: Vec<(Entity<InputState>, String)>,
    seen: Option<Instant>,
    visit: u64,
    _subs: Vec<Subscription>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut subs: Vec<Subscription> = Vec::new();
        // the two text boxes are read on button clicks only, so nothing subscribes to them
        let voice_file = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Models\giong.onnx"));
        let driver = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Downloads\VBCABLE_Driver_Pack"));
        let sliders: Vec<Entity<SliderState>> = SLIDERS
            .iter()
            .map(|(_, _, min, max, step)| {
                cx.new(|_| SliderState::new().min(*min).max(*max).step(*step).default_value(0.))
            })
            .collect();
        for (index, state) in sliders.iter().enumerate() {
            subs.push(cx.subscribe(state, move |page: &mut ChangerPage, _, ev: &SliderEvent, cx| match ev {
                SliderEvent::Change(_) => {
                    page.dragging = Some(index);
                    cx.notify();
                }
                SliderEvent::Release(value) => {
                    page.dragging = None;
                    page.slider_released(index, value.start(), cx);
                }
            }));
        }
        ChangerPage {
            info: None,
            info_loading: false,
            prefs_loaded: false,
            unsaved: Vec::new(),
            queued: Vec::new(),
            prefs_loading: false,
            state: json!({}),
            v: parse_changer(""),
            msg: None,
            open: None,
            voice_file,
            driver,
            sliders,
            dragging: None,
            poll_active: false,
            status_loading: false,
            last_content: None,
            import_busy: false,
            cable_busy: false,
            picked: Vec::new(),
            seen: None,
            visit: 0,
            _subs: subs,
        }
    })
    .into()
}

impl ChangerPage {
    // ----------------------------------------------------------------- data

    fn presets(&self) -> Value {
        self.info.as_ref().map(|i| i["presets"].clone()).unwrap_or(json!([]))
    }

    fn shown_params(&self) -> Value {
        // shortcuts change the voice behind the page's back: follow the engine while it runs
        if self.state["running"].as_bool().unwrap_or(false) && self.state["params"].is_object() {
            return clean_params(&self.state["params"]);
        }
        clean_params(&self.v["params"])
    }

    fn load_info(&mut self, cx: &mut Context<Self>) {
        if self.info_loading {
            return;
        }
        self.info_loading = true;
        request(cx, Method::Get, "/api/changer/info", |page, answer, cx| {
            page.info_loading = false;
            match answer {
                Ok(info) => {
                    page.info = Some(info);
                    if page.engine_present() {
                        page.ensure_polling(cx);
                    }
                }
                Err(e) => {
                    // like the web's `engineInfo().catch`: no engine is the story, the message rides along
                    page.info = Some(json!({"missing": true, "message": e}));
                }
            }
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
            }
            Err(e) => {
                page.prefs_loading = false;
                page.msg = Some((false, e));
            }
        });
    }

    fn engine_present(&self) -> bool {
        self.info.as_ref().is_some_and(|i| !i["missing"].as_bool().unwrap_or(false))
    }

    fn ensure_polling(&mut self, cx: &mut Context<Self>) {
        if self.poll_active {
            return;
        }
        self.poll_active = true;
        self.poll_status(cx);
        cx.spawn(async move |this, cx| loop {
            let nap = this.update(cx, |page, _| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.poll_active = false;
                    return None;
                }
                let busy = page.state["running"].as_bool().unwrap_or(false) || page.state["downloadMb"].is_number();
                Some(if busy { Duration::from_millis(300) } else { Duration::from_secs(3) })
            });
            let Ok(Some(sleep_for)) = nap else { break };
            cx.background_executor().timer(sleep_for).await;
            let keep = this.update(cx, |page, cx| {
                if !page.poll_active {
                    return false;
                }
                page.poll_status(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn poll_status(&mut self, cx: &mut Context<Self>) {
        if self.status_loading {
            return;
        }
        self.status_loading = true;
        request(cx, Method::Get, "/api/changer/status", |page, answer, cx| {
            page.status_loading = false;
            if let Ok(state) = answer {
                let was_content = page.last_content;
                page.last_content = state["content"].as_bool();
                // an AI voice just finished downloading: ask the engine what it can do now
                if page.last_content == Some(true) && was_content == Some(false) {
                    page.load_info(cx);
                }
                page.state = state;
            }
        });
    }

    /// `saveChanger` for every edit: state + preference with the hotkeys kept in step.
    fn change(&mut self, next: Value, cx: &mut Context<Self>) {
        self.v = changer_over(&self.v, &next);
        self.save_pref(next, cx);
        cx.notify();
    }

    /// Writes only the fields `next` changed, over `vt-changer` as stored now: the Sound page or the web may have
    /// added a sound or a hotkey since this page read it.
    fn save_pref(&mut self, next: Value, cx: &mut Context<Self>) {
        if !self.prefs_loaded {
            return; // nothing was read yet: a write now would erase every saved sound and hotkey
        }
        self.queued.push(next.clone());
        kit::put_prefs_fresh(
            cx,
            {
                let next = next.clone();
                move |page: &mut Self, prefs, _| {
                    let fresh = parse_changer(prefs["values"][PREF_KEY].as_str().unwrap_or("{}"));
                    let stored = page.unsaved.iter().chain([&next]).fold(fresh, |v, n| changer_over(&v, n));
                    // the writes run in order, so this one is queued[0]; the edits after it stay shown until theirs
                    page.v = page.queued.iter().skip(1).fold(stored.clone(), |v, n| changer_over(&v, n));
                    Some(json!({"values": {PREF_KEY: changer_pref_body(&stored, &page.presets())}}))
                }
            },
            move |page, answer, _| {
                if !page.queued.is_empty() {
                    page.queued.remove(0);
                }
                match answer {
                    Ok(_) => page.unsaved.clear(),
                    Err(e) => {
                        page.unsaved.push(next);
                        page.msg = Some((false, e));
                    }
                }
            },
        );
    }

    fn set_params(&mut self, next: Value, preset: &str, cx: &mut Context<Self>) {
        self.change(json!({"params": clean_params(&next), "preset": preset}), cx);
        let params = self.v["params"].clone();
        request(cx, Method::Post(json!({"params": params})), "/api/changer/params", |page, answer, _| {
            page.msg = answer.err().map(|e| (false, e));
        });
    }

    fn slider_released(&mut self, index: usize, value: f32, cx: &mut Context<Self>) {
        let (field, _, _, _, step) = SLIDERS[index];
        let mut next = self.shown_params();
        let snapped = (value / step).round() * step;
        next[field] = if field == "semitones" { json!(snapped.round() as i64) } else { json!((snapped * 1e6).round() / 1e6) };
        self.set_params(next, "", cx);
    }

    fn start_stop(&mut self, cx: &mut Context<Self>) {
        if self.state["running"].as_bool().unwrap_or(false) {
            request(cx, Method::Post(json!({})), "/api/changer/stop", |page, answer, cx| {
                page.msg = answer.err().map(|e| (false, e));
                page.poll_status(cx);
            });
            return;
        }
        let body = json!({
            "input": self.v["input"],
            "output": self.v["output"],
            "params": self.v["params"],
            "ai": self.v["ai"],
        });
        request(cx, Method::Post(body), "/api/changer/start", |page, answer, cx| {
            page.msg = answer.err().map(|e| (false, e));
            page.poll_status(cx);
        });
    }

    fn import_voice(&mut self, cx: &mut Context<Self>) {
        if self.import_busy {
            return;
        }
        let path = self.voice_file.read(cx).value().trim().to_string();
        if path.is_empty() {
            return;
        }
        self.import_busy = true;
        self.msg = None;
        cx.notify();
        request(cx, Method::Post(json!({"path": path})), "/api/changer/import", |page, answer, cx| {
            page.import_busy = false;
            match answer {
                Ok(reply) => {
                    let name = reply["name"].as_str().unwrap_or_default().to_string();
                    page.msg = Some((true, tx_with(cx, "IMPORTED_VOICE", &[&name]).to_string()));
                    page.picked.push((page.voice_file.clone(), String::new()));
                    page.load_info(cx);
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn download_models(&mut self, cx: &mut Context<Self>) {
        self.msg = None;
        request(cx, Method::Post(json!({})), "/api/changer/download", |page, answer, cx| {
            page.msg = answer.err().map(|e| (false, e));
            page.poll_status(cx);
        });
    }

    fn install_cable(&mut self, cx: &mut Context<Self>) {
        if self.cable_busy {
            return;
        }
        let dir = self.driver.read(cx).value().trim().to_string();
        if dir.is_empty() {
            return;
        }
        self.cable_busy = true;
        self.msg = None;
        cx.notify();
        // the server waits up to 600 s for the driver's own setup window (UAC included); Rust starts nothing
        request(cx, Method::Post(json!({"dir": dir})), "/api/changer/installCable", |page, answer, cx| {
            page.cable_busy = false;
            match answer {
                Ok(_) => page.load_info(cx),
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn pick_file(&mut self, target: Entity<InputState>, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let chosen = match prompt.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = chosen else { return };
            this.update(cx, |page: &mut ChangerPage, cx| {
                page.picked.push((target, path.to_string_lossy().into_owned()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
        let driver = self.driver.clone();
        cx.spawn(async move |this, cx| {
            let chosen = match prompt.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = chosen else { return };
            this.update(cx, |page: &mut ChangerPage, cx| {
                page.picked.push((driver, path.to_string_lossy().into_owned()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn toggle_picker(&mut self, which: &'static str, cx: &mut Context<Self>) {
        self.open = if self.open == Some(which) { None } else { Some(which) };
        cx.notify();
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

    fn message(&self, cx: &App) -> Option<gpui::Div> {
        let theme = cx.theme();
        self.msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(theme.primary)).when(!ok, |d| d.text_color(theme.danger)).child(m))
    }

    /// one chip opening a panel of options; `on` marks the chosen value inside it
    fn picker(
        &self,
        id: &'static str,
        current: SharedString,
        options: &[(String, SharedString)],
        field: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // colours copied out, so building the rows does not hold the theme across the listeners
        let (line, picked, accent) = (cx.theme().border, cx.theme().muted, cx.theme().primary);
        let open = self.open == Some(id);
        let head = div()
            .id(SharedString::from(format!("vm-{id}-head")))
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(line)
            .cursor_pointer()
            .text_sm()
            .when(open, |d| d.bg(picked).text_color(accent))
            .child(current)
            .on_click(cx.listener(move |page, _, _, cx| page.toggle_picker(id, cx)));
        let panel = open.then(|| {
            let mut rows: Vec<AnyElement> = Vec::new();
            for (value, label) in options {
                let chosen = field_value(self, field) == *value;
                let pick = value.clone();
                rows.push(
                    div()
                        .id(SharedString::from(format!("vm-{id}-{value}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(chosen, |d| d.bg(picked).text_color(accent))
                        .child(label.clone())
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.open = None;
                            page.pick(field, pick.clone(), cx);
                        }))
                        .into_any_element(),
                );
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(rows)
        });
        div().flex().flex_col().gap_1().child(head).children(panel).into_any_element()
    }

    fn pick(&mut self, field: &'static str, value: String, cx: &mut Context<Self>) {
        match field {
            "input" | "output" | "ai" => self.change(json!({ field: value }), cx),
            // like the web: a manual parameter change clears the chosen preset name
            "key" => {
                let mut next = self.shown_params();
                next["key"] = json!(value.parse::<i64>().unwrap_or(0));
                self.set_params(next, "", cx);
            }
            "scale" => {
                let mut next = self.shown_params();
                next["scale"] = json!(value);
                self.set_params(next, "", cx);
            }
            _ => {}
        }
    }

    fn devices_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let info = self.info.clone().unwrap_or(json!({}));
        // plain colours copied out: the pickers need `cx` mutably further down the chain
        let (muted, danger, primary) = (cx.theme().muted, cx.theme().danger, cx.theme().primary);
        let running = self.state["running"].as_bool().unwrap_or(false);
        let mic = device_options(&info["inputs"], &info["input"], cx);
        let out = device_options(&info["outputs"], &info["output"], cx);
        let mic_now = label_of(&mic, self.v["input"].as_str().unwrap_or_default());
        let out_now = label_of(&out, self.v["output"].as_str().unwrap_or_default());
        // `min(1, state.level * 3)`: the engine reports 0..~0.33 for a full meter
        let level = (self.state["level"].as_f64().unwrap_or(0.0) * 3.0).clamp(0., 1.) as f32;
        let ai = self.state["ai"].as_str().filter(|s| !s.is_empty());
        let error = self.state["error"].as_str().filter(|s| !s.is_empty());
        let start_label = if running { tx(cx, "STOP") } else { tx(cx, "START_CHANGING_VOICE") };
        let mut body = self
            .card(tx(cx, "DEVICES"), cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(Self::hint(tx(cx, "YOUR_MICROPHONE"), cx))
                            .child(self.picker("mic", mic_now, &mic, "input", cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(Self::hint(tx(cx, "OUTPUT"), cx))
                            .child(self.picker("out", out_now, &out, "output", cx)),
                    ),
            )
            .child(
                Button::new("vm-start")
                    .when(!running, |b| b.primary())
                    .label(start_label)
                    .on_click(cx.listener(|page, _, _, cx| page.start_stop(cx))),
            );
        if running {
            body = body.child(
                div()
                    .h(px(6.))
                    .w_full()
                    .rounded_full()
                    .bg(muted)
                    .child(div().h_full().rounded_full().bg(primary).w(relative(level))),
            );
        }
        body = body
            .children(ai.map(|a| Self::hint(said(cx, a), cx)))
            .children(error.map(|e| div().text_sm().text_color(danger).child(said(cx, e))))
            .children(self.message(cx));
        body.into_any_element()
    }

    fn presets_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let (line, picked, accent, muted) = (cx.theme().border, cx.theme().muted, cx.theme().primary, cx.theme().muted_foreground);
        let params = self.shown_params();
        let chosen = self.v["preset"].as_str().unwrap_or_default().to_string();
        let preset_chips: Vec<AnyElement> = self
            .presets()
            .as_array()
            .into_iter()
            .flatten()
            .cloned()
            .map(|p| {
                let name = p["name"].as_str().unwrap_or_default().to_string();
                let on = chosen == name;
                let params = p["params"].clone();
                div()
                    .id(SharedString::from(format!("vm-preset-{name}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .text_sm()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(name.clone())
                    .on_click(cx.listener(move |page, _, _, cx| {
                        let mut next = clean_params(&params);
                        next["gain"] = page.shown_params()["gain"].clone();
                        page.set_params(next, &name, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let mut slider_rows: Vec<AnyElement> = Vec::new();
        for (index, (field, code, _, _, _)) in SLIDERS.iter().enumerate() {
            let shown = match self.dragging {
                Some(i) if i == index => self.sliders[index].read(cx).value().start() as f64,
                _ => params[field].as_f64().unwrap_or(0.0),
            };
            let label: SharedString = format!("{}: {}", tx(cx, code), fmt2(shown)).into();
            slider_rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(muted).child(label))
                    .child(div().flex().h(px(26.)).items_center().child(Slider::new(&self.sliders[index]).accessibility_label(tx(cx, code)).w_full()))
                    .into_any_element(),
            );
        }
        let note_options: Vec<(String, SharedString)> =
            NOTES.iter().enumerate().map(|(i, n)| (i.to_string(), (*n).into())).collect();
        let note_now: SharedString = NOTES
            .get(params["key"].as_i64().unwrap_or(0).rem_euclid(12) as usize)
            .copied()
            .unwrap_or("C")
            .into();
        let scale_options: Vec<(String, SharedString)> = SCALES.iter().map(|(id, code)| (id.to_string(), tx(cx, code))).collect();
        let scale_now = label_of(&scale_options, params["scale"].as_str().unwrap_or("major"));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                self.card(tx(cx, "VOICE_PRESETS"), cx)
                    .child(div().flex().flex_wrap().gap_2().children(preset_chips))
                    .child(div().flex().flex_wrap().gap_x_6().gap_y_2().children(slider_rows))
                    .child(div().flex().flex_wrap().gap_4().child(
                        div().flex().flex_col().gap_1().child(Self::hint(tx(cx, "KEY_AUTO_TUNE"), cx)).child(self.picker("note", note_now, &note_options, "key", cx)),
                    ).child(
                        div().flex().flex_col().gap_1().child(Self::hint(tx(cx, "SCALE"), cx)).child(self.picker("scale", scale_now, &scale_options, "scale", cx)),
                    ))
                    .child(Button::new("vm-neutral").label(tx(cx, "BACK_TO_MY_OWN_VOICE")).on_click(cx.listener(|page, _, _, cx| page.set_params(neutral_params(), "", cx)))),
            )
            .into_any_element()
    }

    fn ai_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let info = self.info.clone().unwrap_or(json!({}));
        let danger = cx.theme().danger;
        let content = info["content"].as_bool().unwrap_or(false);
        let downloading = self.state["downloadMb"].as_f64();
        let download_error = self.state["downloadError"].as_str().filter(|s| !s.is_empty());
        let ai_options: Vec<(String, SharedString)> = std::iter::once((String::new(), tx(cx, "NONE")))
            .chain(
                info["voices"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|n| (n.to_string(), SharedString::from(n.to_string()))),
            )
            .collect();
        let ai_now = label_of(&ai_options, self.v["ai"].as_str().unwrap_or_default());
        let import_ok = !self.voice_file.read(cx).value().trim().is_empty() && !self.import_busy;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                self.card(tx(cx, "AI_VOICE_RVC_V2"), cx)
                    .when(!content, |d| {
                        d.child(Self::hint(tx(cx, "BASE_MODELS_NEEDED_ONCE_378_MB"), cx))
                            .child(
                                Button::new("vm-download")
                                    .label(tx(cx, "DOWNLOAD_BASE_MODELS"))
                                    .disabled(downloading.is_some())
                                    .on_click(cx.listener(|page, _, _, cx| page.download_models(cx))),
                            )
                            .children(downloading.map(|mb| Self::hint(tx_with(cx, "DOWNLOADED_MB", &[&fmt2(mb)]), cx)))
                            .children(download_error.map(|e| div().text_sm().text_color(danger).child(said(cx, e))))
                    })
                    .child(div().flex().flex_col().gap_1().child(Self::hint(tx(cx, "USE_AN_AI_VOICE"), cx)).child(self.picker("ai", ai_now, &ai_options, "ai", cx)))
                    .child(Self::hint(tx(cx, "IMPORT_ONNX_VOICE"), cx))
                    .child(div().max_w(px(420.)).child(Input::new(&self.voice_file).small().w_full()))
                    .child(
                        div().flex().flex_wrap().gap_2().child(
                            Button::new("vm-pick-onnx").label(tx(cx, "CHOOSE")).on_click(cx.listener(|page, _, _, cx| {
                                let target = page.voice_file.clone();
                                page.pick_file(target, cx);
                            })),
                        ).child(
                            Button::new("vm-import")
                                .label(tx(cx, "IMPORT_VOICE"))
                                .disabled(!import_ok)
                                .on_click(cx.listener(|page, _, _, cx| page.import_voice(cx))),
                        ),
                    )
                    .child(Self::hint(tx(cx, "LATENCY_ABOUT_1_SECOND_IMPORT_ONLY"), cx))
                    .children(self.message(cx)),
            )
            .into_any_element()
    }

    fn cable_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let info = self.info.clone().unwrap_or(json!({}));
        let virtual_mic = info["virtualMic"].as_bool().unwrap_or(false);
        let dir_ok = !self.driver.read(cx).value().trim().is_empty() && !self.cable_busy;
        let install_label = if self.cable_busy { tx(cx, "DOWNLOADING") } else { tx(cx, "INSTALL_VIRTUAL_MICROPHONE") };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                self.card(tx(cx, "VIRTUAL_MICROPHONE"), cx)
                    .child(if virtual_mic {
                        Self::hint(tx(cx, "VIRTUAL_MICROPHONE_INSTALLED_SET_OUTPUT_HERE"), cx).into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(Self::hint(tx(cx, "OTHERS_HEAR_CHANGED_VOICE_INSTALL_VB"), cx))
                            .child(div().max_w(px(420.)).child(Input::new(&self.driver).small().w_full()))
                            .child(
                                div().flex().flex_wrap().gap_2().child(
                                    Button::new("vm-pick-dir").label(tx(cx, "CHOOSE")).on_click(cx.listener(|page, _, _, cx| page.pick_folder(cx))),
                                ).child(
                                    Button::new("vm-cable")
                                        .label(install_label)
                                        .disabled(!dir_ok)
                                        .on_click(cx.listener(|page, _, _, cx| page.install_cable(cx))),
                                ),
                            )
                            .into_any_element()
                    })
                    .child(
                        Button::new("vm-rescan").label(tx(cx, "RESCAN_DEVICES")).disabled(self.info_loading).on_click(cx.listener(|page, _, _, cx| page.load_info(cx))),
                    ),
            )
            .into_any_element()
    }

    /// Frames carry the window, so file-dialog answers land here; and while no drag is live the thumbs follow
    /// the shown params (the engine's while it runs — shortcuts change the voice behind the page's back).
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (target, want) in self.picked.drain(..) {
            target.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        if !self.prefs_loaded || self.dragging.is_some() {
            return;
        }
        let params = self.shown_params();
        for (index, (field, _, _, _, _)) in SLIDERS.iter().enumerate() {
            let want = params[field].as_f64().unwrap_or(0.0) as f32;
            if (self.sliders[index].read(cx).value().start() - want).abs() > 0.0001 {
                self.sliders[index].update(cx, |s, cx| s.set_value(want, window, cx));
            }
        }
    }
}

fn field_value(page: &ChangerPage, field: &str) -> String {
    match field {
        "key" => page.shown_params()["key"].as_i64().unwrap_or(0).to_string(),
        "scale" => page.shown_params()["scale"].as_str().unwrap_or("major").to_string(),
        other => page.v[other].as_str().unwrap_or_default().to_string(),
    }
}

fn label_of(options: &[(String, SharedString)], value: &str) -> SharedString {
    options.iter().find(|(v, _)| v == value).map(|(_, l)| l.clone()).unwrap_or_else(|| SharedString::from(value.to_string()))
}

impl Render for ChangerPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // the visit counts too: the sound page saves the same preference, and a return inside HIDDEN must still re-read it
        let back = kit::shown_again(&mut self.visit, cx) || self.seen.is_none_or(|t| t.elapsed() > HIDDEN);
        self.seen = Some(Instant::now());
        if back || self.info.is_none() {
            self.load_info(cx);
            self.load_prefs(cx);
        }
        let theme = cx.theme();
        if self.info.is_none() {
            return div()
                .flex()
                .flex_col()
                .gap_4()
                .child(self.card(tx(cx, "VOICE_CHANGER"), cx).child(Self::hint(tx(cx, "DOWNLOADING"), cx)))
                .into_any_element();
        }
        if !self.engine_present() {
            let message = self.info.as_ref().and_then(|i| i["message"].as_str()).map(str::to_string);
            return div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    self.card(tx(cx, "VOICE_CHANGER"), cx)
                        .child(Self::hint(tx(cx, "VOICE_CHANGER_NOT_INSTALLED_SETTINGS_CHECK"), cx))
                        .children(message.map(|m| div().text_sm().text_color(theme.danger).child(m))),
                )
                .into_any_element();
        }
        self.ensure_polling(cx);
        self.sync_inputs(window, cx);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.devices_card(cx))
            .child(self.presets_card(cx))
            .child(self.ai_card(cx))
            .child(self.cable_card(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_goes_over_the_stored_state_not_the_page_copy() {
        // the Sound page added a sound and a toggle key after this page read the preference
        let stored = parse_changer(r#"{"preset":"Robot","sounds":[{"path":"a.wav","key":"F1"}],"toggleKey":"F9"}"#);
        let v = changer_over(&stored, &json!({"output": "CABLE Input"}));
        assert_eq!((&v["output"], &v["preset"], &v["toggleKey"]), (&json!("CABLE Input"), &json!("Robot"), &json!("F9")));
        assert_eq!(v["sounds"][0]["path"], "a.wav");
        let body: Value = serde_json::from_str(&changer_pref_body(&v, &json!([]))).unwrap();
        assert_eq!(body["hotkeys"].as_array().map(Vec::len), Some(2), "the toggle and the sound keep their shortcuts");
    }

    fn info() -> Value {
        json!({
            "inputs": ["Microphone (Realtek)"], "outputs": ["Loa (Realtek)", "CABLE Input"],
            "input": "Microphone (Realtek)", "output": "Loa (Realtek)", "virtualMic": true,
            "presets": [
                {"name": "Giọng thật", "params": neutral_params()},
                {"name": "Con gái", "params": {}}
            ],
            "voices": ["melo"], "content": true
        })
    }

    #[test]
    fn the_hotkey_list_matches_the_web_builder() {
        let v = json!({
            "output": "CABLE Input",
            "toggleKey": "Ctrl+Alt+0",
            "presetKeys": {"Giọng thật": "F9", "Con gái": ""},
            "sounds": [
                {"path": "C:\\Sounds\\a.mp3", "key": "Ctrl+Alt+1", "change": true, "volume": 0.5},
                {"path": "C:\\Sounds\\b.mp3", "key": "", "change": false, "volume": 1},
                {"path": "", "key": "F7", "change": false, "volume": 1}
            ]
        });
        let list = hotkey_list(&v, &info()["presets"]);
        let arr = list.as_array().unwrap();
        assert_eq!(arr.len(), 3, "toggle, the keyed preset, the keyed sound only");
        assert_eq!(arr[0], json!({"key": "Ctrl+Alt+0", "action": "toggle"}));
        assert_eq!(arr[1]["action"], "preset");
        assert_eq!(arr[1]["key"], "F9");
        assert_eq!(arr[2]["action"], "sound");
        assert_eq!(arr[2]["path"], "C:\\Sounds\\a.mp3");
        assert_eq!(arr[2]["output"], "CABLE Input", "the sound row carries the current output");
        assert_eq!(arr[2]["change"], json!(true));
        assert_eq!(arr[2]["volume"], json!(0.5));
        let empty = hotkey_list(&parse_changer(""), &Value::Array(vec![]));
        assert_eq!(empty, json!([]));
    }

    #[test]
    fn voice_options_skip_the_neutral_preset_and_build_engine_json() {
        let options = voice_options(&info());
        assert_eq!(options.len(), 2, "Giọng thật is dropped, the other preset and the AI voice stay");
        assert_eq!(options[0], ("{\"params\":{}}".to_string(), "Con gái".to_string()));
        assert_eq!(options[1].0, "{\"ai\":\"melo\",\"params\":{}}");
        assert_eq!(options[1].1, "melo");
        assert_eq!(voice_options(&json!({"missing": true})), Vec::new());
    }

    #[test]
    fn the_preference_round_trips_hotkeys_and_sound_fields() {
        let saved = json!({
            "input": "Mic A", "output": "CABLE Input",
            "params": {"semitones": 3, "formant": 1.2, "intonation": 1, "autotune": 0, "key": 5, "scale": "minor", "reverb": 0.3, "gain": 0.8},
            "preset": "Con gái", "ai": "melo",
            "sounds": [{"path": "C:\\s.mp3", "key": "Ctrl+Alt+1", "change": true, "volume": 0.5}],
            "presetKeys": {}, "toggleKey": "F8", "hotkeys": [{"key": "old", "action": "toggle"}]
        });
        let v = parse_changer(&saved.to_string());
        assert_eq!(v["input"], "Mic A");
        assert_eq!(v["params"]["semitones"], 3);
        let body = changer_pref_body(&v, &info()["presets"]);
        let back = parse_changer(&body);
        assert_eq!(back["sounds"][0]["volume"], 0.5, "the per-sound volume survives");
        assert_eq!(back["sounds"][0]["key"], "Ctrl+Alt+1");
        assert_eq!(back["hotkeys"].as_array().unwrap().len(), 2, "recomputed: toggle + sound, not the old one");
        assert_eq!(back["hotkeys"][0], json!({"key": "F8", "action": "toggle"}));
        // an unreadable preference falls back to the defaults, like the web's try/catch
        assert_eq!(parse_changer("not json")["params"], neutral_params());
        assert_eq!(parse_changer("")["sounds"], json!([]));
    }

    #[test]
    fn clean_params_fills_old_or_mixed_saves() {
        let p = clean_params(&json!({"semitones": "2", "formant": 1.4, "key": 3.7, "scale": "chromatic"}));
        assert_eq!(p["semitones"], 0, "a string is not a number: the default stands");
        assert_eq!(p["formant"], 1.4);
        assert_eq!(p["key"], 4, "the key rounds to a note index");
        assert_eq!(p["scale"], "chromatic");
        assert_eq!(p["gain"], 1);
        assert_eq!(clean_params(&Value::Null), neutral_params());
    }

    #[test]
    fn slider_labels_trim_like_tofixed_and_plus() {
        assert_eq!(fmt2(1.0), "1");
        assert_eq!(fmt2(1.15), "1.15");
        assert_eq!(fmt2(-0.004), "0");
        assert_eq!(fmt2(12.0), "12");
        assert_eq!(fmt2(0.6666), "0.67");
    }
}
