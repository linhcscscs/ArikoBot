//! The job history: what runs, what finished, cancel / delete, and the finished files.
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, AnyView, App, Context, PromptLevel, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    ActiveTheme,
};
use serde_json::Value;

use crate::kit::{self, encode, file_label, from_server, request, text, tx, Method};

struct History {
    jobs: Vec<Value>,
    poll_active: bool,
    /// When the page was last drawn: a page the menu has left is not drawn, and then its timer stops.
    seen: Option<Instant>,
    load_error: Option<String>,
    action_error: Option<String>,
}

const HIDDEN: Duration = Duration::from_secs(7);

pub fn new(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_: &mut Context<History>| History {
        jobs: Vec::new(),
        poll_active: false,
        seen: None,
        load_error: None,
        action_error: None,
    })
    .into()
}

impl History {
    fn start_polling(&mut self, cx: &mut Context<Self>) {
        if self.poll_active {
            return;
        }
        self.poll_active = true;
        self.load(cx);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.poll_active = false;
                    return false;
                }
                kit::poll(cx, "/api/jobs", Self::loaded);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/jobs", Self::loaded);
    }

    fn loaded(&mut self, answer: Result<Value, String>, _: &mut Context<Self>) {
        match answer {
            Ok(list) => {
                self.jobs = list.as_array().cloned().unwrap_or_default();
                self.load_error = None;
            }
            Err(e) => self.load_error = Some(e),
        }
    }

    /// Cancels a waiting or running job; deletes a finished one after asking.
    fn remove(&mut self, id: String, live: bool, window: &mut Window, cx: &mut Context<Self>) {
        let answer = (!live).then(|| {
            let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
            window.prompt(PromptLevel::Warning, &tx(cx, "DELETE_JOB_FILES"), None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx)
        });
        cx.spawn(async move |this, cx| {
            if let Some(answer) = answer {
                if answer.await != Ok(0) {
                    return;
                }
            }
            this.update(cx, |page, cx| {
                page.action_error = None;
                // a cancel only cancels: a job that ended meanwhile is never deleted without the question
                let path = if live { kit::cancel_path(&id) } else { format!("/api/jobs/{}", encode(&id)) };
                request(cx, Method::Delete, path, |page, answer, cx| {
                    page.action_error = answer.err();
                    page.load(cx);
                })
            })
            .ok();
        })
        .detach();
    }

    fn row(&self, job: &Value, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = text(job, "id").to_string();
        let status = text(job, "status");
        let live = status == "queued" || status == "running";
        let codes = |kind: &str| (job[format!("{kind}Code")].as_str(), job[format!("{kind}Args")].as_array().map(Vec::as_slice));
        let shown = match job["error"].as_str().filter(|s| !s.is_empty()) {
            Some(e) => SharedString::from(from_server(cx, codes("error").0, codes("error").1, e).chars().take(120).collect::<String>()),
            None => {
                let state = match status.as_ref() {
                    "queued" => tx(cx, "WAITING"),
                    "running" => tx(cx, "RUNNING"),
                    "done" => tx(cx, "DONE_2"),
                    "error" => tx(cx, "ERROR_2"),
                    _ => status.clone(),
                };
                if live {
                    let step = from_server(cx, codes("step").0, codes("step").1, &text(job, "step"));
                    let percent = job["percent"].as_f64().map(|p| p.round() as u64).unwrap_or(0);
                    if !step.is_empty() && percent > 0 {
                        format!("{state} · {step} ({percent}%)").into()
                    } else if !step.is_empty() {
                        format!("{state} · {step}").into()
                    } else {
                        state
                    }
                } else {
                    state
                }
            }
        };
        let stem = text(job, "stem");
        let base = if stem.is_empty() { SharedString::from(id.clone()) } else { stem };
        let tgt = text(job, "tgt");
        let source: SharedString = if tgt.is_empty() { base } else { format!("{base} → {tgt}").into() };
        let files = job["files"].as_object().into_iter().flatten().filter_map(|(kind, name)| {
            let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&id), encode(name.as_str()?)));
            Some(
                Button::new(SharedString::from(format!("{id}-{kind}")))
                    .link()
                    .label(file_label(cx, kind))
                    .on_click(move |_, _, cx| cx.open_url(&link)),
            )
        });
        let line = cx.theme().border;
        let act = id.clone();
        div().flex().gap_3().py_1().border_b_1().border_color(line)
            .child(div().w_40().child(text(job, "created").chars().take(19).collect::<String>().replace('T', " ")))
            .child(div().flex_1().child(source))
            .child(div().flex_1().child(shown))
            .child(div().flex_1().flex().flex_wrap().gap_2().children(files))
            .child(Button::new(SharedString::from(format!("{id}-act"))).label(tx(cx, if live { "CANCEL" } else { "DELETE" }))
                .on_click(cx.listener(move |page, _, window, cx| page.remove(act.clone(), live, window, cx))))
    }
}

impl Render for History {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        if !self.poll_active {
            self.start_polling(cx);
        }
        let (muted, danger) = (cx.theme().muted_foreground, cx.theme().danger);
        let rows: Vec<_> = self.jobs.iter().map(|j| self.row(j, cx)).collect();
        div().flex().flex_col()
            .children(self.action_error.clone().map(|e| div().text_color(danger).child(e)))
            .children(self.load_error.clone().map(|e| div().text_color(danger).child(e)))
            .when(rows.is_empty(), |d| d.child(div().text_color(muted).child(tx(cx, "NO_JOBS_YET"))))
            .children(rows)
    }
}
