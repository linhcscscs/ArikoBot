//! Live screen translation (mirroring frontend/src/modules/translate/ScreenPage.jsx + screen/Region.jsx):
//! the whole desktop is grabbed with BitBlt (no window/tab picker dialog, as docs/specs/gpui-18.md §3
//! allows for the native window), the page holds up to eight areas each with its own language pair and
//! pace, every due area is cropped, JPEG-ed (quality 90, longest side ≤ 1600 px) and posted to
//! `POST /api/screen`; a fingerprint of a 48×27 grey copy skips frames nobody changed.
//!
//! Skipped on purpose (spec §4, "điều kiện SKIP"): the click-through overlay over the desktop. The
//! gpui window has no click-through option and a transparent always-on-top layer over the user's own
//! screen cannot be proven without the owner's hardware test, so v1 draws nothing over the desktop:
//! the `overlay` / `size` / `opacity` fields stay in the shared `vt-screen` preference (the web page
//! still reads them) and the translations show inside the "Bản dịch" card of this window, listed per
//! area. `Ctrl+Shift+T` therefore has no effect here either.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{atomic::{AtomicU64, Ordering::Relaxed}, Arc};
use std::time::{Duration, Instant};

use gpui::{
    canvas, div, img, prelude::*, px, AnyElement, AnyView, App, Bounds, Context, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, RenderImage, SharedString, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    ActiveTheme, Disableable as _, Sizable as _,
};
use image::{Frame, RgbaImage};
use serde_json::{json, Value};

use crate::capture;
use crate::kit::{self, request, request_post_bytes, said, tx, tx_with, Method};
use crate::pages::settings::PROVIDERS;
use crate::pages::source::{self, CommonSettings, LANGS};

/// A page the menu has left is not drawn: sharing stops once this long has passed.
const HIDDEN: Duration = Duration::from_secs(7);
const PREF_KEY: &str = "vt-screen";
/// ScreenPage.jsx:57 — eight areas at most.
const AREA_MAX: usize = 8;
/// The preview frame of the desktop, the same box the OCR region picker uses on the video page.
const REGION_W: f32 = 420.0;
const REGION_H: f32 = 236.0;
/// A grabbed frame is worth about this many pixels wide (ScreenPage.jsx:35).
const MAX_SIDE: u32 = 1600;
/// One BitBlt covers the preview and the due area; the preview refreshes about once a second.
const PREVIEW_EVERY: Duration = Duration::from_millis(1000);

const DELAYS: [(&str, &str); 6] = [
    ("300", "N_0_3_SECONDS"),
    ("500", "N_0_5_SECONDS"),
    ("1000", "N_1_SECOND"),
    ("2000", "N_2_SECONDS"),
    ("5000", "N_5_SECONDS"),
    ("10000", "N_10_SECONDS"),
];
const SIZES: [(&str, &str); 5] = [("0", "MATCH_THE_ORIGINAL"), ("14", "14"), ("18", "18"), ("24", "24"), ("32", "32")];
const OPACITIES: [(&str, &str); 4] = [("0.4", "40%"), ("0.6", "60%"), ("0.8", "80%"), ("1", "100%")];

#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub id: String,
    pub on: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub src: String,
    pub tgt: String,
    pub delay: String,
}

static REGION_SEQ: AtomicU64 = AtomicU64::new(0);

/// `area()` of the web page: the whole screen, English into Vietnamese, one second apart.
fn area(like: Option<&Region>) -> Region {
    Region {
        id: format!("{}{:x}", source::now_id(), REGION_SEQ.fetch_add(1, Relaxed)),
        on: true,
        x: 0.,
        y: 0.,
        w: 1.,
        h: 1.,
        src: like.map(|r| r.src.clone()).unwrap_or_else(|| "en".into()),
        tgt: like.map(|r| r.tgt.clone()).unwrap_or_else(|| "vi".into()),
        delay: like.map(|r| r.delay.clone()).unwrap_or_else(|| "1000".into()),
    }
}

fn whole(r: &Region) -> bool {
    r.x == 0. && r.y == 0. && r.w == 1. && r.h == 1.
}

#[derive(Clone, Debug, PartialEq)]
struct ScreenPrefs {
    ai: bool,
    overlay: bool,
    size: String,
    opacity: String,
    regions: Vec<Region>,
}

/// `load()` of the web page: defaults, then whatever the saved object holds; a region list missing
/// or emptied falls back to the single whole-screen area.
fn parse_screen(raw: &str) -> ScreenPrefs {
    let saved = serde_json::from_str::<Value>(raw).unwrap_or(Value::Null);
    let region_of = |j: &Value| -> Option<Region> {
        let num = |k: &str, d: f32| j[k].as_f64().map(|v| v as f32).unwrap_or(d);
        let s = |k: &str, d: &str| j[k].as_str().unwrap_or(d).to_string();
        Some(Region {
            id: s("id", ""),
            on: j["on"].as_bool().unwrap_or(true),
            x: num("x", 0.).clamp(0., 1.),
            y: num("y", 0.).clamp(0., 1.),
            w: num("w", 1.).clamp(0., 1.),
            h: num("h", 1.).clamp(0., 1.),
            src: s("src", "en"),
            tgt: s("tgt", "vi"),
            delay: s("delay", "1000"),
        })
    };
    let mut regions: Vec<Region> = saved["regions"].as_array().map(|a| a.iter().filter_map(region_of).collect()).unwrap_or_default();
    if regions.is_empty() {
        regions.push(area(None));
    }
    regions.truncate(AREA_MAX);
    for r in regions.iter_mut() {
        if r.id.is_empty() {
            r.id = area(None).id;
        }
    }
    ScreenPrefs {
        ai: saved["ai"].as_bool().unwrap_or(false),
        overlay: saved["overlay"].as_bool().unwrap_or(true),
        size: saved["size"].as_str().unwrap_or("0").to_string(),
        opacity: saved["opacity"].as_str().unwrap_or("0.8").to_string(),
        regions,
    }
}

fn screen_pref_json(p: &ScreenPrefs) -> Value {
    let regions: Vec<Value> = p
        .regions
        .iter()
        .map(|r| json!({"id": r.id, "on": r.on, "x": r.x, "y": r.y, "w": r.w, "h": r.h, "src": r.src, "tgt": r.tgt, "delay": r.delay}))
        .collect();
    json!({"ai": p.ai, "overlay": p.overlay, "size": p.size, "opacity": p.opacity, "regions": regions})
}

/// What to write: `vt-screen` as stored now with each setting this page changed since it read `seen` (the areas
/// count as one setting); a setting changed elsewhere and not here stays.
fn screen_write(fresh: &ScreenPrefs, seen: &ScreenPrefs, mine: &ScreenPrefs) -> ScreenPrefs {
    fn pick<T: PartialEq + Clone>(fresh: &T, seen: &T, mine: &T) -> T {
        if mine != seen { mine.clone() } else { fresh.clone() }
    }
    ScreenPrefs {
        ai: pick(&fresh.ai, &seen.ai, &mine.ai),
        overlay: pick(&fresh.overlay, &seen.overlay, &mine.overlay),
        size: pick(&fresh.size, &seen.size, &mine.size),
        opacity: pick(&fresh.opacity, &seen.opacity, &mine.opacity),
        regions: pick(&fresh.regions, &seen.regions, &mine.regions),
    }
}

/// `add` of the web page: the first drawn area replaces the untouched whole-screen one, the newest
/// copy inherits the previous area's languages and pace, eight areas is the ceiling.
fn add_region(regions: &mut Vec<Region>, drawn: [f32; 4]) {
    let like = regions.last().cloned();
    if regions.len() == 1 && whole(&regions[0]) {
        regions.clear();
    }
    let mut r = area(like.as_ref());
    r.x = drawn[0];
    r.y = drawn[1];
    r.w = drawn[2];
    r.h = drawn[3];
    if regions.len() < AREA_MAX {
        regions.push(r);
    }
}

/// `remove` of the web page: the list never ends up empty.
fn remove_region(regions: &mut Vec<Region>, id: &str) {
    if regions.len() > 1 {
        regions.retain(|r| r.id != id);
    } else {
        *regions = vec![area(None)];
    }
}

/// `Frame` of `ScreenController` (Screen.cs:36): image/src/tgt plus the refine four when chosen.
fn screen_body(image: &str, src: &str, tgt: &str, ai: bool, common: Option<&CommonSettings>) -> Value {
    let mut body = json!({"image": image, "src": src, "tgt": tgt});
    if let Some(c) = common.filter(|_| ai).filter(|c| !c.refine.is_empty()) {
        body["refine"] = json!(c.refine);
        body["model"] = json!(c.rmodel);
        body["url"] = json!(c.rurl);
        body["key"] = json!(c.rkey);
    }
    body
}

/// screen.py: `{regions: [{bbox: [x0,y0,x1,y1], source, text}]}` — pixels of the sent image; an
/// `error` line or unreadable output is the message to show.
fn parse_screen_answer(raw: &[u8]) -> Result<Vec<(String, String, [f64; 4])>, String> {
    let value: Value = serde_json::from_slice(raw).unwrap_or(Value::Null);
    if let Some(error) = value["error"].as_str().filter(|s| !s.is_empty()) {
        return Err(error.to_string());
    }
    let mut out = Vec::new();
    for r in value["regions"].as_array().into_iter().flatten() {
        let mut bbox = [0.; 4];
        for (slot, v) in r["bbox"].as_array().into_iter().flatten().take(4).enumerate() {
            bbox[slot] = v.as_f64().unwrap_or(0.);
        }
        let text = r["text"].as_str().unwrap_or_default().to_string();
        if text.is_empty() {
            continue;
        }
        out.push((text, r["source"].as_str().unwrap_or_default().to_string(), bbox));
    }
    Ok(out)
}

/// JSX:112-114 — a pixel box on the sent crop becomes a fraction of the screen inside the area.
fn map_bbox([x0, y0, x1, y1]: [f64; 4], r: &Region, canvas_w: f32, canvas_h: f32) -> [f32; 4] {
    if canvas_w <= 0. || canvas_h <= 0. {
        return [r.x, r.y, 0., 0.];
    }
    [
        r.x + (x0 as f32 / canvas_w) * r.w,
        r.y + (y0 as f32 / canvas_h) * r.h,
        ((x1 - x0) as f32 / canvas_w) * r.w,
        ((y1 - y0) as f32 / canvas_h) * r.h,
    ]
}

/// `changed()` of the web page: no previous print is a change; so is more than three 48×27 points
/// moving by more than 45.
fn print_changed(prev: Option<&[u32]>, now: &[u32]) -> bool {
    match prev {
        None => true,
        Some(old) => {
            let moved = old.iter().zip(now).filter(|(a, b)| a.abs_diff(**b) > 45).count();
            moved > 3
        }
    }
}

/// The crop of one area in screen pixels, clamped into the grab and never empty.
fn region_rect(w: u32, h: u32, r: &Region) -> (u32, u32, u32, u32) {
    let x = (r.x.clamp(0., 1.) * w as f32) as u32;
    let y = (r.y.clamp(0., 1.) * h as f32) as u32;
    let cw = (r.w.clamp(0., 1.) * w as f32).round().max(1.).clamp(1., (w - x).max(1) as f32) as u32;
    let ch = (r.h.clamp(0., 1.) * h as f32).round().max(1.).clamp(1., (h - y).max(1) as f32) as u32;
    (x, y, cw, ch)
}

/// Crop one area out of the BGRA grab, shrink it to the MAX_SIDE cap and hand back real RGB
/// (the swap also makes the channel sums of `fingerprint` match the web's red-channel-plus-all order).
fn crop_rgb(bgra: &[u8], w: u32, h: u32, rect: (u32, u32, u32, u32)) -> Option<image::RgbImage> {
    let (x, y, cw, ch) = rect;
    // only the rows of the area are copied, not the whole desktop
    let (w, h, x, y, cw, ch) = (w as usize, h as usize, x as usize, y as usize, cw as usize, ch as usize);
    if bgra.len() < w * h * 4 || x + cw > w || y + ch > h {
        return None;
    }
    let mut cut = Vec::with_capacity(cw * ch * 4);
    for row in y..y + ch {
        let start = (row * w + x) * 4;
        cut.extend_from_slice(&bgra[start..start + cw * 4]);
    }
    let (cw, ch) = (cw as u32, ch as u32);
    let crop = RgbaImage::from_raw(cw, ch, cut)?;
    let scale = 1.0f32.min(MAX_SIDE as f32 / (cw as f32).max(1.));
    let nw = (cw as f32 * scale).round().max(1.) as u32;
    let nh = (ch as f32 * scale).round().max(1.) as u32;
    let resized = image::imageops::resize(&crop, nw, nh, image::imageops::FilterType::Triangle);
    // the bytes are BGRA while gpui would want exactly that: this one goes to the JPEG encoder, so swap
    let mut rgb = image::DynamicImage::ImageRgba8(resized).to_rgb8();
    rgb.pixels_mut().for_each(|p| p.0.swap(0, 2));
    Some(rgb)
}

/// The 48×27 grey fingerprint of a crop, summed over the channels (ScreenPage.jsx:23-31).
fn fingerprint(img: &image::RgbImage) -> Vec<u32> {
    let small = image::imageops::resize(img, 48, 27, image::imageops::FilterType::Triangle);
    small.pixels().map(|p| p.0.iter().map(|&v| v as u32).sum()).collect()
}

/// JPEG quality 90 as base64 — the payload `POST /api/screen` reads.
fn jpeg_b64(img: &image::RgbImage) -> Option<String> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(img)
        .ok()
        .map(|_| capture::b64(&out))
}

/// Everything the tick needs to decide about one area, computed off the UI thread.
struct Grabbed {
    id: String,
    key: String,
    print: Vec<u32>,
    image_b64: Option<String>,
    canvas_w: u32,
    canvas_h: u32,
    region: Region,
}

struct GrabDone {
    error: Option<String>,
    grabbed: Option<Grabbed>,
    /// the whole desktop as BGRA, when the preview asked for a refresh
    preview: Option<(u32, u32, Vec<u8>)>,
}

/// What a region line holds for the card and, later, any overlay.
struct Line {
    text: String,
    source: String,
    // kept for the on-screen overlay (spec §4), which this page does not draw yet
    #[allow(dead_code)]
    rect: [f32; 4],
}

/// One area's question to the worker, kept while its answer is in flight.
struct Pending {
    key: String,
    print: Vec<u32>,
    canvas_w: f32,
    canvas_h: f32,
    region: Region,
}

struct ScreenPage {
    p: ScreenPrefs,
    /// `vt-screen` as last read or written: a save sends only what differs from it
    seen: ScreenPrefs,
    /// `seen` before the write on its way: put back if that write fails, so the next save still sends its fields
    seen_before: Option<ScreenPrefs>,
    prefs_loaded: bool,
    prefs_loading: bool,
    common: Option<CommonSettings>,
    setup_ready: bool,
    setup_check_at: Option<Instant>,
    warm_done: bool,
    sharing: bool,
    starting: bool,
    /// a grab or a post is in flight — one frame at a time, the worker is single-lined
    busy: bool,
    due: HashMap<String, Instant>,
    known: HashMap<String, (Vec<u32>, String)>,
    results: HashMap<String, Vec<Line>>,
    pending: Option<Pending>,
    preview: Option<Arc<RenderImage>>,
    preview_at: Option<Instant>,
    status: Option<String>,
    token: u64,
    open: Option<String>,
    region_bounds: Rc<Cell<Bounds<Pixels>>>,
    drag_from: Option<(f32, f32)>,
    drag_live: Option<[f32; 4]>,
    drawn_at: Option<Instant>,
}

pub fn new(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.on_app_quit(|page: &mut ScreenPage, _| {
            page.sharing = false;
            page.token += 1;
            async {}
        })
        .detach();
        let p = parse_screen("");
        ScreenPage {
            seen: p.clone(),
            seen_before: None,
            p,
            prefs_loaded: false,
            prefs_loading: false,
            common: None,
            setup_ready: false,
            setup_check_at: None,
            warm_done: false,
            sharing: false,
            starting: false,
            busy: false,
            due: HashMap::new(),
            known: HashMap::new(),
            results: HashMap::new(),
            pending: None,
            preview: None,
            preview_at: None,
            status: None,
            token: 0,
            open: None,
            region_bounds: Rc::new(Cell::new(Bounds::default())),
            drag_from: None,
            drag_live: None,
            drawn_at: None,
        }
    })
    .into()
}

impl ScreenPage {
    // ----------------------------------------------------------------- data

    fn load_prefs(&mut self, cx: &mut Context<Self>) {
        if self.prefs_loading {
            return;
        }
        self.prefs_loading = true;
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            page.prefs_loading = false;
            match answer {
                Ok(prefs) => {
                    page.p = parse_screen(prefs["values"][PREF_KEY].as_str().unwrap_or("{}"));
                    page.seen = page.p.clone();
                    page.common = Some(source::parse_common_settings(&prefs));
                    page.prefs_loaded = true;
                }
                Err(e) => page.status = Some(e),
            }
            cx.notify();
        });
    }

    fn save_pref(&mut self, cx: &mut Context<Self>) {
        if !self.prefs_loaded {
            return; // nothing was read yet: a write now would put the defaults over the saved areas
        }
        // over `vt-screen` as stored now: the web may have changed another setting or the areas meanwhile
        kit::put_prefs_fresh(
            cx,
            |page: &mut Self, prefs, _| {
                let fresh = prefs["values"][PREF_KEY].as_str().map_or_else(|| page.seen.clone(), parse_screen);
                page.p = screen_write(&fresh, &page.seen, &page.p);
                page.seen_before = Some(std::mem::replace(&mut page.seen, page.p.clone()));
                Some(json!({"values": {PREF_KEY: screen_pref_json(&page.p).to_string()}}))
            },
            |page, answer, _| {
                let before = page.seen_before.take();
                if let Err(e) = answer {
                    if let Some(before) = before {
                        page.seen = before; // the screen keeps the edit; the next save sends it again
                    }
                    page.status = Some(e);
                }
            },
        );
    }

    fn check_setup(&mut self, cx: &mut Context<Self>) {
        self.setup_check_at = Some(Instant::now());
        request(cx, Method::Get, "/api/setup", |page, answer, cx| {
            if let Ok(s) = answer {
                page.setup_ready = s["state"].as_str().unwrap_or_default() == "ready";
            }
            cx.notify();
        });
    }

    /// `ask('')` of JSX:86-89 — load the models while the areas are being chosen.
    fn warm(&mut self, cx: &mut Context<Self>) {
        if self.warm_done || !self.prefs_loaded || !self.setup_ready {
            return;
        }
        self.warm_done = true;
        let r = &self.p.regions[0];
        let body = screen_body("", &r.src, &r.tgt, false, None);
        request(cx, Method::Post(body), "/api/screen", |_, answer, _| {
            let _ = answer; // the first frame reports anything that matters
        });
    }

    // ----------------------------------------------------------------- session

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.starting || self.sharing {
            return;
        }
        self.starting = true;
        self.token += 1;
        let token = self.token;
        cx.notify();
        // the honest guard: a BitBlt probe right now answers whether this machine can share at all
        // (off the UI thread, like every later grab)
        cx.spawn(async move |this, cx| {
            let got = cx.background_spawn(async move { capture::grab_desktop() }).await;
            this.update(cx, |page: &mut ScreenPage, cx| {
                if page.token != token || !page.starting {
                    return; // Stop was pressed while the probe ran
                }
                match got {
                    Ok((w, h, bgra)) => {
                        page.set_preview(w, h, bgra, cx);
                        page.preview_at = Some(Instant::now());
                        page.sharing = true;
                        page.starting = false;
                        page.busy = false;
                        page.status = None;
                        page.results.clear();
                        page.known.clear();
                        page.due.clear();
                        page.token += 1;
                        page.ensure_tick(cx);
                    }
                    Err(e) => {
                        page.starting = false;
                        page.status = Some(tx(cx, &e).to_string());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.token += 1;
        let was = self.sharing;
        self.sharing = false;
        self.starting = false;
        self.busy = false;
        self.pending = None;
        self.results.clear();
        self.known.clear();
        self.due.clear();
        if let Some(old) = self.preview.take() {
            cx.drop_image(old, None);
        }
        self.preview_at = None;
        self.status = None;
        if was {
            // JSX:67 catches the stop call and forgets
            request(cx, Method::Delete, "/api/screen", |_, _, _| {});
        }
        cx.notify();
    }

    /// The 100 ms tick of the web page: one frame in flight, the area that waited longest goes first.
    fn ensure_tick(&mut self, cx: &mut Context<Self>) {
        let token = self.token;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            let keep = this.update(cx, |page: &mut ScreenPage, cx| {
                if page.token != token || !page.sharing {
                    return false;
                }
                if page.drawn_at.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.stop(cx);
                    return false;
                }
                page.tick_once(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn refine_flag(&self) -> bool {
        self.p.ai && self.common.as_ref().is_some_and(|c| !c.refine.is_empty())
    }

    fn tick_once(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let now = Instant::now();
        let due = |r: &Region| self.due.get(&r.id).is_none_or(|d| *d <= now);
        let mut candidate: Option<&Region> = None;
        for r in self.p.regions.iter().filter(|r| r.on && due(r)) {
            match candidate {
                // no entry sorts first: `None < Some(_)`
                Some(best) if self.due.get(&best.id) <= self.due.get(&r.id) => {}
                _ => candidate = Some(r),
            }
        }
        let want_preview = self.preview_at.is_none_or(|t| t.elapsed() >= PREVIEW_EVERY);
        if candidate.is_none() && !want_preview {
            return;
        }
        self.busy = true;
        let ai = self.refine_flag();
        let snap = candidate.map(|r| {
            let x = r.clone();
            (x, format!("{},{},{},{},{},{},{}", r.x, r.y, r.w, r.h, r.src, r.tgt, ai))
        });
        let token = self.token;
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    let (w, h, bgra) = match capture::grab_desktop() {
                        Ok(got) => got,
                        Err(e) => {
                            return GrabDone { error: Some(e), grabbed: None, preview: None };
                        }
                    };
                    let grabbed = snap.map(|(r, key)| {
                        let rect = region_rect(w, h, &r);
                        let crop = crop_rgb(&bgra, w, h, rect);
                        let print = crop.as_ref().map(fingerprint).unwrap_or_default();
                        let image_b64 = crop.as_ref().and_then(jpeg_b64);
                        let (cw, ch) = crop.map(|c| (c.width(), c.height())).unwrap_or((1, 1));
                        Grabbed { id: r.id.clone(), key, print, image_b64, canvas_w: cw, canvas_h: ch, region: r }
                    });
                    GrabDone { error: None, grabbed, preview: want_preview.then(|| (w, h, bgra)) }
                })
                .await;
            this.update(cx, |page: &mut ScreenPage, cx| {
                // a finished grab for a session that already stopped is simply dropped
                if page.token == token && page.sharing {
                    page.after_grab(done, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn after_grab(&mut self, done: GrabDone, cx: &mut Context<Self>) {
        self.busy = false;
        if let Some(e) = done.error {
            self.status = Some(tx(cx, &e).to_string());
            return;
        }
        if let Some((w, h, bgra)) = done.preview {
            self.set_preview(w, h, bgra, cx);
            self.preview_at = Some(Instant::now());
        }
        let Some(g) = done.grabbed else { return };
        // the area may have been redrawn or switched off while the grab ran
        let Some(live) = self.p.regions.iter().find(|r| r.id == g.id).filter(|r| r.on).cloned() else { return };
        self.due.insert(g.id.clone(), Instant::now() + delay_of(&g.region));
        let was = self.known.get(&g.id);
        let key_same = was.is_some_and(|(_, k)| *k == g.key);
        let changed = !key_same || print_changed(was.map(|(p, _)| p.as_slice()), &g.print);
        if !changed {
            return;
        }
        let Some(image) = g.image_b64 else { return };
        if self.status.as_deref().unwrap_or_default().is_empty() {
            self.status = Some(tx(cx, "READING_TEXT_FIRST_TIME_MODELS_MUST").to_string());
        }
        self.busy = true;
        self.pending = Some(Pending { key: g.key, print: g.print, canvas_w: g.canvas_w as f32, canvas_h: g.canvas_h as f32, region: live.clone() });
        let id = g.id.clone();
        let body = screen_body(&image, &g.region.src, &g.region.tgt, self.refine_flag(), self.common.as_ref());
        let token = self.token;
        request_post_bytes(cx, body, "/api/screen", move |page, answer, cx| {
            if page.token != token {
                return; // an answer of a session that stopped: the new one has its own frame in flight
            }
            page.after_send(&id, answer, cx);
        });
    }

    fn after_send(&mut self, id: &str, answer: Result<Vec<u8>, (Option<u16>, String)>, cx: &mut Context<Self>) {
        self.busy = false;
        let Some(pending) = self.pending.take() else {
            return;
        };
        match answer {
            Ok(bytes) => match parse_screen_answer(&bytes) {
                Err(e) => self.status = Some(said(cx, &e).to_string()),
                Ok(list) => {
                    let lines: Vec<Line> = list
                        .into_iter()
                        .map(|(text, source, bbox)| Line { text, source, rect: map_bbox(bbox, &pending.region, pending.canvas_w, pending.canvas_h) })
                        .collect();
                    self.known.insert(id.to_string(), (pending.print, pending.key));
                    self.due.insert(id.to_string(), Instant::now() + delay_of(&pending.region));
                    self.results.insert(id.to_string(), lines);
                    self.status = None;
                }
            },
            // the worker is busy with a frame (the web page might be sharing it): silent, JSX:118
            Err((Some(429), _)) => {}
            Err((_, e)) => self.status = Some(e),
        }
    }

    fn set_preview(&mut self, w: u32, h: u32, bgra: Vec<u8>, cx: &mut Context<Self>) {
        let Some(pixels) = RgbaImage::from_raw(w, h, bgra) else { return };
        let image = Arc::new(RenderImage::new(vec![Frame::new(pixels)]));
        if let Some(old) = self.preview.replace(image) {
            cx.drop_image(old, None);
        }
    }

    fn apply_drag(&mut self, pos: gpui::Point<Pixels>) {
        let Some((x0, y0)) = self.drag_from else {
            return;
        };
        let bounds = self.region_bounds.get();
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return;
        }
        let x1 = ((pos.x - bounds.origin.x) / bounds.size.width).clamp(0.0, 1.0);
        let y1 = ((pos.y - bounds.origin.y) / bounds.size.height).clamp(0.0, 1.0);
        let w = (x1 - x0).abs();
        let h = (y1 - y0).abs();
        self.drag_live = Some([x0.min(x1), y0.min(y1), w, h]);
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

    fn picker(
        &self,
        id: String,
        current: &str,
        options: &[(String, SharedString)],
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, String, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let (line, picked, accent) = (cx.theme().border, cx.theme().muted, cx.theme().primary);
        let label = options
            .iter()
            .find(|(v, _)| v == current)
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| current.into());
        let open = self.open.as_deref() == Some(id.as_str());
        let head_id = format!("sc-{id}-head");
        let head = div()
            .id(SharedString::from(head_id))
            .px_3()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(line)
            .cursor_pointer()
            .text_sm()
            .when(open, |d| d.bg(picked).text_color(accent))
            .child(label)
            .on_click(cx.listener({
                let id = id.clone();
                move |page, _, _, cx| {
                page.open = if page.open.as_deref() == Some(id.as_str()) { None } else { Some(id.clone()) };
                cx.notify();
                }
            }));
        let pick = Rc::new(pick);
        let panel = open.then(|| {
            let mut rows: Vec<AnyElement> = Vec::new();
            for (value, label) in options {
                let row_id = format!("sc-{id}-{value}");
                let chosen = *value == current;
                let take = value.clone();
                let pick = pick.clone();
                rows.push(
                    div()
                        .id(SharedString::from(row_id))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(chosen, |d| d.bg(picked).text_color(accent))
                        .child(label.clone())
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.open = None;
                            pick(page, take.clone(), cx);
                        }))
                        .into_any_element(),
                );
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(rows)
        });
        div().flex().flex_col().gap_1().child(head).children(panel).into_any_element()
    }
}

fn delay_of(r: &Region) -> Duration {
    Duration::from_millis(r.delay.parse::<f64>().unwrap_or(1000.).clamp(200., 60_000.) as u64)
}

impl Render for ScreenPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let back = self.drawn_at.is_none_or(|t| t.elapsed() > HIDDEN);
        self.drawn_at = Some(Instant::now());
        if back {
            self.load_prefs(cx);
            if self.setup_check_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                self.check_setup(cx);
            }
            self.warm(cx);
        }
        let (muted, line, accent, bg) =
            (cx.theme().muted_foreground, cx.theme().border, cx.theme().primary, cx.theme().background);
        let refine = self.common.as_ref().map(|c| c.refine.clone()).unwrap_or_default();
        let provider = source_provider_name(&refine, cx);
        let ai_arg = if refine.is_empty() { String::new() } else { format!(" ({provider})") };
        let lang_opts: Vec<(String, SharedString)> =
            LANGS.iter().map(|(code, lbl)| (code.to_string(), lbl.show(cx))).collect();
        let delay_opts: Vec<(String, SharedString)> =
            DELAYS.iter().map(|(v, c)| (v.to_string(), tx(cx, c))).collect();
        let size_opts: Vec<(String, SharedString)> = SIZES.iter().map(|(v, c)| (v.to_string(), tx(cx, c))).collect();
        let opacity_opts: Vec<(String, SharedString)> = OPACITIES.iter().map(|(v, c)| (v.to_string(), (*c).into())).collect();

        let control_card = self
            .card(tx(cx, "SCREEN_TO_TRANSLATE"), cx)
            .child(
                Checkbox::new("sc-ai")
                    .checked(self.p.ai && !refine.is_empty())
                    .label(tx_with(cx, "USE_EXTERNAL_AI_BETTER_WORDING", &[&ai_arg]))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.p.ai = *on;
                        page.save_pref(cx);
                        cx.notify();
                    })),
            )
            .child(Self::hint(tx(cx, "TRANSLATION_OFFLINE_BY_DEFAULT_EXTERNAL_AI"), cx))
            .child(
                Checkbox::new("sc-overlay")
                    .checked(self.p.overlay)
                    .label(tx(cx, "OVERLAY_TRANSLATION_SCREEN_MOUSE_KEYBOARD_PASS"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.p.overlay = *on;
                        page.save_pref(cx);
                        cx.notify();
                    })),
            )
            // the overlay itself is skipped in native v1 (spec §4) — the box keeps the shared
            // preference honest for the web page; lines appear in the card at the foot instead
            .child(Self::hint(tx(cx, "TEXT_AREA_TRANSLATE_DRAG_FRAME_NONE"), cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(self.picker("size".into(), &self.p.size, &size_opts, cx, |page, value, cx| {
                        page.p.size = value;
                        page.save_pref(cx);
                        cx.notify();
                    }))
                    .child(self.picker(
                        "opacity".into(),
                        &self.p.opacity,
                        &opacity_opts,
                        cx,
                        |page, value, cx| {
                            page.p.opacity = value;
                            page.save_pref(cx);
                            cx.notify();
                        },
                    )),
            )
            .child(
                div().flex().items_center().gap_2().when(!self.sharing, |d| {
                    d.child(
                        Button::new("sc-start")
                            .primary()
                            .label(tx(cx, "START_TRANSLATING_THE_SCREEN"))
                            .disabled(!self.setup_ready || self.starting)
                            .on_click(cx.listener(|page, _, _, cx| page.start(cx))),
                    )
                })
                .when(self.sharing, |d| {
                    d.child(Button::new("sc-stop").label(tx(cx, "STOP")).on_click(cx.listener(|page, _, _, cx| page.stop(cx))))
                }),
            )
            .children(self.status.clone().map(|s| div().text_sm().text_color(muted).child(s)));

        // the preview frame: the newest BitBlt, with one numbered box per area, drag adds one
        let bounds_cell = self.region_bounds.clone();
        let boxes: Vec<AnyElement> = self
            .p
            .regions
            .iter()
            .enumerate()
            .filter(|(_, r)| r.on)
            .map(|(i, r)| {
                div()
                    .absolute()
                    .left(px(r.x * REGION_W))
                    .top(px(r.y * REGION_H))
                    .w(px(r.w * REGION_W))
                    .h(px(r.h * REGION_H))
                    .border_2()
                    .border_color(accent)
                    .bg(accent.opacity(0.15))
                    .child(div().text_xs().text_color(accent).child((i + 1).to_string()))
                    .into_any_element()
            })
            .collect();
        let drawing = self.drag_live.filter(|_| self.drag_from.is_some()).map(|[x, y, w, h]| {
            div()
                .absolute()
                .left(px(x * REGION_W))
                .top(px(y * REGION_H))
                .w(px(w * REGION_W))
                .h(px(h * REGION_H))
                .border_1()
                .border_color(accent)
                .bg(accent.opacity(0.1))
        });
        let canvas_box = div()
            .id("sc-region-box")
            .relative()
            .w(px(REGION_W))
            .h(px(REGION_H))
            .rounded_md()
            .bg(bg)
            .border_1()
            .border_color(line)
            .overflow_hidden()
            .cursor_pointer()
            .child(canvas(move |b, _, _| bounds_cell.set(b), |_, _, _, _| {}).absolute().inset_0().size_full())
            .children(self.preview.clone().map(|image| img(image).absolute().inset_0().size_full()))
            .children(boxes)
            .children(drawing)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|page, ev: &MouseDownEvent, _, cx| {
                    let b = page.region_bounds.get();
                    if b.size.width > px(0.) && b.size.height > px(0.) {
                        let x = ((ev.position.x - b.origin.x) / b.size.width).clamp(0.0, 1.0);
                        let y = ((ev.position.y - b.origin.y) / b.size.height).clamp(0.0, 1.0);
                        page.drag_from = Some((x, y));
                        page.drag_live = None;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|page, ev: &MouseMoveEvent, _, cx| {
                if ev.dragging() && page.drag_from.is_some() {
                    page.apply_drag(ev.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|page, ev: &MouseUpEvent, _, cx| {
                    if page.drag_from.is_some() {
                        page.apply_drag(ev.position);
                        page.finish_drag(cx);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|page, ev: &MouseUpEvent, _, cx| {
                    if page.drag_from.is_some() {
                        page.apply_drag(ev.position);
                        page.finish_drag(cx);
                    }
                }),
            );

        let region_rows: Vec<AnyElement> = self
            .p
            .regions
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let id = r.id.clone();
                let mark = whole(r);
                let whole_word = tx(cx, "WHOLE_SCREEN").to_string();
                let mark = if mark { format!(" {whole_word}") } else { String::new() };
                let area_label = tx_with(cx, "AREA", &[&(i + 1).to_string(), &mark]);
                let check = Checkbox::new(SharedString::from(format!("sc-on-{id}")))
                    .checked(r.on)
                    .label(area_label)
                    .on_click(cx.listener(move |page, on: &bool, _, cx| {
                        if let Some(x) = page.p.regions.iter_mut().find(|x| x.id == id) {
                            x.on = *on;
                            page.save_pref(cx);
                        }
                        cx.notify();
                    }));
                let rid = r.id.clone();
                let src = self.picker(format!("src-{rid}"), &r.src, &lang_opts, cx, move |page, value, cx| {
                    if let Some(x) = page.p.regions.iter_mut().find(|x| x.id == rid) {
                        x.src = value;
                        page.save_pref(cx);
                    }
                    cx.notify();
                });
                let rid = r.id.clone();
                let tgt = self.picker(format!("tgt-{rid}"), &r.tgt, &lang_opts, cx, move |page, value, cx| {
                    if let Some(x) = page.p.regions.iter_mut().find(|x| x.id == rid) {
                        x.tgt = value;
                        page.save_pref(cx);
                    }
                    cx.notify();
                });
                let rid = r.id.clone();
                let dly = self.picker(format!("delay-{rid}"), &r.delay, &delay_opts, cx, move |page, value, cx| {
                    if let Some(x) = page.p.regions.iter_mut().find(|x| x.id == rid) {
                        x.delay = value;
                        page.save_pref(cx);
                    }
                    cx.notify();
                });
                let rid = r.id.clone();
                let del = Button::new(SharedString::from(format!("sc-del-{rid}")))
                    .small()
                    .label(tx(cx, "DELETE"))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        remove_region(&mut page.p.regions, &rid);
                        page.save_pref(cx);
                        cx.notify();
                    }));
                div().flex().flex_wrap().items_end().gap_4().child(check).child(src).child(tgt).child(dly).child(del).into_any_element()
            })
            .collect();

        let areas_card = self
            .card(tx(cx, "AREA_TO_TRANSLATE"), cx)
            .when(self.sharing, |c| c.child(Self::hint(tx(cx, "DRAG_PICTURE_ADD_AREAS_UP_8"), cx)).child(canvas_box))
            .children(region_rows)
            .when(!self.sharing, |c| c.child(Self::hint(tx(cx, "DRAW_MORE_AREAS_ONCE_SHARING_HAS"), cx)));

        let mut any_lines = false;
        let out_rows: Vec<AnyElement> = self
            .p
            .regions
            .iter()
            .filter(|r| r.on)
            .flat_map(|r| {
                self.results.get(&r.id).into_iter().flatten().map(move |l| (l.text.clone(), l.source.clone()))
            })
            .inspect(|_| any_lines = true)
            .map(|(text, source)| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pb_2()
                    .border_b_1()
                    .border_color(line)
                    .child(div().child(text))
                    .children(if source.is_empty() { None } else { Some(div().text_xs().text_color(muted).child(source)) })
                    .into_any_element()
            })
            .collect();
        let out_card = self.card(tx(cx, "TRANSLATION"), cx).when(!any_lines, |c| c.child(Self::hint(tx(cx, "NO_TEXT_FOUND_YET"), cx))).children(out_rows);

        div().flex().flex_col().gap_4().child(control_card).child(areas_card).when(self.sharing, |d| d.child(out_card)).into_any_element()
    }
}

impl ScreenPage {
    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        let drawn = self.drag_live.take();
        self.drag_from = None;
        if let Some([x, y, w, h]) = drawn {
            if w > 0.02 && h > 0.02 {
                add_region(&mut self.p.regions, [x, y, w, h]);
                self.save_pref(cx);
            }
        }
        cx.notify();
    }
}

fn source_provider_name(refine: &str, cx: &App) -> String {
    if refine.is_empty() {
        return String::new();
    }
    PROVIDERS.iter().find(|(p, _)| *p == refine).map(|(_, l)| tx(cx, l).to_string()).unwrap_or_else(|| refine.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_puts_only_the_settings_changed_here_over_the_stored_ones() {
        let seen = parse_screen(r#"{"ai":false,"overlay":true,"size":"0","opacity":"0.8","regions":[{"id":"r1"}]}"#);
        let mut mine = seen.clone();
        mine.opacity = "0.5".into();
        // the web switched the AI refine on and added an area meanwhile
        let fresh = parse_screen(r#"{"ai":true,"overlay":true,"size":"0","opacity":"0.8","regions":[{"id":"r1"},{"id":"r2","x":0.5}]}"#);
        let out = screen_write(&fresh, &seen, &mine);
        assert_eq!((out.ai, out.opacity.as_str(), out.regions.len()), (true, "0.5", 2));
        add_region(&mut mine.regions, [0.1, 0.1, 0.2, 0.2]);
        assert_eq!(screen_write(&fresh, &seen, &mine).regions, mine.regions, "areas drawn here are this page's list");
    }

    #[test]
    fn areas_default_merge_and_never_break_the_eight_or_one_rules() {
        let d = parse_screen("");
        assert_eq!(d.regions.len(), 1);
        assert!(whole(&d.regions[0]) && d.regions[0].on && d.regions[0].delay == "1000");
        assert!(d.overlay && !d.ai && d.size == "0" && d.opacity == "0.8");
        let saved = r#"{"ai": true, "regions": [{"id": "a", "on": false, "x": 0.1, "y": 0.2, "w": 0.3, "h": 0.4, "src": "ja", "tgt": "vi", "delay": "300"}]}"#;
        let p = parse_screen(saved);
        assert!(p.ai);
        assert_eq!(p.regions[0].src, "ja");
        assert!(!p.regions[0].on);
        assert_eq!(p.overlay, true, "missing keys keep their default");
        // the first drawn area replaces the whole-screen one, and later ones inherit the last pair
        let mut regions = p.regions.clone();
        add_region(&mut regions, [0.5, 0.5, 0.2, 0.1]);
        assert_eq!(regions.len(), 2, "the untouched whole one stays until the first real area");
        let mut whole_only = parse_screen("").regions;
        add_region(&mut whole_only, [0.1, 0.1, 0.5, 0.5]);
        assert_eq!(whole_only.len(), 1, "the first drawn area replaces it");
        assert_eq!(whole_only[0].src, "en");
        add_region(&mut whole_only, [0.2, 0.2, 0.3, 0.3]);
        assert_eq!(whole_only[1].tgt, "vi", "new areas copy the previous pair and pace");
        // the ceiling and the never-empty floor
        let mut many = vec![];
        for i in 0..AREA_MAX {
            many.push(Region { id: format!("r{i}"), on: true, x: 0., y: 0., w: 0.5, h: 0.5, src: "en".into(), tgt: "vi".into(), delay: "1000".into() });
        }
        add_region(&mut many, [0., 0., 0.1, 0.1]);
        assert_eq!(many.len(), AREA_MAX);
        let only_one = vec![many[0].clone()];
        let mut back = only_one.clone();
        let id = back[0].id.clone();
        remove_region(&mut back, &id);
        assert_eq!(back.len(), 1, "the list never empties");
        assert!(whole(&back[0]));
        let mut mid = only_one.clone();
        mid.push(Region { id: "other".into(), ..only_one[0].clone() });
        remove_region(&mut mid, &id);
        assert_eq!(mid.len(), 1);
        // the preference written back keeps exactly the web keys
        let json = screen_pref_json(&parse_screen(saved));
        assert_eq!(json["regions"][0]["id"], "a");
        assert_eq!(json["regions"][0]["delay"], json!("300"), "delay stays a string like the web");
        assert!(json["opacity"].is_string());
        assert_eq!(parse_screen(&json.to_string()).regions[0].src, "ja");
    }

    #[test]
    fn the_screen_request_is_the_frame_record_of_the_controller() {
        let plain = screen_body("QUJD", "en", "vi", false, None);
        assert_eq!(plain, json!({"image": "QUJD", "src": "en", "tgt": "vi"}));
        // field by field: the struct has a private field, so `..Default::default()` is not allowed here
        let mut common = CommonSettings::default();
        common.refine = "anthropic".into();
        common.rmodel = "claude-x".into();
        common.rurl = "https://api.anthropic.com".into();
        common.rkey = "secret".into();
        let ai = screen_body("", "ja", "vi", true, Some(&common));
        assert_eq!(
            ai,
            json!({"image": "", "src": "ja", "tgt": "vi", "refine": "anthropic", "model": "claude-x",
                   "url": "https://api.anthropic.com", "key": "secret"})
        );
        // an empty choice never reaches the body even with the tick box on
        assert_eq!(screen_body("x", "en", "vi", true, Some(&CommonSettings::default()))["refine"], Value::Null);
    }

    #[test]
    fn answers_map_bbox_and_split_errors() {
        assert_eq!(
            parse_screen_answer(br#"{"regions":[{"bbox":[100,80,300,240],"source":"xin","text":"hello"}]}"#).unwrap(),
            vec![("hello".to_string(), "xin".to_string(), [100., 80., 300., 240.])]
        );
        assert_eq!(parse_screen_answer(br#"{"regions":[]}"#).unwrap(), vec![]);
        assert_eq!(parse_screen_answer(r#"{"error":"Thiếu model OCR"}"#.as_bytes()), Err("Thiếu model OCR".to_string()));
        assert_eq!(parse_screen_answer(b"junk"), Ok(vec![]));
        // JSX:112-114: an 800x400 canvas inside the area (0.2,0.1) of size (0.6,0.5)
        let r = Region { id: "a".into(), on: true, x: 0.2, y: 0.1, w: 0.6, h: 0.5, src: "en".into(), tgt: "vi".into(), delay: "1000".into() };
        let got = map_bbox([100., 80., 300., 240.], &r, 800., 400.);
        let close = |v: f32, e: f32| (v - e).abs() < 1e-5;
        assert!(close(got[0], 0.275) && close(got[1], 0.2) && close(got[2], 0.15) && close(got[3], 0.2), "{got:?}");
        assert!(map_bbox([0., 0., 1., 1.], &r, 0., 100.) == [0.2, 0.1, 0., 0.], "a broken canvas size lands nowhere");
    }

    #[test]
    fn the_fingerprint_tolerates_three_quiet_points() {
        assert!(print_changed(None, &[1, 2, 3]));
        let base: Vec<u32> = (0..48 * 27).map(|i| i as u32 % 200).collect();
        assert!(!print_changed(Some(&base), &base));
        let mut same = base.clone();
        same[0] += 200;
        same[1] += 200;
        same[2] += 200;
        assert!(!print_changed(Some(&base), &same), "three points moving is noise");
        same[3] += 200;
        assert!(print_changed(Some(&base), &same), "the fourth is a change");
    }

    #[test]
    fn crops_and_encodes_a_real_jpeg_from_bgra() {
        // a 4x2 screen, every pixel a flat red (BGRA bytes: 00 00 ff 00)
        let w: u32 = 4;
        let h: u32 = 2;
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for px in bgra.chunks_mut(4) {
            px[2] = 0xff;
        }
        let r = Region { id: "a".into(), on: true, x: 0., y: 0., w: 0.5, h: 1., src: "en".into(), tgt: "vi".into(), delay: "1000".into() };
        let rect = region_rect(w, h, &r);
        assert_eq!(rect, (0, 0, 2, 2));
        let crop = crop_rgb(&bgra, w, h, rect).expect("crop");
        assert_eq!((crop.width(), crop.height()), (2, 2));
        assert_eq!(crop.get_pixel(0, 0).0, [0xff, 0, 0], "B and R swap on the way to RGB");
        let print = fingerprint(&crop);
        assert_eq!(print.len(), 48 * 27);
        assert!(print.iter().all(|&v| v == 255), "a flat red area fingerprints flat");
        let b64 = jpeg_b64(&crop).expect("encode");
        assert!(b64.starts_with("/9j/"), "a JPEG header in base64: {b64}");
        // a whole-screen area maps to the whole grab
        let full = Region { id: "b".into(), on: true, x: 0., y: 0., w: 1., h: 1., ..r.clone() };
        assert_eq!(region_rect(w, h, &full), (0, 0, 4, 2));
        // out-of-range fractions clamp into the picture
        let wild = Region { id: "c".into(), on: true, x: -1., y: 0.5, w: 5., h: 0.5, ..r };
        let (x, y, cw, ch) = region_rect(w, h, &wild);
        assert_eq!((x, y), (0, 1));
        assert!(cw <= w - x && ch <= h - y);
    }

    #[test]
    fn area_delays_stay_sane() {
        assert_eq!(delay_of(&Region { id: String::new(), on: true, x: 0., y: 0., w: 1., h: 1., src: "en".into(), tgt: "vi".into(), delay: "300".into() }), Duration::from_millis(300));
        assert_eq!(delay_of(&Region { delay: "junk".into(), ..Region { id: String::new(), on: true, x: 0., y: 0., w: 1., h: 1., src: "en".into(), tgt: "vi".into(), delay: String::new() } }), Duration::from_millis(1000));
    }
}
