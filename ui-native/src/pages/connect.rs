//! Social accounts page (mirroring frontend/src/modules/share/ConnectPage.jsx): the per-platform guides
//! (YouTube OAuth client, Facebook Page id/token, Threads token), the connect forms, the account states
//! and the disconnect buttons (`docs/specs/gpui-15.md`). The web reloads the states when the window
//! regains focus (back from the Google tab); this window has no focus event, so while an OAuth sign-in
//! is open the page polls `GET /api/social/accounts` every three seconds for about ten minutes and shows
//! WAITING — the callback lands on the server, and the poll picks the connected account up.
use std::collections::HashMap;
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputContentType, InputEvent, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, request, tx, tx_with, Method};

/// The OAuth poll gives up after this many 3-second ticks (~10 minutes, GPUI-15 §1).
const OAUTH_TICKS: u32 = 200;

/// The four platforms of the status pill row, with the fixed labels the web shows (not translated).
const PLATFORMS: [(&str, &str); 4] = [("youtube", "YouTube"), ("facebook", "Facebook Page"), ("instagram", "Instagram"), ("threads", "Threads")];

/// Which `<details>` guide panel is open (the web folds them; here a chip toggles, GPUI-15 §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guide {
    Yt,
    Fb,
    Th,
}

// ----------------------------------------------------------------- pure helpers

/// `GET /api/social/accounts`: youtube/instagram are flags, facebook/threads carry the account name or null.
#[derive(Clone, Debug, Default, PartialEq)]
struct Accounts {
    youtube: bool,
    facebook: Option<String>,
    instagram: bool,
    threads: Option<String>,
}

fn parse_accounts(val: &Value) -> Accounts {
    Accounts {
        youtube: val["youtube"].as_bool().unwrap_or(false),
        facebook: val["facebook"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
        instagram: val["instagram"].as_bool().unwrap_or(false),
        threads: val["threads"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
    }
}

/// The pill row's per-platform state, from the same accounts object post.rs reads.
fn account_on(acc: &Accounts, id: &str) -> bool {
    match id {
        "youtube" => acc.youtube,
        "facebook" => acc.facebook.is_some(),
        "instagram" => acc.instagram,
        "threads" => acc.threads.is_some(),
        _ => false,
    }
}

/// `POST /api/social/youtube` body (`YouTubeClient` record), camelCase.
fn youtube_body(client_id: &str, client_secret: &str) -> Value {
    json!({ "clientId": client_id, "clientSecret": client_secret })
}

/// `POST /api/social/facebook` body (`FacebookPage` record).
fn facebook_body(page_id: &str, token: &str) -> Value {
    json!({ "pageId": page_id, "token": token })
}

/// `POST /api/social/threads` body (`ThreadsToken` record).
fn threads_body(token: &str) -> Value {
    json!({ "token": token })
}

/// When the OAuth wait ends: connected, or the ~10-minute budget spent.
fn oauth_done(connected: bool, tick: u32) -> bool {
    connected || tick >= OAUTH_TICKS
}

struct ConnectPage {
    acc: Accounts,
    /// card key (`yt`/`fb`/`th`, the web `say(card, m)`) → (ok, message)
    msg: HashMap<&'static str, (bool, String)>,
    open: Option<Guide>,
    init_started: bool,
    busy: bool,
    oauth_polling: bool,
    oauth_tick: u32,
    client_id_in: Entity<InputState>,
    client_secret_in: Entity<InputState>,
    page_id_in: Entity<InputState>,
    page_token_in: Entity<InputState>,
    threads_token_in: Entity<InputState>,
    client_id: String,
    client_secret: String,
    page_id: String,
    page_token: String,
    threads_token: String,
    inputs_dirty: bool,
    _subs: Vec<Subscription>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<ConnectPage>| {
        let client_id_in = cx.new(|cx| InputState::new(window, cx));
        // secrets are drawn masked (content_type(Password) is only a hint)
        let client_secret_in = cx.new(|cx| InputState::new(window, cx).masked(true));
        let page_id_in = cx.new(|cx| InputState::new(window, cx));
        let page_token_in = cx.new(|cx| InputState::new(window, cx).masked(true));
        let threads_token_in = cx.new(|cx| InputState::new(window, cx).masked(true));
        let mut subs = Vec::new();
        // every text mirrors into a plain field so the submit helpers never reach into the inputs
        subs.push(cx.subscribe(&client_id_in, |page: &mut ConnectPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.client_id = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&client_secret_in, |page: &mut ConnectPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.client_secret = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&page_id_in, |page: &mut ConnectPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.page_id = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&page_token_in, |page: &mut ConnectPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.page_token = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subs.push(cx.subscribe(&threads_token_in, |page: &mut ConnectPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.threads_token = input.read(cx).value().to_string();
                cx.notify();
            }
        }));
        ConnectPage {
            acc: Accounts::default(),
            msg: HashMap::new(),
            open: None,
            init_started: false,
            busy: false,
            oauth_polling: false,
            oauth_tick: 0,
            client_id_in,
            client_secret_in,
            page_id_in,
            page_token_in,
            threads_token_in,
            client_id: String::new(),
            client_secret: String::new(),
            page_id: String::new(),
            page_token: String::new(),
            threads_token: String::new(),
            inputs_dirty: false,
            _subs: subs,
        }
    })
    .into()
}

impl ConnectPage {
    fn start_init(&mut self, cx: &mut Context<Self>) {
        if self.init_started {
            return;
        }
        self.init_started = true;
        self.load_accounts(cx);
    }

    fn say(&mut self, card: &'static str, ok: bool, text: String) {
        self.msg.insert(card, (ok, text));
    }

    /// One read per open and after every change; the web reloads on window focus, the poll replaces it (§1).
    fn load_accounts(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/social/accounts", |page, answer, _| match answer {
            Ok(v) => page.acc = parse_accounts(&v),
            Err(e) => page.say("yt", false, e),
        });
    }

    /// `POST /api/social/youtube` → the Google consent address opens in the system browser, then the poll
    /// watches for the callback to land (JSX:24-31 without the popup-blocker trick).
    fn connect_youtube(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let body = youtube_body(self.client_id.trim(), self.client_secret.trim());
        request(cx, Method::Post(body), "/api/social/youtube", |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(v) => {
                    let url = v["url"].as_str().unwrap_or_default().to_string();
                    if url.is_empty() {
                        page.say("yt", false, tx(cx, "ERROR_2").to_string());
                        return;
                    }
                    cx.open_url(&url);
                    page.say("yt", true, tx(cx, "SIGN_GOOGLE_TAB_JUST_OPENED_THEN").to_string());
                    page.start_oauth_poll(cx);
                }
                Err(e) => page.say("yt", false, e),
            }
        });
    }

    /// Every 3s a read of the accounts; ends on CONNECTED, on timeout, or when the page goes away
    /// (the spawned loop's update fails and it breaks — pattern `start_setup_poll`, script.rs).
    fn start_oauth_poll(&mut self, cx: &mut Context<Self>) {
        self.oauth_tick = 0; // a second click on Connect gets its full ten minutes too
        if self.oauth_polling {
            return;
        }
        self.oauth_polling = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let keep = this.update(cx, |page, cx| {
                if !page.oauth_polling {
                    return false;
                }
                page.oauth_tick += 1;
                let tick = page.oauth_tick;
                page.check_oauth(tick, cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn check_oauth(&mut self, tick: u32, cx: &mut Context<Self>) {
        kit::poll(cx, "/api/social/accounts", move |page, answer, cx| {
            if !page.oauth_polling {
                return;
            }
            match answer {
                Ok(v) => {
                    page.acc = parse_accounts(&v);
                    if oauth_done(page.acc.youtube, tick) {
                        page.oauth_polling = false;
                        if page.acc.youtube {
                            page.say("yt", true, tx(cx, "CONNECTED").to_string());
                        } else {
                            page.say("yt", false, tx(cx, "NOT_CONNECTED").to_string());
                        }
                    }
                }
                Err(e) => {
                    if tick >= OAUTH_TICKS {
                        page.oauth_polling = false;
                    }
                    page.say("yt", false, e);
                }
            }
        });
    }

    /// Facebook and Threads share the web `connect(card, url, body, …)` (JSX:32-35): on success the
    /// secret field is cleared (the id stays), the card says `label + sep + name` and the states reload.
    fn connect_token(&mut self, card: &'static str, path: &'static str, body: Value, label: String, sep: &'static str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        request(cx, Method::Post(body), path, move |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(v) => {
                    let name = v["name"].as_str().unwrap_or_default().to_string();
                    match card {
                        "fb" => page.page_token.clear(),
                        _ => page.threads_token.clear(),
                    }
                    page.inputs_dirty = true;
                    page.say(card, true, format!("{label}{sep}{name}"));
                    page.load_accounts(cx);
                }
                Err(e) => page.say(card, false, e),
            }
        });
    }

    fn connect_facebook(&mut self, cx: &mut Context<Self>) {
        let body = facebook_body(self.page_id.trim(), &self.page_token);
        // web: tx('PAGE_CONNECTED') + ' ' + r.name
        self.connect_token("fb", "/api/social/facebook", body, tx(cx, "PAGE_CONNECTED").to_string(), " ", cx);
    }

    fn connect_threads(&mut self, cx: &mut Context<Self>) {
        let body = threads_body(&self.threads_token);
        // web: tx('CONNECTED_2') + r.name — the code already ends in "@"
        self.connect_token("th", "/api/social/threads", body, tx(cx, "CONNECTED_2").to_string(), "", cx);
    }

    /// `DELETE /api/social/accounts/{platform}` after a confirm (web deletes at once; here a question
    /// first — disconnecting YouTube also drops a scheduled upload). Facebook takes Instagram with it.
    fn disconnect(&mut self, platform: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let label: SharedString = PLATFORMS.iter().find(|(id, _)| *id == platform).map(|(_, n)| (*n).into()).unwrap_or_else(|| platform.into());
        let buttons = [tx(cx, "DISCONNECT"), tx(cx, "CANCEL")];
        let question: SharedString = format!("{} {}?", tx(cx, "DISCONNECT"), label).into();
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                page.busy = true;
                let card = match platform {
                    "youtube" => "yt",
                    "facebook" => "fb",
                    _ => "th",
                };
                request(cx, Method::Delete, format!("/api/social/accounts/{platform}"), move |page, answer, cx| {
                    page.busy = false;
                    if platform == "youtube" {
                        page.oauth_polling = false;
                    }
                    match answer {
                        Ok(_) => page.load_accounts(cx),
                        Err(e) => page.say(card, false, e),
                    }
                });
            })
            .ok();
        })
        .detach();
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.inputs_dirty {
            return;
        }
        self.inputs_dirty = false;
        if self.page_token_in.read(cx).value().as_ref() != self.page_token {
            let want = self.page_token.clone();
            self.page_token_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        if self.threads_token_in.read(cx).value().as_ref() != self.threads_token {
            let want = self.threads_token.clone();
            self.threads_token_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
    }
}

impl ConnectPage {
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

    /// The header's status span (`State` in the JSX): the connected words in the accent colour.
    fn status(text_label: SharedString, on: bool, cx: &App) -> gpui::Div {
        let theme = cx.theme();
        div()
            .text_xs()
            .when(on, |d| d.text_color(theme.primary))
            .when(!on, |d| d.text_color(theme.muted_foreground))
            .child(text_label)
    }

    fn card_msg(&self, card: &str, cx: &App) -> Option<gpui::Div> {
        let theme = cx.theme();
        let (ok, m) = self.msg.get(card)?;
        let (ok, m) = (*ok, m.clone());
        Some(div().text_sm().when(ok, |d| d.text_color(theme.primary)).when(!ok, |d| d.text_color(theme.danger)).child(m))
    }

    /// A guide step: its sentence, then (web `<A>` inside the sentence — GPUI-15 §4) the real link as its
    /// own row of Button::link.
    fn guide_steps(id_prefix: &'static str, steps: &[StepRow], cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let items: Vec<AnyElement> = steps
            .iter()
            .enumerate()
            .map(|(i, step)| {
                let mut body = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().flex().gap_2().text_xs().text_color(muted).child(format!("{}.", i + 1)).child(div().flex_1().child(step.text.clone())));
                if let Some((label, href)) = step.link {
                    let link_id = SharedString::from(format!("{id_prefix}-link-{i}"));
                    body = body.child(
                        div().pl_4().child(
                            Button::new(link_id)
                                .link()
                                .small()
                                .label(label)
                                .on_click(move |_, _, cx| cx.open_url(href)),
                        ),
                    );
                }
                body.into_any_element()
            })
            .collect();
        div().flex().flex_col().gap_2().p_2().rounded_md().border_1().border_color(cx.theme().border).children(items).into_any_element()
    }

    /// The toggle chip of a guide (the web `<summary>`).
    fn guide_toggle(&self, guide: Guide, code: &'static str, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let open = self.open == Some(guide);
        Self::chip(SharedString::from(format!("cn-guide-{:?}", guide).to_lowercase()), tx(cx, code), open, cx).on_click(cx.listener(move |page, _, _, cx| {
            page.open = if open { None } else { Some(guide) };
            cx.notify();
        }))
    }

    fn field(label_text: SharedString, input: &Entity<InputState>, password: bool, cx: &App) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(300.))
            .child(Self::label(label_text, cx))
            .child(Input::new(input).small().w_full().when(password, |i| i.content_type(InputContentType::Password)))
    }

    fn actions(&self, connect_id: &'static str, connect_label: SharedString, connect: fn(&mut Self, &mut Context<Self>), platform: Option<&'static str>, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut row = div().flex().items_center().gap_2().child(
            Button::new(connect_id)
                .primary()
                .label(connect_label)
                .disabled(self.busy)
                .on_click(cx.listener(move |page, _, _, cx| connect(page, cx))),
        );
        if let Some(platform) = platform.filter(|_| on) {
            row = row.child(
                Button::new(SharedString::from(format!("cn-disc-{platform}")))
                    .label(tx(cx, "DISCONNECT"))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |page, _, window, cx| page.disconnect(platform, window, cx))),
            );
        }
        row.into_any_element()
    }

    /// The `accounts` pill row of post.rs: what is connected, at a glance above the cards.
    fn accounts_row(&self, cx: &App) -> gpui::Div {
        let theme = cx.theme();
        let (muted, accent) = (theme.muted_foreground, theme.primary);
        let pills = PLATFORMS.iter().map(|(id, name)| {
            let ok = account_on(&self.acc, id);
            div()
                .id(SharedString::from(format!("cn-acc-{id}")))
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(if ok { accent } else { theme.border })
                .text_xs()
                .when(ok, |d| d.text_color(accent))
                .when(!ok, |d| d.text_color(muted))
                .child(format!("{name} — {}", tx(cx, if ok { "CONNECTED" } else { "NOT_CONNECTED" })))
        });
        div().flex().flex_wrap().gap_2().children(pills)
    }

    fn youtube_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let open = self.open == Some(Guide::Yt);
        let steps = [
            StepRow::new(tx_with(cx, "OPEN_AND_CREATE_A_PROJECT", &["Google Cloud Console"])).link("Google Cloud Console", "https://console.cloud.google.com/"),
            StepRow::new(tx_with(cx, "APIS_SERVICES_LIBRARY_ENABLE", &["YouTube Data API v3"])),
            StepRow::new(tx(cx, "OAUTH_CONSENT_SCREEN_EXTERNAL_TYPE_ADD")),
            StepRow::new(tx_with(cx, "CREDENTIALS_CREATE_CREDENTIALS_OAUTH_CLIENT_ID", &["Desktop app"])),
            StepRow::new(tx(cx, "PASTE_CLIENT_ID_CLIENT_SECRET_BELOW")),
        ];
        let panel = open.then(|| Self::guide_steps("cn-yt", &steps, cx));
        let callback = kit::url("/api/social/youtube/callback");
        self.card(cx, None)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child("YouTube"))
                    .child(Self::status(
                        if self.acc.youtube { tx(cx, "CONNECTED") } else { tx(cx, "NOT_CONNECTED") },
                        self.acc.youtube,
                        cx,
                    )),
            )
            .child(self.guide_toggle(Guide::Yt, "HOW_GET_CLIENT_ID_ONE_TIME", cx))
            .children(panel)
            .when(open, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(tx_with(cx, "APP_SIGN_CALLBACK_ADDRESS_DESKTOP_APP", &[&callback])),
                )
            })
            .child(div().text_xs().text_color(cx.theme().danger).child(tx(cx, "GOOGLE_LIMITS_IF_PROJECT_NOT_VERIFIED")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(Self::field("Client ID".into(), &self.client_id_in, false, cx))
                    .child(Self::field("Client secret".into(), &self.client_secret_in, true, cx)),
            )
            .child(self.actions("cn-yt-connect", tx(cx, "CONNECT_YOUTUBE"), Self::connect_youtube, Some("youtube"), self.acc.youtube, cx))
            .when(self.oauth_polling, |d| d.child(div().text_xs().text_color(muted).child(format!("{}…", tx(cx, "WAITING")))))
            .children(self.card_msg("yt", cx))
    }

    fn facebook_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.open == Some(Guide::Fb);
        let state: SharedString = match &self.acc.facebook {
            Some(name) => format!("✓ {name}").into(),
            None => tx(cx, "NOT_CONNECTED"),
        };
        let steps = [
            StepRow::new(tx(cx, "MUST_ADMIN_PAGE_POSTING_PERSONAL_PROFILE")),
            StepRow::new(tx_with(cx, "GO_CREATE_APP", &["Meta for Developers"])).link("Meta for Developers", "https://developers.facebook.com/apps/"),
            StepRow::new(tx_with(
                cx,
                "OPEN_CHOOSE_APP_ADD_PERMISSIONS_THEN",
                &["Graph API Explorer", "pages_show_list", "pages_read_engagement", "pages_manage_posts", "pages_manage_engagement"],
            ))
            .link("Graph API Explorer", "https://developers.facebook.com/tools/explorer/"),
            StepRow::new(tx_with(
                cx,
                "EXCHANGE_LONG_LIVED_TOKEN_AT_EXTEND",
                &["Access Token Debugger", "me/accounts", "id", "access_token"],
            ))
            .link("Access Token Debugger", "https://developers.facebook.com/tools/debug/accesstoken/"),
            StepRow::new(tx_with(
                cx,
                "POST_INSTAGRAM_TOO_SWITCH_INSTAGRAM_PROFESSIONAL",
                &["instagram_basic", "instagram_content_publish", "instagram_manage_comments"],
            )),
            StepRow::new(tx(cx, "PASTE_THOSE_TWO_VALUES_BELOW")),
        ];
        let panel = open.then(|| Self::guide_steps("cn-fb", &steps, cx));
        self.card(cx, None)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child("Facebook Page"))
                    .child(Self::status(state, self.acc.facebook.is_some(), cx)),
            )
            .child(self.guide_toggle(Guide::Fb, "HOW_GET_PAGE_ID_TOKEN_ONE", cx))
            .children(panel)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(Self::field("Page ID".into(), &self.page_id_in, false, cx))
                    .child(Self::field("Page access token".into(), &self.page_token_in, true, cx)),
            )
            .child(self.actions("cn-fb-connect", tx(cx, "CONNECT_PAGE"), Self::connect_facebook, Some("facebook"), self.acc.facebook.is_some(), cx))
            .children(self.card_msg("fb", cx))
    }

    fn instagram_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        self.card(cx, None)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child("Instagram"))
                    .child(Self::status(
                        if self.acc.instagram { tx(cx, "LINKED_VIA_PAGE") } else { tx(cx, "NONE_YET") },
                        self.acc.instagram,
                        cx,
                    )),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "SHARES_CONNECTION_FACEBOOK_PAGE_ABOVE_PAGE")))
    }

    fn threads_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.open == Some(Guide::Th);
        let state: SharedString = match &self.acc.threads {
            Some(name) => format!("✓ @{name}").into(),
            None => tx(cx, "NOT_CONNECTED"),
        };
        let steps = [
            StepRow::new(tx_with(cx, "CREATE_APP_USE_CASE", &["Meta for Developers", "Access the Threads API"]))
                .link("Meta for Developers", "https://developers.facebook.com/apps/"),
            StepRow::new(tx_with(
                cx,
                "ADD_PERMISSIONS_ADD_ACCOUNT_AS_THREADS",
                &["threads_basic", "threads_content_publish", "threads_manage_replies"],
            )),
            StepRow::new(tx(cx, "APPS_THREADS_SETTINGS_OPEN_USER_TOKEN")),
        ];
        let panel = open.then(|| Self::guide_steps("cn-th", &steps, cx));
        self.card(cx, None)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child("Threads"))
                    .child(Self::status(state, self.acc.threads.is_some(), cx)),
            )
            .child(self.guide_toggle(Guide::Th, "HOW_GET_TOKEN_ONE_TIME_SETUP", cx))
            .children(panel)
            .child(Self::field("Threads access token".into(), &self.threads_token_in, true, cx))
            .child(self.actions("cn-th-connect", tx(cx, "CONNECT_THREADS"), Self::connect_threads, Some("threads"), self.acc.threads.is_some(), cx))
            .children(self.card_msg("th", cx))
    }

    fn other_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        self.card(cx, Some(tx(cx, "OTHER_NETWORK")))
            .child(div().text_xs().text_color(muted).child(tx(cx, "POSTING_TIKTOK_SHOPEE_VIDEO_NOT_SUPPORTED")))
            .child(div().text_xs().text_color(muted).child(tx(cx, "TOKENS_ENCRYPTED_STORED_ONLY_MACHINE_ITEMS")))
    }
}

/// One guide step: the sentence (arguments already filled) and the real link of a web `<A>`.
struct StepRow {
    text: SharedString,
    link: Option<(&'static str, &'static str)>,
}

impl StepRow {
    fn new(text: SharedString) -> Self {
        Self { text, link: None }
    }
    fn link(mut self, label: &'static str, href: &'static str) -> Self {
        self.link = Some((label, href));
        self
    }
}

impl Render for ConnectPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.init_started {
            self.start_init(cx);
        }
        self.sync_inputs(window, cx);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .pb_6()
            .child(self.accounts_row(cx))
            .child(self.youtube_card(cx))
            .child(self.facebook_card(cx))
            .child(self.instagram_card(cx))
            .child(self.threads_card(cx))
            .child(self.other_card(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_parse_every_shape_the_server_sends() {
        let full = parse_accounts(&json!({"youtube": true, "facebook": "Trang của tôi", "instagram": true, "threads": "shop"}));
        assert_eq!(full, Accounts { youtube: true, facebook: Some("Trang của tôi".into()), instagram: true, threads: Some("shop".into()) });
        let empty = parse_accounts(&json!({"youtube": false, "facebook": null, "instagram": false, "threads": null}));
        assert_eq!(empty, Accounts::default());
        assert_eq!(parse_accounts(&json!({})), Accounts::default(), "a refused or empty answer is simply not connected");
        assert!(account_on(&full, "facebook") && account_on(&full, "threads"));
        assert!(!account_on(&empty, "youtube") && !account_on(&empty, "instagram"));
        assert!(!account_on(&full, "tiktok"), "an unknown platform is never connected");
    }

    #[test]
    fn the_bodies_keep_the_camel_case_field_names() {
        assert_eq!(youtube_body("id-1", "sec-1"), json!({"clientId": "id-1", "clientSecret": "sec-1"}));
        assert_eq!(facebook_body("123456789", "tok"), json!({"pageId": "123456789", "token": "tok"}));
        assert_eq!(threads_body("tok"), json!({"token": "tok"}));
    }

    #[test]
    fn the_oauth_wait_ends_on_connected_or_on_the_budget() {
        assert!(!oauth_done(false, 0));
        assert!(!oauth_done(false, OAUTH_TICKS - 1));
        assert!(oauth_done(true, 1), "connected stops the poll at once");
        assert!(oauth_done(false, OAUTH_TICKS), "~10 minutes spent stops it too");
    }
}
