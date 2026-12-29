//! Affiliate link page (mirroring frontend/src/modules/share/AffiliatePage.jsx): saved link templates, a
//! quick Shopee template maker, product link → final affiliate link with a copy button, and the disclosure
//! sentence the templates carry (advertising rules). Templates live on the server, shared with the web tab;
//! this page is read once, without polling, as on the web. "Attach to the comment" has no shared draft in
//! the native window (GPUI-14 §4): it puts the block on the clipboard and jumps to the posting schedule
//! (kit::goto), where you paste it into the comment box.
use std::sync::{Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use regex::Regex;
use serde_json::{json, Value};

use super::post::PLATFORMS;

/// The product link last typed on this page; the Post page pre-fills its own product boxes with it.
pub(super) static LAST_PRODUCT: Mutex<String> = Mutex::new(String::new());
use crate::kit::{self, encode, request, tx, tx_with, Method};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    /// which link template the picker is open for
    Template,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Template {
    pub(super) name: String,
    template: String,
    disclosure: String,
}

/// The fixed part of each template: where its link goes, or its first fixed parameter (postText.js templateMarkers).
pub(super) fn template_markers(templates: &[Template]) -> Vec<String> {
    let param = Regex::new(r"^[\w.-]+=[^{}]+$").unwrap();
    templates
        .iter()
        .flat_map(|t| {
            let s = t.template.trim();
            if s.contains("{url}") || s.contains("{url_enc}") {
                let head = s.split('{').next().unwrap_or_default();
                let long = head.strip_prefix("https://").or_else(|| head.strip_prefix("http://")).is_some_and(|rest| rest.chars().count() >= 4);
                return if long { vec![head.to_string()] } else { Vec::new() };
            }
            s.split('&').map(str::trim).filter(|x| param.is_match(x)).take(1).map(str::to_string).collect()
        })
        .collect()
}

/// `GET /api/social/affiliate` rows.
pub(super) fn parse_templates(val: &Value) -> Vec<Template> {
    val.as_array()
        .into_iter()
        .flatten()
        .map(|t| Template {
            name: t["name"].as_str().unwrap_or_default().to_string(),
            template: t["template"].as_str().unwrap_or_default().to_string(),
            disclosure: t["disclosure"].as_str().unwrap_or_default().to_string(),
        })
        .collect()
}

/// The web fallback (JSX:16): the chosen name is kept only while such a template exists, else the first one.
pub(super) fn effective_pick(templates: &[Template], want: &str) -> String {
    if templates.iter().any(|t| t.name == want) {
        want.to_string()
    } else {
        templates.first().map(|t| t.name.clone()).unwrap_or_default()
    }
}

/// `POST /api/social/affiliate/link` body, camelCase.
pub(super) fn link_body(template: &str, url: &str, sub: &str) -> Value {
    json!({ "template": template, "url": url, "sub": sub })
}

/// `POST /api/social/affiliate` body (the `AffiliateTemplate` record).
fn template_body(name: &str, template: &str, disclosure: &str) -> Value {
    json!({ "name": name, "template": template, "disclosure": disclosure })
}

/// The Shopee shortcut of the web page (JSX:25): the id goes into the ready-made redirect template.
fn shopee_template(id: &str) -> String {
    format!("https://s.shopee.vn/an_redir?origin_link={{url_enc}}&affiliate_id={id}&sub_id={{sub}}")
}

/// `SHOPEE_AFFILIATE_ID_STRING_DIGITS_PART`: five to twenty digits, trimmed (JSX:24).
fn shopee_id_ok(id: &str) -> bool {
    static ID: OnceLock<Regex> = OnceLock::new();
    ID.get_or_init(|| Regex::new(r"^\d{5,20}$").unwrap()).is_match(id.trim())
}

/// `withLink` of social.js: the comment, then the link line, then the disclosure; empty lines drop out.
pub(super) fn with_link(text: &str, out: &str, disclosure: &str) -> String {
    [text.trim().to_string(), format!("👉 {out}"), disclosure.to_string()].into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

/// The `comment-defaults` body after saving `text` for one platform (`to`), or for all when `to` is empty:
/// then the common text is replaced and no platform keeps its own (AffiliatePage.jsx `saveDefault`).
fn default_update(current: &Value, to: &str, text: &str) -> Value {
    if to.is_empty() {
        return json!({ "comment": text, "platforms": {} });
    }
    let mut platforms = current["platforms"].as_object().cloned().unwrap_or_default();
    platforms.insert(to.to_string(), json!(text));
    json!({ "comment": current["comment"].as_str().unwrap_or_default(), "platforms": platforms })
}

struct AffiliatePage {
    templates: Vec<Template>,
    pick: String,
    disclosure: String,
    out: String,
    /// the platform "save as default comment" writes for; "" = all
    def_to: &'static str,
    /// no template at the first load: the templates card comes first, and stays there
    setup: Option<bool>,
    msg: Option<(bool, String)>,
    load_error: Option<String>,
    busy: bool,
    open: Option<Menu>,
    init_started: bool,
    inputs_dirty: bool,
    link_in: Entity<InputState>,
    sub_in: Entity<InputState>,
    name_in: Entity<InputState>,
    tmpl_in: Entity<InputState>,
    note_in: Entity<InputState>,
    shopee_in: Entity<InputState>,
    out_in: Entity<InputState>,
    link: String,
    sub: String,
    name: String,
    tmpl: String,
    note: String,
    shopee_id: String,
    _subs: Vec<Subscription>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<AffiliatePage>| {
        let link_in = cx.new(|cx| InputState::new(window, cx).placeholder("https://…"));
        let sub_in = cx.new(|cx| InputState::new(window, cx).placeholder("video-12"));
        let name_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "MARKETPLACE_A")));
        let tmpl_in = cx.new(|cx| InputState::new(window, cx).placeholder("tag=abc-20"));
        // the disclosure the web seeds the note field with (JSX:12), in the user's language
        let note_default = tx(cx, "AFFILIATE_DISCLOSURE_DEFAULT").to_string();
        let note_in = cx.new(|cx| InputState::new(window, cx));
        note_in.update(cx, |s, cx| s.set_value(note_default.clone(), window, cx));
        let shopee_in = cx.new(|cx| InputState::new(window, cx).placeholder("17300000000"));
        let out_in = cx.new(|cx| InputState::new(window, cx));
        let mut subs = Vec::new();
        // every text mirrors into a plain field so submit helpers never reach into the inputs
        subs.push(cx.subscribe(&link_in, |page: &mut AffiliatePage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.link = input.read(cx).value().to_string();
                if let Ok(mut last) = LAST_PRODUCT.lock() {
                    last.clone_from(&page.link);
                }
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&sub_in, |page: &mut AffiliatePage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.sub = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&name_in, |page: &mut AffiliatePage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.name = input.read(cx).value().chars().take(60).collect();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&tmpl_in, |page: &mut AffiliatePage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.tmpl = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&note_in, |page: &mut AffiliatePage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.note = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&shopee_in, |page: &mut AffiliatePage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.shopee_id = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        AffiliatePage {
            templates: Vec::new(),
            pick: String::new(),
            disclosure: String::new(),
            out: String::new(),
            def_to: "",
            setup: None,
            msg: None,
            load_error: None,
            busy: false,
            open: None,
            init_started: false,
            inputs_dirty: false,
            link_in,
            sub_in,
            name_in,
            tmpl_in,
            note_in,
            shopee_in,
            out_in,
            link: String::new(),
            sub: String::new(),
            name: String::new(),
            tmpl: String::new(),
            note: note_default,
            shopee_id: String::new(),
            _subs: subs,
        }
    })
    .into()
}

impl AffiliatePage {
    fn start_init(&mut self, cx: &mut Context<Self>) {
        if self.init_started {
            return;
        }
        self.init_started = true;
        self.load(cx);
    }

    /// One read, no timer: the web does not poll this page either (JSX:14-15).
    fn load(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/social/affiliate", |page, answer, _| {
            match answer {
                Ok(list) => {
                    page.templates = parse_templates(&list);
                    page.setup.get_or_insert(page.templates.is_empty());
                    page.load_error = None;
                }
                Err(e) => page.load_error = Some(e),
            }
        });
    }

    fn chosen(&self) -> String {
        effective_pick(&self.templates, &self.pick)
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.inputs_dirty {
            return;
        }
        self.inputs_dirty = false;
        if self.out_in.read(cx).value().as_ref() != self.out {
            self.out_in.update(cx, |s, cx| s.set_value(self.out.clone(), window, cx));
        }
    }

    /// `POST /api/social/affiliate` then reload and select the row (JSX:18 `save`).
    fn save_template(&mut self, name: String, template: String, done: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.msg = None;
        let body = template_body(&name, &template, &self.note);
        request(cx, Method::Post(body), "/api/social/affiliate", move |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(_) => {
                    page.pick = name.clone();
                    page.load(cx);
                    page.msg = Some((true, done.clone()));
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn add_shopee(&mut self, cx: &mut Context<Self>) {
        if !shopee_id_ok(&self.shopee_id) {
            self.msg = Some((false, tx(cx, "SHOPEE_AFFILIATE_ID_STRING_DIGITS_PART").to_string()));
            cx.notify();
            return;
        }
        let id = self.shopee_id.trim().to_string();
        let template = shopee_template(&id);
        let done = tx(cx, "SHOPEE_TEMPLATE_ADDED_CREATE_TEST_LINK").to_string();
        self.save_template("Shopee".into(), template, done, cx);
    }

    /// `POST /api/social/affiliate/link` → `{link, disclosure}` (server errors speak in words, already translated).
    fn make_link(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.msg = None;
        let body = link_body(&self.chosen(), self.link.trim(), self.sub.trim());
        request(cx, Method::Post(body), "/api/social/affiliate/link", |page, answer, _| {
            page.busy = false;
            match answer {
                Ok(v) => {
                    page.out = v["link"].as_str().unwrap_or_default().to_string();
                    page.disclosure = v["disclosure"].as_str().unwrap_or_default().to_string();
                    page.inputs_dirty = true;
                    page.msg = None;
                }
                Err(e) => page.msg = Some((false, e)),
            }
        });
    }

    fn copy_out(&mut self, cx: &mut Context<Self>) {
        if self.out.is_empty() {
            return;
        }
        kit::copy(&self.out, cx);
        self.msg = Some((true, tx(cx, "COPIED_TO_CLIPBOARD").to_string()));
        cx.notify();
    }

    /// The web jumps to the post page with the draft comment extended (JSX:32-36); without a shared draft the
    /// block goes to the clipboard and the window jumps there to paste it.
    fn attach_comment(&mut self, cx: &mut Context<Self>) {
        if self.out.is_empty() {
            self.msg = Some((false, tx(cx, "CREATE_THE_LINK_FIRST").to_string()));
            cx.notify();
            return;
        }
        kit::copy(&with_link("", &self.out, &self.disclosure), cx);
        self.msg = Some((true, tx(cx, "LINK_TEXT_COPIED_PASTE_COMMENT_BOX").to_string()));
        kit::goto("POSTING_SCHEDULE", cx);
    }

    /// The link block becomes the default comment of every new post, or of one platform (`def_to`).
    fn save_default(&mut self, cx: &mut Context<Self>) {
        if self.out.is_empty() {
            self.msg = Some((false, tx(cx, "CREATE_THE_LINK_FIRST").to_string()));
            cx.notify();
            return;
        }
        if self.busy {
            return;
        }
        self.busy = true;
        self.msg = None;
        let (to, text) = (self.def_to, with_link("", &self.out, &self.disclosure));
        request(cx, Method::Get, "/api/social/comment-defaults", move |page, answer, cx| match answer {
            Ok(current) => request(cx, Method::Post(default_update(&current, to, &text)), "/api/social/comment-defaults", |page: &mut Self, answer, cx| {
                page.busy = false;
                page.msg = Some(match answer {
                    Ok(_) => (true, tx(cx, "DEFAULT_COMMENT_SAVED").to_string()),
                    Err(e) => (false, e),
                });
            }),
            Err(e) => {
                page.busy = false;
                page.msg = Some((false, e));
            }
        });
    }

    /// The web asks with `DELETE_TEMPLATE + " " + name + "?"` (JSX:37) — the same joined question here.
    fn remove_template(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let question: SharedString = format!("{} {}?", tx(cx, "DELETE_TEMPLATE"), name).into();
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                page.busy = true;
                let gone = name;
                request(cx, Method::Delete, format!("/api/social/affiliate/{}", encode(&gone)), move |page, answer, cx| {
                    page.busy = false;
                    match answer {
                        Ok(_) => {
                            if page.pick == gone {
                                page.pick.clear();
                            }
                            page.load(cx);
                        }
                        Err(e) => page.msg = Some((false, e)),
                    }
                });
            })
            .ok();
        })
        .detach();
    }
}

impl AffiliatePage {
    fn card(&self, cx: &App, title: Option<SharedString>) -> gpui::Div {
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
            .when_some(title, |d, t| d.child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(t)))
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

    fn message(&self, cx: &App) -> Option<gpui::Div> {
        let theme = cx.theme();
        self.msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(theme.primary)).when(!ok, |d| d.text_color(theme.danger)).child(m))
    }

    fn template_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.muted, theme.primary, theme.muted_foreground);
        let chosen = self.chosen();
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.templates.is_empty() {
            rows.push(div().px_3().py_1().text_sm().text_color(muted).child(tx(cx, "NO_SAMPLE_YET")).into_any_element());
        }
        for t in self.templates.iter() {
            let name = t.name.clone();
            let on = chosen == name;
            rows.push(
                div()
                    .id(SharedString::from(format!("af-tmpl-{name}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(name.clone())
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.pick = name.clone();
                        page.open = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        div().flex().flex_col().gap_1().p_2().rounded_md().border_1().border_color(line).children(rows).into_any_element()
    }

    fn create_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let open = self.open == Some(Menu::Template);
        let chosen = self.chosen();
        let trigger: SharedString = if chosen.is_empty() { tx(cx, "NO_SAMPLE_YET") } else { chosen.into() };
        let panel = open.then(|| self.template_panel(cx));
        let out_ready = !self.out.is_empty();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(cx.theme().secondary)
            .border_1()
            .border_color(cx.theme().border)
            .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "CREATE_AFFILIATE_LINK")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(Self::label(tx(cx, "TEMPLATE"), cx))
                            .child(
                                Self::chip("af-pick".into(), trigger, open, cx).on_click(cx.listener(|page, _, _, cx| {
                                    page.open = if page.open == Some(Menu::Template) { None } else { Some(Menu::Template) };
                                    cx.notify();
                                })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(Self::label(tx(cx, "EXTRA_TRACKING_CODE_OPTIONAL_REPLACES_SUB"), cx))
                            .child(div().w(px(200.)).child(Input::new(&self.sub_in).small().w_full())),
                    ),
            )
            .children(panel)
            .child(Self::label(tx(cx, "PRODUCT_LINK"), cx))
            .child(Input::new(&self.link_in).small().w_full())
            .child(
                Button::new("af-make")
                    .primary()
                    .label(tx(cx, "CREATE_LINK"))
                    .disabled(self.busy)
                    .on_click(cx.listener(|page, _, _, cx| page.make_link(cx))),
            )
            .child(Self::label(tx(cx, "RESULT"), cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.out_in).small().w_full().readonly(true)))
                    .child(
                        Button::new("af-copy")
                            .label(tx(cx, "COPY_TO_CLIPBOARD"))
                            .disabled(!out_ready)
                            .on_click(cx.listener(|page, _, _, cx| page.copy_out(cx))),
                    ),
            )
            .child(
                Button::new("af-attach")
                    .label(tx(cx, "ATTACH_COMMENT_NEW_POST"))
                    .disabled(!out_ready)
                    .on_click(cx.listener(|page, _, _, cx| page.attach_comment(cx))),
            )
            .child(Self::label(tx(cx, "DEFAULT_COMMENT_FOR"), cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .children(std::iter::once(("", tx(cx, "ALL_PLATFORMS"))).chain(PLATFORMS.iter().map(|(id, name)| (*id, SharedString::from(*name)))).map(|(id, name)| {
                        Self::chip(SharedString::from(format!("af-def-{id}")), name, self.def_to == id, cx).on_click(cx.listener(move |page, _, _, cx| {
                            page.def_to = id;
                            cx.notify();
                        }))
                    }))
                    .child(
                        Button::new("af-default")
                            .label(tx(cx, "SAVE_AS_DEFAULT_COMMENT"))
                            .disabled(self.busy || !out_ready)
                            .on_click(cx.listener(|page, _, _, cx| page.save_default(cx))),
                    ),
            )
            .children(self.message(cx))
            .children(self.load_error.clone().map(|e| div().text_sm().text_color(cx.theme().danger).child(e)))
            .child(div().text_xs().text_color(muted).child(tx(cx, "CREATE_AFFILIATE_MARKETING_LINK_FROM_PRODUCT")))
    }

    fn templates_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, line) = (theme.muted_foreground, theme.border);
        let hint = tx_with(
            cx,
            "GET_CODE_FROM_AFFILIATE_PROGRAM_JOINED",
            &[
                tx(cx, "ADD_PARAMETERS").as_ref(),
                "tag=ma-cua-ban-20&sub={sub}",
                tx(cx, "WRAPPER_LINK").as_ref(),
                "https://mang-affiliate.example/track?aff=123&url={url_enc}",
            ],
        );
        let rows: Vec<AnyElement> = self
            .templates
            .iter()
            .map(|t| {
                let name = t.name.clone();
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(220.))
                            .child(div().child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(name.clone())).child(div().text_xs().text_color(muted).child(t.template.clone()))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("af-del-{name}")))
                            .label(tx(cx, "DELETE"))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |page, _, window, cx| page.remove_template(name.clone(), window, cx))),
                    )
                    .into_any_element()
            })
            .collect();
        self.card(cx, Some(tx(cx, "YOUR_TEMPLATES")))
            .child(Self::label(tx(cx, "SHOPEE_ENTER_AFFILIATE_ID_CREATE_READY"), cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(180.)).child(Input::new(&self.shopee_in).small().w_full()))
                    .child(
                        Button::new("af-shopee")
                            .label(tx(cx, "ADD_SHOPEE_TEMPLATE"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|page, _, _, cx| page.add_shopee(cx))),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(hint))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        div().flex().flex_col().gap_1().child(Self::label(tx(cx, "TEMPLATE_NAME"), cx)).child(Input::new(&self.name_in).small().w_full()),
                    )
                    .child(
                        div().flex().flex_col().gap_1().child(Self::label(tx(cx, "TEMPLATE"), cx)).child(Input::new(&self.tmpl_in).small().w_full()),
                    ),
            )
            .child(Self::label(tx(cx, "PUBLIC_CAPTION_SHOWN_LINK"), cx))
            .child(Input::new(&self.note_in).small().w_full())
            .child(div().text_xs().text_color(muted).child(tx(cx, "ADVERTISING_LAWS_PLATFORM_TERMS_USUALLY_REQUIRE")))
            .child(
                Button::new("af-save")
                    .label(tx(cx, "SAVE_TEMPLATE"))
                    .disabled(self.busy)
                    .on_click(cx.listener(|page, _, _, cx| {
                        let done = tx(cx, "TEMPLATE_SAVED").to_string();
                        page.save_template(page.name.clone(), page.tmpl.clone(), done, cx);
                    })),
            )
            .children(self.message(cx))
            .children(rows)
    }
}

impl Render for AffiliatePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.init_started {
            self.start_init(cx);
        }
        self.sync_inputs(window, cx);
        let (link, templates) = (self.create_card(cx).into_any_element(), self.templates_card(cx).into_any_element());
        let cards = if self.setup == Some(true) { [templates, link] } else { [link, templates] };
        div().flex().flex_col().gap_4().pb_6().children(cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_parse_and_the_pick_falls_back_to_the_first() {
        let list = parse_templates(&json!([{"name": "Shopee", "template": "https://s?a={url_enc}", "disclosure": "(quảng cáo)"}, {"name": "Laz"}]));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].disclosure, "(quảng cáo)");
        assert_eq!(list[1].template, "");
        assert_eq!(effective_pick(&list, "Laz"), "Laz");
        assert_eq!(effective_pick(&list, "gone"), "Shopee", "a deleted choice falls back like JSX:16");
        assert_eq!(effective_pick(&[], "any"), "");
        assert_eq!(parse_templates(&json!("nope")).len(), 0);
    }

    #[test]
    fn the_bodies_keep_the_camel_case_field_names() {
        assert_eq!(link_body("Shopee", "https://a", "sub-1"), json!({"template": "Shopee", "url": "https://a", "sub": "sub-1"}));
        assert_eq!(template_body("Laz", "tag=x", ""), json!({"name": "Laz", "template": "tag=x", "disclosure": ""}));
        assert_eq!(shopee_template("17300000000"), "https://s.shopee.vn/an_redir?origin_link={url_enc}&affiliate_id=17300000000&sub_id={sub}");
    }

    #[test]
    fn the_shopee_id_is_a_digit_string_of_five_to_twenty() {
        assert!(shopee_id_ok("12345"));
        assert!(shopee_id_ok("  17300000000  "), "trim first, as the web does");
        assert!(!shopee_id_ok("1234"));
        assert!(!shopee_id_ok("12345678901234567890123"));
        assert!(!shopee_id_ok("12a45"));
        assert!(!shopee_id_ok(""));
    }

    #[test]
    fn the_comment_block_lines_up_the_link_and_the_disclosure() {
        assert_eq!(with_link("", "https://final", "(tài trợ)"), "👉 https://final\n(tài trợ)");
        assert_eq!(with_link("", "https://final", ""), "👉 https://final", "an empty disclosure drops");
        assert_eq!(with_link(" Xem nhé \n", "https://f", "(qc)"), "Xem nhé\n👉 https://f\n(qc)", "after the typed comment");
    }

    #[test]
    fn a_default_for_all_resets_the_platforms_one_for_a_platform_keeps_the_rest() {
        let current = json!({"comment": "chung", "platforms": {"threads": "ngắn"}});
        assert_eq!(default_update(&current, "", "mới"), json!({"comment": "mới", "platforms": {}}));
        assert_eq!(default_update(&current, "youtube", "yt"), json!({"comment": "chung", "platforms": {"threads": "ngắn", "youtube": "yt"}}));
        assert_eq!(default_update(&json!({}), "facebook", "fb"), json!({"comment": "", "platforms": {"facebook": "fb"}}));
    }

    #[test]
    fn delete_urls_encode_the_template_name() {
        assert_eq!(format!("/api/social/affiliate/{}", encode("Shop p/1")), "/api/social/affiliate/Shop%20p%2F1");
    }
}
