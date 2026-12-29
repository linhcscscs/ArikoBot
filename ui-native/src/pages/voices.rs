//! Voice library (mirroring LibraryPage.jsx): list installed and downloadable Piper voices, preview samples,
//! download from the catalog, and delete installed voices after asking.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, AnyView, App, Context, PromptLevel, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    ActiveTheme,
};
use serde_json::{json, Value};

use crate::kit::{encode, request, request_bytes, said, text, tx, tx_with, Method};
use crate::media::{self, Sound, Tracker};

#[derive(Clone, Debug, PartialEq)]
struct InstalledVoice {
    name: String,
    label: String,
    note: String,
    size_mb: f64,
    has_config: bool,
    needs_info: bool,
    busy: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct CatalogVoice {
    key: String,
    name: String,
    lang: String,
    region: String,
    lang_name: String,
    lang_native: String,
    quality: String,
    speakers: u32,
    size_mb: f64,
    installed: bool,
}

const QUALITIES: &[&str] = &["", "x_low", "low", "medium", "high"];
const HIDDEN: Duration = Duration::from_secs(7);
const HIDDEN_PREVIEW: Duration = Duration::from_secs(1);

struct VoicesPage {
    installed: Vec<InstalledVoice>,
    loading_installed: bool,
    installed_error: Option<String>,

    catalog: Option<Vec<CatalogVoice>>,
    loading_catalog: bool,
    catalog_error: Option<String>,
    lang_filter: String,
    quality_filter: String,
    lang_picker_open: bool,

    preview_key: Option<String>,
    preview_loading: bool,
    preview_sound: Option<Sound>,
    preview_token: u64,
    preview_cancel: Arc<AtomicBool>,
    preview_error: Option<String>,
    media_ops: Tracker,

    deleting: HashSet<String>,
    downloading: HashMap<String, u32>,
    downloading_polling: HashSet<String>,
    action_error: Option<String>,

    poll_active: bool,
    /// When the page was last drawn: a page the menu has left is not drawn, and then its timers and preview stop.
    seen: Option<Instant>,
}

pub fn new(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<VoicesPage>| {
        cx.on_app_quit(|page: &mut VoicesPage, cx| {
            page.stop_preview(cx);
            let ops = page.media_ops.clone();
            cx.background_spawn(async move {
                ops.wait(Duration::from_secs(2));
            })
        })
        .detach();
        VoicesPage {
            installed: Vec::new(),
            loading_installed: false,
            installed_error: None,

            catalog: None,
            loading_catalog: false,
            catalog_error: None,
            lang_filter: "vi".into(),
            quality_filter: String::new(),
            lang_picker_open: false,

            preview_key: None,
            preview_loading: false,
            preview_sound: None,
            preview_token: 0,
            preview_cancel: Arc::new(AtomicBool::new(false)),
            preview_error: None,
            media_ops: Tracker::default(),

            deleting: HashSet::new(),
            downloading: HashMap::new(),
            downloading_polling: HashSet::new(),
            action_error: None,

            poll_active: false,
            seen: None,
        }
    })
    .into()
}

fn installed_voice_path(name: &str) -> String {
    format!("/api/library/installed/{}", encode(name))
}

fn installed_sample_path(name: &str) -> String {
    format!("/api/library/installed/{}/sample", encode(name))
}

fn catalog_sample_path(key: &str) -> String {
    format!("/api/library/sample/{}", encode(key))
}

fn download_voice_path(key: &str) -> String {
    format!("/api/library/download/{}", encode(key))
}

fn parse_installed(value: &Value) -> Vec<InstalledVoice> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let name = v["name"].as_str().filter(|s| !s.is_empty())?.to_string();
            Some(InstalledVoice {
                name,
                label: v["label"].as_str().unwrap_or_default().to_string(),
                note: v["note"].as_str().unwrap_or_default().to_string(),
                size_mb: v["sizeMb"].as_f64().unwrap_or(0.0),
                has_config: v["hasConfig"].as_bool().unwrap_or(true),
                needs_info: v["needsInfo"].as_bool().unwrap_or(false),
                busy: v["busy"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

fn parse_catalog(value: &Value) -> Option<Vec<CatalogVoice>> {
    let arr = value.as_array()?;
    Some(
        arr.iter()
            .filter_map(|v| {
                let key = v["key"].as_str().filter(|s| !s.is_empty())?.to_string();
                Some(CatalogVoice {
                    key,
                    name: v["name"].as_str().unwrap_or_default().to_string(),
                    lang: v["lang"].as_str().unwrap_or_default().to_string(),
                    region: v["region"].as_str().unwrap_or_default().to_string(),
                    lang_name: v["langName"].as_str().unwrap_or_default().to_string(),
                    lang_native: v["langNative"].as_str().unwrap_or_default().to_string(),
                    quality: v["quality"].as_str().unwrap_or_default().to_string(),
                    speakers: v["speakers"].as_u64().unwrap_or(1) as u32,
                    size_mb: v["sizeMb"].as_f64().unwrap_or(0.0),
                    installed: v["installed"].as_bool().unwrap_or(false),
                })
            })
            .collect(),
    )
}

fn sync_catalog_installed(catalog: &mut [CatalogVoice], installed: &[InstalledVoice]) {
    let names: HashSet<&str> = installed.iter().map(|v| v.name.as_str()).collect();
    for item in catalog.iter_mut() {
        item.installed = names.contains(item.key.as_str());
    }
}

fn catalog_languages(catalog: &[CatalogVoice]) -> Vec<(String, String)> {
    let mut by_code = BTreeMap::<String, String>::new();
    for v in catalog {
        if !v.lang.is_empty() && !by_code.contains_key(&v.lang) {
            let label = if v.lang_native.is_empty() || v.lang_native == v.lang_name {
                v.lang_name.clone()
            } else {
                format!("{} · {}", v.lang_name, v.lang_native)
            };
            by_code.insert(v.lang.clone(), label);
        }
    }
    let mut list: Vec<_> = by_code.into_iter().collect();
    list.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then_with(|| a.0.cmp(&b.0)));
    list
}

fn filter_catalog<'a>(catalog: &'a [CatalogVoice], lang: &str, quality: &str) -> Vec<&'a CatalogVoice> {
    catalog
        .iter()
        .filter(|v| (lang.is_empty() || v.lang == lang) && (quality.is_empty() || v.quality == quality))
        .collect()
}

fn format_size_mb(size_mb: f64) -> String {
    if !size_mb.is_finite() || size_mb <= 0.0 {
        return "0 MB".into();
    }
    if (size_mb - size_mb.round()).abs() < 1e-6 {
        format!("{} MB", size_mb.round() as u64)
    } else {
        format!("{size_mb:.1} MB")
    }
}

pub(super) fn is_generic_not_found(status: Option<u16>, msg: &str) -> bool {
    status == Some(404)
        && (msg.trim().is_empty() || msg.trim().eq_ignore_ascii_case("not found") || msg.trim().eq_ignore_ascii_case("404 not found"))
}

fn quality_label(quality: &str, cx: &App) -> SharedString {
    match quality {
        "" => tx(cx, "ALL"),
        "medium" => tx(cx, "MEDIUM"),
        other => other.to_string().into(),
    }
}

impl VoicesPage {
    fn start_polling(&mut self, cx: &mut Context<Self>) {
        if self.poll_active {
            return;
        }
        self.poll_active = true;
        self.load_installed(cx);
        if self.catalog.is_none() {
            self.load_catalog(cx);
        }
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.poll_active = false;
                    return false;
                }
                page.load_installed(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn load_installed(&mut self, cx: &mut Context<Self>) {
        if self.loading_installed {
            return;
        }
        self.loading_installed = true;
        request(cx, Method::Get, "/api/library/installed", |page, answer, _| {
            page.loading_installed = false;
            match answer {
                Ok(val) => {
                    page.installed = parse_installed(&val);
                    page.installed_error = None;
                    if let Some(cat) = page.catalog.as_mut() {
                        sync_catalog_installed(cat, &page.installed);
                    }
                }
                Err(e) => page.installed_error = Some(e),
            }
        });
    }

    fn load_catalog(&mut self, cx: &mut Context<Self>) {
        if self.loading_catalog {
            return;
        }
        self.loading_catalog = true;
        self.catalog_error = None;
        cx.notify();
        request(cx, Method::Get, "/api/library/catalog", |page, answer, _| {
            page.loading_catalog = false;
            match answer {
                Ok(val) => {
                    if let Some(mut list) = parse_catalog(&val) {
                        if !page.installed.is_empty() {
                            sync_catalog_installed(&mut list, &page.installed);
                        }
                        page.catalog = Some(list);
                        page.catalog_error = None;
                    }
                }
                Err(e) => page.catalog_error = Some(e),
            }
        });
    }

    fn drop_sound_in_background(&self, sound: Sound, cx: &mut Context<Self>) {
        let guard = self.media_ops.start();
        cx.background_spawn(async move {
            let _guard = guard;
            drop(sound);
        })
        .detach();
    }

    fn stop_preview(&mut self, cx: &mut Context<Self>) {
        self.preview_token = self.preview_token.wrapping_add(1);
        self.preview_cancel.store(true, Relaxed);
        self.preview_loading = false;
        self.preview_key = None;
        if let Some(sound) = self.preview_sound.take() {
            self.drop_sound_in_background(sound, cx);
        }
        cx.notify();
    }

    fn toggle_preview(&mut self, key: String, path: String, cx: &mut Context<Self>) {
        if self.preview_key.as_deref() == Some(key.as_str()) {
            self.preview_error = None;
            self.stop_preview(cx);
            return;
        }
        self.stop_preview(cx);
        self.seen = Some(Instant::now());
        self.preview_key = Some(key);
        self.preview_loading = true;
        self.preview_error = None;
        let token = self.preview_token;
        let cancel = Arc::new(AtomicBool::new(false));
        self.preview_cancel = cancel.clone();
        self.watch_preview(token, cx);
        cx.notify();

        request_bytes(cx, path, move |page, answer, cx| {
            if page.preview_token != token {
                return;
            }
            let bytes = match answer {
                Ok(b) => b,
                Err((status, msg)) => {
                    page.preview_token = page.preview_token.wrapping_add(1);
                    page.preview_loading = false;
                    page.preview_key = None;
                    page.preview_error = Some(if is_generic_not_found(status, &msg) {
                        tx(cx, "THIS_VOICE_HAS_NO_PREVIEW").to_string()
                    } else {
                        msg
                    });
                    return;
                }
            };
            let guard = page.media_ops.start();
            let cancel_bg = cancel.clone();
            cx.spawn(async move |this, cx| {
                let opened: Result<Option<Sound>, String> = cx
                    .background_spawn(async move {
                        let _guard = guard;
                        if cancel_bg.load(Relaxed) {
                            return Ok(None);
                        }
                        let exe = media::ffmpeg_path()?;
                        let sound = Sound::play_bytes_cancelable(&exe, bytes, &cancel_bg)?;
                        if cancel_bg.load(Relaxed) {
                            drop(sound);
                            return Ok(None);
                        }
                        Ok(Some(sound))
                    })
                    .await;
                let mut opened = Some(opened);
                let updated = this.update(cx, |page, cx| {
                    let Some(opened) = opened.take() else {
                        return;
                    };
                    if page.preview_token != token {
                        if let Ok(Some(sound)) = opened {
                            page.drop_sound_in_background(sound, cx);
                        }
                        return;
                    }
                    page.preview_loading = false;
                    match opened {
                        Ok(Some(sound)) => {
                            page.preview_sound = Some(sound);
                            page.preview_error = None;
                        }
                        Ok(None) => {
                            page.preview_key = None;
                        }
                        Err(e) => {
                            page.preview_token = page.preview_token.wrapping_add(1);
                            page.preview_key = None;
                            if !e.is_empty() {
                                page.preview_error = Some(tx(cx, &e).to_string());
                            }
                        }
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    if let Some(Ok(Some(sound))) = opened.take() {
                        let _ = cx.background_spawn(async move { drop(sound) }).await;
                    }
                }
            })
            .detach();
        });
    }

    fn watch_preview(&mut self, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let keep = this.update(cx, |page, cx| {
                if page.preview_token != token {
                    return false;
                }
                let hidden = page.seen.is_none_or(|t| t.elapsed() > HIDDEN_PREVIEW);
                let done = !page.preview_loading && page.preview_sound.as_ref().is_none_or(Sound::finished);
                if done || hidden {
                    page.stop_preview(cx);
                    return false;
                }
                // keep `seen` fresh while this page is visible so leaving the page stops playback promptly
                cx.notify();
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn remove_voice(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.deleting.contains(&name) {
            return;
        }
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx_with(cx, "DELETE_ALONG_DOWNLOADED_MODEL_WILL_NEED", &[&name]),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                if !page.deleting.insert(name.clone()) {
                    return;
                }
                if page.preview_key.as_deref() == Some(name.as_str()) {
                    page.stop_preview(cx);
                }
                page.action_error = None;
                cx.notify();
                let path = installed_voice_path(&name);
                request(cx, Method::Delete, path, move |page, answer, cx| {
                    page.deleting.remove(&name);
                    if let Err(e) = answer {
                        page.action_error = Some(e);
                    } else if let Some(cat) = page.catalog.as_mut() {
                        for item in cat.iter_mut().filter(|v| v.key == name) {
                            item.installed = false;
                        }
                    }
                    page.load_installed(cx);
                });
            })
            .ok();
        })
        .detach();
    }

    fn download_voice(&mut self, key: String, cx: &mut Context<Self>) {
        if self.downloading.contains_key(&key) {
            return;
        }
        self.downloading.insert(key.clone(), 0);
        self.action_error = None;
        cx.notify();
        let path = download_voice_path(&key);
        request(cx, Method::Post(json!({})), path, move |page, answer, cx| match answer {
            Ok(state) => page.apply_download_state(key, &state, true, cx),
            Err(e) => {
                page.downloading.remove(&key);
                page.action_error = Some(e);
            }
        });
    }

    fn apply_download_state(&mut self, key: String, state: &Value, start_poll: bool, cx: &mut Context<Self>) {
        let status = text(state, "status");
        match status.as_ref() {
            "done" => {
                self.downloading.remove(&key);
                if let Some(cat) = self.catalog.as_mut() {
                    for item in cat.iter_mut().filter(|v| v.key == key) {
                        item.installed = true;
                    }
                }
                self.load_installed(cx);
            }
            "error" => {
                self.downloading.remove(&key);
                let msg = state["error"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|e| said(cx, e).to_string())
                    .unwrap_or_else(|| tx(cx, "ERROR_2").to_string());
                self.action_error = Some(msg);
            }
            _ => {
                let pct = state["pct"].as_u64().unwrap_or(0).min(100) as u32;
                self.downloading.insert(key.clone(), pct);
                if start_poll {
                    self.watch_download(key, cx);
                }
            }
        }
    }

    fn watch_download(&mut self, key: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let keep = this.update(cx, |page, cx| {
                if !page.downloading.contains_key(&key) {
                    return false;
                }
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.downloading.remove(&key);
                    page.downloading_polling.remove(&key);
                    return false;
                }
                if !page.downloading_polling.insert(key.clone()) {
                    return true;
                }
                let path = download_voice_path(&key);
                let k = key.clone();
                request(cx, Method::Get, path, move |page, answer, cx| {
                    page.downloading_polling.remove(&k);
                    if !page.downloading.contains_key(&k) {
                        return;
                    }
                    match answer {
                        Ok(state) => page.apply_download_state(k, &state, false, cx),
                        Err(e) => {
                            page.action_error = Some(e);
                            page.downloading.remove(&k);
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

    fn preview_button(&self, id: String, key: String, path: String, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let active = self.preview_key.as_deref() == Some(key.as_str());
        let label = if active && self.preview_loading {
            tx(cx, "DOWNLOADING")
        } else if active {
            tx(cx, "STOP")
        } else {
            tx(cx, "LISTEN")
        };
        Button::new(SharedString::from(id))
            .when(active, |b| b.primary())
            .label(label)
            .on_click(cx.listener(move |page, _, _, cx| page.toggle_preview(key.clone(), path.clone(), cx)))
    }

    fn installed_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, danger) = (theme.border, theme.muted_foreground, theme.danger);
        let heading: SharedString = format!("{} ({})", tx(cx, "PIPER_VOICE"), self.installed.len()).into();

        let rows: Vec<_> = self
            .installed
            .iter()
            .map(|voice| {
                let name = voice.name.clone();
                let show_label = !voice.label.is_empty() && voice.label != voice.name;
                let has_note = !voice.note.is_empty();
                let note = said(cx, &voice.note);
                let missing_cfg = !voice.has_config;
                let del_name = name.clone();
                let preview = self.preview_button(
                    format!("voices-inst-play-{name}"),
                    name.clone(),
                    installed_sample_path(&name),
                    cx,
                );
                let delete_btn = Button::new(SharedString::from(format!("voices-inst-del-{name}")))
                    .label(tx(cx, "DELETE"))
                    .on_click(cx.listener(move |page, _, window, cx| page.remove_voice(del_name.clone(), window, cx)));

                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(SharedString::from(name))
                                    .when(missing_cfg, |d| {
                                        d.child(div().text_sm().text_color(danger).child(format!("{} .onnx.json", tx(cx, "MISSING"))))
                                    }),
                            )
                            .when(show_label, |d| d.child(div().text_sm().child(SharedString::from(voice.label.clone()))))
                            .when(has_note, |d| d.child(div().text_sm().text_color(muted).child(note))),
                    )
                    .child(div().w_24().text_sm().text_color(muted).child(format_size_mb(voice.size_mb)))
                    .child(preview)
                    .child(delete_btn)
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
            .child(div().text_sm().text_color(muted).child(heading))
            .children(self.installed_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .when(rows.is_empty() && self.installed_error.is_none(), |d| {
                d.child(div().text_sm().text_color(muted).child(tx(cx, "NOTHING_YET")))
            })
            .children(rows)
    }

    fn catalog_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);

        let langs = self.catalog.as_deref().map(catalog_languages).unwrap_or_default();
        let active_lang_label: SharedString = if self.lang_filter.is_empty() {
            tx(cx, "ALL")
        } else {
            langs
                .iter()
                .find(|(code, _)| code == &self.lang_filter)
                .map(|(_, label)| SharedString::from(label.clone()))
                .unwrap_or_else(|| SharedString::from(self.lang_filter.clone()))
        };

        let lang_chip = div()
            .id("voices-lang-toggle")
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(line)
            .cursor_pointer()
            .when(self.lang_picker_open, |d| d.bg(picked).text_color(accent))
            .child(active_lang_label)
            .on_click(cx.listener(|page, _, _, cx| {
                page.lang_picker_open = !page.lang_picker_open;
                cx.notify();
            }));

        let lang_panel = self.lang_picker_open.then(|| {
            let mut choices = Vec::with_capacity(langs.len() + 1);
            let all_on = self.lang_filter.is_empty();
            choices.push(
                div()
                    .id("voices-lang-all")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .when(all_on, |d| d.bg(picked).text_color(accent))
                    .child(tx(cx, "ALL"))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.lang_filter.clear();
                        page.lang_picker_open = false;
                        cx.notify();
                    })),
            );
            for (code, label) in langs {
                let on = self.lang_filter == code;
                let pick = code.clone();
                choices.push(
                    div()
                        .id(SharedString::from(format!("voices-lang-{code}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(SharedString::from(label))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.lang_filter = pick.clone();
                            page.lang_picker_open = false;
                            cx.notify();
                        })),
                );
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(choices)
        });

        let quality_chips: Vec<_> = QUALITIES
            .iter()
            .map(|&q| {
                let on = self.quality_filter == q;
                div()
                    .id(SharedString::from(if q.is_empty() { "voices-q-all".to_string() } else { format!("voices-q-{q}") }))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(quality_label(q, cx))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.quality_filter = q.into();
                        cx.notify();
                    }))
            })
            .collect();

        let body = if let Some(err) = &self.catalog_error {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().flex_1().text_sm().text_color(danger).child(err.clone()))
                .child(
                    Button::new("voices-retry-catalog")
                        .label(tx(cx, "CHECK_AGAIN"))
                        .on_click(cx.listener(|page, _, _, cx| page.load_catalog(cx))),
                )
                .into_any_element()
        } else if let Some(catalog) = &self.catalog {
            let rows = filter_catalog(catalog, &self.lang_filter, &self.quality_filter);
            if rows.is_empty() {
                div().text_sm().text_color(muted).child(tx(cx, "NOTHING_YET")).into_any_element()
            } else {
                let items: Vec<_> = rows
                    .into_iter()
                    .map(|v| {
                        let key = v.key.clone();
                        let title: SharedString = if v.speakers > 1 {
                            format!("{} ({})", v.name, v.speakers).into()
                        } else {
                            SharedString::from(v.name.clone())
                        };
                        let lang_info: SharedString = if v.region.is_empty() {
                            SharedString::from(v.lang_name.clone())
                        } else {
                            format!("{} ({})", v.lang_name, v.region).into()
                        };
                        let preview = self.preview_button(
                            format!("voices-cat-play-{key}"),
                            key.clone(),
                            catalog_sample_path(&key),
                            cx,
                        );
                        let right = if v.installed {
                            div().text_sm().text_color(accent).child(tx(cx, "AVAILABLE")).into_any_element()
                        } else {
                            let dl_key = key.clone();
                            let dl_label: SharedString = match self.downloading.get(&key) {
                                Some(&pct) if pct > 0 => format!("{} ({pct}%)", tx(cx, "DOWNLOADING")).into(),
                                Some(_) => tx(cx, "DOWNLOADING"),
                                None => tx(cx, "DOWNLOAD"),
                            };
                            Button::new(SharedString::from(format!("voices-cat-dl-{key}")))
                                .label(dl_label)
                                .on_click(cx.listener(move |page, _, _, cx| page.download_voice(dl_key.clone(), cx)))
                                .into_any_element()
                        };

                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .py_1()
                            .border_b_1()
                            .border_color(line)
                            .child(div().flex_1().child(title))
                            .child(div().w_40().text_sm().text_color(muted).child(lang_info))
                            .child(div().w_20().text_sm().text_color(muted).child(quality_label(&v.quality, cx)))
                            .child(div().w_24().text_sm().text_color(muted).child(format_size_mb(v.size_mb)))
                            .child(preview)
                            .child(right)
                    })
                    .collect();
                div().flex().flex_col().children(items).into_any_element()
            }
        } else {
            div().text_sm().text_color(muted).child(tx(cx, "DOWNLOADING")).into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().text_color(muted).child(tx(cx, "DOWNLOAD_FROM_RHASSPY_PIPER_VOICES")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().text_color(muted).child(tx(cx, "LANGUAGE")))
                            .child(lang_chip),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().text_color(muted).child(tx(cx, "QUALITY")))
                            .children(quality_chips),
                    ),
            )
            .children(lang_panel)
            .child(body)
    }
}

impl Render for VoicesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        if !self.poll_active {
            self.start_polling(cx);
        }
        let danger = cx.theme().danger;
        div()
            .flex()
            .flex_col()
            .gap_4()
            .children(self.action_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(self.preview_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(self.installed_card(cx))
            .child(self.catalog_card(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_installed_voices_from_library_api() {
        let raw = json!([
            {
                "name": "vi_VN-vais1000-medium",
                "label": "Giọng nữ",
                "note": "Tải từ rhasspy/piper-voices",
                "sizeMb": 60.3,
                "hasConfig": true,
                "needsInfo": false,
                "busy": false
            },
            {
                "name": "custom_voice",
                "label": null,
                "note": null,
                "sizeMb": 12.0,
                "hasConfig": false,
                "needsInfo": true,
                "busy": true
            }
        ]);
        let list = parse_installed(&raw);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "vi_VN-vais1000-medium");
        assert_eq!(list[0].label, "Giọng nữ");
        assert!(list[0].has_config);
        assert_eq!(list[1].name, "custom_voice");
        assert_eq!(list[1].label, "");
        assert!(!list[1].has_config);
        assert!(list[1].needs_info);
        assert!(list[1].busy);
    }

    #[test]
    fn parses_filters_and_syncs_catalog_voices() {
        let raw = json!([
            {
                "key": "vi_VN-vais1000-medium",
                "name": "vais1000",
                "lang": "vi",
                "region": "VN",
                "langName": "Vietnamese",
                "langNative": "Tiếng Việt",
                "quality": "medium",
                "speakers": 1,
                "sizeMb": 60.3,
                "installed": false
            },
            {
                "key": "en_US-lessac-high",
                "name": "lessac",
                "lang": "en",
                "region": "US",
                "langName": "English",
                "langNative": "English",
                "quality": "high",
                "speakers": 2,
                "sizeMb": 108.0,
                "installed": true
            }
        ]);
        let mut cat = parse_catalog(&raw).unwrap();
        assert_eq!(cat.len(), 2);
        assert_eq!(catalog_languages(&cat), vec![("en".into(), "English".into()), ("vi".into(), "Vietnamese · Tiếng Việt".into())]);
        assert_eq!(filter_catalog(&cat, "vi", "").len(), 1);
        assert_eq!(filter_catalog(&cat, "", "high").len(), 1);
        assert_eq!(filter_catalog(&cat, "vi", "high").len(), 0);
        assert_eq!(filter_catalog(&cat, "", "").len(), 2);

        let installed = vec![InstalledVoice {
            name: "vi_VN-vais1000-medium".into(),
            label: String::new(),
            note: String::new(),
            size_mb: 60.3,
            has_config: true,
            needs_info: false,
            busy: false,
        }];
        sync_catalog_installed(&mut cat, &installed);
        assert!(cat[0].installed);
        assert!(!cat[1].installed);
    }

    #[test]
    fn builds_encoded_library_paths_and_formats_sizes() {
        assert_eq!(installed_voice_path("vi_VN-vais1000-medium"), "/api/library/installed/vi_VN-vais1000-medium");
        assert_eq!(installed_sample_path("my voice"), "/api/library/installed/my%20voice/sample");
        assert_eq!(catalog_sample_path("en_US-lessac-high"), "/api/library/sample/en_US-lessac-high");
        assert_eq!(download_voice_path("en_US-lessac-high"), "/api/library/download/en_US-lessac-high");

        assert_eq!(format_size_mb(60.3), "60.3 MB");
        assert_eq!(format_size_mb(12.0), "12 MB");
        assert_eq!(format_size_mb(0.0), "0 MB");

        assert!(is_generic_not_found(Some(404), ""));
        assert!(is_generic_not_found(Some(404), "Not Found"));
        assert!(!is_generic_not_found(Some(404), "Giọng này không có bản nghe thử"));
        assert!(!is_generic_not_found(Some(502), "Not Found"));
    }
}
