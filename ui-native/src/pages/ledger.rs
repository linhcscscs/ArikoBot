//! Income/expense book (mirroring frontend/src/modules/share/LedgerPage.jsx, money logic of
//! frontend/src/lib/ledger.js): add, edit and delete entries, filter them, totals per month and per channel
//! for each currency. Amounts are decimal strings summed exactly as i128 in 1/10000 units, never as floats.
//! CSV export and import stay on the web page: their two buttons open it in the browser.
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, Entity, PromptLevel, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, encode, request, tx, tx_with, Method};

/// 1/10000: four decimals at most, as `SCALE` of ledger.js.
const UNIT: i128 = 10_000;
const CATEGORIES: [&str; 6] = ["LEDGER_CAT_AFFILIATE", "LEDGER_CAT_ADS", "LEDGER_CAT_SPONSOR", "LEDGER_CAT_TOOLS", "LEDGER_CAT_PAID", "LEDGER_CAT_OTHER"];

// ----------------------------------------------------------------- pure helpers

#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    id: String,
    date: String,
    kind: String,
    amount: String,
    currency: String,
    channel: String,
    category: String,
    note: String,
    /// the amount as the app stored it (LedgerPage.jsx `f.stored`): an edit left unchanged is not guessed again
    stored: String,
    /// the server's stamp of the entry as read: an edit of an entry changed elsewhere since is refused (Ledger.Save)
    seen: String,
}

fn field(v: &Value, name: &str) -> String {
    v[name].as_str().unwrap_or_default().to_string()
}

/// `GET /api/ledger` rows (the `LedgerEntry` record, camelCase).
fn parse_entries(v: &Value) -> Vec<Entry> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|e| Entry {
            id: field(e, "id"),
            date: field(e, "date"),
            kind: field(e, "kind"),
            amount: field(e, "amount"),
            currency: field(e, "currency"),
            channel: field(e, "channel"),
            category: field(e, "category"),
            note: field(e, "note"),
            stored: field(e, "amount"),
            seen: field(e, "seen"),
        })
        .collect()
}

fn entry_body(e: &Entry) -> Value {
    json!({ "id": e.id, "seen": e.seen, "date": e.date, "kind": e.kind, "amount": e.amount, "currency": e.currency, "channel": e.channel, "category": e.category, "note": e.note })
}

/// After a delete: the form empties when it showed the deleted entry.
fn blank_after_delete(ok: bool, open: &str, deleted: &str) -> bool {
    ok && open == deleted
}

/// `blank()` of the page: a new income in VND on the given date.
fn blank(date: &str) -> Entry {
    Entry { date: date.to_string(), kind: "in".into(), currency: "VND".into(), ..Entry::default() }
}

/// Year, month, day of a day count since 1970-01-01 (Howard Hinnant's algorithm, as post.rs).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The local day, as LedgerPage.jsx `dayKey(new Date())` (UTC would be yesterday before 07:00 in Vietnam).
fn today() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (y, m, d) = super::calendar::to_local(secs.div_euclid(60)).map(|(day, _, _)| day).unwrap_or_else(|| civil_from_days(secs.div_euclid(86_400)));
    format!("{y:04}-{m:02}-{d:02}")
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `^[0-9]{1,3}(G[0-9]{3})+$` with the group separator `sep`.
fn grouped(s: &str, sep: char) -> bool {
    let parts: Vec<&str> = s.split(sep).collect();
    parts.len() > 1 && digits(parts[0]) && parts[0].len() <= 3 && parts[1..].iter().all(|p| digits(p) && p.len() == 3)
}

/// `parseAmount` of ledger.js: "1.234.567", "1,234,567.50", "1 234 567", "12,5" → "1234567" | "1234567.5" | "12.5";
/// `None` when it is not a positive amount. A lone typed "1.234" reads as thousands, as on the web; `stored` = the text
/// came from the app itself, so its own form `^[0-9]{1,12}(\.[0-9]{1,4})?$` ("123.456") is taken as is.
fn parse_amount(text: &str, stored: bool) -> Option<String> {
    let s: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if !s.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b',') || !s.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let seps: Vec<u8> = s.bytes().filter(|b| *b == b'.' || *b == b',').collect();
    let (mut int, mut frac) = (s.clone(), String::new());
    if let Some(last) = s.rfind(['.', ',']) {
        let sep = s.as_bytes()[last] as char;
        let head = &s[..last];
        let one_kind = seps.iter().all(|b| *b == seps[0]);
        let head_thousand = (1..=3).contains(&head.len()) && digits(head) && !head.starts_with('0');
        let canon = sep == '.' && seps.len() == 1 && (1..=12).contains(&head.len()) && digits(head) && (1..=4).contains(&(s.len() - last - 1)) && digits(&s[last + 1..]);
        let thousands = !(stored && canon) && one_kind && (seps.len() > 1 || (s.len() - last - 1 == 3 && head_thousand));
        let group = if thousands { sep } else if sep == '.' { ',' } else { '.' };
        if !thousands {
            int = head.to_string();
            frac = s[last + 1..].to_string();
            if !digits(&frac) || frac.len() > 4 {
                return None;
            }
        }
        if !digits(&int) && !grouped(&int, group) {
            return None;
        }
        int = int.replace(group, "");
    }
    let trimmed = int.trim_start_matches('0');
    let int = if trimmed.is_empty() { "0" } else { trimmed };
    let frac = frac.trim_end_matches('0');
    if int.len() > 12 || format!("{int}{frac}").bytes().all(|b| b == b'0') {
        return None;
    }
    Some(if frac.is_empty() { int.to_string() } else { format!("{int}.{frac}") })
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `parseDate` of ledger.js: "2026-12-22" or "22/12/2026" → "2026-12-22"; `None` for a day that does not exist.
/// Years below 100 fail, as `Date.UTC` maps them to 19xx on the web.
fn parse_date(text: &str) -> Option<String> {
    let t = text.trim();
    let (y, m, d) = if t.len() == 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-' {
        let (y, m, d) = (&t[..4], &t[5..7], &t[8..]);
        if !(digits(y) && digits(m) && digits(d)) {
            return None;
        }
        (y.parse::<i64>().ok()?, m.parse::<u32>().ok()?, d.parse::<u32>().ok()?)
    } else {
        let parts: Vec<&str> = t.split('/').collect();
        if parts.len() != 3 || !parts.iter().all(|p| digits(p)) || parts[0].len() > 2 || parts[1].len() > 2 || parts[2].len() != 4 {
            return None;
        }
        (parts[2].parse::<i64>().ok()?, parts[1].parse::<u32>().ok()?, parts[0].parse::<u32>().ok()?)
    };
    if y < 100 || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return None;
    }
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// A stored amount ("1234.5") in 1/10000 units; the server only keeps valid ones, anything else counts 0.
fn to_units(a: &str) -> i128 {
    let (i, f) = a.split_once('.').unwrap_or((a, ""));
    if !digits(i) || f.len() > 4 || !(f.is_empty() || digits(f)) {
        return 0;
    }
    let frac = format!("{f:0<4}");
    i.parse::<i128>().unwrap_or(0) * UNIT + frac.parse::<i128>().unwrap_or(0)
}

fn from_units(n: i128) -> String {
    let v = n.abs();
    let frac = format!("{:04}", v % UNIT);
    let frac = frac.trim_end_matches('0');
    format!("{}{}{}", if n < 0 { "-" } else { "" }, v / UNIT, if frac.is_empty() { String::new() } else { format!(".{frac}") })
}

/// `show` of ledger.js: 1234567.5 → "1,234,567.5".
fn show(a: &str) -> String {
    let (sign, rest) = a.strip_prefix('-').map_or(("", a), |r| ("-", r));
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let (int, tail) = rest.split_at(end);
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}{tail}")
}

fn month(e: &Entry) -> String {
    e.date.chars().take(7).collect()
}

#[derive(Clone, Debug, PartialEq)]
struct Total {
    key: String,
    currency: String,
    thu: String,
    chi: String,
    left: String,
}

/// `totalsBy`: income / expense / left for each (key, currency), sorted by key then currency.
/// shortcut: byte order instead of `localeCompare`, only accented channel names can sort apart from the web.
fn totals_by(entries: &[Entry], key: impl Fn(&Entry) -> String) -> Vec<Total> {
    let mut rows: std::collections::BTreeMap<(String, String), (i128, i128)> = Default::default();
    for e in entries {
        let r = rows.entry((key(e), e.currency.clone())).or_default();
        if e.kind == "in" {
            r.0 += to_units(&e.amount);
        } else {
            r.1 += to_units(&e.amount);
        }
    }
    rows.into_iter()
        .map(|((key, currency), (thu, chi))| Total { key, currency, thu: from_units(thu), chi: from_units(chi), left: from_units(thu - chi) })
        .collect()
}

#[derive(Clone, Debug, Default)]
struct Filter {
    from: String,
    to: String,
    channel: String,
    kind: String,
}

fn filter_entries(list: &[Entry], f: &Filter) -> Vec<Entry> {
    list.iter()
        .filter(|e| {
            (f.from.is_empty() || e.date >= f.from)
                && (f.to.is_empty() || e.date <= f.to)
                && (f.channel.is_empty() || e.channel == f.channel)
                && (f.kind.is_empty() || e.kind == f.kind)
        })
        .cloned()
        .collect()
}

fn channels(list: &[Entry]) -> Vec<String> {
    let set: std::collections::BTreeSet<String> = list.iter().map(|e| e.channel.clone()).filter(|c| !c.is_empty()).collect();
    set.into_iter().collect()
}

fn currency_ok(c: &str) -> bool {
    c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase())
}

// ----------------------------------------------------------------- page

struct LedgerPage {
    list: Vec<Entry>,
    f: Entry,
    flt: Filter,
    msg: Option<(bool, String)>,
    busy: bool,
    /// `f` changed from code (edit, cancel, after a save): the boxes take its values at the next render
    form_dirty: bool,
    visit: u64,
    date_in: Entity<InputState>,
    amount_in: Entity<InputState>,
    currency_in: Entity<InputState>,
    channel_in: Entity<InputState>,
    category_in: Entity<InputState>,
    note_in: Entity<InputState>,
    from_in: Entity<InputState>,
    to_in: Entity<InputState>,
    excel: Entity<super::excel::ExcelBar>,
    _subs: Vec<Subscription>,
}

/// Every box mirrors into a plain field, so the save never reaches into the inputs.
fn mirror(cx: &mut Context<LedgerPage>, input: &Entity<InputState>, set: fn(&mut LedgerPage, String)) -> Subscription {
    cx.subscribe(input, move |page: &mut LedgerPage, input, ev: &InputEvent, cx| {
        if matches!(ev, InputEvent::Change) {
            set(page, input.read(cx).value().to_string());
            cx.notify();
        }
    })
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<LedgerPage>| {
        let page = cx.weak_entity();
        let excel = super::excel::bar("ledger", move |cx| page.update(cx, |p, cx| p.load(cx)).unwrap_or_default(), cx);
        let date_in = cx.new(|cx| InputState::new(window, cx).placeholder("2026-12-31"));
        let amount_in = cx.new(|cx| InputState::new(window, cx).placeholder("1.234.567"));
        let currency_in = cx.new(|cx| InputState::new(window, cx).placeholder("VND"));
        let channel_in = cx.new(|cx| InputState::new(window, cx));
        let category_in = cx.new(|cx| InputState::new(window, cx));
        let note_in = cx.new(|cx| InputState::new(window, cx));
        let from_in = cx.new(|cx| InputState::new(window, cx).placeholder("2026-01-01"));
        let to_in = cx.new(|cx| InputState::new(window, cx).placeholder("2026-12-31"));
        let subs = vec![
            mirror(cx, &date_in, |p, v| p.f.date = v),
            mirror(cx, &amount_in, |p, v| p.f.amount = v),
            mirror(cx, &currency_in, |p, v| p.f.currency = v.chars().take(3).collect()),
            mirror(cx, &channel_in, |p, v| p.f.channel = v.chars().take(80).collect()),
            mirror(cx, &category_in, |p, v| p.f.category = v.chars().take(80).collect()),
            mirror(cx, &note_in, |p, v| p.f.note = v.chars().take(500).collect()),
            // a half-typed date filters nothing yet
            mirror(cx, &from_in, |p, v| p.flt.from = parse_date(&v).unwrap_or_default()),
            mirror(cx, &to_in, |p, v| p.flt.to = parse_date(&v).unwrap_or_default()),
        ];
        LedgerPage {
            list: Vec::new(),
            f: blank(&today()),
            flt: Filter::default(),
            msg: None,
            busy: false,
            form_dirty: true,
            visit: 0,
            date_in,
            amount_in,
            currency_in,
            channel_in,
            category_in,
            note_in,
            from_in,
            to_in,
            excel,
            _subs: subs,
        }
    })
    .into()
}

impl LedgerPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/ledger", |page, answer, _| match answer {
            Ok(list) => page.list = parse_entries(&list),
            Err(e) => page.msg = Some((false, e)),
        });
    }

    fn sync_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.form_dirty {
            return;
        }
        self.form_dirty = false;
        let f = self.f.clone();
        let boxes = [
            (self.date_in.clone(), f.date),
            (self.amount_in.clone(), f.amount),
            (self.currency_in.clone(), f.currency),
            (self.channel_in.clone(), f.channel),
            (self.category_in.clone(), f.category),
            (self.note_in.clone(), f.note),
        ];
        for (input, value) in boxes {
            if input.read(cx).value().as_ref() != value {
                input.update(cx, |s, cx| s.set_value(value, window, cx));
            }
        }
    }

    fn set_form(&mut self, f: Entry, cx: &mut Context<Self>) {
        self.f = f;
        self.form_dirty = true;
        self.msg = None;
        cx.notify();
    }

    /// `save()` of the page, its checks in the same order.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let fail = |page: &mut Self, code: &str, cx: &mut Context<Self>| {
            page.msg = Some((false, tx(cx, code).to_string()));
            cx.notify();
        };
        let Some(date) = parse_date(&self.f.date) else { return fail(self, "LEDGER_BAD_DATE", cx) };
        let Some(amount) = parse_amount(&self.f.amount, self.f.amount == self.f.stored) else { return fail(self, "LEDGER_BAD_AMOUNT", cx) };
        let currency = self.f.currency.trim().to_uppercase();
        if !currency_ok(&currency) {
            return fail(self, "LEDGER_BAD_CURRENCY", cx);
        }
        let entry = Entry { date, amount, currency, ..self.f.clone() };
        self.busy = true;
        cx.notify();
        kit::request_coded(cx, Method::Post(entry_body(&entry)), "/api/ledger", move |page, answer, cx| {
            page.busy = false;
            match answer {
                Ok(_) => {
                    let next = Entry { kind: entry.kind.clone(), currency: entry.currency.clone(), channel: entry.channel.clone(), ..blank(&entry.date) };
                    page.set_form(next, cx);
                    page.load(cx);
                }
                Err((code, e)) => {
                    page.msg = Some((false, e));
                    // changed or deleted in another window: the form shows the stored copy (or a new entry), never saved over
                    if matches!(code.as_deref(), Some("RECORD_CHANGED_ELSEWHERE" | "LEDGER_ENTRY_NOT_FOUND")) {
                        let id = entry.id.clone();
                        request(cx, Method::Get, "/api/ledger", move |page: &mut Self, answer, _| {
                            let Ok(list) = answer else { return };
                            page.list = parse_entries(&list);
                            if page.f.id == id {
                                page.f = page.list.iter().find(|x| x.id == id).cloned().unwrap_or_else(|| blank(&today()));
                                page.form_dirty = true;
                            }
                        });
                    }
                }
            }
        });
    }

    fn remove(&mut self, e: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "LEDGER_DELETE"), tx(cx, "CANCEL")];
        let question = tx_with(cx, "LEDGER_DELETE_CONFIRM", &[&show(&e.amount), &e.currency, &e.date]);
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |_, cx| {
                let id = e.id.clone();
                request(cx, Method::Delete, format!("/api/ledger/{}", encode(&id)), move |page, answer, cx| {
                    let answer_ok = answer.is_ok();
                    if let Err(err) = answer {
                        page.msg = Some((false, err));
                    }
                    if blank_after_delete(answer_ok, &page.f.id, &id) {
                        page.set_form(blank(&today()), cx);
                    }
                    page.load(cx);
                });
            })
            .ok();
        })
        .detach();
    }
}

impl LedgerPage {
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

    fn labeled(label: SharedString, input: &Entity<InputState>, width: f32, cx: &App) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(width))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(label))
            .child(Input::new(input).small().w_full())
    }

    /// The web's `<datalist>`: a click on a suggestion fills the box.
    fn suggestions(&self, prefix: &str, values: Vec<String>, channel: bool, cx: &mut Context<Self>) -> gpui::Div {
        let chips: Vec<AnyElement> = values
            .into_iter()
            .enumerate()
            .map(|(i, value)| {
                let on = if channel { self.f.channel == value } else { self.f.category == value };
                Self::chip(SharedString::from(format!("{prefix}-{i}")), value.clone().into(), on, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        let mut f = page.f.clone();
                        if channel {
                            f.channel = value.clone();
                        } else {
                            f.category = value.clone();
                        }
                        page.set_form(f, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        div().flex().flex_wrap().gap_1().children(chips)
    }

    fn form_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, danger, accent) = (theme.muted_foreground, theme.danger, theme.primary);
        let editing = !self.f.id.is_empty();
        let kinds: Vec<AnyElement> = [("in", "LEDGER_IN"), ("out", "LEDGER_OUT")]
            .into_iter()
            .map(|(kind, code)| {
                Self::chip(SharedString::from(format!("lg-kind-{kind}")), tx(cx, code), self.f.kind == kind, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.f.kind = kind.into();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let cats: Vec<String> = CATEGORIES.iter().map(|c| tx(cx, c).to_string()).collect();
        let chans = channels(&self.list);
        Self::card(cx, tx(cx, "LEDGER_TITLE"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(Self::labeled(tx(cx, "LEDGER_DATE"), &self.date_in, 150., cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, "LEDGER_KIND")))
                            .child(div().flex().gap_1().children(kinds)),
                    )
                    .child(Self::labeled(tx(cx, "LEDGER_AMOUNT"), &self.amount_in, 180., cx))
                    .child(Self::labeled(tx(cx, "LEDGER_CURRENCY"), &self.currency_in, 160., cx)),
            )
            .child(Self::labeled(tx(cx, "LEDGER_CHANNEL"), &self.channel_in, 320., cx))
            .when(!chans.is_empty(), |d| d.child(self.suggestions("lg-chan", chans, true, cx)))
            .child(Self::labeled(tx(cx, "LEDGER_CATEGORY"), &self.category_in, 320., cx))
            .child(self.suggestions("lg-cat", cats, false, cx))
            .child(div().text_xs().text_color(muted).child(tx(cx, "LEDGER_NOTE")))
            .child(Input::new(&self.note_in).small().w_full())
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("lg-save")
                            .primary()
                            .label(tx(cx, if editing { "LEDGER_SAVE" } else { "LEDGER_ADD" }))
                            .disabled(self.busy)
                            .on_click(cx.listener(|page, _, _, cx| page.save(cx))),
                    )
                    .when(editing, |d| {
                        d.child(Button::new("lg-cancel").label(tx(cx, "LEDGER_CANCEL")).on_click(cx.listener(|page, _, _, cx| page.set_form(blank(&today()), cx))))
                    }),
            )
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().text_color(if ok { accent } else { danger }).child(m)))
            .child(div().text_xs().text_color(muted).child(tx(cx, "LEDGER_HINT")))
    }

    fn filter_card(&self, shown: usize, cx: &mut Context<Self>) -> gpui::Div {
        let muted = cx.theme().muted_foreground;
        let chan_chips: Vec<AnyElement> = std::iter::once((String::new(), tx(cx, "LEDGER_ALL")))
            .chain(channels(&self.list).into_iter().map(|c| (c.clone(), SharedString::from(c))))
            .enumerate()
            .map(|(i, (value, label))| {
                Self::chip(SharedString::from(format!("lg-fch-{i}")), label, self.flt.channel == value, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.flt.channel = value.clone();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let kind_chips: Vec<AnyElement> = [("", "LEDGER_ALL"), ("in", "LEDGER_IN"), ("out", "LEDGER_OUT")]
            .into_iter()
            .map(|(kind, code)| {
                Self::chip(SharedString::from(format!("lg-fk-{kind}")), tx(cx, code), self.flt.kind == kind, cx)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.flt.kind = kind.into();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        // CSV export and import stay on the web page (a file save and a file read with the CSV rules of ledger.js)
        let web = kit::url("/#ledger");
        let web2 = web.clone();
        Self::card(cx, tx(cx, "LEDGER_FILTER"))
            .child(div().flex().flex_wrap().gap_4().child(Self::labeled(tx(cx, "LEDGER_FROM"), &self.from_in, 150., cx)).child(Self::labeled(tx(cx, "LEDGER_TO"), &self.to_in, 150., cx)))
            .child(div().text_xs().text_color(muted).child(tx(cx, "LEDGER_CHANNEL")))
            .child(div().flex().flex_wrap().gap_1().children(chan_chips))
            .child(div().text_xs().text_color(muted).child(tx(cx, "LEDGER_KIND")))
            .child(div().flex().flex_wrap().gap_1().children(kind_chips))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(Button::new("lg-export").label(tx(cx, "LEDGER_EXPORT")).disabled(shown == 0).on_click(move |_, _, cx| cx.open_url(&web)))
                    .child(Button::new("lg-import").label(tx(cx, "LEDGER_IMPORT")).on_click(move |_, _, cx| cx.open_url(&web2))),
            )
            .child(self.excel.clone())
    }

    fn totals_card(title: SharedString, rows: Vec<Total>, first: SharedString, empty: SharedString, cx: &App) -> gpui::Div {
        let theme = cx.theme();
        let (muted, line, danger, accent) = (theme.muted_foreground, theme.border, theme.danger, theme.primary);
        if rows.is_empty() {
            return Self::card(cx, title).child(div().text_xs().text_color(muted).child(tx(cx, "LEDGER_EMPTY")));
        }
        let row = |cells: [SharedString; 5], head: bool, warn: Option<bool>| {
            let [a, b, c, d, e] = cells;
            div()
                .flex()
                .gap_3()
                .py_1()
                .border_b_1()
                .border_color(line)
                .text_sm()
                .when(head, |x| x.text_xs().text_color(muted))
                .child(div().w(px(180.)).min_w_0().child(a))
                .child(div().w(px(60.)).child(b))
                .child(div().w(px(140.)).child(c))
                .child(div().w(px(140.)).child(d))
                .child(div().w(px(140.)).when_some(warn, |x, w| x.text_color(if w { danger } else { accent })).child(e))
        };
        let head = row([first, tx(cx, "LEDGER_CURRENCY_SHORT"), tx(cx, "LEDGER_IN"), tx(cx, "LEDGER_OUT"), tx(cx, "LEDGER_LEFT")], true, None);
        let body: Vec<gpui::Div> = rows
            .into_iter()
            .map(|r| {
                let key: SharedString = if r.key.is_empty() { empty.clone() } else { r.key.into() };
                row([key, r.currency.into(), show(&r.thu).into(), show(&r.chi).into(), show(&r.left).into()], false, Some(r.left.starts_with('-')))
            })
            .collect();
        Self::card(cx, title).child(head).children(body)
    }

    fn entries_card(&self, shown: &[Entry], cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, line) = (theme.muted_foreground, theme.border);
        if shown.is_empty() {
            return Self::card(cx, tx(cx, "LEDGER_ENTRIES")).child(div().text_sm().text_color(muted).child(tx(cx, "LEDGER_EMPTY")));
        }
        let head = div()
            .flex()
            .gap_3()
            .pb_1()
            .border_b_1()
            .border_color(line)
            .text_xs()
            .text_color(muted)
            .child(div().w(px(100.)).child(tx(cx, "LEDGER_DATE")))
            .child(div().w(px(50.)).child(tx(cx, "LEDGER_KIND")))
            .child(div().w(px(180.)).child(tx(cx, "LEDGER_AMOUNT")))
            .child(div().w(px(160.)).child(tx(cx, "LEDGER_CHANNEL")))
            .child(div().flex_1().child(tx(cx, "LEDGER_CATEGORY")));
        let rows: Vec<AnyElement> = shown
            .iter()
            .rev()
            .map(|e| {
                let (for_edit, for_drop) = (e.clone(), e.clone());
                let kind = tx(cx, if e.kind == "in" { "LEDGER_IN" } else { "LEDGER_OUT" });
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .text_sm()
                    .child(div().w(px(100.)).child(e.date.clone()))
                    .child(div().w(px(50.)).child(kind))
                    .child(div().w(px(180.)).child(format!("{} {}", show(&e.amount), e.currency)))
                    .child(div().w(px(160.)).min_w_0().child(e.channel.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(120.))
                            .child(div().child(e.category.clone()))
                            .when(!e.note.is_empty(), |d| d.child(div().text_xs().text_color(muted).child(e.note.clone()))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("lg-edit-{}", e.id)))
                            .label(tx(cx, "LEDGER_EDIT"))
                            .on_click(cx.listener(move |page, _, _, cx| page.set_form(for_edit.clone(), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("lg-del-{}", e.id)))
                            .label(tx(cx, "LEDGER_DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.remove(for_drop.clone(), window, cx))),
                    )
                    .into_any_element()
            })
            .collect();
        Self::card(cx, tx(cx, "LEDGER_ENTRIES")).child(head).children(rows)
    }
}

impl Render for LedgerPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if kit::shown_again(&mut self.visit, cx) {
            self.load(cx);
        }
        self.sync_form(window, cx);
        let shown = filter_entries(&self.list, &self.flt);
        let mut by_month = totals_by(&shown, month);
        by_month.reverse();
        let by_channel = totals_by(&shown, |e| e.channel.clone());
        let form = self.form_card(cx);
        let filter = self.filter_card(shown.len(), cx);
        let months = Self::totals_card(tx(cx, "LEDGER_BY_MONTH"), by_month, tx(cx, "LEDGER_MONTH"), SharedString::default(), cx);
        let chans = Self::totals_card(tx(cx, "LEDGER_BY_CHANNEL"), by_channel, tx(cx, "LEDGER_CHANNEL"), tx(cx, "LEDGER_NO_CHANNEL"), cx);
        let entries = self.entries_card(&shown, cx);
        div().flex().flex_col().gap_4().pb_6().child(form).child(filter).child(months).child(chans).child(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(date: &str, kind: &str, amount: &str, currency: &str, channel: &str) -> Entry {
        Entry { date: date.into(), kind: kind.into(), amount: amount.into(), currency: currency.into(), channel: channel.into(), ..Entry::default() }
    }

    fn parse_amount_typed(text: &str) -> Option<String> {
        parse_amount(text, false)
    }

    #[test]
    fn an_amount_the_app_stored_round_trips() {
        for a in ["123.456", "0.5", "1234.5678"] {
            assert_eq!(parse_amount(a, true).as_deref(), Some(a), "stored {a} is taken as is");
        }
        assert_eq!(parse_amount("1.234", false).as_deref(), Some("1234"), "typed fresh: still thousands");
        assert_eq!(parse_amount("1.234.567", true).as_deref(), Some("1234567"), "not the canonical form: guessed");
        let row = &parse_entries(&json!([{"id": "a", "amount": "123.456"}]))[0];
        assert_eq!(parse_amount(&row.amount, row.amount == row.stored).as_deref(), Some("123.456"), "an edit left unchanged");
    }

    #[test]
    fn amounts_parse_like_ledger_js() {
        assert_eq!(parse_amount_typed("1.234.567").as_deref(), Some("1234567"));
        assert_eq!(parse_amount_typed("1,234,567.50").as_deref(), Some("1234567.5"));
        assert_eq!(parse_amount_typed("1 234 567").as_deref(), Some("1234567"));
        assert_eq!(parse_amount_typed("1\u{a0}234").as_deref(), Some("1234"));
        assert_eq!(parse_amount_typed("12,5").as_deref(), Some("12.5"));
        assert_eq!(parse_amount_typed("1.234").as_deref(), Some("1234"), "a lone 1.234 is thousands");
        assert_eq!(parse_amount_typed("0.234").as_deref(), Some("0.234"), "a zero head is not a thousands group");
        assert_eq!(parse_amount_typed("1234.5678").as_deref(), Some("1234.5678"));
        assert_eq!(parse_amount_typed("1.234.567,89").as_deref(), Some("1234567.89"));
        assert_eq!(parse_amount_typed("007").as_deref(), Some("7"));
        assert_eq!(parse_amount_typed("1.23456"), None, "five decimals");
        assert_eq!(parse_amount_typed("0"), None);
        assert_eq!(parse_amount_typed("0,000"), None);
        assert_eq!(parse_amount_typed("-5"), None);
        assert_eq!(parse_amount_typed("abc"), None);
        assert_eq!(parse_amount_typed(""), None);
        assert_eq!(parse_amount_typed(".5"), None);
        assert_eq!(parse_amount_typed("1,23.4"), None, "a broken group");
        assert_eq!(parse_amount_typed("1234567890123"), None, "thirteen integer digits");
        assert_eq!(parse_amount_typed("123456789012").as_deref(), Some("123456789012"));
    }

    #[test]
    fn dates_parse_and_reject_days_that_do_not_exist() {
        assert_eq!(parse_date("2026-12-22").as_deref(), Some("2026-12-22"));
        assert_eq!(parse_date(" 5/1/2026 ").as_deref(), Some("2026-01-05"));
        assert_eq!(parse_date("29/02/2024").as_deref(), Some("2024-02-29"));
        assert_eq!(parse_date("2025-02-29"), None);
        assert_eq!(parse_date("2026-13-01"), None);
        assert_eq!(parse_date("2026-1-01"), None);
        assert_eq!(parse_date("0050-01-01"), None, "Date.UTC maps two-digit years to 19xx");
        assert_eq!(parse_date(""), None);
        let t = today();
        assert_eq!(parse_date(&t), Some(t.clone()), "today is a valid ISO date");
    }

    #[test]
    fn sums_are_exact_in_ten_thousandths() {
        assert_eq!(to_units("1234.5"), 12_345_000);
        assert_eq!(to_units("0.0001"), 1);
        assert_eq!(from_units(12_345_000), "1234.5");
        assert_eq!(from_units(-1), "-0.0001");
        assert_eq!(from_units(0), "0");
        // 0.1 + 0.2 is not 0.30000000000000004 here
        assert_eq!(from_units(to_units("0.1") + to_units("0.2")), "0.3");
        let big = "999999999999.9999";
        assert_eq!(from_units(to_units(big) * 3), "2999999999999.9997");
    }

    #[test]
    fn show_groups_the_integer_part() {
        assert_eq!(show("1234567.5"), "1,234,567.5");
        assert_eq!(show("-1234"), "-1,234");
        assert_eq!(show("123"), "123");
        assert_eq!(show("0.25"), "0.25");
    }

    #[test]
    fn totals_go_per_key_and_currency_sorted() {
        let list = vec![
            e("2026-01-05", "in", "100.5", "VND", "yt"),
            e("2026-01-09", "out", "200", "VND", "yt"),
            e("2026-02-01", "in", "10", "USD", ""),
            e("2026-01-20", "in", "0.25", "USD", "tt"),
        ];
        let months = totals_by(&list, month);
        assert_eq!(months.len(), 3);
        assert_eq!((months[0].key.as_str(), months[0].currency.as_str()), ("2026-01", "USD"));
        assert_eq!((months[1].thu.as_str(), months[1].chi.as_str(), months[1].left.as_str()), ("100.5", "200", "-99.5"));
        assert_eq!(months[2].key, "2026-02");
        let chans = totals_by(&list, |x| x.channel.clone());
        assert_eq!(chans[0].key, "", "no channel sorts first");
        assert_eq!(chans.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["", "tt", "yt"]);
    }

    #[test]
    fn filters_and_channels() {
        let list = vec![e("2026-01-05", "in", "1", "VND", "yt"), e("2026-03-01", "out", "1", "VND", "tt"), e("2026-02-01", "in", "1", "VND", "")];
        let f = Filter { from: "2026-02-01".into(), ..Filter::default() };
        assert_eq!(filter_entries(&list, &f).len(), 2);
        let f = Filter { to: "2026-02-01".into(), kind: "in".into(), ..Filter::default() };
        assert_eq!(filter_entries(&list, &f).len(), 2);
        let f = Filter { channel: "tt".into(), ..Filter::default() };
        assert_eq!(filter_entries(&list, &f)[0].date, "2026-03-01");
        assert_eq!(channels(&list), ["tt", "yt"]);
    }

    #[test]
    fn a_failed_delete_keeps_the_form_and_its_message() {
        assert!(blank_after_delete(true, "a", "a"));
        assert!(!blank_after_delete(false, "a", "a"), "refused: the entry is still there, and blanking would clear the message");
        assert!(!blank_after_delete(true, "b", "a"));
    }

    #[test]
    fn entries_round_trip_the_camel_case_record() {
        let v = json!([{"id": "a1", "seen": "s1", "date": "2026-01-05", "kind": "out", "amount": "12.5", "currency": "USD", "channel": "yt", "category": "Ads", "note": "n"}]);
        let list = parse_entries(&v);
        assert_eq!(entry_body(&list[0]), v[0]);
        assert_eq!(parse_entries(&json!(null)).len(), 0);
        assert!(currency_ok("VND") && !currency_ok("vn") && !currency_ok("VNDD") && !currency_ok("VN1"));
        assert_eq!(blank("2026-01-01").currency, "VND");
    }
}
