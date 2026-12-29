//! The welcome of the Rust window, "Rise": the old interface goes dark and the mascot is seen from close, in its ring
//! of fire (the scene of `assets/splash.svg`), slowly opening its eyes. Then the view widens: the ring is seen whole
//! and behind it the night sky of Aries comes out (the constellation drawn star by star, the sign of the ram large and
//! faint) and one tall flame stands around the ram. From its middle a pulse of fire runs outwards and strikes the
//! walls of the window, beat after beat, while the server answers ("loading"); then the screen leaves.
//! A click skips it. Going back to the web interface plays it the other way round: the flame sinks, one pulse runs in.
//!
//! gpui has no CSS animation, so each frame is computed from the time: the ring is painted as paths (rotation, scale
//! and heat colour per frame), the mascot comes as four rasterised layers (disc, halo, body, eyes) cut out of the SVG.
use std::sync::Arc;

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, Bounds, Corners, Hsla, Image, ImageFormat, PathBuilder, Pixels,
    Point, RenderImage, SharedString, Window, App,
};

const SPLASH: &str = include_str!("../../assets/splash.svg");

/// The scene plays through its intro, then loops until the server has answered, but never shorter than this.
pub const MIN_SECONDS: f32 = 4.5;
/// Whatever happens, the welcome ends after this long.
pub const MAX_SECONDS: f32 = 15.;
/// How long the scene takes to dissolve once it may go.
pub const FADE_SECONDS: f32 = 0.5;
pub const LEAVING_SECONDS: f32 = 1.4;
const INTRO: f32 = 1.9; // the intro of splash.svg
const LOADING_TURN: f32 = 2.5; // seconds per turn of the ring while loading
const RED: u32 = 0xff2e62;
const ORANGE: u32 = 0xff8a1f;
const GOLD: u32 = 0xffd23f;
const CREAM: u32 = 0xfff3b0;
const DARK: u32 = 0x160604; // a night with fire in it
/// The artwork is 256 units wide, drawn this many pixels wide.
const SIZE: f32 = 190.;
/// How far above the middle of the window the centre of the artwork sits.
const LIFT: f32 = 40.;

pub fn mascot() -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Svg, include_bytes!("../../assets/icon.svg").to_vec()))
}

// ---------- easing, the CSS ones ----------

/// `cubic-bezier(x1, y1, x2, y2)` at progress `x`.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let at = |a: f32, b: f32, s: f32| 3. * a * s * (1. - s).powi(2) + 3. * b * s * s * (1. - s) + s.powi(3);
    let (mut low, mut high) = (0f32, 1f32);
    for _ in 0..24 {
        let mid = (low + high) / 2.;
        if at(x1, x2, mid) < x { low = mid } else { high = mid }
    }
    at(y1, y2, (low + high) / 2.)
}

/// 0 before `from`, 1 after `from + length`, in between the progress.
fn part(t: f32, from: f32, length: f32) -> f32 {
    ((t - from) / length).clamp(0., 1.)
}

fn ease_out(x: f32) -> f32 {
    bezier(0., 0., 0.58, 1., x)
}

fn ease_in_out(x: f32) -> f32 {
    bezier(0.42, 0., 0.58, 1., x)
}

/// 0 → 1 → 0 over one cycle, for an `alternate` or a `0%, 50%, 100%` animation.
fn there_and_back(cycle: f32, t: f32) -> f32 {
    1. - (2. * (t / cycle).fract() - 1.).abs()
}

fn mix(a: f32, b: f32, x: f32) -> f32 {
    a + (b - a) * x
}

fn colour(hex: u32, alpha: f32) -> Hsla {
    Hsla { a: alpha.clamp(0., 1.), ..Hsla::from(rgb(hex)) }
}

fn heat(from: u32, to: u32, x: f32) -> Hsla {
    let (a, b) = (rgb(from), rgb(to));
    Hsla::from(gpui::Rgba { r: mix(a.r, b.r, x), g: mix(a.g, b.g, x), b: mix(a.b, b.b, x), a: 1. })
}

// ---------- the scene at one moment ----------

/// Every moving part of splash.svg `t` seconds after the start. Scales and angles are about the origins the CSS uses.
#[derive(Debug, Clone, Copy)]
struct Pose {
    glow: (f32, f32),         // alpha, scale
    ring: (f32, f32, f32),    // degrees, scale, alpha
    flames: [f32; 3],         // 0..1 between the cool and the hot colour of each layer
    disc: f32,                // alpha
    bust: (f32, f32),         // scale, alpha
    halo: (f32, f32),         // lift in art units, alpha
    eyes: f32,                // scaleY
    name: f32,                // alpha
    dots: [(f32, f32); 3],    // alpha, scale
}

fn pose(t: f32) -> Pose {
    let u = (t - INTRO).max(0.); // time spent loading
    let spin = bezier(0.2, 0.75, 0.25, 1., part(t, 0., INTRO));
    let ring = if t < INTRO { (mix(-160., 360., spin), mix(0.82, 1., spin), mix(0.2, 1., spin)) } else { (u / LOADING_TURN * 360. % 360., 1., 1.) };
    let flame = |cycle: f32| if t < INTRO { 0. } else { ease_in_out(there_and_back(2. * cycle, u)) };
    let pop = bezier(0.3, 1.5, 0.5, 1., part(t, 0., 0.8));
    let rise = ease_out(part(t, 0.5, 0.7));
    let glow = if t < INTRO {
        let x = ease_out(part(t, 0., INTRO));
        (0.6 * x, mix(0.85, 1., x))
    } else {
        let v = ease_in_out(there_and_back(1.25, u));
        (mix(0.6, 1., v), mix(1., 1.06, v))
    };
    let blink = {
        let x = (u / 3.4).fract() * 100.;
        if x < 91. { 1. } else if x < 94. { mix(1., 0.08, (x - 91.) / 3.) } else if x < 96. { 0.08 } else { mix(0.08, 1., (x - 96.) / 4.) }
    };
    let dot = |delay: f32| {
        let appear = part(t, 1.2, 0.7);
        let (mut alpha, mut scale) = (0.35 * ease_out(appear), mix(0.7, 1., ease_out(appear)));
        if u > delay {
            let x = ((u - delay) / 1.2).fract();
            let v = if x < 0.3 { ease_in_out(x / 0.3) } else if x < 0.6 { ease_in_out(1. - (x - 0.3) / 0.3) } else { 0. };
            (alpha, scale) = (0.35 + 0.65 * v, 1. + 0.35 * v);
        }
        (alpha, scale)
    };
    Pose {
        glow,
        ring,
        flames: [flame(2.3), flame(1.9), flame(1.5)],
        disc: ease_out(part(t, 0., 0.4)),
        bust: (mix(0.6, 1., pop), pop.clamp(0., 1.)),
        halo: (if t < INTRO { 14. * (1. - rise) } else { -3. * ease_in_out(there_and_back(3.8, u)) }, rise),
        eyes: if t < INTRO { mix(0.08, 1., ease_in_out(part(t, 0.5, INTRO - 0.5))) } else { blink }, // slowly
        name: ease_out(part(t, 1.2, 0.7)),
        dots: [dot(0.), dot(0.2), dot(0.4)],
    }
}

// ---------- the pictures ----------

#[derive(Debug, Clone, Copy)]
enum Cmd {
    Move(Point<f32>),
    Cubic(Point<f32>, Point<f32>, Point<f32>),
    Close,
}

/// The pictures of the scene, made once when the window opens.
pub struct Sprites {
    ring: Vec<Vec<Cmd>>, // the three flame layers, then the highlight over them
    disc: Option<Arc<RenderImage>>,
    halo: Option<Arc<RenderImage>>,
    body: Option<Arc<RenderImage>>,
    eyes: Option<Arc<RenderImage>>,
}

/// `d` of a path made of M, C, L and Z only, which is all the flames are.
fn parse_path(d: &str) -> Vec<Cmd> {
    let mut out = Vec::new();
    let mut numbers: Vec<f32> = Vec::new();
    let mut letter = 'M';
    let flush = |letter: char, numbers: &mut Vec<f32>, out: &mut Vec<Cmd>| {
        let p = |i: usize| point(numbers[i], numbers[i + 1]);
        match letter {
            'M' if numbers.len() >= 2 => out.push(Cmd::Move(p(0))),
            'L' if numbers.len() >= 2 => out.push(Cmd::Move(p(0))), // never in these flames
            'C' => out.extend(numbers.chunks_exact(6).map(|c| Cmd::Cubic(point(c[0], c[1]), point(c[2], c[3]), point(c[4], c[5])))),
            'Z' => out.push(Cmd::Close),
            _ => {}
        }
        numbers.clear();
    };
    let mut word = String::new();
    for ch in d.chars().chain([' ']) {
        if ch.is_ascii_digit() || ch == '.' || (ch == '-' && word.is_empty()) {
            word.push(ch);
            continue;
        }
        if let Ok(n) = word.parse::<f32>() {
            numbers.push(n);
        }
        word.clear();
        if ch == '-' {
            word.push(ch);
        } else if ch.is_ascii_alphabetic() {
            flush(letter, &mut numbers, &mut out);
            letter = ch;
            if ch == 'Z' {
                flush(letter, &mut numbers, &mut out);
            }
        }
    }
    flush(letter, &mut numbers, &mut out);
    out
}

/// From the opening tag of a `<g>` to its matching `</g>`.
fn group<'a>(svg: &'a str, open: &str) -> &'a str {
    let Some(start) = svg.find(open) else { return "" };
    let mut depth = 0;
    let mut at = start;
    while let Some(next) = svg[at..].find(['<']) {
        at += next;
        if svg[at..].starts_with("</g>") {
            depth -= 1;
            at += 4;
            if depth == 0 {
                return &svg[start..at];
            }
        } else if svg[at..].starts_with("<g") && svg[at + 2..].starts_with([' ', '>']) {
            depth += 1;
            at += 2;
        } else {
            at += 1;
        }
    }
    ""
}

/// A 256-unit SVG with the gradients of `splash.svg` around the given artwork.
fn wrap(svg: &str, art: &str) -> String {
    let defs = svg.find("<defs>").zip(svg.find("</defs>")).map(|(a, b)| &svg[a..b + 7]).unwrap_or("");
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">{defs}{art}</svg>"#)
}

fn flame_paths(svg: &str) -> Vec<Vec<Cmd>> {
    let ring = group(svg, r#"<g class="ring">"#);
    let d = |of: &str| ring.find(of).and_then(|i| ring[i..].find(" d=\"").map(|j| i + j + 4)).and_then(|i| ring[i..].find('"').map(|j| &ring[i..i + j]));
    [r#"class="fl1""#, r#"class="fl2""#, r#"class="fl3""#, if ring.contains(r#"class="fl4""#) { r#"class="fl4""# } else { r#"fill="url(#fl-hi)""# }]
        .iter()
        .map(|of| match *of {
            // the highlight is the one path with no class: its `d` comes before its fill
            r#"fill="url(#fl-hi)""# => ring.find(of).and_then(|i| ring[..i].rfind(" d=\"").map(|j| j + 4)).and_then(|i| ring[i..].find('"').map(|j| parse_path(&ring[i..i + j]))).unwrap_or_default(),
            _ => d(of).map(parse_path).unwrap_or_default(),
        })
        .collect()
}

pub fn sprites(cx: &App) -> Arc<Sprites> {
    let renderer = cx.svg_renderer();
    let draw = |art: String| renderer.render_single_frame(wrap(SPLASH, &art).as_bytes(), 2.).ok();
    let bust = group(SPLASH, r#"<g class="bust">"#);
    let eyes = group(bust, r#"<g class="eyes">"#);
    Arc::new(Sprites {
        ring: flame_paths(SPLASH),
        disc: draw(group(SPLASH, r#"<g class="disc">"#).to_string()),
        halo: draw(group(SPLASH, r#"<g class="halo">"#).to_string()),
        body: draw(bust.replace(eyes, "")),
        eyes: draw(eyes.to_string()),
    })
}

// ---------- drawing ----------

/// Where art coordinates land on the screen: about `middle`, `k` pixels per unit.
fn on_screen(middle: Point<Pixels>, k: f32, x: f32, y: f32) -> Point<Pixels> {
    point(middle.x + px((x - 128.) * k), middle.y + px((y - 128.) * k))
}

fn paint_ring(bounds: Bounds<Pixels>, sprites: &Sprites, pose: &Pose, size: f32, window: &mut Window) {
    let (degrees, scale, alpha) = pose.ring;
    let (sin, cos) = degrees.to_radians().sin_cos();
    let k = size / 256. * scale;
    let middle = point(bounds.center().x, bounds.center().y - px(LIFT));
    let map = |p: Point<f32>| {
        let (x, y) = (p.x - 128., p.y - 128.);
        point(middle.x + px((x * cos - y * sin) * k), middle.y + px((x * sin + y * cos) * k))
    };
    const HEAT: [(u32, u32); 3] = [(0xff2e62, 0xff5c1f), (0xff8a1f, 0xffd23f), (0xffd23f, 0xfff3b0)];
    for (i, cmds) in sprites.ring.iter().enumerate() {
        let mut path = PathBuilder::fill();
        for cmd in cmds {
            match *cmd {
                Cmd::Move(p) => path.move_to(map(p)),
                Cmd::Cubic(a, b, to) => path.cubic_bezier_to(map(to), map(a), map(b)),
                Cmd::Close => path.close(),
            }
        }
        let paint = match HEAT.get(i) {
            Some(&(cool, hot)) => Hsla { a: alpha, ..heat(cool, hot, pose.flames[i]) },
            None => colour(CREAM, 0.9 * alpha), // the hottest, innermost fire
        };
        if let Ok(path) = path.build() {
            window.paint_path(path, paint);
        }
    }
}

/// A layer of the artwork, stretched by `scale` about (`ox`, `oy`) and moved `dy` units down.
fn paint_layer(bounds: Bounds<Pixels>, image: &Option<Arc<RenderImage>>, size: f32, (ox, oy): (f32, f32), (sx, sy): (f32, f32), dy: f32, window: &mut Window) {
    let Some(image) = image else { return };
    let k = size / 256.;
    let middle = point(bounds.center().x, bounds.center().y - px(LIFT));
    let (left, top) = (ox + (0. - ox) * sx, oy + (0. - oy) * sy + dy);
    let drawn = Bounds { origin: on_screen(middle, k, left, top), size: gpui::size(px(256. * sx * k), px(256. * sy * k)) };
    let _ = window.paint_image(bounds, drawn, Corners::default(), image.clone(), 0, false);
}

/// One painted layer, drawn over the whole window with the given alpha.
fn layer_of(alpha: f32, draw: impl Fn(Bounds<Pixels>, &mut Window) + 'static) -> gpui::Div {
    div().absolute().top_0().left_0().size_full().opacity(alpha.clamp(0., 1.)).child(canvas(|_, _, _| {}, move |bounds, _, window, _| draw(bounds, window)).absolute().size_full())
}

/// What the screen shows at one moment, apart from the scene.
#[derive(Debug, Clone, Copy)]
struct Frame {
    screen: f32, // backdrop and glow
    title: f32,
    art: f32, // alpha of the whole scene
    shrink: f32, // size of the scene: above 1 seen from close, below 1 folding away
    clock: f32,                // seconds, for flicker and twinkle
    sky: f32,                  // how much of the constellation and the sign is out
    flame: f32,                // how tall the flame stands (overshoots 1 when it catches)
    pulse: Option<(f32, f32)>, // radius in pixels, strength
}

const CLOSE: f32 = 2.6; // how many times larger the mascot is at the start, seen from close
const WIDEN: (f32, f32) = (1.7, 1.); // when the view starts to widen, and for how long
const WIDE: f32 = WIDEN.0 + WIDEN.1; // the whole scene is in view: the flame catches, the pulses start

const BEAT: f32 = 1.3; // seconds between two pulses
const REACH: f32 = 1100.; // how far a pulse runs in one beat, in pixels: past the corner of the window
const SPLASH_OF_A_HIT: f32 = 260.; // a wall glows while the pulse is this far beyond it

/// Where a pulse of `radius` meets a wall `distance` from its middle: half the length of the lit stretch and how
/// bright it is. Nothing before it arrives or once it is well past.
fn hit(radius: f32, distance: f32) -> Option<(f32, f32)> {
    let past = radius - distance;
    (past > 0. && past < SPLASH_OF_A_HIT).then(|| ((radius * radius - distance * distance).sqrt(), 1. - past / SPLASH_OF_A_HIT))
}

/// The four bright stars of Aries as seen in the sky (41 Arietis, Hamal, Sheratan, Mesarthim), in pixels from the mascot.
const ARIES: [(f32, f32); 4] = [(-310., -282.), (84., -130.), (198., -22.), (209., 38.)];

fn spot(window: &mut Window, at: Point<Pixels>, radius: f32, paint: Hsla) {
    let mut disc = PathBuilder::fill();
    disc.add_polygon(&(0..16).map(|a| { let r = a as f32 / 16. * std::f32::consts::TAU; point(at.x + px(r.cos() * radius), at.y + px(r.sin() * radius)) }).collect::<Vec<_>>(), true);
    if let Ok(path) = disc.build() {
        window.paint_path(path, paint);
    }
}

/// Behind everything: small stars, the constellation joined star by star, and the sign of Aries, large and faint.
fn paint_sky(bounds: Bounds<Pixels>, f: &Frame, window: &mut Window) {
    if f.sky <= 0.01 {
        return;
    }
    let middle = point(bounds.center().x, bounds.center().y - px(LIFT));
    let at = |x: f32, y: f32| point(middle.x + px(x), middle.y + px(y));
    let twinkle = |i: usize| 0.75 + 0.25 * (f.clock * 3. + i as f32 * 1.7).sin();
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    for i in 0..18usize {
        let (x, y) = (((i * 97 % 41) as f32 / 41. - 0.5) * w, ((i * 57 % 37) as f32 / 37. - 0.5) * h);
        spot(window, at(x, y), 1.3, colour(CREAM, 0.4 * f.sky * twinkle(i)));
    }
    // the sign: a stem that parts into two horns curling outwards and down
    for (width, alpha) in [(22., 0.05), (9., 0.13)] {
        for side in [-1f32, 1.] {
            let mut horn = PathBuilder::stroke(px(width));
            horn.move_to(at(0., 105.)); // the stem ends at the foot of the flame, clear of the title
            horn.line_to(at(0., -60.));
            horn.cubic_bezier_to(at(side * 225., -105.), at(side * 30., -345.), at(side * 255., -315.));
            if let Ok(path) = horn.build() {
                window.paint_path(path, colour(GOLD, alpha * f.sky));
            }
        }
    }
    let out = f.sky * ARIES.len() as f32; // stars come out one after another, each line follows its star
    for (i, pair) in ARIES.windows(2).enumerate() {
        let drawn = (out - 1. - i as f32).clamp(0., 1.);
        if drawn > 0. {
            let (a, b) = (pair[0], pair[1]);
            let mut line = PathBuilder::stroke(px(1.5));
            line.move_to(at(a.0, a.1));
            line.line_to(at(mix(a.0, b.0, drawn), mix(a.1, b.1, drawn)));
            if let Ok(path) = line.build() {
                window.paint_path(path, colour(CREAM, 0.45));
            }
        }
    }
    for (i, star) in ARIES.iter().enumerate() {
        let lit = (out - i as f32).clamp(0., 1.) * twinkle(i + 20);
        spot(window, at(star.0, star.1), 10., colour(GOLD, 0.16 * lit));
        spot(window, at(star.0, star.1), if i == 1 { 4.5 } else { 3.2 }, colour(CREAM, lit)); // Hamal is the bright one
    }
}

/// The flame the ram stands in: three tongues, each red outside, orange, gold at the heart, swaying at the tip.
fn paint_flame(bounds: Bounds<Pixels>, f: &Frame, window: &mut Window) {
    if f.flame <= 0.01 {
        return;
    }
    let middle = point(bounds.center().x, bounds.center().y - px(LIFT));
    let at = |x: f32, y: f32| point(middle.x + px(x), middle.y + px(y));
    let seen = f.flame.min(1.);
    // One body of fire with five tongues, drawn three times: red outside, then orange and gold, smaller, inside it.
    // (where a tongue stands, how tall, phase) and the dips between two tongues (where, how high)
    let tongues = [(-118f32, 0.5f32, 1.9f32), (-62., 0.74, 3.3), (8., 1., 0.), (78., 0.66, 4.1), (124., 0.46, 5.6)];
    let dips = [(-92f32, 0.22f32), (-28., 0.34), (44., 0.3), (102., 0.2)];
    let foot = 115.;
    for (k, hex, alpha) in [(1f32, RED, 0.44f32), (0.76, ORANGE, 0.42), (0.52, GOLD, 0.4)] {
        let tall = 365. * k * f.flame;
        let mut fire = PathBuilder::fill();
        fire.move_to(at(-150. * k, foot));
        let mut from = (-150. * k, foot, -28. * k); // where the edge stands, and how far it bellies out there
        for (i, (x, high, phase)) in tongues.into_iter().enumerate() {
            let tip = (x * k + (8. + 16. * high) * (f.clock * 5.1 + phase).sin() + 5. * (f.clock * 8.3 + phase * 2.).sin(), foot - tall * high * (1. + 0.06 * (f.clock * 7. + phase).sin()));
            let next = dips.get(i).map_or((150. * k, foot, 28. * k), |(x, high)| (x * k, foot - tall * high, 0.));
            let (rise, fall) = (from.1 - tip.1, next.1 - tip.1);
            fire.cubic_bezier_to(at(tip.0, tip.1), at(from.0 + from.2, from.1 - rise * 0.5), at(tip.0 - 6. * k, tip.1 + rise * 0.35));
            fire.cubic_bezier_to(at(next.0, next.1), at(tip.0 + 6. * k, tip.1 + fall * 0.35), at(next.0 + next.2, next.1 - fall * 0.5));
            from = next;
        }
        fire.cubic_bezier_to(at(-150. * k, foot), at(90. * k, foot + 14. * k), at(-90. * k, foot + 14. * k));
        fire.close();
        if let Ok(path) = fire.build() {
            window.paint_path(path, colour(hex, alpha * seen));
        }
    }
}

/// A ring of fire running out from the mascot, and the glow where it strikes each wall of the window.
fn paint_pulse(bounds: Bounds<Pixels>, f: &Frame, window: &mut Window) {
    let Some((radius, strength)) = f.pulse else { return };
    let middle = point(bounds.center().x, bounds.center().y - px(LIFT));
    if radius > 1. {
        for (width, hex, alpha) in [(26f32, RED, 0.14f32), (10., ORANGE, 0.4), (3., CREAM, 0.8)] {
            let mut ring = PathBuilder::stroke(px(width));
            for a in 0..=96 {
                let r = a as f32 / 96. * std::f32::consts::TAU;
                let at = point(middle.x + px(r.cos() * radius), middle.y + px(r.sin() * radius));
                if a == 0 { ring.move_to(at) } else { ring.line_to(at) }
            }
            if let Ok(path) = ring.build() {
                window.paint_path(path, colour(hex, alpha * strength));
            }
        }
    }
    let (left, right, top, bottom) = (bounds.left(), bounds.right(), bounds.top(), bounds.bottom());
    // (distance to the wall, the point of the wall nearest the mascot, the direction along the wall)
    let walls = [
        (f32::from(middle.y - top), point(middle.x, top + px(2.)), (1f32, 0f32)),
        (f32::from(bottom - middle.y), point(middle.x, bottom - px(2.)), (1., 0.)),
        (f32::from(middle.x - left), point(left + px(2.), middle.y), (0., 1.)),
        (f32::from(right - middle.x), point(right - px(2.), middle.y), (0., 1.)),
    ];
    for (distance, nearest, along) in walls {
        let Some((half, bright)) = hit(radius, distance) else { continue };
        for (width, hex, alpha) in [(22f32, RED, 0.3f32), (9., ORANGE, 0.7), (3., CREAM, 1.)] {
            let mut glow = PathBuilder::stroke(px(width));
            glow.move_to(point(nearest.x - px(along.0 * half), nearest.y - px(along.1 * half)));
            glow.line_to(point(nearest.x + px(along.0 * half), nearest.y + px(along.1 * half)));
            if let Ok(path) = glow.build() {
                window.paint_path(path, colour(hex, alpha * bright));
            }
        }
    }
}

/// `t` seconds after the window opened; `done` is how long ago the server answered and the scene may leave.
fn opening(t: f32, done: Option<f32>) -> (Pose, Frame) {
    let fade = 1. - done.map_or(0., |d| ease_out(part(d, 0., FADE_SECONDS)));
    let pose = pose(t);
    let pulse = (t > WIDE).then(|| {
        let x = ((t - WIDE) / BEAT).fract();
        (REACH * x, 1. - x)
    });
    let wide = ease_in_out(part(t, WIDEN.0, WIDEN.1));
    let frame = Frame { screen: fade, // dark from the first frame: fading in showed the page behind for a moment
        title: pose.name * part(t, WIDE - 0.3, 0.4) * fade, art: fade, shrink: mix(CLOSE, 1., wide), clock: t, sky: ease_out(part(t, WIDEN.0 + 0.2, 1.2)), flame: bezier(0.3, 1.5, 0.5, 1., part(t, WIDE - 0.4, 0.7)), pulse };
    (pose, frame)
}

/// The way back: the screen stays dark to the end and the scene folds away behind it; the window closes right after.
fn leaving(t: f32) -> (Pose, Frame) {
    let folded = ease_out(part(t, 0.25, 0.95));
    let x = part(t, 0.1, 0.8);
    let pulse = (x > 0. && x < 1.).then(|| (0.8 * REACH * (1. - x), (4. * x * (1. - x)).min(1.))); // one pulse runs back in
    (pose(INTRO + 0.6 + t), Frame { screen: ease_out(part(t, 0., 0.3)), title: ease_out(part(t, 0.1, 0.3)), art: 1. - ease_out(part(t, 0.9, 0.4)), shrink: 1. - 0.45 * folded, clock: t, sky: 1. - ease_out(part(t, 0.6, 0.5)), flame: 1. - folded, pulse })
}

#[derive(Debug, Clone, Copy)]
pub enum Mode {
    /// The window has been open this long; `Some(d)` once the scene may go, d seconds ago.
    Opening(f32, Option<f32>),
    /// Going back to the web interface for this long.
    Leaving(f32),
}

/// The layer to put over the whole window: `title` in heavy letters under the mascot, `caption` small under it.
pub fn layer(mode: Mode, sprites: Arc<Sprites>, title: SharedString, caption: SharedString) -> gpui::Div {
    let (pose, f) = match mode {
        Mode::Opening(t, done) => opening(t, done),
        Mode::Leaving(t) => leaving(t),
    };
    let edge = move |angle: f32, hex: u32, glow: f32| linear_gradient(angle, linear_color_stop(colour(hex, glow * f.screen), 0.), linear_color_stop(colour(hex, 0.), 1.));
    let size = SIZE * f.shrink;
    let art = f.art;
    let with = |draw: fn(Bounds<Pixels>, &Sprites, &Pose, f32, &mut Window)| {
        let (sprites, pose) = (sprites.clone(), pose);
        move |bounds: Bounds<Pixels>, window: &mut Window| draw(bounds, &sprites, &pose, size, window)
    };
    // the dots of the loading caption
    let dots = div().absolute().left_0().top(gpui::relative(0.5)).mt(px(SIZE / 2. - LIFT + 86.)).w_full().flex().justify_center().gap_4().children(
        [0xff2e62u32, 0xff8a1f, 0xffd23f].into_iter().zip(pose.dots).map(move |(hex, (alpha, scale))| {
            div().size(px(10. * scale)).rounded_full().bg(colour(hex, alpha * f.title * art))
        }),
    );
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(colour(DARK, f.screen)) // opaque: the page behind showed through the caption
        // firelight: strongest from below, a little from the sides and the top
        .child(div().absolute().top_0().left_0().w_full().h(px(120.)).bg(edge(180., RED, 0.22)))
        .child(div().absolute().bottom_0().left_0().w_full().h(gpui::relative(0.45)).bg(edge(0., 0xff4a12, 0.6)))
        .child(div().absolute().top_0().left_0().h_full().w(px(160.)).bg(edge(90., 0xff4a12, 0.28)))
        .child(div().absolute().top_0().right_0().h_full().w(px(160.)).bg(edge(270., 0xff4a12, 0.28)))
        .child(layer_of(art, move |bounds: Bounds<Pixels>, window: &mut Window| paint_sky(bounds, &f, window)))
        .child(layer_of(art, move |bounds: Bounds<Pixels>, window: &mut Window| paint_flame(bounds, &f, window)))
        .child(layer_of(art, move |bounds: Bounds<Pixels>, window: &mut Window| paint_pulse(bounds, &f, window)))
        .child(layer_of(pose.glow.0 * art, with(|bounds, _, pose, size, window| {
            // a soft disc of orange light behind the ring: rings of falling alpha, innermost last
            let middle = point(bounds.center().x, bounds.center().y - px(LIFT));
            for i in 0..12 {
                let x = i as f32 / 12.;
                let radius = 128. * pose.glow.1 * (1. - x) * size / 256.;
                let mut disc = PathBuilder::fill();
                disc.add_polygon(&(0..48).map(|a| { let r = a as f32 / 48. * std::f32::consts::TAU; point(middle.x + px(r.cos() * radius), middle.y + px(r.sin() * radius)) }).collect::<Vec<_>>(), true);
                if let Ok(path) = disc.build() {
                    window.paint_path(path, colour(0xff8a1f, 0.07));
                }
            }
        })))
        .child(layer_of(pose.ring.2 * art, with(|bounds, sprites, pose, size, window| paint_ring(bounds, sprites, pose, size, window))))
        .child(layer_of(pose.disc * art, with(|bounds, sprites, pose, size, window| paint_layer(bounds, &sprites.disc, size, (128., 170.), (pose.bust.0, pose.bust.0), 0., window))))
        .child(layer_of(pose.halo.1 * art, with(|bounds, sprites, pose, size, window| paint_layer(bounds, &sprites.halo, size, (128., 128.), (1., 1.), pose.halo.0, window))))
        .child(layer_of(pose.bust.1 * art, with(|bounds, sprites, pose, size, window| paint_layer(bounds, &sprites.body, size, (128., 170.), (pose.bust.0, pose.bust.0), 0., window))))
        .child(layer_of(pose.bust.1 * art, with(|bounds, sprites, pose, size, window| {
            // The eyes are drawn whole and a lid comes down over them: the picture is cut off above the lid, where
            // the face of the body layer shows, and the lash is drawn along the cut. Wide open, the lash lies on the
            // one in the artwork (M85 140 C93 129 113 129 121 140), so nothing jumps when the lid is gone.
            let pop = pose.bust.0;
            let k = size / 256.;
            let middle = point(bounds.center().x, bounds.center().y - px(LIFT));
            let to = |x: f32, y: f32| on_screen(middle, k, 128. + (x - 128.) * pop, 170. + (y - 170.) * pop);
            let open = pose.eyes.clamp(0., 1.);
            let (ends, peak) = (mix(166., 140., open), mix(161., 129., open));
            let Some(eyes) = &sprites.eyes else { return };
            let drawn = Bounds::from_corners(to(0., 0.), to(256., 256.));
            let below = Bounds::from_corners(to(0., if open > 0.98 { 0. } else { mix(ends, peak, 0.75) }), to(256., 256.));
            window.with_content_mask(Some(gpui::ContentMask { bounds: below }), |window| {
                let _ = window.paint_image(bounds, drawn, Corners::default(), eyes.clone(), 0, false);
            });
            if open <= 0.98 {
                for x in [103f32, 153.] {
                    let mut lash = PathBuilder::stroke(px(4.6 * k * pop));
                    lash.move_to(to(x - 18., ends));
                    lash.cubic_bezier_to(to(x + 18., ends), to(x - 10., peak), to(x + 10., peak));
                    if let Ok(path) = lash.build() {
                        window.paint_path(path, colour(0x3b1626, 1.));
                    }
                }
            }
        })))
        .child(
            div().absolute().left_0().top(gpui::relative(0.5)).mt(px(SIZE / 2. - LIFT + 14.)).w_full().flex().justify_center()
                .child(div().text_2xl().font_weight(gpui::FontWeight::BLACK).text_color(colour(0xffffff, f.title * art)).child(title)),
        )
        .child(
            div().absolute().left_0().top(gpui::relative(0.5)).mt(px(SIZE / 2. - LIFT + 50.)).w_full().flex().justify_center()
                .child(div().text_sm().text_color(colour(CREAM, 0.8 * f.title * art)).child(caption)),
        )
        .child(dots)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_runs_from_zero_to_one() {
        for (a, b, c, d) in [(0.2, 0.75, 0.25, 1.), (0.3, 1.5, 0.5, 1.), (0.42, 0., 0.58, 1.)] {
            assert!(bezier(a, b, c, d, 0.).abs() < 1e-3 && (bezier(a, b, c, d, 1.) - 1.).abs() < 1e-3);
        }
        assert!(bezier(0.3, 1.5, 0.5, 1., 0.5) > 1., "the pop overshoots");
    }

    #[test]
    fn the_intro_runs_into_the_loading_loop_without_a_jump() {
        let (before, after) = (pose(INTRO - 0.001), pose(INTRO + 0.001));
        let turn = |d: f32| ((d + 180.) % 360. + 360.) % 360. - 180.; // distance on the circle
        assert!(turn(before.ring.0 - after.ring.0).abs() < 1., "{before:?} {after:?}");
        assert!((before.ring.1 - after.ring.1).abs() < 0.01 && (before.ring.2 - after.ring.2).abs() < 0.01);
        assert!((before.eyes - after.eyes).abs() < 0.05 && (before.glow.0 - after.glow.0).abs() < 0.05);
        let start = pose(0.);
        assert!(start.ring.2 <= 0.21 && start.bust.1 < 0.01 && start.name < 0.01 && start.eyes <= 0.081, "{start:?}");
        let loading = pose(INTRO + 2.5 / 2.);
        assert!((loading.ring.0 - 180.).abs() < 1., "half a turn after {} s: {}", 2.5 / 2., loading.ring.0);
    }

    #[test]
    fn the_flames_of_the_splash_are_found_and_closed() {
        let ring = flame_paths(SPLASH);
        assert_eq!(ring.len(), 4);
        for (i, cmds) in ring.iter().enumerate() {
            assert!(matches!(cmds.first(), Some(Cmd::Move(_))) && matches!(cmds.last(), Some(Cmd::Close)), "layer {i}: {} commands", cmds.len());
            assert!(cmds.len() > 10, "layer {i}");
        }
        let curves = |i: usize| ring[i].iter().filter(|c| matches!(c, Cmd::Cubic(..))).count();
        assert!(curves(0) > 20 && curves(1) > 20 && curves(2) > 20);
    }

    #[test]
    fn the_artwork_splits_into_layers() {
        for (open, needle) in [(r#"<g class="disc">"#, "<circle"), (r#"<g class="halo">"#, "<ellipse"), (r#"<g class="bust">"#, "<path")] {
            assert!(group(SPLASH, open).contains(needle), "{open}");
        }
        let bust = group(SPLASH, r#"<g class="bust">"#);
        let eyes = group(bust, r#"<g class="eyes">"#);
        assert!(!eyes.is_empty() && bust.replace(eyes, "").len() < bust.len(), "the eyes come out of the bust");
        assert!(wrap(SPLASH, eyes).contains(r#"id="ir""#), "the eyes keep their gradients");
    }

    #[test]
    fn it_goes_only_after_the_screen_has_faded() {
        assert!(opening(2.5, None).1.art == 1.);
        assert!(opening(0., None).1.flame < 0.01 && opening(WIDE + 0.6, None).1.flame > 0.9 && opening(WIDE + 1., None).1.sky > 0.99);
        assert!(opening(MIN_SECONDS, Some(FADE_SECONDS)).1.art < 0.01);
        let back = leaving(LEAVING_SECONDS).1;
        assert!(back.screen == 1. && back.art < 0.01);
    }

    #[test]
    fn a_pulse_runs_out_and_strikes_the_walls() {
        assert!(opening(WIDE - 0.1, None).1.pulse.is_none(), "nothing before the view is wide");
        let (near, far) = (opening(WIDE + 0.1, None).1.pulse.unwrap(), opening(WIDE + 0.9, None).1.pulse.unwrap());
        assert!(near.0 < far.0 && near.1 > far.1, "it grows and fades: {near:?} {far:?}");
        let next = opening(WIDE + BEAT + 0.05, None).1.pulse.unwrap();
        assert!(next.0 < near.0 + 60., "the next beat starts from the middle again: {next:?}");
        assert!(hit(300., 350.).is_none(), "not there yet");
        let (touch, spread) = (hit(351., 350.).unwrap(), hit(450., 350.).unwrap());
        assert!(touch.0 < 30. && touch.1 > 0.99 && spread.0 > 250. && spread.1 < touch.1, "{touch:?} {spread:?}");
        assert!(hit(350. + SPLASH_OF_A_HIT, 350.).is_none(), "the wall goes dark again");
        let (a, b) = (leaving(0.3).1.pulse.unwrap(), leaving(0.7).1.pulse.unwrap());
        assert!(a.0 > b.0, "on the way back it runs inwards");
    }

    #[test]
    fn it_opens_its_eyes_from_close_and_then_the_view_widens() {
        let (start, opened, wide) = (opening(0., None), opening(WIDEN.0, None), opening(WIDE, None));
        assert!((start.1.shrink - CLOSE).abs() < 0.01 && start.0.eyes < 0.1 && start.1.sky < 0.01, "{start:?}");
        assert!((opened.1.shrink - CLOSE).abs() < 0.01 && opened.0.eyes > 0.9, "the eyes are open before the view moves: {opened:?}");
        assert!((wide.1.shrink - 1.).abs() < 0.01 && wide.1.sky > 0.5, "{wide:?}");
        assert!(opening(WIDEN.0 + 0.5, None).1.title < 0.01, "no words over the close view");
    }
}
