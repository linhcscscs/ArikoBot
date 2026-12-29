//! Parts a page needs that the install left out (frontend/src/components/NeedGate.jsx, lib/needs.js). A leaf of the web
//! tree declares `needs: ['ocr', 'lama?']` in modules/<parent>/index.js: a part without `?` takes the page's place until
//! it is downloaded, a part with `?` is used by one option only and gets a small note beside it. The declarations are
//! read from those files at build time, never copied. Nothing downloads before the button.
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, App, Context, Entity, FontWeight, Global, SharedString};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{self, encode, from_server, request, tx, tx_with, Method};

/// The parents' index.js, where the leaves declare their `needs` (the same files menu.rs mirrors).
const TREES: [&str; 6] = [
    include_str!("../../frontend/src/modules/home/index.js"),
    include_str!("../../frontend/src/modules/translate/index.js"),
    include_str!("../../frontend/src/modules/voice/index.js"),
    include_str!("../../frontend/src/modules/auto/index.js"),
    include_str!("../../frontend/src/modules/share/index.js"),
    include_str!("../../frontend/src/modules/system/index.js"),
];

/// One declared part: its server id and whether only an option of the page uses it (`'lama?'`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Need {
    pub id: String,
    pub optional: bool,
}

/// The `needs` of the leaf with this web id in one index.js source; empty when the leaf declares none.
fn needs_in(src: &str, leaf: &str) -> Vec<Need> {
    for part in src.split("{ id: ").skip(1) {
        let id = part.split('\'').nth(1).unwrap_or_default();
        if id != leaf {
            continue;
        }
        // the leaf ends where the next object starts
        let own = part.split("{ ").next().unwrap_or(part);
        let Some(at) = own.find("needs: [") else { return Vec::new() };
        let list = &own[at + 8..];
        let list = &list[..list.find(']').unwrap_or(list.len())];
        return list
            .split(',')
            .map(|s| s.trim().trim_matches(|c| c == '\'' || c == '"'))
            .filter(|s| !s.is_empty())
            .map(|s| Need { id: s.trim_end_matches('?').to_string(), optional: s.ends_with('?') })
            .collect();
    }
    Vec::new()
}

/// The `needs` of a leaf of the web tree (by its web id, `kit::feature_id`).
pub(crate) fn needs_of(leaf: &str) -> Vec<Need> {
    TREES.iter().map(|src| needs_in(src, leaf)).find(|n| !n.is_empty()).unwrap_or_default()
}

/// One part of `GET /api/modules`, as the parts card and the quick download dialog both read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ModuleItem {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) about: String,
    /// the language codes the server sends beside the Vietnamese text (Modules.cs)
    pub(crate) name_code: Option<String>,
    pub(crate) about_code: Option<String>,
    pub(crate) installed: bool,
    pub(crate) license: String,
    pub(crate) removable: bool,
    /// MB on disk (0: nothing downloaded)
    pub(crate) disk: u64,
    /// parts this one needs; installing it installs the missing ones first
    pub(crate) requires: Vec<String>,
    /// full paths a removal or update could not delete: the user deletes them by hand
    pub(crate) leftovers: Vec<String>,
    /// MB the last update or removal freed
    pub(crate) freed: u64,
}

pub(crate) fn parse_modules(value: &Value) -> Option<Vec<ModuleItem>> {
    let arr = value.as_array()?;
    Some(
        arr.iter()
            .filter_map(|m| {
                let id = m["id"].as_str()?.to_string();
                Some(ModuleItem {
                    id,
                    name: m["name"].as_str().unwrap_or_default().to_string(),
                    about: m["about"].as_str().unwrap_or_default().to_string(),
                    name_code: m["nameCode"].as_str().map(str::to_string),
                    about_code: m["aboutCode"].as_str().map(str::to_string),
                    installed: m["installed"].as_bool().unwrap_or(false),
                    license: m["license"].as_str().unwrap_or_default().to_string(),
                    removable: m["removable"].as_bool().unwrap_or(false),
                    disk: m["disk"].as_f64().unwrap_or(0.0).max(0.0).round() as u64,
                    requires: strings(&m["requires"]),
                    leftovers: strings(&m["leftovers"]),
                    freed: m["freed"].as_f64().unwrap_or(0.0).max(0.0).round() as u64,
                })
            })
            .collect(),
    )
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect()
}

/// What installing this part downloads, in order: the parts it needs that are missing (theirs first), then itself
/// (`JobRunner.WithRequired`). Their licences are accepted along with its own.
pub(crate) fn with_required<'a>(id: &str, list: &'a [ModuleItem]) -> Vec<&'a ModuleItem> {
    fn walk<'a>(id: &str, list: &'a [ModuleItem], out: &mut Vec<&'a ModuleItem>, seen: &mut Vec<String>) {
        let Some(m) = list.iter().find(|m| m.id == id) else { return };
        if seen.iter().any(|s| s == id) {
            return;
        }
        seen.push(id.to_string());
        for r in &m.requires {
            if list.iter().any(|p| p.id == *r && !p.installed) {
                walk(r, list, out, seen);
            }
        }
        out.push(m);
    }
    let mut out = Vec::new();
    walk(id, list, &mut out, &mut Vec::new());
    out
}

pub(crate) fn install_module_body(id: &str, agree: bool) -> Value {
    json!({ "id": id, "agree": agree })
}


/// The parts whose licence applies when `id` is installed: its own and that of every missing part it pulls in.
/// One "I agree" covers them all (the same list the parts card shows).
pub(crate) fn licensed<'a>(id: &str, list: &'a [ModuleItem]) -> Vec<&'a ModuleItem> {
    with_required(id, list).into_iter().filter(|p| !p.license.is_empty()).collect()
}

/// The parts a feature names that the server lists, in the feature's order, each with "only an option uses it".
/// A part the server does not list shows nothing (FeaturesCard.jsx `need`).
pub(crate) fn feature_parts<'a>(needs: &[Need], list: &'a [ModuleItem]) -> Vec<(&'a ModuleItem, bool)> {
    needs.iter().filter_map(|n| list.iter().find(|m| m.id == n.id).map(|m| (m, n.optional))).collect()
}

/// What `GET /api/modules` said: still asking, could not tell (the plain Python server: nothing is blocked), or the list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Known {
    Asking,
    Unknown,
    List(Vec<Value>),
}

/// What the window shows in a page's place.
#[derive(Debug, PartialEq)]
pub(crate) enum Gate<'a> {
    /// No required part, or all of them are there, or the server cannot tell: the page.
    Page,
    /// A required part is declared and the server has not answered yet: neither, so nothing typed gets lost.
    Wait,
    /// The parts to download first.
    Missing(Vec<&'a Value>),
}

/// The module of the list a declared part names, when it is not installed (lib/needs.js `missing`).
pub(crate) fn lacking<'a>(id: &str, known: &'a Known) -> Option<&'a Value> {
    let Known::List(list) = known else { return None };
    list.iter().find(|m| m["id"] == id && !m["installed"].as_bool().unwrap_or(false))
}

/// The pure decision of the gate: only a required part blocks a page.
pub(crate) fn gate<'a>(needs: &[Need], known: &'a Known) -> Gate<'a> {
    let required: Vec<&Need> = needs.iter().filter(|n| !n.optional).collect();
    if required.is_empty() {
        return Gate::Page;
    }
    match known {
        Known::Asking => Gate::Wait,
        Known::Unknown => Gate::Page,
        Known::List(_) => {
            let lack: Vec<&Value> = required.iter().filter_map(|n| lacking(&n.id, known)).collect();
            if lack.is_empty() { Gate::Page } else { Gate::Missing(lack) }
        }
    }
}

/// What an answer of `GET /api/modules` tells, and whether to ask again: 503 is a server still installing its Python,
/// and without another try the gates would stay off for the whole session (lib/needs.js `load`).
fn read_list(answer: Result<Vec<u8>, Option<u16>>) -> (Known, bool) {
    match answer {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(Value::Array(list)) => (Known::List(list), false),
            _ => (Known::Unknown, false),
        },
        Err(status) => (Known::Unknown, status == Some(503)),
    }
}

/// A download on its way: the job the server started, or the reason it could not.
#[derive(Default)]
struct Download {
    sending: bool,
    job: Option<Value>,
    error: Option<String>,
    /// reads of the job that failed in a row: past POLL_FAILS (the job is gone) the follow loop stops
    fails: u32,
}

/// As the pages that follow a job (comic.rs): five failed reads in a row and the job is given up.
const POLL_FAILS: u32 = 5;

/// One answer of `GET /api/modules` shared by every gate and note, and the downloads started from them.
pub(crate) struct Parts {
    known: Known,
    asked: bool,
    agreed: HashSet<String>,
    downloads: HashMap<String, Download>,
}

struct PartsHandle(Entity<Parts>);
impl Global for PartsHandle {}

pub(crate) fn init(cx: &mut App) {
    let parts = cx.new(|_| Parts { known: Known::Asking, asked: false, agreed: HashSet::new(), downloads: HashMap::new() });
    cx.set_global(PartsHandle(parts));
}

fn handle(cx: &App) -> Option<Entity<Parts>> {
    cx.try_global::<PartsHandle>().map(|h| h.0.clone())
}

/// The list as known now; the first call asks the server (once for every gate and note).
pub(crate) fn known(cx: &mut App) -> Known {
    let Some(parts) = handle(cx) else { return Known::Unknown };
    if !parts.read(cx).asked {
        parts.update(cx, |p, cx| p.ask(cx));
    }
    parts.read(cx).known.clone()
}

impl Parts {
    fn ask(&mut self, cx: &mut Context<Self>) {
        self.asked = true;
        kit::request_bytes(cx, "/api/modules", |parts, answer, cx| {
            let (known, again) = read_list(answer.map_err(|(status, _)| status));
            parts.known = known;
            if again {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    this.update(cx, |parts, cx| parts.ask(cx)).ok();
                })
                .detach();
            }
            cx.refresh_windows();
        });
    }

    fn download(&mut self, id: String, cx: &mut Context<Self>) {
        if self.downloads.get(&id).is_some_and(|d| d.sending || d.job.as_ref().is_some_and(crate::top::live)) {
            return;
        }
        let agree = self.agreed.contains(&id);
        self.downloads.insert(id.clone(), Download { sending: true, ..Default::default() });
        cx.refresh_windows();
        request(cx, Method::Post(install_module_body(&id, agree)), "/api/modules", move |parts, answer, cx| {
            let d = parts.downloads.entry(id.clone()).or_default();
            d.sending = false;
            match answer {
                Ok(v) => match v["id"].as_str() {
                    Some(job) => {
                        d.job = Some(json!({ "id": job, "status": "queued" }));
                        Parts::follow(id, job.to_string(), cx);
                    }
                    None => parts.ask(cx),
                },
                Err(e) => d.error = Some(e),
            }
            cx.refresh_windows();
        });
    }

    /// Reads the download job every 1.5 s until it ends, then asks for the list again.
    fn follow(id: String, job: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let (id, job) = (id.clone(), job.clone());
            let more = this.update(cx, |_, cx| {
                kit::poll(cx, format!("/api/jobs/{}", encode(&job)), move |parts, answer, cx| {
                    let d = parts.downloads.entry(id).or_default();
                    match answer {
                        Ok(j) => {
                            d.fails = 0;
                            d.error = (j["status"] == "error").then(|| {
                                from_server(cx, j["errorCode"].as_str(), j["errorArgs"].as_array().map(Vec::as_slice), j["error"].as_str().unwrap_or_default()).to_string()
                            });
                            let ended = !crate::top::live(&j);
                            d.job = Some(j);
                            if ended {
                                parts.ask(cx);
                            }
                        }
                        Err(e) => {
                            d.error = Some(e);
                            d.fails += 1;
                            if d.fails >= POLL_FAILS {
                                d.job = None; // no longer live: the loop ends and Download can be pressed again
                            }
                        }
                    }
                    cx.refresh_windows();
                });
            });
            let live = this.update(cx, |parts, _| parts.downloads.values().any(|d| d.job.as_ref().is_some_and(|j| j["id"] == job.as_str() && crate::top::live(j))));
            if more.is_err() || !matches!(live, Ok(true)) {
                break;
            }
        })
        .detach();
    }
}

/// What the part is, its size, its licence with the box to agree, Download, and the progress or the error
/// (NeedModule.jsx `NeedOffer`).
fn offer(m: &Value, cx: &mut App) -> AnyElement {
    let theme = cx.theme();
    let (muted, danger, accent, line) = (theme.muted_foreground, theme.danger, theme.primary, theme.border);
    let id = m["id"].as_str().unwrap_or_default().to_string();
    let about = from_server(cx, m["aboutCode"].as_str(), None, m["about"].as_str().unwrap_or_default());
    // the licence of the part and of each missing part it pulls in, as the parts card lists them
    let all = handle(cx).and_then(|p| match &p.read(cx).known {
        Known::List(list) => parse_modules(&Value::Array(list.clone())),
        _ => None,
    });
    let licences: Vec<(String, String)> = licensed(&id, all.as_deref().unwrap_or_default())
        .iter()
        .map(|p| (from_server(cx, p.name_code.as_deref(), None, &p.name).to_string(), kit::said(cx, &p.license).to_string()))
        .collect();
    let size = m["size"].as_u64().filter(|s| *s > 0);
    let parts = handle(cx);
    let (agreed, sending, job, error) = parts.as_ref().map_or((false, false, None, None), |p| {
        let p = p.read(cx);
        let d = p.downloads.get(&id);
        (p.agreed.contains(&id), d.is_some_and(|d| d.sending), d.and_then(|d| d.job.clone()), d.and_then(|d| d.error.clone()))
    });
    let running = sending || job.as_ref().is_some_and(crate::top::live);
    let progress = job.as_ref().filter(|j| crate::top::live(j)).map(|j| {
        let step = from_server(cx, j["stepCode"].as_str(), j["stepArgs"].as_array().map(Vec::as_slice), j["step"].as_str().unwrap_or_default());
        let pct = crate::top::percent(j);
        let words: SharedString = match (step.is_empty(), pct) {
            (true, Some(p)) => format!("{} {p}%", tx(cx, "DOWNLOADING")).into(),
            (true, None) => tx(cx, "DOWNLOADING"),
            (false, Some(p)) => format!("{step} {p}%").into(),
            (false, None) => step,
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_sm().text_color(muted).child(words))
            .child(div().w(px(240.)).h(px(4.)).rounded(px(2.)).bg(line).child(div().h_full().rounded(px(2.)).bg(accent).w(px(240. * pct.unwrap_or(0).clamp(0, 100) as f32 / 100.))))
    });
    let needs_license = !licences.is_empty();
    let agree = needs_license.then(|| {
        let id = id.clone();
        Checkbox::new(SharedString::from(format!("need-agree-{id}")))
            .checked(agreed)
            .label(tx(cx, "I_AGREE"))
            .on_click(move |on: &bool, _, cx| {
                if let Some(p) = handle(cx) {
                    let (on, id) = (*on, id.clone());
                    p.update(cx, |p, cx| {
                        if on { p.agreed.insert(id) } else { p.agreed.remove(&id) };
                        cx.refresh_windows();
                    });
                }
            })
    });
    let go = id.clone();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_sm().text_color(muted).child(tx_with(cx, "NOT_MACHINE_SO_MUST_DOWNLOADED_USE", &[about.as_ref()])))
        .children(size.map(|s| div().text_sm().text_color(muted).child(format!("{}: {s} MB", tx(cx, "SIZE")))))
        .children(licences.iter().map(|(n, l)| div().text_sm().text_color(muted).child(if licences.len() > 1 { format!("{n}: {l}") } else { l.clone() })))
        .children(agree)
        .children(progress)
        .children(error.map(|e| div().text_sm().text_color(danger).child(e)))
        .child(
            div().flex().child(
                Button::new(SharedString::from(format!("need-get-{id}")))
                    .primary()
                    .small()
                    .label(tx(cx, if running { "DOWNLOADING" } else { "DOWNLOAD" }))
                    .disabled(running || (needs_license && !agreed))
                    .on_click(move |_, _, cx| {
                        if let Some(p) = handle(cx) {
                            let id = go.clone();
                            p.update(cx, |p, cx| p.download(id, cx));
                        }
                    }),
            ),
        )
        .into_any_element()
}

fn name(m: &Value, cx: &App) -> SharedString {
    from_server(cx, m["nameCode"].as_str(), None, m["name"].as_str().unwrap_or_default())
}

/// For `Shell::render`: what takes the place of this page (by its title code), `None` to draw the page itself.
pub(crate) fn page_gate(code: &str, cx: &mut App) -> Option<AnyElement> {
    let needs = needs_of(&kit::feature_id(code));
    if needs.iter().all(|n| n.optional) {
        return None; // a page without a required part never asks the server
    }
    let known = known(cx);
    match gate(&needs, &known) {
        Gate::Page => None,
        Gate::Wait => Some(div().into_any_element()),
        Gate::Missing(lack) => {
            let theme = cx.theme();
            let (line, muted, panel) = (theme.border, theme.muted_foreground, theme.secondary);
            let blocks: Vec<AnyElement> = lack
                .into_iter()
                .map(|m| div().flex().flex_col().gap_2().pt_3().border_t_1().border_color(line).child(div().font_weight(FontWeight::SEMIBOLD).child(name(m, cx))).child(offer(m, cx)).into_any_element())
                .collect();
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .max_w(px(640.))
                    .p_5()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(line)
                    .bg(panel)
                    .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(tx(cx, "NEED_PAGE_TITLE")))
                    .child(div().text_sm().text_color(muted).child(tx(cx, "NEED_PAGE_ABOUT")))
                    .children(blocks)
                    .into_any_element(),
            )
        }
    }
}

/// Is this part known to be missing? (`false` while asking or when the server cannot tell.)
pub(crate) fn missing(id: &str, cx: &mut App) -> bool {
    lacking(id, &known(cx)).is_some()
}

/// The small note beside the one option that uses a missing part (NeedGate.jsx `NeedNote`).
pub(crate) fn note(id: &str, cx: &mut App) -> Option<AnyElement> {
    let known = known(cx);
    let m = lacking(id, &known)?;
    let theme = cx.theme();
    let (line, warn) = (theme.border, theme.primary);
    Some(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(8.))
            .border_1()
            .border_color(line)
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).text_color(warn).child(tx_with(cx, "NEED_OPTION", &[name(m, cx).as_ref()])))
            .child(offer(m, cx))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(id: &str, optional: bool) -> Need {
        Need { id: id.into(), optional }
    }

    #[test]
    fn the_needs_come_from_the_web_tree() {
        assert_eq!(needs_of("comic"), [need("ocr", true), need("lama", true), need("manga", true)]);
        assert_eq!(needs_of("screen"), [need("ocr", true)], "the web made OCR optional: the page opens and offers it");
        assert_eq!(needs_of("video"), [need("gpu", true), need("xtts", true), need("vieneu", true), need("vieneu-rust", true), need("ocr", true), need("separate", true)]);
        assert!(needs_of("history").is_empty() && needs_of("no-such-leaf").is_empty());
        // every page the window has: its leaf parses, and names only parts the server knows (Modules.cs)
        for (code, _) in crate::pages::PAGES {
            for n in needs_of(&kit::feature_id(code)) {
                assert!(["gpu", "lama", "xtts", "vieneu", "vieneu-rust", "ocr", "manga", "separate"].contains(&n.id.as_str()), "{code}: {}", n.id);
            }
        }
    }

    fn item(id: &str, installed: bool, requires: &[&str], license: &str) -> ModuleItem {
        ModuleItem {
            id: id.into(), name: id.into(), about: String::new(), name_code: None, about_code: None, installed, license: license.into(),
            removable: true, disk: 0, requires: requires.iter().map(|r| r.to_string()).collect(), leftovers: Vec::new(), freed: 0,
        }
    }

    #[test]
    fn a_feature_shows_the_parts_the_server_lists() {
        let list = [item("ocr", true, &[], ""), item("lama", false, &[], "")];
        let shown = feature_parts(&[need("ocr", false), need("lama", true), need("nope", false)], &list);
        let ids: Vec<(&str, bool)> = shown.iter().map(|(m, opt)| (m.id.as_str(), *opt)).collect();
        assert_eq!(ids, [("ocr", false), ("lama", true)], "an unknown part shows nothing; the order is the feature's");
        assert!(feature_parts(&[], &list).is_empty());
        assert!(feature_parts(&[need("ocr", false)], &[]).is_empty(), "no list yet: no line");
    }

    #[test]
    fn every_licence_that_applies_is_listed_once() {
        let list = [item("xtts", false, &["torch"], "Coqui"), item("torch", false, &["cuda"], "BSD"), item("cuda", true, &[], "NVIDIA"), item("free", false, &[], "")];
        let ids = |id: &str| licensed(id, &list).iter().map(|m| m.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("xtts"), ["torch", "xtts"], "required part first; the installed cuda asks nothing");
        assert!(ids("free").is_empty(), "no licence: no box");
        let cyc = [item("p", false, &["q"], "LP"), item("q", false, &["p"], "LQ")];
        assert_eq!(licensed("p", &cyc).len(), 2, "a loop lists each once and ends");
    }

    #[test]
    fn the_request_body_is_the_one_of_the_parts_card() {
        assert_eq!(install_module_body("xtts", true), json!({ "id": "xtts", "agree": true }));
        assert_eq!(install_module_body("ocr", false), json!({ "id": "ocr", "agree": false }));
    }

    #[test]
    fn a_leaf_without_needs_does_not_borrow_the_next_ones() {
        let src = "{ id: 'a', name: 'A' },\n{ id: 'b', needs: ['ocr'] },";
        assert!(needs_in(src, "a").is_empty());
        assert_eq!(needs_in(src, "b"), [need("ocr", false)]);
    }

    #[test]
    fn only_a_missing_required_part_takes_the_page() {
        let list = Known::List(vec![json!({ "id": "ocr", "installed": false }), json!({ "id": "lama", "installed": false }), json!({ "id": "gpu", "installed": true })]);
        let comic = [need("ocr", false), need("lama", true)];
        let Gate::Missing(lack) = gate(&comic, &list) else { panic!() };
        assert_eq!(lack.len(), 1, "the optional lama does not block");
        assert_eq!(lack[0]["id"], "ocr");
        assert_eq!(gate(&[need("lama", true)], &list), Gate::Page, "only optional parts: the page, with a note");
        assert_eq!(gate(&[need("gpu", false)], &list), Gate::Page, "installed");
        assert_eq!(gate(&comic, &Known::Asking), Gate::Wait, "nothing drawn while asking");
        assert_eq!(gate(&comic, &Known::Unknown), Gate::Page, "a server that cannot tell blocks nothing");
        assert_eq!(gate(&[], &Known::Asking), Gate::Page);
        assert_eq!(gate(&[need("nope", false)], &list), Gate::Page, "a part the server does not list blocks nothing");
        assert!(lacking("lama", &list).is_some() && lacking("gpu", &list).is_none() && lacking("lama", &Known::Asking).is_none());
    }

    #[test]
    fn only_a_server_still_setting_up_is_asked_again() {
        let list = br#"[{"id":"ocr","installed":false},{"id":"youtube","installed":true}]"#.to_vec();
        let (known, again) = read_list(Ok(list));
        assert!(!again && gate(&[need("ocr", false)], &known) != Gate::Page, "a part no page names (youtube) changes nothing");
        assert_eq!(read_list(Err(Some(503))), (Known::Unknown, true));
        assert_eq!(read_list(Err(Some(404))), (Known::Unknown, false), "the plain Python server has no such route");
        assert_eq!(read_list(Err(None)), (Known::Unknown, false));
        assert_eq!(read_list(Ok(b"{}".to_vec())), (Known::Unknown, false));
    }
}
