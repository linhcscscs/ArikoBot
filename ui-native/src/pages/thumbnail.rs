//! Cover picture page (mirroring frontend/src/modules/translate/ThumbnailPage.jsx), reduced: the web page
//! draws the cover on a browser canvas (frame grab from the video, text blocks, logo, drag to place; the
//! drawing rules are in frontend/src/lib/thumbnail.js) and the native window has neither the canvas nor a
//! video decoder for it. Here: choose a finished job, see the cover saved for it
//! (`GET /api/jobs/{id}/thumbnail`), open the saved file, and a button opening the web page to make or
//! change it. A video file of this machine without a job is also left to the web page.
use std::sync::Arc;

use gpui::{div, img, prelude::*, px, AnyElement, AnyView, App, Context, Image, ImageFormat, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    ActiveTheme,
};
use serde_json::Value;

use crate::kit::{self, encode, request, request_bytes, tx, Method};

// ----------------------------------------------------------------- pure helpers

#[derive(Clone, Debug, PartialEq)]
struct DoneJob {
    id: String,
    label: String,
    /// the saved cover's file name in the job's files, when there is one
    cover: Option<String>,
}

/// `jobs.filter(j => j.status === 'done' && j.files?.video)`, labelled `j.stem || j.id`.
fn done_jobs(list: &Value) -> Vec<DoneJob> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|j| j["status"] == "done" && j["files"]["video"].as_str().is_some_and(|v| !v.is_empty()))
        .filter_map(|j| {
            let id = j["id"].as_str().filter(|s| !s.is_empty())?.to_string();
            let stem = j["stem"].as_str().unwrap_or_default();
            Some(DoneJob {
                label: if stem.is_empty() { id.clone() } else { stem.to_string() },
                cover: j["files"]["thumbnail"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
                id,
            })
        })
        .collect()
}

/// The job kept when the list comes again: the chosen one while it is still listed, else the newest.
fn keep_pick(jobs: &[DoneJob], want: &str) -> String {
    if jobs.iter().any(|j| j.id == want) {
        want.to_string()
    } else {
        jobs.first().map(|j| j.id.clone()).unwrap_or_default()
    }
}

/// The server stores PNG or JPG only (ThumbnailsController); anything else is not drawn.
fn cover_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

// ----------------------------------------------------------------- page

struct ThumbnailPage {
    jobs: Vec<DoneJob>,
    pick: String,
    cover: Option<Arc<Image>>,
    /// the job the shown cover belongs to; answers for an older pick are dropped
    cover_for: String,
    error: Option<String>,
    visit: u64,
}

pub fn new(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_cx: &mut Context<ThumbnailPage>| ThumbnailPage { jobs: Vec::new(), pick: String::new(), cover: None, cover_for: String::new(), error: None, visit: 0 })
        .into()
}

impl ThumbnailPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/jobs", |page, answer, cx| match answer {
            Ok(list) => {
                page.jobs = done_jobs(&list);
                page.error = None;
                let pick = keep_pick(&page.jobs, &page.pick);
                page.choose(pick, cx);
            }
            Err(e) => page.error = Some(e),
        });
    }

    fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        self.pick = id.clone();
        self.cover = None;
        self.cover_for = id.clone();
        cx.notify();
        if id.is_empty() {
            return;
        }
        request_bytes(cx, format!("/api/jobs/{}/thumbnail", encode(&id)), move |page, answer, _| {
            if page.cover_for != id {
                return;
            }
            match answer {
                Ok(bytes) => page.cover = cover_format(&bytes).map(|f| Arc::new(Image::from_bytes(f, bytes))),
                Err((Some(404), _)) => page.cover = None, // no cover saved yet
                Err((_, e)) => page.error = Some(e),
            }
        });
    }
}

impl Render for ThumbnailPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if kit::shown_again(&mut self.visit, cx) {
            self.load(cx);
        }
        let theme = cx.theme();
        let (muted, danger, line, secondary, primary, chip_on) = (theme.muted_foreground, theme.danger, theme.border, theme.secondary, theme.primary, theme.muted);
        let chips: Vec<AnyElement> = self
            .jobs
            .iter()
            .map(|j| {
                let id = j.id.clone();
                let on = self.pick == id;
                div()
                    .id(SharedString::from(format!("th-job-{id}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if on { primary } else { line })
                    .cursor_pointer()
                    .text_sm()
                    .when(on, |d| d.bg(chip_on).text_color(primary))
                    .child(j.label.clone())
                    .on_click(cx.listener(move |page, _, _, cx| page.choose(id.clone(), cx)))
                    .into_any_element()
            })
            .collect();
        let saved = self.jobs.iter().find(|j| j.id == self.pick).and_then(|j| {
            let name = j.cover.clone()?;
            Some(kit::url(&format!("/api/jobs/{}/files/{}", encode(&j.id), encode(&name))))
        });
        let web = kit::url("/#thumbnail");
        div().flex().flex_col().gap_4().pb_6().child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_md()
                .bg(secondary)
                .border_1()
                .border_color(line)
                .child(div().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(tx(cx, "THUMB_PICTURE")))
                .child(div().text_xs().text_color(muted).child(tx(cx, "THUMB_PICK_JOB")))
                .when(chips.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "THUMB_NO_VIDEO"))))
                .child(div().flex().flex_wrap().gap_2().children(chips))
                // contain-fit in a 16:9 box: a vertical or square cover keeps its shape
                .children(self.cover.clone().map(|c| img(c).w(px(480.)).h(px(270.))))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Button::new("th-web").primary().label(tx(cx, "OPEN_ON_WEB_PAGE")).on_click(move |_, _, cx| cx.open_url(&web)))
                        .children(saved.map(|link| Button::new("th-saved").link().label(tx(cx, "THUMB_SAVED_LINK")).on_click(move |_, _, cx| cx.open_url(&link)))),
                )
                .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
                .child(div().text_xs().text_color(muted).child(tx(cx, "THUMB_ABOUT"))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_finished_jobs_with_a_video_are_offered() {
        let list = json!([
            {"id": "aaaaaaaaaaaa", "status": "done", "stem": "phim", "files": {"video": "phim.mp4", "thumbnail": "thumbnail.png"}},
            {"id": "bbbbbbbbbbbb", "status": "done", "files": {"video": "b.mp4"}},
            {"id": "cccccccccccc", "status": "running", "files": {"video": "c.mp4"}},
            {"id": "dddddddddddd", "status": "done", "files": {"srt": "d.srt"}}
        ]);
        let jobs = done_jobs(&list);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0], DoneJob { id: "aaaaaaaaaaaa".into(), label: "phim".into(), cover: Some("thumbnail.png".into()) });
        assert_eq!(jobs[1].label, "bbbbbbbbbbbb", "no stem: the id");
        assert_eq!(jobs[1].cover, None);
        assert_eq!(done_jobs(&json!({"error": "x"})).len(), 0);
    }

    #[test]
    fn the_pick_survives_a_reload_or_falls_back_to_the_newest() {
        let jobs = done_jobs(&json!([{"id": "a", "status": "done", "files": {"video": "a.mp4"}}, {"id": "b", "status": "done", "files": {"video": "b.mp4"}}]));
        assert_eq!(keep_pick(&jobs, "b"), "b");
        assert_eq!(keep_pick(&jobs, "gone"), "a");
        assert_eq!(keep_pick(&jobs, ""), "a");
        assert_eq!(keep_pick(&[], "a"), "");
    }

    #[test]
    fn covers_are_png_or_jpeg_by_content() {
        assert_eq!(cover_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0]), Some(ImageFormat::Png));
        assert_eq!(cover_format(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(ImageFormat::Jpeg));
        assert_eq!(cover_format(b"GIF89a"), None);
        assert_eq!(cover_format(&[]), None);
    }
}
