//! Product video page (mirroring frontend/src/modules/share/ProductVideoPage.jsx): 2–12 pictures of this
//! machine in order, a title and short selling lines, a voice (or none, then seconds per picture), a frame
//! format and optional background music go to `POST /api/product-videos` (multipart); the job is followed
//! to the end and its files open from here. Reduced: "get pictures from a product page link"
//! (`POST /api/product-videos/page`) stays on the web page, and the pictures are listed by file name, not
//! shown as thumbnails.
use std::path::PathBuf;
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PathPromptOptions, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    progress::Progress,
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use super::source::{lang_label, LANGS};
use crate::kit::{self, encode, file_label, from_server, request, text, tx, tx_with, Method};

const MIN: usize = 2;
const MAX: usize = 12;
/// Polling gives up after this many failed answers in a row (crawl.rs).
const POLL_FAILS: u32 = 5;
const FORMATS: [(&str, &str); 3] = [("9:16", "VERTICAL_9_16"), ("1:1", "SQUARE_1_1"), ("16:9", "LANDSCAPE_16_9")];

// ----------------------------------------------------------------- pure helpers

/// `add`: new pictures join at the end, never past twelve.
fn add_pics(list: &mut Vec<PathBuf>, new: Vec<PathBuf>) {
    let room = MAX.saturating_sub(list.len());
    list.extend(new.into_iter().take(room));
}

/// `left(i)`: the picture swaps with the one before it.
fn move_earlier(list: &mut [PathBuf], i: usize) {
    if i > 0 && i < list.len() {
        list.swap(i - 1, i);
    }
}

/// `v.voice.split(/:(.*)/s)`: "piper:name" → ("piper", "name"), "sapi" → ("sapi", ""), "" → ("", "").
fn split_voice(voice: &str) -> (&str, &str) {
    voice.split_once(':').unwrap_or((voice, ""))
}

/// The text fields of the form, in the web's order (`ProductVideoForm`).
fn form_fields(title: &str, text: &str, format: &str, seconds: &str, voice: &str, lang: &str) -> Vec<(String, String)> {
    let (tts, name) = split_voice(voice);
    [("title", title), ("text", text), ("format", format), ("seconds", seconds), ("tts", tts), ("voice", name), ("lang", lang)]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Every picture as a `pictures` part, in order, then the music.
fn form_files(pics: &[PathBuf], music: Option<&PathBuf>) -> Vec<(String, PathBuf)> {
    pics.iter().map(|p| ("pictures".to_string(), p.clone())).chain(music.map(|m| ("music".to_string(), m.clone()))).collect()
}

fn file_name(path: &PathBuf) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

/// `GET /api/library/installed` → (name, label) of the Piper voices.
fn parse_piper(val: &Value) -> Vec<(String, String)> {
    val.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let name = v["name"].as_str().filter(|s| !s.is_empty())?.to_string();
            Some((name, v["label"].as_str().unwrap_or_default().to_string()))
        })
        .collect()
}

fn job_live(job: &Value) -> bool {
    matches!(text(job, "status").as_ref(), "queued" | "running")
}

// ----------------------------------------------------------------- page

struct ProductVideoPage {
    pics: Vec<PathBuf>,
    music: Option<PathBuf>,
    title: String,
    text: String,
    seconds: String,
    voice: String,
    lang: String,
    format: &'static str,
    piper: Vec<(String, String)>,
    title_in: Entity<InputState>,
    text_in: Entity<TextareaState>,
    seconds_in: Entity<InputState>,
    _subs: Vec<Subscription>,
    sending: bool,
    job: Option<Value>,
    poll_token: u64,
    poll_fails: u32,
    error: Option<String>,
    visit: u64,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<ProductVideoPage>| {
        let title_in = cx.new(|cx| InputState::new(window, cx));
        let text_in = cx.new(|cx| TextareaState::new(window, cx).placeholder(tx(cx, "PRODUCT_TEXT_PLACEHOLDER")));
        let seconds_in = cx.new(|cx| InputState::new(window, cx).default_value("3"));
        let subs = vec![
            cx.subscribe(&title_in, |page: &mut ProductVideoPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.title = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&text_in, |page: &mut ProductVideoPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.text = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            cx.subscribe(&seconds_in, |page: &mut ProductVideoPage, input, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    page.seconds = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
        ];
        ProductVideoPage {
            pics: Vec::new(),
            music: None,
            title: String::new(),
            text: String::new(),
            seconds: "3".into(),
            voice: String::new(),
            lang: "vi".into(),
            format: "9:16",
            piper: Vec::new(),
            title_in,
            text_in,
            seconds_in,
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

impl ProductVideoPage {
    /// `refreshVoices()` when the page opens: the Piper voices installed.
    fn load_voices(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/library/installed", |page, answer, _| {
            if let Ok(val) = answer {
                page.piper = parse_piper(&val);
            }
        });
    }

    fn busy(&self) -> bool {
        self.sending || self.job.as_ref().is_some_and(job_live)
    }

    fn pick_pictures(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = prompt.await {
                this.update(cx, |page, cx| {
                    add_pics(&mut page.pics, paths);
                    page.error = None;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn pick_music(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = prompt.await {
                this.update(cx, |page, cx| {
                    page.music = paths.into_iter().next();
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// `submit` of the web page: at least two pictures, then the multipart form.
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        if self.pics.len() < MIN {
            self.error = Some(tx_with(cx, "ADD_2_12_PICTURES", &[&MIN.to_string(), &MAX.to_string()]).to_string());
            cx.notify();
            return;
        }
        let fields = form_fields(&self.title, &self.text, self.format, self.seconds.trim(), &self.voice, &self.lang);
        let files = form_files(&self.pics, self.music.as_ref());
        self.sending = true;
        self.error = None;
        self.job = None;
        self.poll_token += 1;
        self.poll_fails = 0;
        cx.notify();
        // answers `{id}` only; the poll below fills in the rest
        request(cx, Method::Multipart(fields, files), "/api/product-videos", |page, answer, cx| {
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
                if page.poll_token != token || !page.job.as_ref().is_some_and(job_live) {
                    return false;
                }
                kit::poll(cx, format!("/api/jobs/{}", encode(&id)), move |page, answer, _| {
                    if page.poll_token != token {
                        return;
                    }
                    match answer {
                        Ok(job) => {
                            page.poll_fails = 0;
                            page.job = Some(job);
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

    fn cancel_job(&mut self, id: String, cx: &mut Context<Self>) {
        let path = format!("/api/jobs/{}", encode(&id));
        request(cx, Method::Delete, format!("{path}?cancel=true"), move |page, answer, cx| {
            if let Err(e) = answer {
                page.error = Some(e);
                return;
            }
            request(cx, Method::Get, path, |page, answer, _| match answer {
                Ok(job) => page.job = Some(job),
                Err(e) => page.error = Some(e),
            });
        });
    }
}

impl ProductVideoPage {
    fn card(cx: &App, title: SharedString) -> gpui::Div {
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

    fn label(text_label: SharedString, cx: &App) -> gpui::Div {
        div().text_xs().text_color(cx.theme().muted_foreground).child(text_label)
    }

    fn pictures_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (muted, line) = (cx.theme().muted_foreground, cx.theme().border);
        let rows: Vec<AnyElement> = self
            .pics
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let n = (i + 1).to_string();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(div().w(px(70.)).text_xs().text_color(muted).child(tx_with(cx, "PICTURE_N", &[&n])))
                    .child(div().flex_1().min_w_0().text_sm().child(file_name(p)))
                    .child(
                        Button::new(SharedString::from(format!("pv-left-{i}")))
                            .label(tx(cx, "MOVE_EARLIER"))
                            .disabled(i == 0)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                move_earlier(&mut page.pics, i);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("pv-drop-{i}")))
                            .label(tx(cx, "REMOVE_PICTURE"))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                if i < page.pics.len() {
                                    page.pics.remove(i);
                                }
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        Self::card(cx, tx(cx, "PRODUCT_PICTURES"))
            .children(rows)
            .child(
                div().flex().child(
                    Button::new("pv-files")
                        .label(tx(cx, "ADD_PICTURES_FROM_COMPUTER"))
                        .disabled(self.pics.len() >= MAX)
                        .on_click(cx.listener(|page, _, _, cx| page.pick_pictures(cx))),
                ),
            )
            .child(div().text_xs().text_color(muted).child(tx_with(cx, "PRODUCT_PICTURES_HINT", &[&MIN.to_string(), &MAX.to_string()])))
    }

    fn text_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        Self::card(cx, tx(cx, "SELLING_TEXT"))
            .child(Self::label(tx(cx, "TITLE"), cx))
            .child(Input::new(&self.title_in).small().w_full())
            .child(Self::label(tx(cx, "SHORT_LINES_ONE_PER_PICTURE"), cx))
            .child(div().h(px(130.)).w_full().child(Textarea::new(&self.text_in).h(px(130.))))
            .child(div().text_xs().text_color(muted).child(tx(cx, "PRODUCT_TEXT_HINT")))
    }

    fn voice_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        let mut voices: Vec<(String, SharedString)> = vec![(String::new(), tx(cx, "NO_VOICE_TEXT_ONLY")), ("sapi".into(), "Windows (SAPI)".into())];
        voices.extend(self.piper.iter().map(|(name, label)| (format!("piper:{name}"), format!("Piper · {}", if label.is_empty() { name } else { label }).into())));
        if !voices.iter().any(|(v, _)| *v == self.voice) {
            voices.push((self.voice.clone(), self.voice.clone().into())); // `withCurrent`: a voice no longer listed stays visible
        }
        let voice_chips: Vec<AnyElement> = voices
            .into_iter()
            .enumerate()
            .map(|(i, (value, label))| {
                Self::chip(SharedString::from(format!("pv-voice-{i}")), label, self.voice == value, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.voice = value.clone();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let lang_chips: Vec<AnyElement> = LANGS
            .iter()
            .map(|(code, _)| {
                let code = *code;
                Self::chip(SharedString::from(format!("pv-lang-{code}")), lang_label(code, cx), self.lang == code, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.lang = code.to_string();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let format_chips: Vec<AnyElement> = FORMATS
            .into_iter()
            .map(|(value, code)| {
                Self::chip(SharedString::from(format!("pv-format-{value}")), tx(cx, code), self.format == value, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.format = value;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let music: SharedString = self.music.as_ref().map(|m| file_name(m).into()).unwrap_or_default();
        let has_voice = !self.voice.is_empty();
        Self::card(cx, tx(cx, "VOICE_AND_MUSIC"))
            .child(Self::label(tx(cx, "VOICE"), cx))
            .child(div().flex().flex_wrap().gap_1().children(voice_chips))
            .when(has_voice, |d| d.child(Self::label(tx(cx, "READING_LANGUAGE"), cx)).child(div().flex().flex_wrap().gap_1().children(lang_chips)))
            .when(!has_voice, |d| d.child(Self::label(tx(cx, "SECONDS_PER_PICTURE"), cx)).child(div().w(px(120.)).child(Input::new(&self.seconds_in).small().w_full())))
            .child(Self::label(tx(cx, "FORMAT"), cx))
            .child(div().flex().flex_wrap().gap_1().children(format_chips))
            .child(Self::label(tx(cx, "BACKGROUND_MUSIC_OPTIONAL"), cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Button::new("pv-music").label(tx(cx, "CHOOSE")).on_click(cx.listener(|page, _, _, cx| page.pick_music(cx))))
                    .when(self.music.is_some(), |d| {
                        d.child(div().text_sm().child(music)).child(Button::new("pv-music-drop").label("×").on_click(cx.listener(|page, _, _, cx| {
                            page.music = None;
                            cx.notify();
                        })))
                    }),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "VOICE_MUSIC_HINT")))
    }

    /// `JobResult`: the step and percent while it runs, the error, or the files when done.
    fn job_card(&self, job: &Value, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (danger, accent) = (theme.danger, theme.primary);
        let id = text(job, "id").to_string();
        let status = text(job, "status");
        let live = job_live(job);
        let line: SharedString = match status.as_ref() {
            "error" => from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), job["error"].as_str().unwrap_or_default()),
            "done" => tx(cx, "DONE_2"),
            _ => {
                let step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), job["step"].as_str().unwrap_or_default());
                let word = if step.is_empty() { tx(cx, if status == "queued" { "WAITING" } else { "RUNNING" }) } else { step };
                match job["percent"].as_f64() {
                    Some(p) => format!("{word} · {}%", p.round() as i64).into(),
                    None => word,
                }
            }
        };
        let files: Vec<AnyElement> = job["files"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(kind, name)| {
                let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&id), encode(name.as_str()?)));
                Some(
                    Button::new(SharedString::from(format!("pv-file-{kind}")))
                        .link()
                        .label(file_label(cx, kind))
                        .on_click(move |_, _, cx| cx.open_url(&link))
                        .into_any_element(),
                )
            })
            .collect();
        let bar = live.then(|| {
            let bar = Progress::new(SharedString::from(format!("pv-prog-{id}")));
            match job["percent"].as_f64() {
                Some(v) => bar.value(v.clamp(0.0, 100.0) as f32),
                None => bar.loading(true),
            }
        });
        let cancel_id = id.clone();
        Self::card(cx, tx(cx, "RESULT"))
            .child(div().text_sm().when(status == "done", |d| d.text_color(accent)).when(status == "error", |d| d.text_color(danger)).child(line))
            .children(bar)
            .when(live && !id.is_empty(), |d| {
                d.child(div().flex().child(Button::new("pv-cancel").label(tx(cx, "CANCEL")).on_click(cx.listener(move |page, _, _, cx| page.cancel_job(cancel_id.clone(), cx)))))
            })
            .when(status == "done" && !files.is_empty(), |d| d.child(div().flex().flex_wrap().gap_2().children(files)))
    }
}

impl Render for ProductVideoPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if kit::shown_again(&mut self.visit, cx) {
            self.load_voices(cx);
        }
        let danger = cx.theme().danger;
        let muted = cx.theme().muted_foreground;
        let pictures = self.pictures_card(cx);
        let words = self.text_card(cx);
        let voice = self.voice_card(cx);
        let job = self.job.clone().map(|j| self.job_card(&j, cx));
        div()
            .flex()
            .flex_col()
            .gap_4()
            .pb_6()
            .child(pictures)
            .child(words)
            .child(voice)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(Button::new("pv-go").primary().label(tx(cx, "CREATE_VIDEO")).disabled(self.busy()).on_click(cx.listener(|page, _, _, cx| page.submit(cx))))
                    .when(self.sending, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "SENDING")))),
            )
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(job)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(n: usize) -> Vec<PathBuf> {
        (0..n).map(|i| PathBuf::from(format!("p{i}.jpg"))).collect()
    }

    #[test]
    fn pictures_stop_at_twelve_and_move_earlier() {
        let mut list = paths(10);
        add_pics(&mut list, paths(5));
        assert_eq!(list.len(), MAX);
        let mut list = paths(3);
        move_earlier(&mut list, 2);
        assert_eq!(list[1], PathBuf::from("p2.jpg"));
        move_earlier(&mut list, 0);
        move_earlier(&mut list, 9);
        assert_eq!(list[0], PathBuf::from("p0.jpg"), "the first and an unknown index stay");
    }

    #[test]
    fn the_voice_splits_like_the_web_regex() {
        assert_eq!(split_voice("piper:vi_VN-vais1000-medium"), ("piper", "vi_VN-vais1000-medium"));
        assert_eq!(split_voice("piper:a:b"), ("piper", "a:b"), "only the first colon");
        assert_eq!(split_voice("sapi"), ("sapi", ""));
        assert_eq!(split_voice(""), ("", ""));
    }

    #[test]
    fn the_form_carries_every_field_and_each_picture() {
        let fields = form_fields("Áo", "a\nb", "1:1", "2.5", "piper:x", "en");
        let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("tts"), Some("piper"));
        assert_eq!(get("voice"), Some("x"));
        assert_eq!(get("seconds"), Some("2.5"));
        assert_eq!(get("format"), Some("1:1"));
        assert_eq!(fields.len(), 7);
        let music = PathBuf::from("m.mp3");
        let files = form_files(&paths(2), Some(&music));
        assert_eq!(files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["pictures", "pictures", "music"]);
        assert_eq!(form_files(&paths(2), None).len(), 2);
    }

    #[test]
    fn piper_voices_parse_and_skip_nameless() {
        let v = serde_json::json!([{"name": "a", "label": "A"}, {"name": ""}, {"name": "b"}]);
        assert_eq!(parse_piper(&v), [("a".to_string(), "A".to_string()), ("b".to_string(), String::new())]);
    }
}
