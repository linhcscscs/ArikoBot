//! Shared UI widgets that many pages used to repeat verbatim.
use gpui::{div, prelude::*, px, App, SharedString};
use gpui_component::ActiveTheme;
use std::time::Duration;

/// How long a hidden status or notification stays before it fades. Pages with a different delay
/// (5 s, 12 s) keep their own constant.
pub const HIDDEN: Duration = Duration::from_secs(7);

/// A card panel: theme-synced corner radius (`--r`), secondary background, thin border, and an optional semibold title.
pub fn card(cx: &App, title: Option<SharedString>) -> gpui::Div {
    let theme = cx.theme();
    let frame = crate::theme::frame_now(cx);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_4()
        .rounded(px(frame.r))
        .bg(theme.secondary)
        .border_1()
        .border_color(theme.border)
        .when_some(title, |d, t| d.child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(t)))
}

/// A toggle chip: a small clickable label whose border turns primary when on, using theme control radius (`--rc`).
pub fn chip(id: SharedString, label: SharedString, on: bool, cx: &App) -> gpui::Stateful<gpui::Div> {
    let theme = cx.theme();
    let frame = crate::theme::frame_now(cx);
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded(px(frame.rc))
        .border_1()
        .border_color(if on { theme.primary } else { theme.border })
        .cursor_pointer()
        .text_sm()
        .when(on, |d| d.bg(theme.muted).text_color(theme.primary))
        .child(label)
}
