//! Products book page (mirroring frontend/src/modules/share/ProductsPage.jsx, server Products.cs): the products,
//! the tracking links made for them (and the post each went into), the affiliate network's report imported from a
//! file on this machine, and the results matched to those links by sub id. The server reads the report file;
//! here the import takes the column mapping the server guessed or remembered (change it in the web page).
//! Read when the page is opened and after each action, as on the web.
use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PathPromptOptions, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use super::calendar::platform_name;
use crate::kit::{self, encode, request, text, tx, tx_with, Method};

/// The report columns the import maps, with their labels (JSX `FIELDS`).
const MAP: [(&str, &str); 6] = [
    ("sub", "PRODUCTS_MAP_SUB"),
    ("clicks", "PRODUCTS_MAP_CLICKS"),
    ("orders", "PRODUCTS_MAP_ORDERS"),
    ("commission", "PRODUCTS_MAP_COMMISSION"),
    ("date", "PRODUCTS_MAP_DATE"),
    ("product", "PRODUCTS_MAP_PRODUCT"),
];

// ----------------------------------------------------------------- pure helpers

/// `POST /api/products` body from the typed form: [name, url, shop, price, commission, note, tags]. `seen` is the
/// stamp of the product as the form read it: the server refuses the save when it changed since (Products.Save).
/// `None` when the price or the commission is typed but is not a number.
fn product_body(id: &str, seen: &str, f: &[String; 7]) -> Option<Value> {
    let number = |s: &str| -> Option<Value> {
        let s = s.trim();
        if s.is_empty() {
            return Some(Value::Null);
        }
        s.parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| json!(n))
    };
    let tags: Vec<&str> = f[6].split(',').map(str::trim).filter(|t| !t.is_empty()).collect();
    Some(json!({
        "id": id, "seen": seen, "name": f[0].trim(), "url": f[1].trim(), "shop": f[2].trim(),
        "price": number(&f[3])?, "commission": number(&f[4])?, "note": f[5], "tags": tags,
    }))
}

/// A product as the form's texts, in `product_body` order.
fn product_form(p: &Value) -> [String; 7] {
    let s = |k: &str| match &p[k] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let tags = p["tags"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    [s("name"), s("url"), s("shop"), s("price"), s("commission"), s("note"), tags]
}

/// The grey line under a product name: shop · price · commission% · #tags.
fn product_line(p: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(shop) = p["shop"].as_str().filter(|s| !s.is_empty()) {
        parts.push(shop.into());
    }
    if p["price"].is_number() {
        parts.push(p["price"].to_string());
    }
    if p["commission"].is_number() {
        parts.push(format!("{}%", p["commission"]));
    }
    parts.extend(p["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|t| format!("#{t}")));
    parts.join(" · ")
}

/// The search of the web page: name, shop, note and tags, case ignored.
fn search_hit(p: &Value, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let tags = p["tags"].as_array().into_iter().flatten().filter_map(Value::as_str);
    [p["name"].as_str(), p["shop"].as_str(), p["note"].as_str()].into_iter().flatten().chain(tags).collect::<Vec<_>>().join(" ").to_lowercase().contains(&q)
}

/// `GET /api/products/report` with the dates that are filled in.
fn report_path(from: &str, to: &str) -> String {
    let qs: Vec<String> = [("from", from.trim()), ("to", to.trim())].into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}={}", encode(v))).collect();
    if qs.is_empty() { "/api/products/report".into() } else { format!("/api/products/report?{}", qs.join("&")) }
}

/// The result rows (`products` or `posts`), highest commission first (the web's default order).
fn sorted_rows(data: &Value, by: &str) -> Vec<Value> {
    let mut rows = data[by].as_array().cloned().unwrap_or_default();
    let key = |r: &Value| r["sum"]["commission"].as_f64().unwrap_or(-1.0);
    rows.sort_by(|a, b| key(b).total_cmp(&key(a)));
    rows
}

/// The header the preview mapped a figure to; `None` for "no column".
fn mapped_column(preview: &Value, key: &str) -> Option<String> {
    let i = usize::try_from(preview["map"][key].as_i64()?).ok()?;
    Some(preview["headers"][i].as_str().filter(|h| !h.is_empty()).map_or_else(|| format!("#{}", i + 1), str::to_string))
}

fn num(v: &Value) -> String {
    if v.is_number() { v.to_string() } else { "–".into() }
}

/// `money(s)` of the page: one amount only when every row had one currency; else each currency's amount, never added
/// together ("" = unknown currency, shown as —).
fn money(s: &Value) -> String {
    let code = |c: &str| if c.is_empty() { "—".to_string() } else { c.to_string() };
    if s["commission"].is_number() {
        return match s["currency"].as_str() {
            None => num(&s["commission"]),
            Some(c) => format!("{} {}", num(&s["commission"]), code(c)),
        };
    }
    s["commissions"].as_object().into_iter().flatten().map(|(c, v)| format!("{} {}", num(v), code(c))).collect::<Vec<_>>().join(" · ")
}

/// The "Tổng" lines: one per currency of `totals.currencies` with its matched sum, never a cross-currency total.
fn total_lines(report: &Value) -> Vec<(String, Value)> {
    report["totals"]["currencies"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| (c["currency"].as_str().filter(|s| !s.is_empty()).unwrap_or("—").to_string(), c["matched"].clone()))
        .collect()
}

/// The import's answer as the web joins it: imported counts, then replaced rows and the assumed date order when present.
fn import_lines(r: &Value) -> Vec<(&'static str, Vec<String>)> {
    let mut out = vec![("PRODUCTS_IMPORTED", ["added", "duplicates", "skipped"].map(|k| r[k].to_string()).to_vec())];
    if r["replaced"].as_i64().unwrap_or(0) > 0 {
        out.push(("PRODUCTS_IMPORTED_REPLACED", vec![r["replaced"].to_string()]));
    }
    if r["dateOrderAssumed"].as_bool() == Some(true) {
        out.push(("PRODUCTS_DATE_ORDER_ASSUMED", Vec::new()));
    }
    out
}

fn pct(v: &Value) -> String {
    v.as_f64().map_or("–".into(), |f| format!("{:.1}%", f * 100.0))
}

// ----------------------------------------------------------------- page

struct ProductsPage {
    visit: u64,
    list: Vec<Value>,
    links: Vec<Value>,
    /// the product the form edits; "" = a new one
    edit_id: String,
    /// the `seen` stamp of that product as the form was filled
    edit_seen: String,
    /// a product to put into the form (`Null` empties it), applied in `render` where the window is
    pending_form: Option<Value>,
    q: String,
    msg: Option<(bool, String)>,
    busy: bool,
    /// the link whose post box is open
    link_edit: Option<String>,
    pending_post: Option<String>,
    pending_path: Option<String>,
    preview: Option<Value>,
    row_order: bool,
    /// the order-id column (`map.order`, -1 = none), chosen here over the server's guess
    order_col: i64,
    import_msg: Option<(bool, String)>,
    report: Option<Value>,
    nets: Vec<String>,
    by_posts: bool,
    report_msg: Option<(bool, String)>,
    form: [Entity<InputState>; 7],
    search_in: Entity<InputState>,
    post_in: Entity<InputState>,
    network_in: Entity<InputState>,
    currency_in: Entity<InputState>,
    path_in: Entity<InputState>,
    from_in: Entity<InputState>,
    to_in: Entity<InputState>,
    excel: Entity<super::excel::ExcelBar>,
    _subs: Vec<Subscription>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<ProductsPage>| {
        let page = cx.weak_entity();
        let excel = super::excel::bar("products", move |cx| page.update(cx, |p, cx| p.load(cx)).unwrap_or_default(), cx);
        let form = std::array::from_fn(|i| cx.new(|cx| if i == 1 { InputState::new(window, cx).placeholder("https://…") } else { InputState::new(window, cx) }));
        let search_in = cx.new(|cx| InputState::new(window, cx));
        let post_in = cx.new(|cx| InputState::new(window, cx));
        let network_in = cx.new(|cx| InputState::new(window, cx).placeholder("Shopee"));
        let currency_in = cx.new(|cx| InputState::new(window, cx).placeholder("VND").default_value("VND"));
        let path_in = cx.new(|cx| InputState::new(window, cx).placeholder(r"C:\Users\...\report.csv"));
        let from_in = cx.new(|cx| InputState::new(window, cx).placeholder("2026-12-01"));
        let to_in = cx.new(|cx| InputState::new(window, cx).placeholder("2026-12-31"));
        let mut subs = vec![cx.subscribe(&search_in, |page: &mut ProductsPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.q = input.read(cx).value().to_string();
                cx.notify();
            }
        })];
        // another file: the old preview's column mapping must not be imported against it
        subs.push(cx.subscribe(&path_in, |page: &mut ProductsPage, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) && page.preview.take().is_some() {
                cx.notify();
            }
        }));
        // the results follow the dates once a date is whole (or emptied), as the web reloads on change
        for date in [&from_in, &to_in] {
            subs.push(cx.subscribe(date, |page: &mut ProductsPage, input, ev: &InputEvent, cx| {
                let len = input.read(cx).value().trim().len();
                if matches!(ev, InputEvent::Change) && (len == 0 || len == 10) {
                    page.load_report(cx);
                }
            }));
        }
        ProductsPage {
            visit: 0,
            list: Vec::new(),
            links: Vec::new(),
            edit_id: String::new(),
            edit_seen: String::new(),
            pending_form: None,
            q: String::new(),
            msg: None,
            busy: false,
            link_edit: None,
            pending_post: None,
            pending_path: None,
            preview: None,
            row_order: false,
            order_col: -1,
            import_msg: None,
            report: None,
            nets: Vec::new(),
            by_posts: false,
            report_msg: None,
            form,
            search_in,
            post_in,
            network_in,
            currency_in,
            path_in,
            from_in,
            to_in,
            excel,
            _subs: subs,
        }
    })
    .into()
}

impl ProductsPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/products", |page, answer, _| match answer {
            Ok(v) => page.list = v.as_array().cloned().unwrap_or_default(),
            Err(e) => page.msg = Some((false, e)),
        });
        request(cx, Method::Get, "/api/products/links", |page, answer, _| match answer {
            Ok(v) => page.links = v.as_array().cloned().unwrap_or_default(),
            Err(e) => page.msg = Some((false, e)),
        });
    }

    fn load_report(&mut self, cx: &mut Context<Self>) {
        let path = report_path(&self.from_in.read(cx).value(), &self.to_in.read(cx).value());
        request(cx, Method::Get, path, |page, answer, _| match answer {
            Ok(v) => page.report = Some(v),
            Err(e) => page.report_msg = Some((false, e)),
        });
        request(cx, Method::Get, "/api/products/report/networks", |page, answer, _| match answer {
            Ok(v) => page.nets = v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect(),
            Err(e) => page.report_msg = Some((false, e)),
        });
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let typed: [String; 7] = {
            let app: &App = cx;
            std::array::from_fn(|i| self.form[i].read(app).value().to_string())
        };
        let Some(body) = product_body(&self.edit_id, &self.edit_seen, &typed) else {
            self.msg = Some((false, tx(cx, "PRODUCTS_NUMBER_INVALID").to_string()));
            cx.notify();
            return;
        };
        self.busy = true;
        self.msg = None;
        let id = self.edit_id.clone();
        kit::request_coded(cx, Method::Post(body), "/api/products", move |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(_) => {
                    page.pending_form = Some(Value::Null);
                    page.msg = Some((true, tx(cx, "PRODUCTS_SAVED").to_string()));
                    page.load(cx);
                }
                Err((code, e)) => {
                    page.msg = Some((false, e));
                    // changed or deleted in another window: the form shows the stored copy (or starts blank), never saved over
                    if matches!(code.as_deref(), Some("RECORD_CHANGED_ELSEWHERE" | "PRODUCTS_NOT_FOUND")) {
                        request(cx, Method::Get, "/api/products", move |page: &mut Self, answer, _| {
                            if let Ok(v) = answer {
                                page.list = v.as_array().cloned().unwrap_or_default();
                                if page.edit_id == id {
                                    page.pending_form = Some(page.list.iter().find(|p| p["id"] == id.as_str()).cloned().unwrap_or(Value::Null));
                                }
                            }
                        });
                    }
                }
            }
        });
        cx.notify();
    }

    /// Asks, then runs `then` (a DELETE) — the web's `confirm()`.
    fn confirm(&mut self, question: SharedString, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| then(page, cx)).ok();
        })
        .detach();
    }

    fn remove(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let question = tx_with(cx, "PRODUCTS_DELETE_CONFIRM", &[name.as_str()]);
        self.confirm(
            question,
            move |_, cx| {
                request(cx, Method::Delete, format!("/api/products/{}", encode(&id)), move |page: &mut Self, answer, cx| {
                    if let Err(e) = answer {
                        page.msg = Some((false, e));
                    }
                    // the product being edited is gone: the form starts blank, or saving would re-create it (web setF(BLANK))
                    if page.edit_id == id {
                        page.pending_form = Some(Value::Null);
                    }
                    page.load(cx);
                });
            },
            window,
            cx,
        );
    }

    fn save_post(&mut self, id: String, post_id: String, cx: &mut Context<Self>) {
        let body = json!({ "postLink": self.post_in.read(cx).value().trim(), "postId": post_id });
        request(cx, Method::Put(body), format!("/api/products/links/{}", encode(&id)), |page, answer, cx| match answer {
            Ok(_) => {
                page.link_edit = None;
                page.load(cx);
            }
            Err(e) => page.msg = Some((false, e)),
        });
    }

    fn remove_link(&mut self, id: String, sub: String, window: &mut Window, cx: &mut Context<Self>) {
        let question = tx_with(cx, "PRODUCTS_LINK_DELETE_CONFIRM", &[sub.as_str()]);
        self.confirm(
            question,
            move |_, cx| {
                request(cx, Method::Delete, format!("/api/products/links/{}", encode(&id)), |page: &mut Self, answer, cx| {
                    if let Err(e) = answer {
                        page.msg = Some((false, e));
                    }
                    page.load(cx);
                });
            },
            window,
            cx,
        );
    }

    fn pick_file(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = prompt.await {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.pending_path = Some(path.to_string_lossy().into_owned());
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
    }

    fn report_file(&self, cx: &App) -> Value {
        json!({ "path": self.path_in.read(cx).value().trim(), "network": self.network_in.read(cx).value().trim(), "currency": self.currency_in.read(cx).value().trim() })
    }

    fn read_file(&mut self, cx: &mut Context<Self>) {
        let body = self.report_file(cx);
        request(cx, Method::Post(body), "/api/products/report/preview", |page, answer, _| match answer {
            Ok(v) => {
                page.row_order = v["map"]["rowOrder"].as_bool().unwrap_or(false);
                page.order_col = v["map"]["order"].as_i64().unwrap_or(-1);
                page.preview = Some(v);
                page.import_msg = None;
            }
            Err(e) => {
                page.preview = None;
                page.import_msg = Some((false, e));
            }
        });
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        let Some(preview) = &self.preview else { return };
        let mut map = preview["map"].clone();
        map["rowOrder"] = json!(self.row_order);
        map["order"] = json!(self.order_col);
        let mut body = self.report_file(cx);
        body["map"] = map;
        request(cx, Method::Post(body), "/api/products/report/import", |page, answer, cx| match answer {
            Ok(r) => {
                let lines: Vec<String> = import_lines(&r)
                    .into_iter()
                    .map(|(code, args)| tx_with(cx, code, &args.iter().map(String::as_str).collect::<Vec<_>>()).to_string())
                    .collect();
                page.import_msg = Some((true, lines.join(" ")));
                page.load(cx);
                page.load_report(cx);
            }
            Err(e) => page.import_msg = Some((false, e)),
        });
    }

    fn clear_network(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let question = tx_with(cx, "PRODUCTS_CLEAR_CONFIRM", &[name.as_str()]);
        self.confirm(
            question,
            move |_, cx| {
                request(cx, Method::Delete, format!("/api/products/report/{}", encode(&name)), |page: &mut Self, answer, cx| {
                    if let Err(e) = answer {
                        page.report_msg = Some((false, e));
                    }
                    page.load_report(cx);
                });
            },
            window,
            cx,
        );
    }

    fn fill_form(&mut self, p: &Value, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_id = p["id"].as_str().unwrap_or_default().to_string();
        self.edit_seen = p["seen"].as_str().unwrap_or_default().to_string();
        for (input, value) in self.form.iter().zip(product_form(p)) {
            input.update(cx, |s, cx| s.set_value(value, window, cx));
        }
    }
}

// ----------------------------------------------------------------- view

fn card(title: SharedString, cx: &App) -> gpui::Div {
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

fn hint(t: SharedString, cx: &App) -> gpui::Div {
    div().text_xs().text_color(cx.theme().muted_foreground).child(t)
}

fn field(label: SharedString, input: &Entity<InputState>, cx: &App) -> gpui::Div {
    div().flex().flex_col().gap_1().flex_1().min_w(px(180.)).child(hint(label, cx)).child(Input::new(input).small().w_full())
}

fn message(msg: &Option<(bool, String)>, cx: &App) -> Option<gpui::Div> {
    let theme = cx.theme();
    let (ok, bad) = (theme.primary, theme.danger);
    msg.clone().map(|(good, m)| div().text_sm().text_color(if good { ok } else { bad }).child(m))
}

fn row(cells: Vec<AnyElement>, cx: &App) -> gpui::Div {
    div().flex().items_center().gap_2().py_1().border_b_1().border_color(cx.theme().border).children(cells)
}

fn cell(content: impl IntoElement, w: f32) -> AnyElement {
    div().w(px(w)).flex_none().min_w_0().truncate().child(content).into_any_element()
}

impl ProductsPage {
    fn book_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let labels = ["PRODUCTS_NAME", "PRODUCT_LINK", "PRODUCTS_SHOP", "PRODUCTS_PRICE", "PRODUCTS_COMMISSION_PERCENT", "PRODUCTS_NOTE", "PRODUCTS_TAGS"];
        let fields = self.form.iter().zip(labels).map(|(input, code)| field(tx(cx, code), input, cx));
        let items: Vec<AnyElement> = self
            .list
            .iter()
            .filter(|p| search_hit(p, &self.q))
            .map(|p| {
                let id = text(p, "id").to_string();
                let (edit_p, del_id, del_name) = (p.clone(), id.clone(), text(p, "name").to_string());
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(220.))
                            .child(div().child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(text(p, "name"))).child(hint(product_line(p).into(), cx)))
                            .when(!text(p, "url").is_empty(), |d| d.child(hint(text(p, "url"), cx))),
                    )
                    .child(Button::new(SharedString::from(format!("pr-edit-{id}"))).label(tx(cx, "PRODUCTS_EDIT")).on_click(cx.listener(move |page, _, _, cx| {
                        page.pending_form = Some(edit_p.clone());
                        page.msg = None;
                        cx.notify();
                    })))
                    .child(
                        Button::new(SharedString::from(format!("pr-del-{id}")))
                            .label(tx(cx, "DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.remove(del_id.clone(), del_name.clone(), window, cx))),
                    )
                    .into_any_element()
            })
            .collect();
        card(tx(cx, "PRODUCTS_BOOK"), cx)
            .child(div().flex().flex_wrap().gap_3().children(fields))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("pr-save").primary().label(tx(cx, "PRODUCTS_SAVE")).disabled(self.busy).on_click(cx.listener(|page, _, _, cx| page.save(cx))))
                    .when(!self.edit_id.is_empty(), |d| {
                        d.child(Button::new("pr-new").label(tx(cx, "PRODUCTS_NEW")).on_click(cx.listener(|page, _, _, cx| {
                            page.pending_form = Some(Value::Null);
                            cx.notify();
                        })))
                    }),
            )
            .children(message(&self.msg, cx))
            .child(self.excel.clone())
            .when(!self.list.is_empty(), |d| d.child(field(tx(cx, "PRODUCTS_SEARCH"), &self.search_in, cx)))
            .when(self.list.is_empty(), |d| d.child(hint(tx(cx, "PRODUCTS_EMPTY"), cx)))
            .children(items)
            .into_any_element()
    }

    fn links_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut c = card(tx(cx, "PRODUCTS_LINKS_MADE"), cx);
        if self.links.is_empty() {
            return c.child(hint(tx(cx, "PRODUCTS_LINKS_EMPTY"), cx)).into_any_element();
        }
        let widths = [180., 110., 120., 220., 90., 170.];
        let heads = ["PRODUCTS_COL_PRODUCT", "PRODUCTS_COL_SUB", "PRODUCTS_COL_PLATFORM", "PRODUCTS_COL_POST", "PRODUCTS_COL_DATE"];
        let mut head: Vec<AnyElement> = heads.iter().zip(widths).map(|(code, w)| cell(div().text_xs().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, code)), w)).collect();
        head.push(cell("", widths[5]));
        c = c.child(row(head, cx));
        for l in self.links.iter().rev() {
            let id = text(l, "id").to_string();
            let post = [text(l, "postLink"), text(l, "postId")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
            let (edit_id, edit_post, save_id, post_id, del_id, del_sub) = (id.clone(), post.to_string(), id.clone(), text(l, "postId").to_string(), id.clone(), text(l, "sub").to_string());
            let editing = self.link_edit.as_deref() == Some(id.as_str());
            let post_cell: AnyElement = if editing {
                div().flex().gap_1().child(div().flex_1().child(Input::new(&self.post_in).small().w_full())).into_any_element()
            } else {
                div().child(post).into_any_element()
            };
            let actions = if editing {
                div()
                    .flex()
                    .gap_1()
                    .child(Button::new(SharedString::from(format!("pr-lsave-{id}"))).primary().label(tx(cx, "PRODUCTS_SAVE_POST")).on_click(cx.listener(move |page, _, _, cx| {
                        page.save_post(save_id.clone(), post_id.clone(), cx)
                    })))
                    .child(Button::new(SharedString::from(format!("pr-lcancel-{id}"))).label(tx(cx, "CANCEL")).on_click(cx.listener(|page, _, _, cx| {
                        page.link_edit = None;
                        cx.notify();
                    })))
            } else {
                div()
                    .flex()
                    .gap_1()
                    .child(Button::new(SharedString::from(format!("pr-ledit-{id}"))).label(tx(cx, "PRODUCTS_EDIT")).on_click(cx.listener(move |page, _, _, cx| {
                        page.link_edit = Some(edit_id.clone());
                        page.pending_post = Some(edit_post.clone());
                        cx.notify();
                    })))
                    .child(Button::new(SharedString::from(format!("pr-ldel-{id}"))).label(tx(cx, "DELETE")).on_click(cx.listener(move |page, _, window, cx| page.remove_link(del_id.clone(), del_sub.clone(), window, cx))))
            };
            let cells = vec![
                cell(text(l, "productName"), widths[0]),
                cell(text(l, "sub"), widths[1]),
                cell(platform_name(&text(l, "platform")).to_string(), widths[2]),
                div().w(px(widths[3])).flex_none().min_w_0().child(post_cell).into_any_element(),
                cell(text(l, "at").chars().take(10).collect::<String>(), widths[4]),
                div().w(px(widths[5])).flex_none().child(actions).into_any_element(),
            ];
            c = c.child(row(cells, cx));
        }
        c.into_any_element()
    }

    fn import_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut c = card(tx(cx, "PRODUCTS_IMPORT"), cx)
            .child(hint(tx(cx, "PRODUCTS_IMPORT_HINT"), cx))
            .child(field(tx(cx, "PRODUCTS_NETWORK"), &self.network_in, cx))
            .child(div().w(px(320.)).child(field(tx(cx, "PRODUCTS_CURRENCY"), &self.currency_in, cx)))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(field(tx(cx, "PRODUCTS_FILE"), &self.path_in, cx))
                    .child(Button::new("pr-pick").label(tx(cx, "CHOOSE")).on_click(cx.listener(|page, _, _, cx| page.pick_file(cx)))),
            )
            .child(Button::new("pr-read").label(tx(cx, "PRODUCTS_READ_FILE")).on_click(cx.listener(|page, _, _, cx| page.read_file(cx))));
        if let Some(pre) = &self.preview {
            let rows = pre["rows"].to_string();
            let mut line = tx_with(cx, "PRODUCTS_PREVIEW_ROWS", &[rows.as_str()]).to_string();
            if pre["saved"].as_bool() == Some(true) {
                line = format!("{line} · {}", tx(cx, "PRODUCTS_MAP_REMEMBERED"));
            }
            let mapping = MAP.iter().map(|(key, code)| {
                let col = mapped_column(pre, key).map_or_else(|| tx(cx, "PRODUCTS_NO_COLUMN"), SharedString::from);
                div().text_sm().child(format!("{}: {col}", tx(cx, code)))
            }).collect::<Vec<_>>();
            // the order-id column: none, or one of the file's headers (JSX FIELDS `order`)
            let heads: Vec<String> = pre["headers"].as_array().into_iter().flatten().enumerate().map(|(i, h)| h.as_str().filter(|h| !h.is_empty()).map_or_else(|| format!("#{}", i + 1), str::to_string)).collect();
            let picks = std::iter::once((-1i64, tx(cx, "PRODUCTS_NO_COLUMN").to_string())).chain(heads.into_iter().enumerate().map(|(i, h)| (i as i64, h))).map(|(i, h)| {
                let b = Button::new(SharedString::from(format!("pr-map-order-{i}"))).small().label(h).on_click(cx.listener(move |page, _, _, cx| {
                    page.order_col = i;
                    cx.notify();
                }));
                if self.order_col == i { b.primary() } else { b }
            }).collect::<Vec<_>>();
            c = c
                .child(hint(line.into(), cx))
                .children(mapping)
                .child(hint(tx(cx, "PRODUCTS_MAP_ORDER_ID"), cx))
                .child(div().flex().flex_wrap().gap_1().children(picks))
                .child(Checkbox::new("pr-row-order").checked(self.row_order).label(tx(cx, "PRODUCTS_ROW_IS_ORDER")).on_click(cx.listener(|page, on: &bool, _, cx| {
                    page.row_order = *on;
                    cx.notify();
                })))
                .child(Button::new("pr-import").primary().label(tx(cx, "PRODUCTS_IMPORT_BUTTON")).on_click(cx.listener(|page, _, _, cx| page.import(cx))));
        }
        c.children(message(&self.import_msg, cx)).into_any_element()
    }

    fn result_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let by = if self.by_posts { "posts" } else { "products" };
        let toggle = |id: &'static str, code: &str, posts: bool, cx: &mut Context<Self>| {
            let b = Button::new(id).label(tx(cx, code)).on_click(cx.listener(move |page, _, _, cx| {
                page.by_posts = posts;
                cx.notify();
            }));
            if self.by_posts == posts { b.primary() } else { b }
        };
        let mut c = card(tx(cx, "PRODUCTS_RESULTS"), cx)
            .child(div().flex().flex_wrap().gap_3().child(field(tx(cx, "PRODUCTS_FROM"), &self.from_in, cx)).child(field(tx(cx, "PRODUCTS_TO"), &self.to_in, cx)))
            .child(div().flex().gap_2().child(toggle("pr-by-product", "PRODUCTS_BY_PRODUCT", false, cx)).child(toggle("pr-by-post", "PRODUCTS_BY_POST", true, cx)));
        let rows = self.report.as_ref().map(|d| sorted_rows(d, by)).unwrap_or_default();
        if rows.is_empty() {
            c = c.child(hint(tx(cx, "PRODUCTS_NO_DATA"), cx));
        } else {
            let widths = [260., 90., 90., 110., 90.];
            let name_code = if self.by_posts { "PRODUCTS_COL_POST" } else { "PRODUCTS_COL_PRODUCT" };
            let heads = [name_code, "PRODUCTS_CLICKS", "PRODUCTS_ORDERS", "PRODUCTS_COMMISSION", "PRODUCTS_CONVERSION"];
            let bold = |t: SharedString| div().text_xs().font_weight(gpui::FontWeight::SEMIBOLD).child(t);
            c = c.child(row(heads.iter().zip(widths).map(|(code, w)| cell(bold(tx(cx, code)), w)).collect(), cx));
            let figures = |s: &Value| vec![cell(num(&s["clicks"]), widths[1]), cell(num(&s["orders"]), widths[2]), cell(money(s), widths[3]), cell(pct(&s["conversion"]), widths[4])];
            for r in &rows {
                let name = if self.by_posts {
                    let post = [text(r, "postLink"), text(r, "postId")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
                    format!("{} {} {post}", text(r, "product"), text(r, "sub"))
                } else {
                    text(r, "name").to_string()
                };
                let mut cells = vec![cell(name, widths[0])];
                cells.extend(figures(&r["sum"]));
                c = c.child(row(cells, cx));
            }
            for (currency, sum) in self.report.as_ref().map(total_lines).unwrap_or_default() {
                let mut cells = vec![cell(bold(format!("{} · {currency}", tx(cx, "PRODUCTS_TOTAL")).into()), widths[0])];
                cells.extend(figures(&sum));
                c = c.child(row(cells, cx));
            }
        }
        if let Some(d) = &self.report {
            let count = d["unmatched"]["count"].as_i64().unwrap_or(0);
            if count > 0 {
                let line = format!("{} · {}", tx_with(cx, "PRODUCTS_UNMATCHED_COUNT", &[count.to_string().as_str()]), money(&d["totals"]["unmatched"]));
                c = c.child(hint(line.into(), cx));
            }
        }
        for name in &self.nets {
            let gone = name.clone();
            c = c.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().font_weight(gpui::FontWeight::SEMIBOLD).child(name.clone()))
                    .child(
                        Button::new(SharedString::from(format!("pr-clear-{name}")))
                            .label(tx(cx, "PRODUCTS_CLEAR_NETWORK"))
                            .on_click(cx.listener(move |page, _, window, cx| page.clear_network(gone.clone(), window, cx))),
                    ),
            );
        }
        c.children(message(&self.report_msg, cx)).into_any_element()
    }
}

impl Render for ProductsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if kit::shown_again(&mut self.visit, cx) {
            self.load(cx);
            self.load_report(cx);
        }
        if let Some(p) = self.pending_form.take() {
            self.fill_form(&p, window, cx);
        }
        if let Some(v) = self.pending_post.take() {
            self.post_in.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        if let Some(v) = self.pending_path.take() {
            self.path_in.update(cx, |s, cx| s.set_value(v, window, cx));
            self.preview = None;
        }
        let cards = [self.book_card(cx), self.links_card(cx), self.import_card(cx), self.result_card(cx)];
        div().flex().flex_col().gap_4().pb_6().children(cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(price: &str, commission: &str, tags: &str) -> [String; 7] {
        ["Áo", " https://shop/a ", "Shop A", price, commission, "ghi chú", tags].map(str::to_string)
    }

    #[test]
    fn the_product_body_sends_numbers_or_null_and_split_tags() {
        let body = product_body("p1", "ab12", &typed("150000", "12.5", "áo, , hè ")).unwrap();
        assert_eq!(body["id"], json!("p1"));
        assert_eq!(body["seen"], json!("ab12"), "the stamp read goes back, so a change made elsewhere is refused");
        assert_eq!(body["url"], json!("https://shop/a"));
        assert_eq!(body["price"], json!(150000.0));
        assert_eq!(body["commission"], json!(12.5));
        assert_eq!(body["tags"], json!(["áo", "hè"]));
        assert_eq!(product_body("", "", &typed("", " ", "")).unwrap()["price"], Value::Null, "empty is no price");
        assert!(product_body("", "", &typed("abc", "", "")).is_none(), "not a number");
    }

    #[test]
    fn a_product_goes_back_into_the_form() {
        let p = json!({ "id": "p1", "name": "Áo", "url": "", "shop": "S", "price": 150000, "commission": null, "note": "n", "tags": ["a", "b"] });
        assert_eq!(product_form(&p), ["Áo", "", "S", "150000", "", "n", "a, b"].map(str::to_string));
        assert_eq!(product_form(&Value::Null), std::array::from_fn(|_| String::new()));
        assert_eq!(product_line(&p), "S · 150000 · #a · #b");
    }

    #[test]
    fn search_looks_at_name_shop_note_and_tags() {
        let p = json!({ "name": "Áo thun", "shop": "Shop A", "note": "", "tags": ["Hè"] });
        assert!(search_hit(&p, ""));
        assert!(search_hit(&p, " áo "));
        assert!(search_hit(&p, "hè"));
        assert!(!search_hit(&p, "quần"));
    }

    #[test]
    fn money_never_adds_currencies_and_totals_are_one_line_each() {
        assert_eq!(money(&json!({ "commission": 1500, "currency": "VND", "commissions": { "VND": 1500 } })), "1500 VND");
        assert_eq!(money(&json!({ "commission": 3, "currency": "", "commissions": { "": 3 } })), "3 —", "unknown currency");
        assert_eq!(money(&json!({ "commission": 0, "currency": null, "commissions": {} })), "0", "no rows: no currency");
        let m = money(&json!({ "commission": null, "currency": null, "commissions": { "USD": 2, "VND": 1000 } }));
        assert!(m.contains("2 USD") && m.contains("1000 VND") && m.contains(" · "), "{m}");
        assert_eq!(money(&Value::Null), "");
        let report = json!({ "totals": { "currencies": [
            { "currency": "VND", "matched": { "commission": 1000 } },
            { "currency": "", "matched": { "commission": 3 } }
        ] } });
        let lines = total_lines(&report);
        assert_eq!(lines.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>(), ["VND", "—"]);
        assert_eq!(lines[0].1["commission"], json!(1000));
        assert!(total_lines(&json!({})).is_empty());
        let codes = |r: Value| import_lines(&r).into_iter().map(|(c, _)| c).collect::<Vec<_>>();
        assert_eq!(codes(json!({ "added": 2, "duplicates": 0, "skipped": 1 })), ["PRODUCTS_IMPORTED"]);
        assert_eq!(codes(json!({ "added": 2, "replaced": 3, "dateOrderAssumed": true })), ["PRODUCTS_IMPORTED", "PRODUCTS_IMPORTED_REPLACED", "PRODUCTS_DATE_ORDER_ASSUMED"]);
        assert_eq!(import_lines(&json!({ "added": 2, "duplicates": 1, "skipped": 0 }))[0].1, ["2", "1", "0"]);
    }

    #[test]
    fn the_report_query_holds_only_filled_dates() {
        assert_eq!(report_path("", " "), "/api/products/report");
        assert_eq!(report_path("2026-12-01", ""), "/api/products/report?from=2026-12-01");
        assert_eq!(report_path("2026-12-01", "2026-12-31"), "/api/products/report?from=2026-12-01&to=2026-12-31");
    }

    #[test]
    fn results_sort_by_commission_and_columns_map_to_headers() {
        let data = json!({ "products": [{ "id": "a", "sum": { "commission": 5 } }, { "id": "b", "sum": { "commission": 9.5 } }, { "id": "c", "sum": {} }] });
        let ids: Vec<_> = sorted_rows(&data, "products").iter().map(|r| r["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, ["b", "a", "c"]);
        let pre = json!({ "headers": ["Sub ID", ""], "map": { "sub": 0, "clicks": 1, "orders": -1 } });
        assert_eq!(mapped_column(&pre, "sub").as_deref(), Some("Sub ID"));
        assert_eq!(mapped_column(&pre, "clicks").as_deref(), Some("#2"), "an empty header shows its number");
        assert_eq!(mapped_column(&pre, "orders"), None);
        assert_eq!(pct(&json!(0.1234)), "12.3%");
        let mixed = json!({ "products": [{ "id": "m", "sum": { "commission": null, "currency": null, "commissions": { "VND": 1000, "USD": 2 } } }, { "id": "a", "sum": { "commission": 5 } }] });
        assert_eq!(sorted_rows(&mixed, "products")[1]["id"], json!("m"), "a null commission sorts last, no failure");
        assert_eq!(pct(&Value::Null), "–");
    }
}
