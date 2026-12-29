//! The web interface's colours (frontend/src/styles.css), so both windows look the same.
use gpui::{rgb, App, Hsla, WindowAppearance};
use gpui_component::{Theme, ThemeMode};

struct Look {
    dark: bool,
    bg: u32,
    panel: u32,
    panel2: u32,
    line: u32,
    text: u32,
    mute: u32,
    accent: u32,
    on_accent: u32,
    err: u32,
    frame: Frame,
}

/// The colours of the frame (rail, page column, heading): `--rail`, `--rail-text`, `--rail-on`, `--rail-mark`, `--colbg`,
/// `--sel`, `--cue` of each `[data-theme]` in frontend/src/styles.css (tokens of docs/design/ui-mockup-c.md).
#[derive(Clone, Copy)]
pub struct Frame {
    pub rail: u32,
    pub rail_text: u32,
    pub rail_on: u32,
    pub rail_mark: u32,
    pub colbg: u32,
    pub sel: u32,
    pub cue: u32,
    /// The mascot looks (light, dark) mark the page title with a short gold cue.
    pub mascot: bool,
}
impl gpui::Global for Frame {}

const GOLD: u32 = 0xffd23f;
const NIGHT: u32 = 0x14213d;
const fn frame(rail: u32, rail_text: u32, colbg: u32, sel: u32, mascot: bool) -> Frame {
    Frame { rail, rail_text, rail_on: GOLD, rail_mark: GOLD, colbg, sel, cue: GOLD, mascot }
}

const LIGHT: Look = Look { dark: false, bg: 0xeef1f6, panel: 0xffffff, panel2: 0xe9edf4, line: 0xcfd6e2, text: NIGHT, mute: 0x56617a, accent: 0x2456c9, on_accent: 0xffffff, err: 0xc02b2b, frame: frame(NIGHT, 0xc3cce0, 0xf7f9fc, 0xe3ebfb, true) };
const DARK: Look = Look { dark: true, bg: 0x0f1428, panel: 0x1a2244, panel2: 0x232d55, line: 0x36426e, text: 0xe9edf7, mute: 0xa3afcc, accent: 0x6fbbed, on_accent: 0x0b0f1e, err: 0xff8a8a, frame: frame(0x0b0f1e, 0xc3cce0, 0x131936, 0x1f3560, true) };
/// Flat and quiet: paper, ink, one blue; the rail keeps its ink, marked in sky blue.
const SIMPLE: Look = Look {
    dark: false, bg: 0xf6f7f9, panel: 0xffffff, panel2: 0xeef0f3, line: 0xc9ced6, text: 0x1c2029, mute: 0x565e6c, accent: 0x1d5bbf, on_accent: 0xffffff, err: 0xc02b2b,
    frame: Frame { rail: NIGHT, rail_text: 0xc3cce0, rail_on: 0xffffff, rail_mark: 0x6fbbed, colbg: 0xffffff, sel: 0xe4ecfa, cue: 0x1d5bbf, mascot: false },
};
const CYBER: Look = Look { dark: true, bg: 0x0b0f1e, panel: 0x111830, panel2: 0x19223f, line: 0x2b3a66, text: 0xeaf6ff, mute: 0x8fa3c9, accent: 0x2de2e6, on_accent: 0x0b0f1e, err: 0xff5c8a, frame: frame(0x060913, 0x9fc9e8, 0x0e1428, 0x10394a, false) };
const CINEMA: Look = Look { dark: true, bg: 0x17120f, panel: 0x221b16, panel2: 0x2c231c, line: 0x4a3b2e, text: 0xf4eadc, mute: 0xb6a591, accent: 0xe9a23b, on_accent: 0x1d150d, err: 0xff8a7a, frame: frame(0x0f0b08, 0xc4b29c, 0x1c1612, 0x3d2d18, false) };
const CONTRAST: Look = Look {
    dark: true, bg: 0x000000, panel: 0x000000, panel2: 0x141414, line: 0xffffff, text: 0xffffff, mute: 0xe0e0e0, accent: 0x8fd8ff, on_accent: 0x000000, err: 0xff9090,
    frame: Frame { rail: 0x000000, rail_text: 0xffffff, rail_on: 0xffeb3b, rail_mark: 0xffeb3b, colbg: 0x000000, sel: 0x003a5c, cue: 0xffeb3b, mascot: false },
};

fn look(name: &str, system_dark: bool) -> &'static Look {
    match name {
        "light" => &LIGHT,
        "dark" => &DARK,
        "simple" => &SIMPLE,
        "cyber" => &CYBER,
        "cinema" => &CINEMA,
        "contrast" => &CONTRAST,
        _ if system_dark => &DARK,
        _ => &LIGHT,
    }
}

/// The look in use, "auto" resolved the way the web's `data-theme` is (lib/theme.js `applyTheme`).
struct InUse(&'static str);
impl gpui::Global for InUse {}

fn resolve(name: &str, system_dark: bool) -> &'static str {
    match name {
        "light" => "light",
        "dark" => "dark",
        "simple" => "simple",
        "cyber" => "cyber",
        "cinema" => "cinema",
        "contrast" => "contrast",
        _ if system_dark => "dark",
        _ => "light",
    }
}

/// `Some(dark)` while the light or the dark look is in use: the top bar's switch flips only these two (Shell.jsx `useLook`).
pub fn light_or_dark(cx: &App) -> Option<bool> {
    match cx.try_global::<InUse>().map_or("light", |l| l.0) {
        "light" => Some(false),
        "dark" => Some(true),
        _ => None,
    }
}

/// The frame colours now in use (light until a theme is applied).
pub fn frame_now(cx: &App) -> Frame {
    cx.try_global::<Frame>().copied().unwrap_or(LIGHT.frame)
}

pub fn apply(name: &str, cx: &mut App) {
    let system_dark = matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
    let l = look(name, system_dark);
    cx.set_global(InUse(resolve(name, system_dark)));
    Theme::change(if l.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    let c = |v: u32| Hsla::from(rgb(v));
    let t = Theme::global_mut(cx);
    t.background = c(l.bg);
    t.foreground = c(l.text);
    t.border = c(l.line);
    t.input = c(l.line);
    t.popover = c(l.panel);
    t.popover_foreground = c(l.text);
    t.secondary = c(l.panel);
    t.secondary_hover = c(l.panel2);
    t.secondary_foreground = c(l.text);
    t.muted = c(l.panel2);
    t.muted_foreground = c(l.mute);
    t.primary = c(l.accent);
    t.primary_hover = c(l.accent);
    t.primary_foreground = c(l.on_accent);
    t.danger = c(l.err);
    t.button_primary = c(l.accent);
    t.button_primary_hover = c(l.accent);
    t.button_primary_active = c(l.accent);
    t.button_primary_foreground = c(l.on_accent);
    // gpui-component paints buttons, the primary one too, from its resolved tokens, not from the colours above: without
    // this a primary button kept the default theme's black (white in dark) instead of the accent
    t.tokens = (&t.colors).into();
    cx.set_global(l.frame);
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_web_theme_has_a_look_and_simple_is_its_own() {
        for name in ["light", "dark", "simple", "cyber", "cinema", "contrast"] {
            assert!(!std::ptr::eq(look(name, false), look("auto", true)) || name == "dark", "{name}");
        }
        let s = look("simple", true);
        assert_eq!((s.bg, s.accent, s.frame.rail_mark, s.frame.cue), (0xf6f7f9, 0x1d5bbf, 0x6fbbed, 0x1d5bbf));
        assert!(!s.dark && !s.frame.mascot, "simple stays light and has no gold cue whatever Windows uses");
        assert!(look("auto", false).frame.mascot && look("auto", true).frame.mascot, "the default is the mascot look");
        assert_eq!(look("dark", false).bg, 0x0f1428, "dark follows mockup C");
    }

    #[test]
    fn auto_resolves_to_light_or_dark_and_the_others_stay() {
        assert_eq!(resolve("auto", true), "dark");
        assert_eq!(resolve("", false), "light");
        assert_eq!(resolve("simple", true), "simple");
        for name in ["light", "dark", "simple", "cyber", "cinema", "contrast"] {
            assert!(std::ptr::eq(look(resolve(name, false), false), look(name, false)), "{name}");
        }
    }
}
