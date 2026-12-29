//! Link-in-bio page (mirroring frontend/src/modules/share/BioPage.jsx), reduced: the saved definition
//! (`GET /api/bio`) is shown read-only — title, intro and the links — with only the two trivial edits:
//! show/hide a link and move it up or down, saved back whole with `PUT /api/bio`. Editing texts and
//! pictures, the preview and writing index.html stay on the web page (a button opens it): the HTML
//! generator lives in frontend/src/lib/bio.js only, so the two windows can never build different pages.
use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    ActiveTheme, Disableable as _,
};
use serde_json::Value;

use crate::kit::{self, request, text, tx, tx_with, Method};

// ----------------------------------------------------------------- pure helpers

#[derive(Clone, Debug, PartialEq)]
struct BioLink {
    label: String,
    url: String,
    note: String,
    on: bool,
}

/// The links of a saved definition; `on` is true unless it is `false`, as `l.on !== false` on the web.
fn links(def: &Value) -> Vec<BioLink> {
    def["links"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| BioLink {
            label: l["label"].as_str().unwrap_or_default().to_string(),
            url: l["url"].as_str().unwrap_or_default().to_string(),
            note: l["note"].as_str().unwrap_or_default().to_string(),
            on: l["on"].as_bool() != Some(false),
        })
        .collect()
}

/// `move(i, d)` of the page: swaps link `i` with its neighbour; false when there is none.
fn move_link(def: &mut Value, i: usize, down: bool) -> bool {
    let Some(list) = def["links"].as_array_mut() else { return false };
    let Some(j) = (if down { i.checked_add(1) } else { i.checked_sub(1) }) else { return false };
    if i >= list.len() || j >= list.len() {
        return false;
    }
    list.swap(i, j);
    true
}

/// `setLink(i, { on })`: every other field of the link (picture, note…) stays as saved.
fn set_on(def: &mut Value, i: usize, on: bool) -> bool {
    match def["links"].get_mut(i) {
        Some(link) if link.is_object() => {
            link["on"] = Value::Bool(on);
            true
        }
        _ => false,
    }
}

/// Each link's name for a merge: label and address, with a count for the same pair met again.
fn link_keys(def: &Value) -> Vec<(String, String, usize)> {
    let mut met: Vec<(String, String, usize)> = Vec::new();
    links(def)
        .into_iter()
        .map(|l| {
            let n = met.iter().filter(|(a, b, _)| *a == l.label && *b == l.url).count();
            met.push((l.label.clone(), l.url.clone(), n));
            (l.label, l.url, n)
        })
        .collect()
}

/// The definition to write: the one stored now (`fresh`) with only what this page did since it read `seen` — the
/// links it showed or hid, and its order of the links it knows when it moved one. Texts, pictures and links added,
/// edited or removed on the web stay as stored; a link gone there does not come back.
fn bio_write(fresh: &Value, seen: &Value, mine: &Value) -> Value {
    let mut out = fresh.clone();
    let (was, now, here) = (link_keys(seen), link_keys(mine), link_keys(fresh));
    let on_in = |def: &Value, keys: &[(String, String, usize)], k: &(String, String, usize)| keys.iter().position(|x| x == k).and_then(|i| links(def).get(i).map(|l| l.on));
    let Some(list) = out["links"].as_array_mut() else { return out };
    for (i, k) in here.iter().enumerate() {
        if let (Some(before), Some(after)) = (on_in(seen, &was, k), on_in(mine, &now, k)) {
            if before != after && list[i].is_object() {
                list[i]["on"] = Value::Bool(after);
            }
        }
    }
    if was != now {
        // moved here: the links this page knows take its order, in the places they hold now
        let slots: Vec<usize> = (0..here.len()).filter(|&i| now.contains(&here[i])).collect();
        let mut moved: Vec<(usize, Value)> = slots.iter().map(|&i| (now.iter().position(|k| *k == here[i]).unwrap_or(0), list[i].clone())).collect();
        moved.sort_by_key(|(rank, _)| *rank);
        for (slot, (_, link)) in slots.into_iter().zip(moved) {
            list[slot] = link;
        }
    }
    out
}

// ----------------------------------------------------------------- page

struct BioPage {
    /// the saved definition, kept whole so a save sends back every field the web wrote
    def: Option<Value>,
    /// the definition as last read or written: what the toggles and moves are measured against
    seen: Option<Value>,
    changed: bool,
    busy: bool,
    msg: Option<(bool, String)>,
    visit: u64,
}

pub fn new(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_cx: &mut Context<BioPage>| BioPage { def: None, seen: None, changed: false, busy: false, msg: None, visit: 0 }).into()
}

impl BioPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/bio", |page, answer, _| match answer {
            Ok(def) => {
                page.def = def.is_object().then_some(def);
                page.seen = page.def.clone();
                page.changed = false;
            }
            Err(e) => page.msg = Some((false, e)),
        });
    }

    /// Reads the page again first and writes it with only this page's toggles and moves (`bio_write`).
    fn save(&mut self, cx: &mut Context<Self>) {
        let (Some(mine), Some(seen)) = (self.def.clone(), self.seen.clone()) else { return };
        if self.busy {
            return;
        }
        self.busy = true;
        self.msg = None;
        cx.notify();
        request(cx, Method::Get, "/api/bio", move |page, answer, cx| {
            let fresh = match answer {
                Ok(fresh) if fresh.is_object() => fresh,
                Ok(_) => seen.clone(), // nothing stored: what was read is all there is
                Err(e) => {
                    page.busy = false;
                    page.msg = Some((false, e));
                    return;
                }
            };
            let def = bio_write(&fresh, &seen, &mine);
            request(cx, Method::Put(def.clone()), "/api/bio", |page, answer, cx| {
                page.busy = false;
                match answer {
                    Ok(_) => {
                        page.def = Some(def.clone());
                        page.seen = Some(def);
                        page.changed = false;
                        page.msg = Some((true, tx(cx, "BIO_SAVED").to_string()));
                    }
                    Err(e) => page.msg = Some((false, e)),
                }
            });
        });
    }

    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Value) -> bool) {
        // while a save is out the page is about to show what was written: an edit now would be lost
        if !self.busy && self.def.as_mut().is_some_and(change) {
            self.changed = true;
            self.msg = None;
            cx.notify();
        }
    }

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

    fn link_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let (muted, line) = (theme.muted_foreground, theme.border);
        let list = self.def.as_ref().map(links).unwrap_or_default();
        let last = list.len().saturating_sub(1);
        list.into_iter()
            .enumerate()
            .map(|(i, l)| {
                let n = (i + 1).to_string();
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(240.))
                            .child(div().text_xs().text_color(muted).child(tx_with(cx, "BIO_LINK_N", &[&n])))
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(l.label))
                            .child(div().text_xs().text_color(muted).child(l.url))
                            .when(!l.note.is_empty(), |d| d.child(div().text_xs().child(l.note))),
                    )
                    .child(
                        Checkbox::new(SharedString::from(format!("bio-on-{i}")))
                            .checked(l.on)
                            .label(tx(cx, "BIO_ON"))
                            .on_click(cx.listener(move |page, on: &bool, _, cx| {
                                let on = *on;
                                page.edit(cx, |def| set_on(def, i, on));
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("bio-up-{i}")))
                            .label(tx(cx, "BIO_UP"))
                            .disabled(i == 0)
                            .on_click(cx.listener(move |page, _, _, cx| page.edit(cx, |def| move_link(def, i, false)))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("bio-down-{i}")))
                            .label(tx(cx, "BIO_DOWN"))
                            .disabled(i == last)
                            .on_click(cx.listener(move |page, _, _, cx| page.edit(cx, |def| move_link(def, i, true)))),
                    )
                    .into_any_element()
            })
            .collect()
    }
}

impl Render for BioPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // a fresh read on each visit (the web page may have saved meanwhile), never over unsaved toggles
        if kit::shown_again(&mut self.visit, cx) && !self.changed {
            self.load(cx);
        }
        let theme = cx.theme();
        let (muted, danger, accent) = (theme.muted_foreground, theme.danger, theme.primary);
        let empty = SharedString::default();
        let (title, intro) = self.def.as_ref().map(|d| (text(d, "title"), text(d, "intro"))).unwrap_or((empty.clone(), empty));
        let rows = self.link_rows(cx);
        let web = kit::url("/#bio");
        let head = Self::card(cx, tx(cx, "BIO_TITLE"))
            .child(div().text_xs().text_color(muted).child(tx(cx, "BIO_PAGE_TITLE")))
            .child(div().child(title))
            .child(div().text_xs().text_color(muted).child(tx(cx, "BIO_INTRO")))
            .child(div().text_sm().child(intro));
        let list = Self::card(cx, tx(cx, "BIO_LINKS")).when(rows.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "BIO_NO_LINKS")))).children(rows);
        let actions = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("bio-save")
                            .primary()
                            .label(tx(cx, "BIO_SAVE"))
                            .disabled(self.busy || !self.changed)
                            .on_click(cx.listener(|page, _, _, cx| page.save(cx))),
                    )
                    // texts, pictures, preview and index.html: on the web page, the only HTML generator
                    .child(Button::new("bio-web").label(tx(cx, "OPEN_ON_WEB_PAGE")).on_click(move |_, _, cx| cx.open_url(&web))),
            )
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().text_color(if ok { accent } else { danger }).child(m)))
            .child(div().text_xs().text_color(muted).child(tx(cx, "BIO_HINT")));
        div().flex().flex_col().gap_4().pb_6().child(head).child(list).child(actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn def() -> Value {
        json!({"title": "Shop", "links": [
            {"label": "A", "url": "https://a", "note": "", "image": "data:x", "on": true},
            {"label": "B", "url": "https://b"},
            {"label": "C", "url": "https://c", "on": false}
        ]})
    }

    #[test]
    fn links_read_on_unless_false() {
        let list = links(&def());
        assert_eq!(list.len(), 3);
        assert!(list[0].on && list[1].on, "a missing `on` shows, like l.on !== false");
        assert!(!list[2].on);
        assert_eq!(links(&json!(null)).len(), 0);
    }

    #[test]
    fn moves_swap_neighbours_and_stop_at_the_ends() {
        let mut d = def();
        assert!(!move_link(&mut d, 0, false));
        assert!(!move_link(&mut d, 2, true));
        assert!(move_link(&mut d, 0, true));
        assert_eq!(d["links"][1]["label"], "A");
        assert_eq!(d["links"][1]["image"], "data:x", "the whole link moves, picture included");
        assert!(!move_link(&mut json!({}), 0, true));
    }

    #[test]
    fn a_save_puts_only_this_pages_toggle_and_move_over_the_stored_page() {
        let seen = def();
        let mut mine = seen.clone();
        assert!(set_on(&mut mine, 0, false));
        assert!(move_link(&mut mine, 2, false)); // C before B
        // on the web meanwhile: the title changed, link B removed, link D added, C's picture set
        let fresh = json!({"title": "Shop 2", "links": [
            {"label": "A", "url": "https://a", "note": "", "image": "data:x", "on": true},
            {"label": "C", "url": "https://c", "on": false, "image": "data:c"},
            {"label": "D", "url": "https://d"}
        ]});
        let out = bio_write(&fresh, &seen, &mine);
        assert_eq!(out["title"], "Shop 2");
        let labels: Vec<&str> = out["links"].as_array().unwrap().iter().map(|l| l["label"].as_str().unwrap()).collect();
        assert_eq!(labels, ["A", "C", "D"], "B stays removed, D stays");
        assert_eq!(out["links"][0]["on"], false, "the toggle made here");
        assert_eq!(out["links"][1]["image"], "data:c");

        // only a move here: a toggle made elsewhere is kept, the order is this page's
        let mut moved = seen.clone();
        assert!(move_link(&mut moved, 0, true)); // B, A, C
        let mut fresh = seen.clone();
        assert!(set_on(&mut fresh, 2, true));
        let out = bio_write(&fresh, &seen, &moved);
        let labels: Vec<&str> = out["links"].as_array().unwrap().iter().map(|l| l["label"].as_str().unwrap()).collect();
        assert_eq!(labels, ["B", "A", "C"]);
        assert_eq!(out["links"][2]["on"], true);
        assert_eq!(bio_write(&fresh, &seen, &seen), fresh, "nothing done here: the stored page as it is");
    }

    #[test]
    fn toggles_keep_the_other_fields() {
        let mut d = def();
        assert!(set_on(&mut d, 0, false));
        assert_eq!(d["links"][0], json!({"label": "A", "url": "https://a", "note": "", "image": "data:x", "on": false}));
        assert!(set_on(&mut d, 1, false));
        assert_eq!(d["links"][1]["on"], json!(false));
        assert!(!set_on(&mut d, 9, true));
        assert_eq!(d["title"], "Shop");
    }
}
