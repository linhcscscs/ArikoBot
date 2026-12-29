//! Skill store page (mirroring frontend/src/modules/ai/MarketPage.jsx): the vendors' own public GitHub
//! repositories only — no server proxy exists, so the calls go straight to `api.github.com` (git trees,
//! recursive) and `raw.githubusercontent.com` (the selected `SKILL.md`). Anonymous quota is about 60
//! requests/hour; a refused call shows GitHub's own answer or the rate-limit note. Saving a skill appends
//! it to `mine` in the `vt-skills` preference — the web hands it to the Skill AI draft form instead, which
//! this window has no way to prefill (docs/specs/gpui-13.md §2, §4).
use std::collections::HashMap;

use gpui::{div, prelude::*, px, AnyView, App, Context, Entity, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    ActiveTheme, Disableable as _, Sizable as _,
};
use serde_json::{json, Value};

use crate::kit::{encode, request, request_bytes, tx, tx_with, Method};
use crate::pages::skills::skill_json;
use crate::pages::source::{clean_skills, now_id, ROLE_ORDER, SKILL_MAX};

/// The same five sources as `SOURCES` in MarketPage.jsx.
pub(crate) const SOURCES: [(&str, &str); 5] = [
    ("anthropics/skills", "Anthropic"),
    ("openai/skills", "OpenAI"),
    ("google-gemini/gemini-skills", "Google Gemini"),
    ("microsoft/skills", "Microsoft"),
    ("huggingface/skills", "Hugging Face"),
];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    path: String,
    size: u64,
    name: String,
}

#[derive(Clone, Debug)]
struct SkillView {
    name: String,
    description: String,
    text: String,
    link: String,
}

struct MarketPage {
    repo: String,
    q: String,
    q_in: Entity<InputState>,
    /// repo → loaded tree, the cache the web keeps too
    lists: HashMap<String, Vec<Item>>,
    loading: bool,
    saving: bool,
    role: String,
    view: Option<SkillView>,
    msg: Option<(bool, String)>,
    /// only the result of the last asked-for preview is shown (the web's `asked` token)
    asked: u64,
    _subs: Vec<Subscription>,
}

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let q_in = cx.new(|cx| InputState::new(window, cx).placeholder("writing, brand, seo…"));
        let subs = vec![cx.subscribe(&q_in, |page: &mut MarketPage, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                page.q = input.read(cx).value().to_string();
                cx.notify();
            }
        })];
        MarketPage {
            repo: SOURCES[0].0.into(),
            q: String::new(),
            q_in,
            lists: HashMap::new(),
            loading: false,
            saving: false,
            role: "subtitle".into(),
            view: None,
            msg: None,
            asked: 0,
            _subs: subs,
        }
    })
    .into()
}

// ----------------------------------------------------------------- pure helpers

pub(crate) fn tree_url(repo: &str) -> String {
    format!("https://api.github.com/repos/{repo}/git/trees/HEAD?recursive=1")
}

/// `HEAD` is a symbolic ref — GitHub resolves it to the default branch, as the web relies on.
pub(crate) fn raw_url(repo: &str, path: &str) -> String {
    format!("https://raw.githubusercontent.com/{}/HEAD/{}", repo, path.split('/').map(encode).collect::<Vec<_>>().join("/"))
}

pub(crate) fn tree_link(repo: &str, path: &str) -> String {
    let segs: Vec<&str> = path.split('/').collect();
    let folder = &segs[..segs.len().saturating_sub(1)];
    format!("https://github.com/{}/tree/HEAD/{}", repo, folder.iter().map(|s| encode(s)).collect::<Vec<_>>().join("/"))
}

/// `/(^|\/)SKILL\.md$/` from the web page.
pub(crate) fn is_skill(path: &str) -> bool {
    path == "SKILL.md" || path.ends_with("/SKILL.md")
}

/// The folder above the file: `path.split('/').slice(-2)[0]`.
pub(crate) fn dir_name(path: &str) -> String {
    let segs: Vec<&str> = path.split('/').collect();
    if segs.len() >= 2 { segs[segs.len() - 2].to_string() } else { path.to_string() }
}

/// The tree answer filtered to `SKILL.md` blobs, named by their folder and sorted by that name.
pub(crate) fn parse_tree(val: &Value) -> Vec<Item> {
    let mut items: Vec<Item> = val["tree"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["type"].as_str() == Some("blob") && x["path"].as_str().is_some_and(|p| is_skill(p)))
        .map(|x| {
            let path = x["path"].as_str().unwrap_or_default().to_string();
            Item { size: x["size"].as_u64().unwrap_or(0), name: dir_name(&path), path }
        })
        .collect();
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.path.cmp(&b.path)));
    items
}

/// The card's list: the web only filters the loaded paths as plain text — no GitHub search call.
pub(crate) fn filter_items<'a>(items: &'a [Item], q: &str) -> Vec<&'a Item> {
    let needle = q.trim().to_lowercase();
    items.iter().filter(|i| i.path.to_lowercase().contains(&needle)).collect()
}

/// The opening `---\n…\n---` block: its inner text and what follows it.
fn front_block(full: &str) -> Option<(&str, &str)> {
    let rest = full.strip_prefix("---\n")?;
    let idx = rest.find("\n---")?;
    let tail = &rest[idx + "\n---".len()..];
    Some((&rest[..idx], tail.strip_prefix('\n').unwrap_or(tail)))
}

/// `parseSkill`'s field reader: `key:` at a line start, continuation lines indented, the `>|`/`>-`
/// marker dropped, whitespace folded to one space, surrounding quotes dropped.
fn fold_field(front: &str, key: &str) -> String {
    let prefix = format!("{key}:");
    let mut value = String::new();
    let mut capturing = false;
    for line in front.lines() {
        if !capturing {
            if let Some(rest) = line.strip_prefix(&prefix) {
                value = rest.chars().skip_while(|c| *c == ' ' || *c == '\t').collect();
                capturing = true;
            }
        } else if line.starts_with(' ') || line.starts_with('\t') {
            value.push('\n');
            value.push_str(line);
        } else {
            break;
        }
    }
    if !capturing {
        return String::new();
    }
    if let Some(t) = value.strip_prefix(['>', '|']) {
        value = t.strip_prefix('-').map(str::to_string).unwrap_or(t.to_string());
    }
    let folded = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = folded.as_str();
    if let Some(t) = out.strip_prefix(['"', '\'']) {
        out = t;
    }
    if let Some(t) = out.strip_suffix(['"', '\'']) {
        out = t;
    }
    out.to_string()
}

/// `parseSkill` from MarketPage.jsx: name (or the folder fallback), description, and the text after the
/// front matter, from a raw `SKILL.md`.
pub(crate) fn parse_frontmatter(source: &str, fallback: &str) -> (String, String, String) {
    let full = source.replace('\r', "");
    let (name, description, rest) = match front_block(&full) {
        Some((front, tail)) => (fold_field(front, "name"), fold_field(front, "description"), tail.to_string()),
        None => (String::new(), String::new(), full.clone()),
    };
    let name = if name.is_empty() { fallback.to_string() } else { name };
    (name, description, rest.trim().to_string())
}

/// A GitHub answer that came back an error: the web names the rate limit for 403/429, otherwise the status.
fn gh_error(code: Option<u16>, raw: String, cx: &App) -> String {
    match code {
        Some(403) | Some(429) => tx(cx, "GITHUB_RATE_LIMITS_REQUESTS_60_PER").to_string(),
        Some(c) => format!("{} {c}", tx(cx, "GITHUB_RETURNED")),
        None => raw,
    }
}

// ----------------------------------------------------------------- server calls

impl MarketPage {
    fn show_list(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.lists.contains_key(&self.repo) {
            return; // cached between sources, as the web's `lists` map
        }
        self.loading = true;
        self.msg = None;
        let repo = self.repo.clone();
        request_bytes(cx, tree_url(&repo), move |page, answer, cx| {
            page.loading = false;
            match answer {
                Ok(bytes) => {
                    let val: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                    page.lists.insert(repo.clone(), parse_tree(&val));
                }
                Err((code, e)) => {
                    if page.repo == repo {
                        page.msg = Some((false, gh_error(code, e, cx)));
                    }
                }
            }
            // the source was changed while this list loaded: that click was refused, so ask for its list now
            if page.repo != repo {
                page.show_list(cx);
            }
        });
    }

    fn change_repo(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.repo == name {
            return;
        }
        self.asked += 1; // answers for the source being left are dropped
        self.repo = name.to_string();
        self.view = None;
        self.msg = None;
        cx.notify();
        self.show_list(cx);
    }

    fn preview(&mut self, path: String, cx: &mut Context<Self>) {
        self.asked += 1;
        let token = self.asked;
        let repo = self.repo.clone();
        let fallback = dir_name(&path);
        self.msg = None;
        request_bytes(cx, raw_url(&repo, &path), move |page, answer, cx| {
            if page.asked != token {
                return;
            }
            match answer {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).to_string();
                    let (name, description, body) = parse_frontmatter(&text, &fallback);
                    page.view = Some(SkillView { name, description, text: body, link: tree_link(&repo, &path) });
                }
                Err((code, e)) => page.msg = Some((false, gh_error(code, e, cx))),
            }
        });
    }

    /// v1 of the web's "put into the skill editor": no way to hand a draft to another page exists yet, so the
    /// skill goes straight into `mine`, the same `clean_skills` cut, and the message tells you where to fix it.
    fn save_into_skills(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some(v) = self.view.clone() else { return };
        self.saving = true;
        self.msg = None;
        let draft = json!([{ "id": now_id(), "role": self.role.clone(), "name": v.name, "text": v.text }]);
        // re-read the preference first: this page never held it and the web tab may have changed it meanwhile
        request(cx, Method::Get, "/api/prefs", move |page, answer, cx| {
            let prefs = match answer {
                Ok(p) => p,
                Err(e) => {
                    page.saving = false;
                    page.msg = Some((false, e));
                    return;
                }
            };
            let raw = prefs["values"]["vt-skills"].as_str().unwrap_or("{}");
            let mut root: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
            if !root.is_object() {
                root = json!({});
            }
            let mut fresh = clean_skills(&draft);
            let Some(new) = fresh.pop() else {
                page.saving = false;
                page.msg = Some((false, tx(cx, "NO_VALID_SKILL").to_string()));
                return;
            };
            let mut mine = clean_skills(&root["mine"]);
            mine.retain(|s| s.id != new.id);
            mine.push(new);
            root["mine"] = Value::Array(mine.iter().map(skill_json).collect());
            request(cx, Method::Put(json!({ "values": { "vt-skills": root.to_string() } })), "/api/prefs", |page, answer, cx| {
                page.saving = false;
                page.msg = Some(match answer {
                    Ok(_) => (true, tx(cx, "SAVED").to_string()),
                    Err(e) => (false, e),
                });
            });
        });
    }
}

// ----------------------------------------------------------------- render

impl MarketPage {
    fn card(&self, title: Option<SharedString>, cx: &App) -> gpui::Div {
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

    fn source_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, accent, danger) = (theme.muted_foreground, theme.primary, theme.danger);
        let chips: Vec<_> = SOURCES
            .iter()
            .map(|(repo, name)| {
                let label: SharedString = format!("{name} (github.com/{repo})").into();
                let on = *repo == self.repo;
                let pick = *repo;
                Self::chip(SharedString::from(format!("mk-src-{pick}")), label, on, cx)
                    .on_click(cx.listener(move |page, _, _, cx| page.change_repo(pick, cx)))
            })
            .collect();
        self.card(Some(tx(cx, "OFFICIAL_SKILL_STORE")), cx)
            .child(div().text_xs().text_color(muted).child(tx(cx, "SOURCE")))
            .child(div().flex().flex_wrap().gap_2().children(chips))
            .child(div().text_xs().text_color(muted).child(tx(cx, "FILTER_BY_NAME")))
            .child(div().max_w(px(340.)).child(Input::new(&self.q_in).small().w_full()))
            .child(
                Button::new("mk-load")
                    .primary()
                    .label(tx(cx, "VIEW_LIST"))
                    .disabled(self.loading)
                    .on_click(cx.listener(|page, _, _, cx| page.show_list(cx))),
            )
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            .child(div().text_xs().text_color(muted).child(tx(cx, "ONLY_CONNECTS_PUBLIC_REPOSITORIES_RUN_BY")))
    }

    fn view_card(&self, v: &SkillView, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, line, accent) = (theme.muted_foreground, theme.border, theme.primary);
        let len = v.text.chars().count();
        let extra = if len > SKILL_MAX { format!(" {}", tx_with(cx, "LONGER_THAN_SHORTEN_BEFORE_SAVING", &[&SKILL_MAX.to_string()])) } else { String::new() };
        let chars_line = tx_with(cx, "CHARACTERS", &[&len.to_string(), &extra, &tx(cx, "VIEW_SOURCE_AND_LICENSE").to_string()]);
        let link = v.link.clone();
        let role_chips: Vec<_> = ROLE_ORDER
            .iter()
            .map(|(role, code)| {
                let on = self.role == *role;
                let pick = role.to_string();
                Self::chip(SharedString::from(format!("mk-role-{role}")), tx(cx, code), on, cx).on_click(cx.listener(move |page, _, _, cx| {
                    page.role = pick.clone();
                    cx.notify();
                }))
            })
            .collect();
        self.card(None, cx)
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(v.name.clone()))
            .when(!v.description.is_empty(), |d| d.child(div().text_xs().text_color(muted).child(v.description.clone())))
            .child(
                div()
                    .id("mk-text")
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .bg(theme.background)
                    .child(div().text_xs().child(v.text.clone())),
            )
            .child(
                div()
                    .id("mk-chars")
                    .cursor_pointer()
                    .text_xs()
                    .text_color(accent)
                    .child(chars_line)
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&link))),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "USED_FOR_POSITION")))
            .child(div().flex().flex_wrap().gap_2().children(role_chips))
            .child(
                Button::new("mk-use")
                    .primary()
                    .label(tx(cx, "PUT_INTO_THE_SKILL_EDITOR"))
                    .disabled(self.saving)
                    .on_click(cx.listener(|page, _, _, cx| page.save_into_skills(cx))),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "READ_OVER_SHORTEN_IF_NEEDED_THEN")))
    }

    fn list_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme();
        let (muted, line) = (theme.muted_foreground, theme.border);
        let body = match self.lists.get(&self.repo) {
            None => div().text_sm().text_color(muted).child(tx(cx, "CHOOSE_SOURCE_THEN_CLICK_VIEW_LIST")).into_any_element(),
            Some(items) => {
                let shown = filter_items(items, &self.q);
                if shown.is_empty() {
                    div().text_sm().text_color(muted).child(tx(cx, "NO_MATCHING_SKILL")).into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .children(shown.into_iter().map(|it| {
                            let (path, name) = (it.path.clone(), it.name.clone());
                            let kb = it.size.saturating_add(999) / 1000;
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .py_1()
                                .border_b_1()
                                .border_color(line)
                                .child(
                                    div().flex_1().min_w(px(220.)).flex().flex_wrap().items_center().gap_2().child(
                                        div().font_weight(gpui::FontWeight::SEMIBOLD).child(name),
                                    ).child(div().text_xs().text_color(muted).child(format!("{} · {kb} KB", it.path))),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("mk-view-{path}")))
                                        .label(tx(cx, "VIEW"))
                                        .on_click(cx.listener(move |page, _, _, cx| page.preview(path.clone(), cx))),
                                )
                                .into_any_element()
                        }))
                        .into_any_element()
                }
            }
        };
        self.card(Some(tx(cx, "LIST")), cx).child(body)
    }
}

impl Render for MarketPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.view.clone();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.source_card(cx))
            .when_some(view, |d, v| d.child(self.view_card(&v, cx)))
            .child(self.list_card(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn github_urls_encode_each_segment() {
        assert_eq!(tree_url("anthropics/skills"), "https://api.github.com/repos/anthropics/skills/git/trees/HEAD?recursive=1");
        assert_eq!(raw_url("a/b", "docs/My Skill/SKILL.md"), "https://raw.githubusercontent.com/a/b/HEAD/docs/My%20Skill/SKILL.md");
        assert_eq!(tree_link("a/b", "docs/My Skill/SKILL.md"), "https://github.com/a/b/tree/HEAD/docs/My%20Skill");
        assert_eq!(tree_link("a/b", "SKILL.md"), "https://github.com/a/b/tree/HEAD/");
        assert!(crate::kit::url(&tree_url("a/b")).starts_with("https://api.github.com/"), "absolute calls must not get the server prefix");
    }

    #[test]
    fn tree_is_filtered_to_skill_files_named_by_folder() {
        assert!(is_skill("SKILL.md") && is_skill("a/b/SKILL.md"));
        assert!(!is_skill("a/SKILL.mdx") && !is_skill("readme.md"));
        let val = json!({"tree": [
            {"type": "tree", "path": "writing/SKILL.md", "size": 1},
            {"type": "blob", "path": "writing/SKILL.md", "size": 2500},
            {"type": "blob", "path": "brand/SKILL.md", "size": 1001},
            {"type": "blob", "path": "notes.md", "size": 9},
            {"type": "blob", "path": "SKILL.md", "size": 50}
        ]});
        let items = parse_tree(&val);
        assert_eq!(items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["brand", "SKILL.md", "writing"]);
        assert_eq!(items[1].path, "SKILL.md");
        assert_eq!(dir_name("a/b/SKILL.md"), "b");
        assert_eq!(dir_name("SKILL.md"), "SKILL.md");
        // the card's filter: substring of the path, case-insensitive, blank keeps all
        assert_eq!(filter_items(&items, "WRIT").iter().map(|i| i.path.as_str()).collect::<Vec<_>>(), vec!["writing/SKILL.md"]);
        assert_eq!(filter_items(&items, "  ").len(), 3);
        assert_eq!(filter_items(&items, "nope").len(), 0);
    }

    #[test]
    fn frontmatter_matches_the_web_parser() {
        let src = "---\r\nname: Writing\ndescription: >-\r\n  One long\r\n  folded line\r\nlicense: MIT\r\n---\r\nBody  here\r\n";
        let (name, desc, text) = parse_frontmatter(src, "folder");
        assert_eq!(name, "Writing");
        assert_eq!(desc, "One long folded line");
        assert_eq!(text, "Body  here");
        // quoted values and the `|` marker; a continuation line must be indented, a bare `|` folds to empty
        let src = "---\nname: \"Q\"\ndescription: |\n  pipe  me\n---\ntext";
        let (name, desc, text) = parse_frontmatter(src, "folder");
        assert_eq!(name, "Q");
        assert_eq!(desc, "pipe me");
        assert_eq!(text, "text");
        let (desc, _) = (fold_field("description: |", "description"), fold_field("description:\nbar", "description"));
        assert_eq!(desc, "");
        let (name, desc, text) = parse_frontmatter("just text\nhere", "folder");
        assert_eq!((name.as_str(), desc.as_str(), text.as_str()), ("folder", "", "just text\nhere"));
    }

    #[test]
    fn a_view_skill_cleans_like_the_web_form() {
        // what `save_into_skills` builds: id base36 + u-, text cut to the maximum, role kept
        let long = "x".repeat(9000);
        let draft = json!([{ "id": now_id(), "role": "crawl", "name": "Brand voice", "text": long }]);
        let saved = clean_skills(&draft);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].text.chars().count(), SKILL_MAX);
        assert_eq!(saved[0].role, "crawl");
        assert!(saved[0].id.starts_with("u-"));
    }
}
