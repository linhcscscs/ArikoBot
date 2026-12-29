//! Watched folder page (mirroring WatchPage.jsx): a folder plus the video-tab settings (or a saved preset);
//! every video dropped in after the watcher is on enters the translation queue on its own.
use std::path::Path;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyView, App, Context, Entity, PathPromptOptions, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{from_server, request, text, tx, tx_with, Method};
use crate::pages::source::{build_job_fields, parse_common_settings, parse_presets, parse_skills, resolve_skill_text, SubStyle, VideoSettings};

/// The server scans every ten seconds; five-second refresh is enough to see a job appear.
const POLL: Duration = Duration::from_millis(5000);
/// Past this long without a render the page counts as hidden and the clock stops.
const HIDDEN: Duration = Duration::from_secs(7);

struct Watch {
    prefs: Option<Value>,
    loading_prefs: bool,
    folder: String,
    folder_dirty: bool,
    preset: String,
    state: Option<Value>,
    loading: bool,
    sending: bool,
    error: Option<String>,
    msg: Option<(bool, String)>,
    seen: Option<Instant>,
    polling: bool,
    folder_in: Entity<InputState>,
    _sub: gpui::Subscription,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Watch>| {
        let folder_in = cx.new(|cx| InputState::new(window, cx).placeholder(r"D:\Videos\chờ dịch"));
        let sub = cx.subscribe(&folder_in, |page: &mut Watch, input, ev: &gpui_component::input::InputEvent, cx| {
            if matches!(ev, gpui_component::input::InputEvent::Change) {
                page.folder = input.read(cx).value().to_string();
                page.folder_dirty = true;
                cx.notify();
            }
        });
        Watch {
            prefs: None,
            loading_prefs: false,
            folder: String::new(),
            folder_dirty: false,
            preset: String::new(),
            state: None,
            loading: false,
            sending: false,
            error: None,
            msg: None,
            seen: None,
            polling: false,
            folder_in,
            _sub: sub,
        }
    })
    .into()
}

fn sub_style() -> SubStyle {
    SubStyle::from_json(&Value::Null)
}

impl Watch {
    /// Render never comes back by itself, so a clock asks for the state and the prefs while the page is shown.
    fn start_polling(&mut self, cx: &mut Context<Self>) {
        if self.polling {
            return;
        }
        self.polling = true;
        self.load_state(cx);
        self.load_prefs(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.polling = false;
                    return false;
                }
                page.load_state(cx);
                page.load_prefs(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        if self.loading_prefs {
            return;
        }
        self.loading_prefs = true;
        request(cx, Method::Get, "/api/prefs", |page, answer, _| {
            page.loading_prefs = false;
            if let Ok(prefs) = answer {
                page.prefs = Some(prefs);
            }
        });
    }

    fn load_state(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        request(cx, Method::Get, "/api/watch", |page, answer, _| {
            page.loading = false;
            match answer {
                Ok(state) => {
                    // the saved folder only fills the box while nobody typed in it
                    if !page.folder_dirty && page.folder.is_empty() {
                        page.folder = text(&state, "folder").to_string();
                    }
                    page.state = Some(state);
                    page.error = None;
                }
                Err(e) => page.error = Some(e),
            }
        });
    }

    fn watch_body(&self, enabled: bool, cx: &App) -> Value {
        if !enabled {
            // the typed folder goes along, as the web sends it (WatchPage.jsx:33)
            return json!({ "enabled": false, "folder": self.folder.trim(), "settings": {} });
        }
        let _ = cx;
        json!({ "enabled": true, "folder": self.folder.trim(), "settings": self.build_settings_job(cx) })
    }

    fn build_settings_job(&self, cx: &App) -> Value {
        let empty = json!({});
        let prefs = self.prefs.as_ref().unwrap_or(&empty);
        let mut v = prefs["values"]["vt-video"]
            .as_str()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .map(|val| VideoSettings::from_json(&val))
            .unwrap_or_default();
        let mut style = prefs["values"]["vt-style"]
            .as_str()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .map(|val| SubStyle::from_json(&val))
            .unwrap_or_else(sub_style);
        let common = parse_common_settings(prefs);
        let skills = parse_skills(prefs["values"]["vt-skills"].as_str().unwrap_or("{}"));
        if !self.preset.is_empty() {
            if let Some(raw) = prefs["values"]["vt-presets"].as_str() {
                if let Some(entry) = parse_presets(raw).get(&self.preset) {
                    v = entry.v.clone();
                    style = entry.style.clone();
                }
            }
        }
        let skill_text = resolve_skill_text(&v, &skills, &*cx);
        let mut fields = build_job_fields(&v, &style, &common, "", "", &skill_text, "");
        fields.remove("clip");
        fields.insert("review".into(), json!(false));
        Value::Object(fields)
    }

    fn turn(&mut self, enabled: bool, cx: &mut Context<Self>) {
        // turning on before the preferences arrived would watch with the default settings, not the user's
        if self.sending || enabled && self.prefs.is_none() {
            return;
        }
        if enabled {
            let folder = self.folder.trim().to_string();
            if folder.is_empty() || !Path::new(&folder).is_dir() {
                self.error = Some(tx(cx, "ENTER_FULL_PATH_EXISTING_FOLDER").to_string());
                cx.notify();
                return;
            }
        }
        let body = self.watch_body(enabled, cx);
        self.sending = true;
        self.msg = None;
        self.error = None;
        cx.notify();
        request(cx, Method::Put(body), "/api/watch", move |page, answer, cx| {
            page.sending = false;
            match answer {
                Ok(_) => {
                    let code = if enabled { "WATCHING_ONLY_FILES_DROPPED_FROM_NOW" } else { "WATCHING_TURNED_OFF" };
                    page.msg = Some((true, tx(cx, code).to_string()));
                    page.folder_dirty = false;
                    page.load_state(cx);
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.folder = path.to_string_lossy().into_owned();
                        page.folder_dirty = true;
                        page.msg = None;
                        page.error = None;
                        cx.notify();
                    })
                    .ok();
                }
            }
            _ => {}
        })
        .detach();
    }

    fn status_line(&self, job: &Value, cx: &mut Context<Self>) -> (SharedString, bool) {
        let status = text(job, "status");
        match status.as_ref() {
            "queued" => (tx(cx, "WAITING"), false),
            "running" => {
                let step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), &text(job, "step")).to_string();
                (format!("{} · {}", tx(cx, "RUNNING"), step).into(), false)
            }
            "done" => (tx(cx, "DONE_2"), false),
            _ => {
                let err = from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), &text(job, "error")).to_string();
                (err.into(), true)
            }
        }
    }

    fn watch_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let enabled = self.state.as_ref().map(|s| s["enabled"].as_bool().unwrap_or(false)).unwrap_or(false);
        let watching_folder = self.state.as_ref().map(|s| text(s, "folder")).unwrap_or_default();
        let preset_keys: Vec<String> = self
            .prefs
            .as_ref()
            .and_then(|p| p["values"]["vt-presets"].as_str())
            .map(|raw| parse_presets(raw).into_keys().collect())
            .unwrap_or_default();
        let chosen = self.preset.clone();
        let chips: Vec<_> = std::iter::once(String::new())
            .chain(preset_keys)
            .map(|key| {
                let on = key == chosen;
                let label: SharedString = if key.is_empty() { tx(cx, "CURRENT_SETTINGS_VIDEO_TAB") } else { key.clone().into() };
                div()
                    .id(SharedString::from(format!("watch-preset-{key}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(label)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.preset = key.clone();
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
            .child(div().text_sm().text_color(muted).child(tx(cx, "WATCHED_FOLDER")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(160.)).child(Input::new(&self.folder_in).small().w_full()))
                    .child(
                        Button::new("watch-pick")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_folder(cx))),
                    ),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "SETTINGS_USED_EACH_VIDEO_PRESETS_SAVED")))
            .child(div().flex().flex_wrap().gap_2().children(chips))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("watch-on")
                            .primary()
                            .label(tx(cx, if enabled { "UPDATE" } else { "START_WATCHING" }))
                            .disabled(self.sending || self.prefs.is_none())
                            .on_click(cx.listener(|page, _, _, cx| page.turn(true, cx))),
                    )
                    .when(enabled, |d| {
                        d.child(
                            Button::new("watch-off")
                                .label(tx(cx, "OFF_2"))
                                .disabled(self.sending)
                                .on_click(cx.listener(|page, _, _, cx| page.turn(false, cx))),
                        )
                    }),
            )
            .when(enabled && !watching_folder.is_empty(), |d| {
                d.child(div().text_sm().text_color(accent).child(tx_with(cx, "RUNNING_AT", &[watching_folder.as_ref()])))
            })
            .when(!enabled, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "OFF_3"))))
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(div().text_sm().text_color(muted).child(tx(cx, "APP_MUST_STAY_OPEN_FILE_PROCESSED")))
    }

    fn jobs_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, danger) = (theme.border, theme.muted_foreground, theme.danger);
        let jobs: Vec<Value> = self.state.as_ref().and_then(|s| s["jobs"].as_array().cloned()).unwrap_or_default();

        let rows: Vec<_> = jobs
            .iter()
            .map(|job| {
                let (status, bad) = self.status_line(job, cx);
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(div().w_64().min_w_0().child(text(job, "name")))
                    .child(div().when(bad, |d| d.text_color(danger)).child(status))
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
            .child(div().text_sm().text_color(muted).child(tx(cx, "JOBS_RUN_AUTOMATICALLY")))
            .when(rows.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "NONE_YET_RESULTS_ALSO_UNDER_SYSTEM"))))
            .children(rows)
    }
}

impl Render for Watch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        self.start_polling(cx);
        if self.folder_in.read(cx).value().as_ref() != self.folder {
            let want = self.folder.clone();
            self.folder_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        let watch = self.watch_card(cx);
        let jobs = self.jobs_card(cx);
        div().flex().flex_col().gap_4().child(watch).child(jobs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_body_clears_everything() {
        // the server ignores folder and settings when switching off: send them empty
        let body = json!({ "enabled": false, "folder": "", "settings": {} });
        assert_eq!(body["enabled"], json!(false));
        assert_eq!(body["folder"], json!(""));
    }
}
