//! The web interface's colours (design-system/ariko-bot/tokens.json), so both windows look the same.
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
    accent2: u32,
    on_accent: u32,
    err: u32,
    on_err: u32,
    frame: Frame,
}

/// The colours and radii of the frame (rail, page column, heading): `--rail`, `--rail-text`, `--rail-on`,
/// `--rail-mark`, `--colbg`, `--sel`, `--cue`, `--r`, `--rc` of each theme in design-system/ariko-bot/tokens.json.
#[derive(Clone, Copy)]
pub struct Frame {
    pub rail: u32,
    pub rail_text: u32,
    pub rail_on: u32,
    pub rail_mark: u32,
    pub colbg: u32,
    pub sel: u32,
    pub cue: u32,
    /// Card/panel corner radius in px (`--r`).
    pub r: f32,
    /// Control/button corner radius in px (`--rc`).
    pub rc: f32,
    /// The mascot looks (light, dark) mark the page title with a short gold cue.
    pub mascot: bool,
}
impl gpui::Global for Frame {}

// BEGIN GENERATED TOKENS (tools/sync_tokens_rust.py)
const LIGHT: Look = Look {
    dark: false, bg: 0xeef1f6, panel: 0xffffff, panel2: 0xe9edf4, line: 0xcfd6e2,
    text: 0x14213d, mute: 0x56617a, accent: 0x2456c9, accent2: 0x1c449f, on_accent: 0xffffff,
    err: 0xc02b2b, on_err: 0xffffff,
    frame: Frame { rail: 0x14213d, rail_text: 0xc3cce0, rail_on: 0xffd23f, rail_mark: 0xffd23f, colbg: 0xf7f9fc, sel: 0xe3ebfb, cue: 0xffd23f, r: 12.0, rc: 8.0, mascot: true },
};
const DARK: Look = Look {
    dark: true, bg: 0x0f1428, panel: 0x1a2244, panel2: 0x232d55, line: 0x36426e,
    text: 0xe9edf7, mute: 0xa3afcc, accent: 0x6fbbed, accent2: 0x4fa3dc, on_accent: 0x0b0f1e,
    err: 0xff8a8a, on_err: 0x0b0f1e,
    frame: Frame { rail: 0x0b0f1e, rail_text: 0xc3cce0, rail_on: 0xffd23f, rail_mark: 0xffd23f, colbg: 0x131936, sel: 0x1f3560, cue: 0xffd23f, r: 12.0, rc: 8.0, mascot: true },
};
const SIMPLE: Look = Look {
    dark: false, bg: 0xf6f7f9, panel: 0xffffff, panel2: 0xeef0f3, line: 0xc9ced6,
    text: 0x1c2029, mute: 0x565e6c, accent: 0x1d5bbf, accent2: 0x174a9c, on_accent: 0xffffff,
    err: 0xc02b2b, on_err: 0xffffff,
    frame: Frame { rail: 0x14213d, rail_text: 0xc3cce0, rail_on: 0xffffff, rail_mark: 0x6fbbed, colbg: 0xffffff, sel: 0xe4ecfa, cue: 0x1d5bbf, r: 6.0, rc: 6.0, mascot: false },
};
const CYBER: Look = Look {
    dark: true, bg: 0x0b0f1e, panel: 0x111830, panel2: 0x19223f, line: 0x2b3a66,
    text: 0xeaf6ff, mute: 0x8fa3c9, accent: 0x2de2e6, accent2: 0x1fb8bd, on_accent: 0x0b0f1e,
    err: 0xff5c8a, on_err: 0x0b0f1e,
    frame: Frame { rail: 0x060913, rail_text: 0x9fc9e8, rail_on: 0x2de2e6, rail_mark: 0x2de2e6, colbg: 0x0e1428, sel: 0x10394a, cue: 0x2de2e6, r: 2.0, rc: 2.0, mascot: false },
};
const CINEMA: Look = Look {
    dark: true, bg: 0x17120f, panel: 0x221b16, panel2: 0x2c231c, line: 0x4a3b2e,
    text: 0xf4eadc, mute: 0xb6a591, accent: 0xe9a23b, accent2: 0xc9862a, on_accent: 0x1d150d,
    err: 0xff8a7a, on_err: 0x1d150d,
    frame: Frame { rail: 0x0f0b08, rail_text: 0xc4b29c, rail_on: 0xe9a23b, rail_mark: 0xe9a23b, colbg: 0x1c1612, sel: 0x3d2d18, cue: 0xe9a23b, r: 6.0, rc: 6.0, mascot: false },
};
const CONTRAST: Look = Look {
    dark: true, bg: 0x000000, panel: 0x000000, panel2: 0x141414, line: 0xffffff,
    text: 0xffffff, mute: 0xe0e0e0, accent: 0x8fd8ff, accent2: 0xffffff, on_accent: 0x000000,
    err: 0xff9090, on_err: 0x000000,
    frame: Frame { rail: 0x000000, rail_text: 0xffffff, rail_on: 0xffeb3b, rail_mark: 0xffeb3b, colbg: 0x000000, sel: 0x003a5c, cue: 0xffeb3b, r: 4.0, rc: 4.0, mascot: false },
};
// END GENERATED TOKENS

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
    t.primary_hover = c(l.accent2);
    t.primary_foreground = c(l.on_accent);
    t.danger = c(l.err);
    t.danger_foreground = c(l.on_err);
    t.button_primary = c(l.accent);
    t.button_primary_hover = c(l.accent2);
    t.button_primary_active = c(l.accent2);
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
        assert_eq!(look("dark", false).bg, 0x0f1428, "dark follows UI v2 tokens.json");
        let cy = look("cyber", false);
        assert_eq!((cy.frame.cue, cy.frame.rail_on, cy.frame.r, cy.frame.rc), (0x2de2e6, 0x2de2e6, 2.0, 2.0));
        let ci = look("cinema", false);
        assert_eq!((ci.frame.cue, ci.frame.rail_on, ci.frame.r, ci.frame.rc), (0xe9a23b, 0xe9a23b, 6.0, 6.0));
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
