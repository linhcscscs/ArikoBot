//! Finished jobs and a local video player (via `media::Player`) with pause and seek.
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    canvas, div, img, prelude::*, px, AnyView, App, Bounds, ClickEvent, Context, Pixels, RenderImage, SharedString,
    Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    ActiveTheme,
};
use serde_json::Value;

use crate::kit::{self, encode, file_label, request, text, tx, Method};
use crate::media::{self, Player, Tracker, HEIGHT, WIDTH};

struct Playing {
    job_id: String,
    title: SharedString,
    file: Option<PathBuf>,
    player: Option<Player>,
    last_frame: Option<Arc<RenderImage>>,
    seek_time: f64,
    paused: bool,
    ended: bool,
    duration: Option<f64>,
    has_frame: bool,
}

impl Playing {
    fn current_time(&self) -> f64 {
        self.player.as_ref().map(Player::time).unwrap_or(self.seek_time)
    }
}

struct ResultPage {
    jobs: Vec<Value>,
    data_dir: Option<PathBuf>,
    loading_config: bool,
    loading_jobs: bool,
    playing: Option<Playing>,
    bar_bounds: Rc<Cell<Bounds<Pixels>>>,
    tick_token: u64,
    open_token: u64,
    seek_token: u64,
    open_cancel: Arc<AtomicBool>,
    probe_cancel: Arc<AtomicBool>,
    media_ops: Tracker,
    poll_active: bool,
    /// When the page was last drawn: a page the menu has left is not drawn, and then it neither plays nor polls the server.
    seen: Option<Instant>,
    jobs_error: Option<String>,
    player_error: Option<String>,
}

const HIDDEN: Duration = Duration::from_secs(7);
const HIDDEN_PLAYER: Duration = Duration::from_secs(1);
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

pub fn new(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<ResultPage>| {
        cx.on_app_quit(|page: &mut ResultPage, cx| {
            page.close_player(None, cx);
            let ops = page.media_ops.clone();
            cx.background_spawn(async move {
                ops.wait(Duration::from_secs(2));
            })
        })
        .detach();
        ResultPage {
            jobs: Vec::new(),
            data_dir: None,
            loading_config: false,
            loading_jobs: false,
            playing: None,
            bar_bounds: Rc::new(Cell::new(Bounds::default())),
            tick_token: 0,
            open_token: 0,
            seek_token: 0,
            open_cancel: Arc::new(AtomicBool::new(false)),
            probe_cancel: Arc::new(AtomicBool::new(false)),
            media_ops: Tracker::default(),
            poll_active: false,
            seen: None,
            jobs_error: None,
            player_error: None,
        }
    })
    .into()
}

fn finished_jobs(list: &Value) -> Vec<Value> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|j| j["status"].as_str() == Some("done"))
        .cloned()
        .collect()
}

fn has_video(job: &Value) -> bool {
    job["id"].as_str().is_some_and(|s| !s.is_empty())
        && job["files"]["video"].as_str().is_some_and(|s| !s.is_empty())
}

fn video_file(job: &Value, data_dir: Option<&Path>) -> Option<PathBuf> {
    let id = job["id"].as_str().filter(|s| !s.is_empty())?;
    let name = job["files"]["video"].as_str().filter(|s| !s.is_empty())?;
    if let Some(dir) = data_dir {
        let local = dir.join(id).join("out").join(name);
        if local.is_file() {
            return Some(local);
        }
    }
    if let Some(exported) = job["exported"].as_array() {
        for path in exported.iter().filter_map(Value::as_str) {
            let candidate = Path::new(path);
            if candidate.file_name().and_then(|n| n.to_str()) == Some(name) && candidate.is_file() {
                return Some(candidate.to_path_buf());
            }
        }
    }
    Some(PathBuf::from(kit::url(&format!("/api/jobs/{}/files/{}", encode(id), encode(name)))))
}

fn job_title(job: &Value) -> SharedString {
    let stem = text(job, "stem");
    let base = if stem.is_empty() { text(job, "id") } else { stem };
    let tgt = text(job, "tgt");
    if tgt.is_empty() {
        base
    } else {
        format!("{base} → {tgt}").into()
    }
}

fn clamp_seek(seconds: f64, duration: Option<f64>) -> f64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0.0;
    }
    match duration {
        Some(dur) if dur.is_finite() && dur > 0.0 => seconds.min((dur - 0.1).max(0.0)),
        _ => seconds,
    }
}

fn format_time(seconds: f64) -> String {
    let secs = if seconds.is_finite() && seconds > 0.0 { seconds.floor() as u64 } else { 0 };
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn format_clock(now: f64, duration: Option<f64>) -> String {
    match duration {
        Some(dur) if dur.is_finite() && dur > 0.0 => format!("{} / {}", format_time(now.min(dur)), format_time(dur)),
        _ => format_time(now),
    }
}

impl ResultPage {
    fn start_polling(&mut self, cx: &mut Context<Self>) {
        if self.poll_active {
            return;
        }
        self.poll_active = true;
        if self.data_dir.is_none() {
            self.load_config(cx);
        }
        self.load_jobs(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.poll_active = false;
                    return false;
                }
                if page.data_dir.is_none() {
                    page.load_config(cx);
                }
                page.load_jobs(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn load_config(&mut self, cx: &mut Context<Self>) {
        if self.loading_config {
            return;
        }
        self.loading_config = true;
        request(cx, Method::Get, "/api/config", |page, answer, _| {
            page.loading_config = false;
            if let Ok(cfg) = answer {
                if let Some(dir) = cfg["dataDir"].as_str().filter(|s| !s.is_empty()) {
                    page.data_dir = Some(PathBuf::from(dir));
                }
            }
        });
    }

    fn load_jobs(&mut self, cx: &mut Context<Self>) {
        if self.loading_jobs {
            return;
        }
        self.loading_jobs = true;
        request(cx, Method::Get, "/api/jobs", |page, answer, _| {
            page.loading_jobs = false;
            match answer {
                Ok(list) => {
                    page.jobs = finished_jobs(&list);
                    page.jobs_error = None;
                }
                Err(e) => page.jobs_error = Some(e),
            }
        });
    }

    fn drop_player_in_background(&self, player: Player, cx: &mut Context<Self>) {
        let guard = self.media_ops.start();
        cx.background_spawn(async move {
            let _guard = guard;
            drop(player);
        })
        .detach();
    }

    fn close_player(&mut self, mut window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.tick_token = self.tick_token.wrapping_add(1);
        self.open_token = self.open_token.wrapping_add(1);
        self.seek_token = self.seek_token.wrapping_add(1);
        self.open_cancel.store(true, Relaxed);
        self.probe_cancel.store(true, Relaxed);
        self.player_error = None;
        if let Some(mut playing) = self.playing.take() {
            if let Some(img) = playing.last_frame.take() {
                cx.drop_image(img, window.as_deref_mut());
            }
            if let Some(mut player) = playing.player.take() {
                if let Some(img) = player.take_image() {
                    cx.drop_image(img, window.as_deref_mut());
                }
                self.drop_player_in_background(player, cx);
            }
        }
    }

    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        self.tick_token = self.tick_token.wrapping_add(1);
        let token = self.tick_token;
        cx.spawn(async move |this, cx| {
            let mut paused_waits = 0u32;
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                let keep = this.update(cx, |page, cx| {
                    if page.tick_token != token {
                        return false;
                    }
                    let hidden = page.seen.is_none_or(|t| t.elapsed() > HIDDEN_PLAYER);
                    let Some(playing) = page.playing.as_mut() else {
                        return false;
                    };
                    let Some(player) = playing.player.as_mut() else {
                        // Still opening or seeking in the background: keep `seen` fresh if visible, or pause if hidden.
                        if hidden && !playing.paused {
                            playing.paused = true;
                        }
                        cx.notify();
                        return !hidden;
                    };
                    let mut finished_player = None;
                    if !playing.paused {
                        let now = player.time();
                        let over = player.finished() || playing.duration.is_some_and(|d| d > 0.0 && now >= d);
                        if over {
                            // Release ffmpeg decoders right away at EOF; replaying always seeks to 0:00.
                            let final_time = playing.duration.unwrap_or(now);
                            if let Some(mut done_player) = playing.player.take() {
                                if let Some(img) = done_player.take_image() {
                                    if let Some(prev) = playing.last_frame.replace(img) {
                                        cx.drop_image(prev, None);
                                    }
                                }
                                finished_player = Some(done_player);
                            }
                            playing.seek_time = final_time;
                            playing.paused = true;
                            playing.ended = true;
                            if let Some(done_player) = finished_player {
                                page.drop_player_in_background(done_player, cx);
                            }
                            cx.notify();
                            return false;
                        }
                        if hidden {
                            player.pause(true);
                            playing.paused = true;
                            cx.notify();
                            return false;
                        }
                        cx.notify();
                        return true;
                    }
                    // When paused right after a seek, keep refreshing briefly until the first frame arrives.
                    paused_waits += 1;
                    if playing.has_frame || paused_waits > 60 {
                        return false;
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn open_job(&mut self, job: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.close_player(Some(window), cx);
        self.seen = Some(Instant::now());
        let job_id = text(&job, "id").to_string();
        let title = job_title(&job);
        let data_dir = self.data_dir.clone();
        let open_token = self.open_token;
        let seek_token = self.seek_token;
        let open_cancel = Arc::new(AtomicBool::new(false));
        let probe_cancel = Arc::new(AtomicBool::new(false));
        self.open_cancel = open_cancel.clone();
        self.probe_cancel = probe_cancel.clone();
        self.player_error = None;
        self.playing = Some(Playing {
            job_id,
            title,
            file: None,
            player: None,
            last_frame: None,
            seek_time: 0.0,
            paused: false,
            ended: false,
            duration: None,
            has_frame: false,
        });
        self.start_ticker(cx);
        cx.notify();

        let guard = self.media_ops.start();
        cx.spawn(async move |this, cx| {
            let opened: Result<Option<(Player, PathBuf, PathBuf)>, String> = cx
                .background_spawn(async move {
                    let _guard = guard;
                    if open_cancel.load(Relaxed) {
                        return Ok(None);
                    }
                    let Some(file) = video_file(&job, data_dir.as_deref()) else {
                        return Ok(None);
                    };
                    let exe = media::ffmpeg_path()?;
                    let player = Player::open_cancelable(&exe, &file, 0.0, &open_cancel)?;
                    if open_cancel.load(Relaxed) {
                        drop(player);
                        return Ok(None);
                    }
                    Ok(Some((player, exe, file)))
                })
                .await;

            let mut opened = Some(opened);
            let updated = this.update(cx, |page, cx| {
                let Some(opened) = opened.take() else {
                    return;
                };
                if page.open_token != open_token || page.seek_token != seek_token {
                    if let Ok(Some((player, _, _))) = opened {
                        page.drop_player_in_background(player, cx);
                    }
                    return;
                }
                match opened {
                    Ok(Some((player, exe, file))) => {
                        let Some(playing) = page.playing.as_mut() else {
                            page.drop_player_in_background(player, cx);
                            return;
                        };
                        if playing.paused {
                            player.pause(true);
                        }
                        playing.file = Some(file.clone());
                        playing.player = Some(player);
                        playing.ended = false;
                        page.player_error = None;
                        page.start_ticker(cx);

                        let probe_guard = page.media_ops.start();
                        let probe_cancel = probe_cancel.clone();
                        cx.spawn(async move |this, cx| {
                            let duration = cx
                                .background_spawn(async move {
                                    let _guard = probe_guard;
                                    media::probe_duration_cancelable(&exe, &file, &probe_cancel, PROBE_TIMEOUT)
                                })
                                .await;
                            this.update(cx, |page, cx| {
                                if page.open_token == open_token {
                                    if let Some(playing) = page.playing.as_mut() {
                                        playing.duration = duration;
                                        cx.notify();
                                    }
                                }
                            })
                            .ok();
                        })
                        .detach();
                    }
                    Ok(None) => {
                        page.close_player(None, cx);
                    }
                    Err(e) => {
                        page.close_player(None, cx);
                        if !e.is_empty() {
                            page.player_error = Some(tx(cx, &e).to_string());
                        }
                    }
                }
                cx.notify();
            });
            if updated.is_err() {
                if let Some(Ok(Some((player, _, _)))) = opened.take() {
                    let _ = cx.background_spawn(async move { drop(player) }).await;
                }
            }
        })
        .detach();
    }

    fn toggle_pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(playing) = self.playing.as_mut() else {
            return;
        };
        if playing.paused {
            let at_end = playing.ended
                || playing.player.as_ref().is_some_and(|p| {
                    p.finished() || playing.duration.is_some_and(|d| d > 0.0 && p.time() >= d - 0.1)
                });
            if at_end {
                self.seek(0.0, true, window, cx);
                return;
            }
            playing.paused = false;
            if let Some(player) = playing.player.as_ref() {
                player.pause(false);
            }
            self.seen = Some(Instant::now());
            self.start_ticker(cx);
        } else {
            if let Some(player) = playing.player.as_ref() {
                player.pause(true);
            }
            playing.paused = true;
            self.tick_token = self.tick_token.wrapping_add(1);
        }
        cx.notify();
    }

    fn seek(&mut self, target: f64, force_play: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(playing) = self.playing.as_mut() else {
            return;
        };
        let Some(file) = playing.file.clone() else {
            return;
        };
        let to = clamp_seek(target, playing.duration);
        let paused = if force_play { false } else { playing.paused };
        playing.paused = paused;
        playing.ended = false;
        playing.seek_time = to;
        playing.has_frame = false;
        let mut old_player = playing.player.take();
        if let Some(old) = old_player.as_mut() {
            if let Some(img) = old.take_image() {
                if let Some(prev) = playing.last_frame.replace(img) {
                    cx.drop_image(prev, Some(window));
                }
            }
        }
        if let Some(old) = old_player {
            self.drop_player_in_background(old, cx);
        }

        self.tick_token = self.tick_token.wrapping_add(1);
        self.seek_token = self.seek_token.wrapping_add(1);
        self.open_cancel.store(true, Relaxed);
        let open_cancel = Arc::new(AtomicBool::new(false));
        self.open_cancel = open_cancel.clone();
        self.seen = Some(Instant::now());
        self.player_error = None;
        let open_token = self.open_token;
        let seek_token = self.seek_token;
        self.start_ticker(cx);
        cx.notify();

        let guard = self.media_ops.start();
        cx.spawn(async move |this, cx| {
            let opened: Result<Option<Player>, String> = cx
                .background_spawn(async move {
                    let _guard = guard;
                    if open_cancel.load(Relaxed) {
                        return Ok(None);
                    }
                    let exe = media::ffmpeg_path()?;
                    let player = Player::open_cancelable(&exe, &file, to, &open_cancel)?;
                    if open_cancel.load(Relaxed) {
                        drop(player);
                        return Ok(None);
                    }
                    Ok(Some(player))
                })
                .await;

            let mut opened = Some(opened);
            let updated = this.update(cx, |page, cx| {
                let Some(opened) = opened.take() else {
                    return;
                };
                if page.open_token != open_token || page.seek_token != seek_token {
                    if let Ok(Some(player)) = opened {
                        page.drop_player_in_background(player, cx);
                    }
                    return;
                }
                match opened {
                    Ok(Some(player)) => {
                        let Some(playing) = page.playing.as_mut() else {
                            page.drop_player_in_background(player, cx);
                            return;
                        };
                        if playing.paused {
                            player.pause(true);
                        }
                        playing.player = Some(player);
                        page.player_error = None;
                        page.start_ticker(cx);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        if !e.is_empty() {
                            page.player_error = Some(tx(cx, &e).to_string());
                        }
                        // nothing is opening any more: show Play and let the 33 ms ticker end
                        if let Some(playing) = page.playing.as_mut() {
                            playing.paused = true;
                        }
                        page.tick_token = page.tick_token.wrapping_add(1);
                    }
                }
                cx.notify();
            });
            if updated.is_err() {
                if let Some(Ok(Some(player))) = opened.take() {
                    let _ = cx.background_spawn(async move { drop(player) }).await;
                }
            }
        })
        .detach();
    }

    fn seek_by(&mut self, delta: f64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(playing) = self.playing.as_ref() else {
            return;
        };
        let raw = playing.current_time();
        let now = playing.duration.map(|d| raw.min(d)).unwrap_or(raw);
        self.seek(now + delta, false, window, cx);
    }

    fn player_panel(&self, playing: &Playing, frame: Option<Arc<RenderImage>>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground);

        let raw_time = playing.current_time();
        let duration = playing.duration;
        let now = duration.map(|d| raw_time.min(d)).unwrap_or(raw_time);
        let fraction = duration.filter(|&d| d > 0.0).map(|d| (now / d).clamp(0.0, 1.0) as f32).unwrap_or(0.0);
        let paused = playing.paused;

        let bar_bounds = self.bar_bounds.clone();
        let seek_bar = div()
            .id("result-seek")
            .relative()
            .w(px(WIDTH as f32))
            .h(px(12.))
            .rounded_md()
            .bg(picked)
            .cursor_pointer()
            .overflow_hidden()
            .child(div().h_full().w(px(fraction * WIDTH as f32)).bg(accent))
            .child(canvas(move |bounds, _, _| bar_bounds.set(bounds), |_, _, _, _| {}).absolute().inset_0().size_full())
            .on_click(cx.listener(|page, event: &ClickEvent, window, cx| {
                let bounds = page.bar_bounds.get();
                if bounds.size.width > px(0.) {
                    let ratio = ((event.position().x - bounds.origin.x) / bounds.size.width).clamp(0.0, 1.0) as f64;
                    if let Some(dur) = page.playing.as_ref().and_then(|p| p.duration) {
                        page.seek(ratio * dur, false, window, cx);
                    }
                }
            }));

        let picture = div()
            .w(px(WIDTH as f32))
            .h(px(HEIGHT as f32))
            .rounded_md()
            .bg(picked)
            .border_1()
            .border_color(line)
            .overflow_hidden()
            .children(frame.map(|f| img(f).w(px(WIDTH as f32)).h(px(HEIGHT as f32))));

        let controls = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new("result-play-pause")
                    .when(paused, |b| b.primary())
                    .label(if paused { tx(cx, "PLAY") } else { "⏸".into() })
                    .on_click(cx.listener(|page, _, window, cx| page.toggle_pause(window, cx))),
            )
            .child(
                Button::new("result-seek-start")
                    .label("0:00")
                    .on_click(cx.listener(|page, _, window, cx| page.seek(0.0, false, window, cx))),
            )
            .child(
                Button::new("result-seek-back")
                    .label("-10s")
                    .on_click(cx.listener(|page, _, window, cx| page.seek_by(-10.0, window, cx))),
            )
            .child(
                Button::new("result-seek-fwd")
                    .label("+10s")
                    .on_click(cx.listener(|page, _, window, cx| page.seek_by(10.0, window, cx))),
            )
            .child(div().text_sm().text_color(muted).child(format_clock(now, duration)));

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().child(playing.title.clone()))
                    .child(Button::new("result-stop").label(tx(cx, "STOP")).on_click(cx.listener(|page, _, window, cx| {
                        page.close_player(Some(window), cx);
                        cx.notify();
                    }))),
            )
            .child(picture)
            .child(seek_bar)
            .child(controls)
    }

    fn row(&self, job: &Value, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked) = (theme.border, theme.secondary);
        let id = text(job, "id").to_string();
        let title = job_title(job);
        let active = self.playing.as_ref().is_some_and(|p| p.job_id == id);

        let files: Vec<_> = job["files"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(kind, name)| {
                let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&id), encode(name.as_str()?)));
                Some(
                    Button::new(SharedString::from(format!("res-file-{id}-{kind}")))
                        .link()
                        .label(file_label(cx, kind))
                        .on_click(move |_, _, cx| cx.open_url(&link)),
                )
            })
            .collect();

        let play_btn = has_video(job).then(|| {
            let play_job = job.clone();
            Button::new(SharedString::from(format!("res-play-{id}")))
                .when(active, |b| b.primary())
                .label(tx(cx, "PLAY"))
                .on_click(cx.listener(move |page, _, window, cx| {
                    page.open_job(play_job.clone(), window, cx);
                }))
        });

        div()
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .py_1()
            .rounded_md()
            .border_b_1()
            .border_color(line)
            .when(active, |d| d.bg(picked))
            .child(div().w_40().child(text(job, "created").chars().take(19).collect::<String>().replace('T', " ")))
            .child(div().flex_1().child(title))
            .child(div().flex_1().flex().flex_wrap().gap_2().children(files))
            .children(play_btn)
    }
}

impl Render for ResultPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        if !self.poll_active {
            self.start_polling(cx);
        }
        let mut current_frame = None;
        if let Some(playing) = self.playing.as_mut() {
            if let Some(player) = playing.player.as_mut() {
                let (frame, old) = player.frame();
                if let Some(old) = old {
                    cx.drop_image(old, Some(window));
                }
                if frame.is_some() {
                    playing.has_frame = true;
                    if let Some(prev) = playing.last_frame.take() {
                        cx.drop_image(prev, Some(window));
                    }
                }
                current_frame = frame;
            }
            if current_frame.is_none() {
                current_frame = playing.last_frame.clone();
            }
        }

        let player_view = self.playing.as_ref().map(|p| self.player_panel(p, current_frame, cx));
        let rows: Vec<_> = self.jobs.iter().map(|j| self.row(j, cx)).collect();
        let (muted, danger) = (cx.theme().muted_foreground, cx.theme().danger);

        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(self.player_error.clone().map(|e| div().text_color(danger).child(e)))
            .children(self.jobs_error.clone().map(|e| div().text_color(danger).child(e)))
            .children(player_view)
            .when(rows.is_empty(), |d| d.child(div().text_color(muted).child(tx(cx, "NO_JOBS_YET"))))
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn filters_finished_jobs_only() {
        let list = json!([
            {"id": "a", "status": "running"},
            {"id": "b", "status": "done"},
            {"id": "c", "status": "error"},
            {"id": "d", "status": "done"}
        ]);
        let done = finished_jobs(&list);
        assert_eq!(done.len(), 2);
        assert_eq!(done[0]["id"], "b");
        assert_eq!(done[1]["id"], "d");
    }

    #[test]
    fn resolves_video_file_local_exported_or_url() {
        let base = std::env::temp_dir().join(format!("vt-result-test-{}", std::process::id()));
        let out = base.join("abc123").join("out");
        std::fs::create_dir_all(&out).unwrap();
        let local_mp4 = out.join("clip.mp4");
        std::fs::write(&local_mp4, b"mp4").unwrap();

        let job = json!({"id": "abc123", "files": {"video": "clip.mp4"}});
        assert_eq!(video_file(&job, Some(&base)).unwrap(), local_mp4);

        // Falls back to exported copy when data_dir is unknown
        let exported = base.join("clip.mp4");
        std::fs::write(&exported, b"mp4").unwrap();
        let job_exp = json!({"id": "abc123", "files": {"video": "clip.mp4"}, "exported": [exported.to_string_lossy()]});
        assert_eq!(video_file(&job_exp, None).unwrap(), exported);

        // Falls back to HTTP URL when neither local file exists
        let job_remote = json!({"id": "zzz", "files": {"video": "phim mới.mp4"}});
        let url = video_file(&job_remote, Some(&base)).unwrap();
        assert!(url.to_string_lossy().ends_with("/api/jobs/zzz/files/phim%20m%E1%BB%9Bi.mp4"));

        // Non-video jobs return None
        let job_srt = json!({"id": "sub1", "files": {"srt": "a.srt"}});
        assert_eq!(video_file(&job_srt, Some(&base)), None);
        assert!(!has_video(&job_srt));
        assert!(has_video(&job));
        assert!(!has_video(&json!({"id": "", "files": {"video": "clip.mp4"}})));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn clamps_seek_targets_and_formats_clock() {
        assert_eq!(clamp_seek(-5.0, Some(60.0)), 0.0);
        assert_eq!(clamp_seek(f64::NAN, Some(60.0)), 0.0);
        assert!((clamp_seek(90.0, Some(60.0)) - 59.9).abs() < 1e-6);
        assert_eq!(clamp_seek(25.0, None), 25.0);

        assert_eq!(format_clock(12.8, Some(90.0)), "00:12 / 01:30");
        assert_eq!(format_clock(95.0, Some(90.0)), "01:30 / 01:30");
        assert_eq!(format_clock(3661.0, None), "1:01:01");
    }
}
