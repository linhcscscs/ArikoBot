//! The frame of the web interface (frontend/src/shell/, docs/design/ui-mockup-c.md): a rail of six parents, the column of
//! the open parent's pages under group labels, foldable. The tree mirrors frontend/src/modules/*/index.js.
use std::sync::Arc;

use gpui::{div, img, prelude::*, px, rgb, rgba, Context, FontWeight, Hsla, Image, ImageFormat};
use gpui_component::ActiveTheme;

use crate::kit::{self, tx, LANGUAGES};
use crate::theme::frame_now;
use crate::{welcome, Shell};

/// A group of a parent's column: the code of its label ("" = none, as the first group) and its page title codes.
type Group = (&'static str, &'static [&'static str]);
/// (web id, name code, short name code for the rail, icon path as in the parent's index.js, its column)
type Parent = (&'static str, &'static str, &'static str, &'static str, &'static [Group]);

/// The six parents in rail order (frontend/src/modules/index.js); system sits at the foot of the rail.
/// RESULT has no web page: it sits under Home, beside the jobs.
pub(crate) const PARENTS: &[Parent] = &[
    ("home", "HM_NAME", "HM_NAME", "M4 11l8-7 8 7M6 10v10h4v-6h4v6h4V10", &[("", &["OVERVIEW", "HISTORY", "RESULT", "GD_NAME"])]),
    ("translate", "TRANSLATE", "TRANSLATE", "M4 5h16v11H10l-4 4v-4H4zM8 9h8M8 12h5", &[
        ("VIDEO", &["VIDEO", "DOWNLOAD_VIDEOS", "SHORTS", "THUMB_PICTURE"]),
        ("IMAGE", &["IMAGE_TRANSLATION"]),
        ("LIVE", &["SCREEN_TRANSLATION", "VOICE_TRANSLATION"]),
    ]),
    ("voice", "VOICE", "VOICE", "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3zM5 11a7 7 0 0 0 14 0M12 18v3", &[
        ("", &["VOICE_LIBRARY", "CREATE_VOICE", "READ_SCRIPT"]),
        ("VOICE_CHANGER", &["LIVE_VOICE_CHANGER", "SOUNDS_AND_SHORTCUTS"]),
    ]),
    ("auto", "AUTO_AI", "AUTO_AI_SHORT", "M4 4h6v6H4zM14 14h6v6h-6zM10 7h7v7", &[
        ("", &["WORKFLOW", "COMPOSE", "ANALYZE", "WATCHED_FOLDER", "CHANNEL_WATCH"]),
        ("AI", &["AGENT", "SKILLS", "SKILL_STORE"]),
    ]),
    ("share", "POST", "POST", "M21 3 3 11l7 3 3 7zM10 14l5-5", &[
        ("POST", &["POSTING_SCHEDULE", "CAL_TITLE", "CONNECT_ACCOUNT", "POST_STATS"]),
        ("AFFILIATE", &["PRODUCTS_BOOK", "CREATE_AFFILIATE_LINK", "PRODUCT_VIDEO", "BIO_TITLE", "DATA_COLLECTION", "LEDGER_TITLE"]),
    ]),
    ("system", "SYSTEM", "SYSTEM", "M4 7h9M19 7h1M4 17h1M11 17h9M16 4v6M8 14v6", &[("", &["SY_APPEARANCE", "SY_TRANSLATION", "SY_FEATURES", "SY_MACHINE"])]),
];

/// The name a page goes by in the column and its heading, where the web names it differently from the page's code.
pub(crate) fn label(code: &str) -> &str {
    match code {
        "HISTORY" => "TASK",
        other => other,
    }
}

/// The parent a page sits under.
pub(crate) fn parent_of(code: &str) -> Option<&'static Parent> {
    PARENTS.iter().find(|p| p.4.iter().any(|g| g.1.contains(&code)))
}

/// A parent is shown unless it is Share on a server without the posting API (App.jsx `posting`).
fn open(parent: &str, posting: bool) -> bool {
    posting || parent != "share"
}

pub(crate) fn icon(path: &str, color: u32) -> Arc<Image> {
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='40' viewBox='0 0 24 24' fill='none' stroke='#{color:06x}' stroke-width='1.7' stroke-linecap='round' stroke-linejoin='round'><path d='{path}'/></svg>"
    );
    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
}

impl Shell {
    /// The position of a page, if it is not switched off.
    pub(crate) fn shown(&self, code: &str, cx: &gpui::App) -> Option<usize> {
        let open = parent_of(code).is_some_and(|p| open(p.0, self.posting));
        (open && !kit::hidden(code, cx)).then(|| self.pages.iter().position(|(c, _)| *c == code)).flatten()
    }

    fn first_shown(&self, parent: &Parent, cx: &gpui::App) -> Option<usize> {
        parent.4.iter().flat_map(|g| g.1.iter()).find_map(|c| self.shown(c, cx))
    }

    /// The rail: the mascot, one button per parent that has a page left, system at the foot.
    pub(crate) fn rail(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let f = frame_now(cx);
        let current = parent_of(self.pages[self.page].0).map(|p| p.0);
        // a job runs: a dot on Home, where it can be followed, while another parent is open (Rail.jsx `busy`)
        let busy = self.busy().then_some("home").filter(|h| current != Some(*h));
        let button = |shell: &Self, parent: &'static Parent, cx: &mut Context<Self>| {
            let first = shell.first_shown(parent, cx)?;
            let on = current == Some(parent.0);
            let color = if on { f.rail_on } else { f.rail_text };
            Some(
                div()
                    .id(parent.0)
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.))
                    .w(px(56.))
                    .flex_none()
                    .pt(px(8.))
                    .pb(px(6.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(rgb(color))
                    .hover(|d| d.bg(rgba(0xffffff14)))
                    .when(on, |d| {
                        d.bg(rgba(0xffffff17))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().absolute().left(px(-4.)).top(px(12.)).bottom(px(12.)).w(px(3.)).rounded_r(px(3.)).bg(rgb(f.rail_mark)))
                    })
                    .child(img(icon(parent.3, color)).size(px(20.)))
                    .when(busy == Some(parent.0), |d| {
                        d.child(div().absolute().top(px(6.)).right(px(10.)).size(px(8.)).rounded_full().bg(rgb(0xff9f1c)).border_1().border_color(rgb(f.rail)))
                    })
                    .child(div().whitespace_nowrap().child(tx(cx, parent.2)))
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.page = first;
                        cx.notify();
                    })),
            )
        };
        let (foot, top): (Vec<&Parent>, Vec<&Parent>) = PARENTS.iter().partition(|p| p.0 == "system");
        let top: Vec<_> = top.into_iter().filter_map(|p| button(self, p, cx)).collect();
        let foot: Vec<_> = foot.into_iter().filter_map(|p| button(self, p, cx)).collect();
        let home = PARENTS.iter().find_map(|p| self.first_shown(p, cx)).unwrap_or(0);
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.))
            .w(px(64.))
            .flex_none()
            .pt(px(6.))
            .pb(px(10.))
            .bg(rgb(f.rail))
            .child(
                div().id("brand").mb(px(6.)).cursor_pointer().child(img(welcome::mascot()).size(px(42.))).on_click(cx.listener(move |shell, _, _, cx| {
                    shell.page = home;
                    cx.notify();
                })),
            )
            .children(top)
            .child(div().flex_1())
            .children(foot)
    }

    /// The column of the open parent: its name, its pages under group labels, then the way back and the languages.
    pub(crate) fn column(&self, danger: Hsla, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let f = frame_now(cx);
        let (line, mute, accent, text, hover) = (cx.theme().border, cx.theme().muted_foreground, cx.theme().primary, cx.theme().foreground, cx.theme().muted);
        let parent = parent_of(self.pages[self.page].0);
        let mut kids: Vec<gpui::AnyElement> = Vec::new();
        for (section, codes) in parent.map_or(&[][..], |p| p.4) {
            let pages: Vec<usize> = codes.iter().filter_map(|c| self.shown(c, cx)).collect();
            // a label stays only when a page of its group is left
            if !section.is_empty() && !pages.is_empty() {
                kids.push(div().flex_none().pt(px(14.)).px(px(14.)).pb(px(4.)).text_xs().font_weight(FontWeight::SEMIBOLD).text_color(mute).child(tx(cx, section)).into_any_element());
            }
            for i in pages {
                let code = self.pages[i].0;
                let on = i == self.page;
                kids.push(
                    div()
                        .id(code)
                        .relative()
                        .flex()
                        .items_center()
                        .flex_none()
                        .min_h(px(36.))
                        .py(px(6.))
                        .pl(px(14.))
                        .pr(px(10.))
                        .rounded(px(8.))
                        .text_sm()
                        .cursor_pointer()
                        .hover(|d| d.bg(hover))
                        .when(on, |d| {
                            d.bg(rgb(f.sel))
                                .text_color(accent)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(div().absolute().left(px(4.)).top(px(9.)).bottom(px(9.)).w(px(3.)).rounded(px(3.)).bg(accent))
                        })
                        .child(tx(cx, label(code)))
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            shell.page = i;
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
        }
        let active = kit::language(cx);
        let languages: Vec<_> = LANGUAGES
            .iter()
            .map(|&(code, name)| {
                div()
                    .id(code)
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .text_xs()
                    .cursor_pointer()
                    .text_color(mute)
                    .when(code == active, |d| d.bg(rgb(f.sel)).text_color(accent))
                    .child(name)
                    .on_click(cx.listener(move |shell, _, _, cx| shell.choose_language(code, cx)))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .w(px(184.))
            .flex_none()
            .bg(rgb(f.colbg))
            .text_color(text)
            .border_r_1()
            .border_color(line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(56.))
                    .flex_none()
                    .px(px(16.))
                    .border_b_1()
                    .border_color(line)
                    .font_weight(FontWeight::SEMIBOLD)
                    .children(parent.map(|p| tx(cx, p.1))),
            )
            .child(div().id("kids").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(2.)).py(px(10.)).px(px(8.)).children(kids))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .border_t_1()
                    .border_color(line)
                    .child(
                        div()
                            .id("old-ui")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .text_sm()
                            .cursor_pointer()
                            .hover(|d| d.bg(hover))
                            .child(tx(cx, "BACK_TO_OLD_INTERFACE"))
                            .on_click(cx.listener(|shell, _, _, cx| shell.leave(cx))),
                    )
                    .child(div().flex().gap_1().children(languages))
                    .children(self.lang_error.clone().map(|e| div().text_xs().text_color(danger).child(e))),
            )
    }

    /// The button that folds the column away, at the left of the top bar.
    pub(crate) fn fold_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let color = if self.mini { cx.theme().primary } else { cx.theme().muted_foreground };
        let panel = "M4 5h16v14H4zM9 5v14";
        div()
            .id("side-fold")
            .flex()
            .items_center()
            .justify_center()
            .size(px(34.))
            .flex_none()
            .rounded(px(10.))
            .cursor_pointer()
            .hover(|d| d.bg(cx.theme().muted))
            .child(img(icon(panel, hex(color))).size(px(18.)))
            .on_click(cx.listener(|shell, _, _, cx| {
                shell.mini = !shell.mini;
                cx.notify();
            }))
    }
}

/// An Hsla as the 0xrrggbb an SVG stroke takes.
pub(crate) fn hex(c: Hsla) -> u32 {
    let c = c.to_rgb();
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
    byte(c.r) << 16 | byte(c.g) << 8 | byte(c.b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::feature_id;
    use crate::pages::PAGES;

    /// The web tree, read from the parents' index.js: (parent id, [(section, [leaf ids])]).
    fn web() -> Vec<(String, Vec<(String, Vec<String>)>)> {
        let files = [
            include_str!("../../frontend/src/modules/home/index.js"),
            include_str!("../../frontend/src/modules/translate/index.js"),
            include_str!("../../frontend/src/modules/voice/index.js"),
            include_str!("../../frontend/src/modules/auto/index.js"),
            include_str!("../../frontend/src/modules/share/index.js"),
            include_str!("../../frontend/src/modules/system/index.js"),
        ];
        let quoted = |s: &str| s.split('\'').nth(1).unwrap_or("").to_string();
        files
            .iter()
            .map(|src| {
                let body = &src[src.find("export default").expect("a parent")..];
                let id = quoted(&body[body.find("id:").unwrap()..]);
                let mut groups = vec![(String::new(), Vec::new())];
                for part in body.split("{ ").skip(1) {
                    if let Some(rest) = part.strip_prefix("section: ") {
                        // tx('CODE') or a plain 'word': the code or the word
                        groups.push((quoted(rest), Vec::new()));
                    } else if let Some(rest) = part.strip_prefix("id: ") {
                        groups.last_mut().unwrap().1.push(quoted(rest));
                    }
                }
                (id, groups)
            })
            .collect()
    }

    /// Web pages the window has no page for yet, and window pages the web has no page for.
    const NOT_HERE: &[&str] = &[];
    const ONLY_HERE: &[&str] = &["result"];

    #[test]
    fn the_rail_has_the_six_web_parents_in_order() {
        let ids: Vec<_> = PARENTS.iter().map(|p| p.0).collect();
        assert_eq!(ids, ["home", "translate", "voice", "auto", "share", "system"]);
        assert_eq!(web().iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), ids, "frontend/src/modules/index.js order");
    }

    #[test]
    fn each_parent_has_the_web_groups_labels_and_page_order() {
        for ((id, groups), parent) in web().into_iter().zip(PARENTS) {
            let want: Vec<(String, Vec<String>)> = groups
                .into_iter()
                .map(|(s, ids)| (s, ids.into_iter().filter(|i| !NOT_HERE.contains(&i.as_str())).collect::<Vec<_>>()))
                .filter(|(s, ids)| !(s.is_empty() && ids.is_empty()))
                .collect();
            let have: Vec<(String, Vec<String>)> = parent
                .4
                .iter()
                .map(|(s, codes)| (s.to_string(), codes.iter().map(|c| feature_id(c)).filter(|i| !ONLY_HERE.contains(&i.as_str())).collect()))
                .collect();
            assert_eq!(have, want, "parent {id}");
        }
    }

    #[test]
    fn every_page_is_reachable_once_and_every_entry_is_a_page() {
        let tree: Vec<&str> = PARENTS.iter().flat_map(|p| p.4.iter().flat_map(|g| g.1.iter().copied())).collect();
        for (code, _) in PAGES {
            assert_eq!(tree.iter().filter(|c| *c == code).count(), 1, "{code} in the menu once");
            assert!(parent_of(code).is_some());
        }
        for code in &tree {
            assert!(PAGES.iter().any(|(c, _)| c == code), "{code} has a page");
        }
        assert_eq!(tree.len(), PAGES.len());
    }

    #[test]
    fn jumps_from_pages_land_under_the_right_parent() {
        assert_eq!(parent_of("POSTING_SCHEDULE").map(|p| p.0), Some("share"));
        assert_eq!(parent_of("HISTORY").map(|p| p.0), Some("home"));
        assert_eq!(parent_of("READ_SCRIPT").map(|p| p.0), Some("voice"), "script moved from Translate to Voice");
        assert_eq!(label("HISTORY"), "TASK");
        assert_eq!(label("VIDEO"), "VIDEO");
    }

    #[test]
    fn share_hides_only_without_the_posting_api() {
        let shown = |posting| PARENTS.iter().filter(|p| open(p.0, posting)).map(|p| p.0).collect::<Vec<_>>();
        assert_eq!(shown(true).len(), 6);
        assert_eq!(shown(false), ["home", "translate", "voice", "auto", "system"]);
    }

    #[test]
    fn an_svg_stroke_takes_the_theme_colour() {
        assert_eq!(hex(Hsla::from(rgb(0x1d5bbf))), 0x1d5bbf);
    }
}
