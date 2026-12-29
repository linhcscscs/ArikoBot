//! A native window (GPUI) beside the React one: the menu and the pages ported so far, talking to the running server
//! and reading the same language files as the web UI.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod capture;
mod kit;
mod media;
mod need;
mod pages;
mod recorder;
mod theme;
mod top;
mod welcome;

use gpui::{div, prelude::*, px, size, AnyView, Bounds, Context, FocusHandle, KeyBinding, Window, WindowBounds, WindowOptions};
use gpui_component::{ActiveTheme, Root};
use serde_json::json;

use kit::{request, tx, Method};

struct Shell {
    pages: Vec<(&'static str, AnyView)>,
    page: usize,
    /// The page column is folded away (the rail stays).
    mini: bool,
    /// When the welcome started; `None` once it has played or was skipped.
    welcome: Option<std::time::Instant>,
    /// The server has answered (or failed to): the welcome may end.
    ready: bool,
    /// When the welcome began to dissolve.
    done: Option<std::time::Instant>,
    /// The pictures of the welcome and the way back; `None` when they are switched off.
    sprites: Option<std::sync::Arc<welcome::Sprites>>,
    /// Set while the way back plays; the window closes when it ends.
    leaving: Option<std::time::Instant>,
    lang_error: Option<String>,
    /// `GET /api/jobs`, newest first, for the job pill and the rail's dot.
    jobs: Vec<serde_json::Value>,
    /// The jobs seen running or waiting while this window was open.
    seen_jobs: std::collections::HashSet<String>,
    /// The server has the posting API (`/api/social`); without it the Share parent is hidden.
    posting: bool,
    /// Held by the frame so Ctrl K reaches it when no field has the focus.
    focus: FocusHandle,
    /// The Ctrl K palette, while open.
    palette: Option<top::Palette>,
    /// The job panel under the pill is open; the error of its last Cancel.
    panel: bool,
    panel_error: Option<String>,
}

/// Not for someone who asked the system for less motion (the web interface tells us).
fn calm() -> bool {
    std::env::var_os("VT_NO_INTRO").is_some()
}

/// Opens the web interface and closes this window.
fn go_back(cx: &mut gpui::App) {
    // not cx.open_url: it opens on a background thread, which quitting kills before the browser is asked
    if std::env::var_os("VT_HOSTED").is_none() {
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &kit::url("/")]).spawn();
    }
    cx.quit();
}

impl Shell {
    fn leave(&mut self, cx: &mut Context<Self>) {
        if calm() {
            return go_back(cx);
        }
        if self.leaving.is_some() {
            return;
        }
        self.welcome = None;
        self.leaving = Some(std::time::Instant::now());
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs_f32(welcome::LEAVING_SECONDS)).await;
            cx.update(go_back);
        })
        .detach();
        cx.notify();
    }

    fn choose_language(&mut self, code: &'static str, cx: &mut Context<Self>) {
        self.lang_error = None;
        kit::pick_language(code, cx);
        request(cx, Method::Put(json!({ "values": { "vt-lang": code } })), "/api/prefs", |shell, answer, _| {
            shell.lang_error = answer.err();
        });
    }
}

mod menu;

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // a page asked to see another (kit::goto): take the request before drawing, unknown codes are dropped
        if let Some(want) = kit::take_goto(cx) {
            let codes: Vec<&'static str> = self.pages.iter().map(|(code, _)| *code).collect();
            if let Some(i) = kit::goto_target(&codes, want.as_ref()) {
                self.page = i;
            }
        }
        kit::showing(self.page, cx); // pages read their preferences again when they are opened again
        if let Some(since) = self.welcome {
            let t = since.elapsed().as_secs_f32();
            if self.done.is_none() && ((self.ready && t >= welcome::MIN_SECONDS) || t >= welcome::MAX_SECONDS) {
                self.done = Some(std::time::Instant::now());
            }
            if self.done.is_some_and(|d| d.elapsed().as_secs_f32() >= welcome::FADE_SECONDS) {
                self.welcome = None;
            }
        }
        let welcome = self.welcome.zip(self.sprites.clone()).map(|(since, sprites)| {
            window.request_animation_frame();
            let mode = welcome::Mode::Opening(since.elapsed().as_secs_f32(), self.done.map(|d| d.elapsed().as_secs_f32()));
            welcome::layer(mode, sprites, tx(cx, "WELCOME_TO_RISE"), tx(cx, "WELCOME_TO_RUST_INTERFACE"))
                .id("welcome")
                .occlude()
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.welcome = None;
                    cx.notify();
                }))
        });
        let leaving = self.leaving.zip(self.sprites.clone()).map(|(since, sprites)| {
            window.request_animation_frame();
            welcome::layer(welcome::Mode::Leaving(since.elapsed().as_secs_f32()), sprites, tx(cx, "BACK_TO_OLD_INTERFACE"), "".into()).id("leaving").occlude()
        });
        let theme = cx.theme();
        let (background, text, danger, line) = (theme.background, theme.foreground, theme.danger, theme.border);
        let cue = theme::frame_now(cx);
        let rail = self.rail(cx);
        let top = self.top_bar(cx);
        let (title, view) = &self.pages[self.page];
        let title = *title;
        let column = (!self.mini).then(|| self.column(danger, cx));
        // a part the page cannot run without takes its place until it is downloaded (need.rs)
        let gate = need::page_gate(title, cx);
        let gated = gate.is_some();
        let body = gate.unwrap_or_else(|| view.clone().into_any_element());
        let heading = || {
            // the heading of the web page: a hairline, marked with a short cue in the mascot looks
            let rule = div().h(px(2.)).bg(line).when(cue.mascot, |d| d.child(div().w(px(72.)).h_full().bg(gpui::rgb(cue.cue))));
            div().flex().flex_col().gap_2().child(div().text_2xl().child(tx(cx, menu::label(title)))).child(rule)
        };
        let page = if title == "WORKFLOW" {
            // the workflow canvas owns the whole window: its toolbar floats over it, so no padding or heading there
            div().id("page").flex_1().min_w_0().min_h_0().flex().flex_col().child(body)
        } else if title == "VIDEO" && !gated {
            // the Video sheet scrolls by itself so its run bar stays pinned at the foot of the window
            div().id("page").flex_1().min_w_0().min_h_0().flex().flex_col().gap_3().px_6().pt_4().child(heading()).child(div().flex_1().min_h_0().flex().flex_col().child(body))
        } else {
            let page = div().id("page").flex_1().min_w_0().min_h_0().flex().flex_col().gap_3().px_6().py_4().overflow_y_scroll().child(heading()).child(body);
            match kit::shot_scroll(cx) {
                Some(handle) => page.track_scroll(&handle),
                None => page,
            }
        };
        let palette = self.palette_view(cx);
        let panel = self.panel_view(cx);

        let main = div().flex_1().min_w_0().flex().flex_col().child(top).child(page);
        div()
            .id("shell")
            .relative()
            .track_focus(&self.focus)
            .on_action(cx.listener(|shell, _: &top::OpenPalette, window, cx| shell.open_palette(window, cx)))
            .flex()
            .size_full()
            .bg(background)
            .text_color(text)
            .child(rail)
            .children(column)
            .child(main)
            .children(panel)
            .children(palette)
            .children(welcome)
            .children(leaving)
    }
}

/// The marks gpui-component draws inside its own controls. It asks the asset source for them by path, and with no
/// source a ticked box was a filled square without its tick.
struct Marks;
impl gpui::AssetSource for Marks {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(mark(path).map(|d| format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="{d}"/></svg>"#).into_bytes().into()))
    }
    fn list(&self, _: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        Ok(Vec::new())
    }
}

/// The drawing of a control's mark: the tick, and the dash of a half-ticked box.
fn mark(path: &str) -> Option<&'static str> {
    match path {
        "icons/check.svg" => Some("M20 6 9 17l-5-5"),
        "icons/minus.svg" => Some("M5 12h14"),
        _ => None,
    }
}

fn main() {
    gpui_platform::application().with_assets(Marks).run(|cx| {
        gpui_component::init(cx);
        cx.bind_keys([KeyBinding::new("ctrl-k", top::OpenPalette, None)]);
        need::init(cx);
        theme::apply("auto", cx);
        kit::set_language("vi", cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1100.), px(700.)), cx))),
            titlebar: Some(gpui::TitlebarOptions { title: Some("Ariko Bot".into()), ..Default::default() }),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            let pages = pages::PAGES.iter().map(|(code, new)| (*code, new(window, cx))).collect();
            let sprites = (!calm()).then(|| welcome::sprites(cx));
            let welcome = sprites.is_some().then(std::time::Instant::now);
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            let shell = cx.new(|_| Shell {
                pages,
                page: 0,
                mini: false,
                welcome,
                ready: false,
                done: None,
                sprites,
                leaving: None,
                lang_error: None,
                jobs: Vec::new(),
                seen_jobs: Default::default(),
                posting: true,
                focus,
                palette: None,
                panel: false,
                panel_error: None,
            });
            // for screenshots, which cannot click (tools/ui-native-shot.ps1): `VT_SHOT=CODE[,palette][,panel][,key=value…]`
            // starts on the page with that title code and opens the palette or the job panel. `scroll=900` scrolls the
            // page down that far after 3 s; `rows=3` (Video: the unfolded rows) and `bot=2` (Agent: the first bot's
            // editor on that tab) are read by their pages (kit::shot).
            if let Ok(shot) = std::env::var("VT_SHOT") {
                shell.update(cx, |shell, cx| {
                    for part in shot.split(',').map(str::trim).filter(|p| !p.contains('=')) {
                        match part {
                            "palette" => shell.open_palette(window, cx),
                            "panel" => shell.panel = true,
                            code => shell.page = shell.pages.iter().position(|(c, _)| *c == code).unwrap_or(shell.page),
                        }
                    }
                    if let Some(down) = kit::shot("scroll").and_then(|s| s.parse::<f32>().ok()) {
                        let handle = gpui::ScrollHandle::new();
                        cx.set_global(kit::ShotScroll(handle.clone()));
                        cx.spawn(async move |_, cx| {
                            cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                            handle.set_offset(gpui::point(px(0.), px(-down)));
                            cx.update(|cx| cx.refresh_windows());
                        })
                        .detach();
                    }
                });
            }
            // the look chosen in the web interface; the first answer of the server also ends the welcome
            shell.update(cx, |_, cx| {
                Shell::watch_jobs(cx);
                // the plain Python server has no posting API: the Share parent goes (App.jsx)
                kit::request_bytes(cx, "/api/social/accounts", |shell, answer, _| {
                    if matches!(answer, Err((Some(404), _))) {
                        shell.posting = false;
                    }
                });
                request(cx, Method::Get, "/api/prefs", |shell, answer, cx| {
                    shell.ready = true;
                    cx.notify();
                    if let Ok(saved) = answer {
                        theme::apply(saved["values"]["vt-theme"].as_str().unwrap_or("auto"), cx);
                    }
                });
            });
            cx.new(|cx| Root::new(shell, window, cx))
        })
        .detach();
        cx.activate(true);
    });
}
