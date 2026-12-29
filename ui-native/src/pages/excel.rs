//! Excel (.xlsx) export, template and import of one list (ledger | products | posts | channels), the bar of
//! frontend/src/components/ExcelBar.jsx over `/api/excel/{list}`. Refused rows are listed with their Excel row
//! number; the good ones are kept.
use std::path::PathBuf;

use gpui::{div, prelude::*, App, Context, Entity, PathPromptOptions, Window};
use gpui_component::{button::Button, ActiveTheme, Disableable as _};
use serde_json::Value;

use crate::kit::{self, from_server, request, tx, tx_with, Method};

const SHOWN: usize = 20; // refused rows listed; the rest are counted

/// The address of the whole list (`template` false) or of the template with sample rows, headers in `lang`.
fn sheet_url(list: &str, template: bool, lang: &str) -> String {
    format!("/api/excel/{list}{}?lang={}", if template { "/template" } else { "" }, kit::encode(lang))
}

/// The name the server gave the file (`attachment; filename=ledger.xlsx; …`), only its last part, else `fallback`.
fn file_name(disposition: &str, fallback: &str) -> String {
    let name = disposition.split(';').map(str::trim).find_map(|p| p.strip_prefix("filename=")).unwrap_or("").trim_matches('"');
    let name = name.rsplit(['/', '\\']).next().unwrap_or("");
    if name.is_empty() { fallback.to_string() } else { name.to_string() }
}

/// The import answer `{ added, skipped, refused: [{ row, code, text, args }] }`.
fn outcome(answer: &Value) -> (u64, u64, Vec<Value>) {
    let n = |k: &str| answer[k].as_u64().unwrap_or(0);
    (n("added"), n("skipped"), answer["refused"].as_array().cloned().unwrap_or_default())
}

/// The import answer's `notice: {text, code, args}`, when there is one to say.
fn notice(answer: &Value) -> Option<&Value> {
    answer.get("notice").filter(|n| n["code"].as_str().is_some_and(|c| !c.is_empty()) || n["text"].as_str().is_some_and(|t| !t.is_empty()))
}

/// One line per refused row (the first `SHOWN`), then one for the rest. `say` fills a code, `why` translates a row's reason.
fn refused_lines(refused: &[Value], say: impl Fn(&str, &[&str]) -> String, why: impl Fn(&Value) -> String) -> Vec<String> {
    let mut lines: Vec<String> = refused.iter().take(SHOWN).map(|r| say("EXCEL_REFUSED_ROW", &[&r["row"].to_string(), &why(r)])).collect();
    if refused.len() > SHOWN {
        lines.push(say("EXCEL_REFUSED_MORE", &[&(refused.len() - SHOWN).to_string()]));
    }
    lines
}

pub struct ExcelBar {
    list: &'static str,
    busy: bool,
    msg: Option<(bool, String)>,
    refused: Vec<Value>,
    on_done: Box<dyn Fn(&mut App)>,
}

/// The bar of one list; `on_done` reloads the page's list after an import.
pub fn bar(list: &'static str, on_done: impl Fn(&mut App) + 'static, cx: &mut App) -> Entity<ExcelBar> {
    cx.new(|_| ExcelBar { list, busy: false, msg: None, refused: Vec::new(), on_done: Box::new(on_done) })
}

impl ExcelBar {
    fn start(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.msg = None;
        self.refused.clear();
        true
    }

    /// Fetches the sheet, then asks where to save it (the name the server gave), then writes it.
    fn save(&mut self, template: bool, cx: &mut Context<Self>) {
        if !self.start() {
            return;
        }
        let fallback = format!("{}{}.xlsx", self.list, if template { "-mau" } else { "" });
        kit::request_file(cx, sheet_url(self.list, template, kit::language(cx)), move |bar, answer, cx| {
            let (bytes, disposition) = match answer {
                Ok(got) => got,
                Err(e) => {
                    bar.busy = false;
                    bar.msg = Some((false, e));
                    return;
                }
            };
            let dir = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads")).filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir);
            let prompt = cx.prompt_for_new_path(&dir, Some(&file_name(&disposition, &fallback)));
            cx.spawn(async move |this, cx| {
                let written = match prompt.await {
                    Ok(Ok(Some(path))) => cx.background_spawn(async move { std::fs::write(&path, bytes).map(|_| Some(path)).map_err(|e| e.to_string()) }).await,
                    Ok(Err(e)) => Err(e.to_string()),
                    _ => Ok(None), // cancelled
                };
                this.update(cx, |bar, cx| {
                    bar.busy = false;
                    bar.msg = written.map_or_else(|e| Some((false, e)), |saved| saved.map(|p| (true, p.display().to_string())));
                    cx.notify();
                })
                .ok();
            })
            .detach();
        });
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update(cx, |bar, cx| bar.upload(path, cx)).ok();
        })
        .detach();
    }

    fn upload(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.start() {
            return;
        }
        let body = Method::Multipart(Vec::new(), vec![("file".into(), path)]);
        request(cx, body, format!("/api/excel/{}", self.list), |bar, answer, cx| {
            bar.busy = false;
            match answer {
                Ok(v) => {
                    let (added, skipped, refused) = outcome(&v);
                    let mut text = tx_with(cx, "EXCEL_IMPORTED", &[&added.to_string(), &skipped.to_string(), &refused.len().to_string()]).to_string();
                    // e.g. "posts scheduled: keep the app open" (ExcelBar.jsx:40)
                    if let Some(n) = notice(&v) {
                        text.push('\n');
                        text.push_str(&from_server(cx, n["code"].as_str(), n["args"].as_array().map(Vec::as_slice), n["text"].as_str().unwrap_or_default()));
                    }
                    bar.msg = Some((refused.is_empty(), text));
                    bar.refused = refused;
                    (bar.on_done)(cx);
                }
                Err(e) => bar.msg = Some((false, e)),
            }
        });
    }
}

impl Render for ExcelBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, danger, accent) = (theme.muted_foreground, theme.danger, theme.primary);
        let lines = refused_lines(
            &self.refused,
            |code, args| tx_with(cx, code, args).to_string(),
            |r| from_server(cx, r["code"].as_str(), r["args"].as_array().map(Vec::as_slice), r["text"].as_str().unwrap_or_default()).to_string(),
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Button::new("xl-export").label(tx(cx, "EXCEL_EXPORT")).disabled(self.busy).on_click(cx.listener(|bar, _, _, cx| bar.save(false, cx))))
                    .child(Button::new("xl-template").label(tx(cx, "EXCEL_TEMPLATE")).disabled(self.busy).on_click(cx.listener(|bar, _, _, cx| bar.save(true, cx))))
                    .child(Button::new("xl-import").label(tx(cx, "EXCEL_IMPORT")).disabled(self.busy).on_click(cx.listener(|bar, _, _, cx| bar.import(cx)))),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "EXCEL_TEMPLATE_HINT")))
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().text_color(if ok { accent } else { danger }).child(m)))
            .children(lines.into_iter().map(|l| div().text_xs().text_color(danger).child(l)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_import_notice_is_said_only_when_it_has_words() {
        let with = json!({"added": 2, "notice": {"code": "EXCEL_POSTS_SCHEDULED", "args": [2], "text": "x"}});
        assert_eq!(notice(&with).unwrap()["code"], "EXCEL_POSTS_SCHEDULED");
        assert!(notice(&json!({"added": 1})).is_none());
        assert!(notice(&json!({"notice": {"code": "", "text": ""}})).is_none());
        assert!(notice(&json!({"notice": {"text": "Đã nhập"}})).is_some());
    }

    #[test]
    fn addresses_of_the_list_and_its_template() {
        assert_eq!(sheet_url("ledger", false, "vi"), "/api/excel/ledger?lang=vi");
        assert_eq!(sheet_url("posts", true, "zh"), "/api/excel/posts/template?lang=zh");
    }

    #[test]
    fn the_file_name_comes_from_the_header_without_folders() {
        assert_eq!(file_name("attachment; filename=ledger.xlsx; filename*=UTF-8''ledger.xlsx", "x.xlsx"), "ledger.xlsx");
        assert_eq!(file_name("attachment; filename=\"products-mau.xlsx\"", "x.xlsx"), "products-mau.xlsx");
        assert_eq!(file_name("attachment; filename=..\\..\\evil.xlsx", "x.xlsx"), "evil.xlsx");
        assert_eq!(file_name("", "posts.xlsx"), "posts.xlsx");
    }

    #[test]
    fn the_answer_gives_counts_and_refused_rows_capped() {
        let refused: Vec<Value> = (2..25).map(|row| json!({"row": row, "code": "EXCEL_BAD_NUMBER", "text": "Số không hợp lệ: x", "args": ["x"]})).collect();
        let (added, skipped, list) = outcome(&json!({"added": 3, "skipped": 1, "refused": refused}));
        assert_eq!((added, skipped, list.len()), (3, 1, 23));
        let say = |code: &str, args: &[&str]| format!("{code}({})", args.join(","));
        let lines = refused_lines(&list, say, |r| r["args"][0].as_str().unwrap().to_string());
        assert_eq!(lines.len(), SHOWN + 1);
        assert_eq!(lines[0], "EXCEL_REFUSED_ROW(2,x)");
        assert_eq!(lines[SHOWN], "EXCEL_REFUSED_MORE(3)");
        assert_eq!(outcome(&json!({})), (0, 0, vec![]));
    }
}
