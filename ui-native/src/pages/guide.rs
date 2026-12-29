//! Guide (mirroring frontend/src/modules/home/guide/GuidePage.jsx): the tasks on the left, the chosen task's numbered
//! steps on the right. Text only: the web's step pictures are left out. The tasks and their step codes are read from
//! the web's guide.js at build time, so a new task or step needs no edit here.
use gpui::{div, prelude::*, px, AnyView, App, Context, FontWeight, SharedString, Window};
use gpui_component::ActiveTheme;

use crate::kit::tx;

const GUIDE_JS: &str = include_str!("../../../frontend/src/modules/home/guide/guide.js");

/// (title code, intro code, step codes) of each task, in the order of guide.js.
fn tasks(src: &str) -> Vec<(String, String, Vec<String>)> {
    let quoted = |s: &str| s.split('\'').nth(1).unwrap_or("").to_string();
    src.split("{ id: ")
        .skip(1)
        .filter_map(|part| {
            let title = quoted(&part[part.find("title:")?..]);
            let intro = quoted(&part[part.find("intro:")?..]);
            let steps = part[part.find("steps:")?..].split("['").skip(1).map(|s| s.split('\'').next().unwrap_or("").to_string()).collect();
            Some((title, intro, steps))
        })
        .collect()
}

struct GuidePage {
    tasks: Vec<(String, String, Vec<String>)>,
    pick: usize,
}

pub fn new(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_: &mut Context<GuidePage>| GuidePage { tasks: tasks(GUIDE_JS), pick: 0 }).into()
}

impl Render for GuidePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (line, muted, accent, sel) = (theme.border, theme.muted_foreground, theme.primary, theme.muted);
        let list: Vec<_> = self
            .tasks
            .iter()
            .enumerate()
            .map(|(i, (title, _, _))| {
                let on = i == self.pick;
                div()
                    .id(SharedString::from(format!("gd-{i}")))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .hover(|d| d.bg(sel))
                    .when(on, |d| d.bg(sel).text_color(accent).font_weight(FontWeight::SEMIBOLD))
                    .child(tx(cx, title))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.pick = i;
                        cx.notify();
                    }))
            })
            .collect();
        let body = self.tasks.get(self.pick).map(|(title, intro, steps)| {
            let steps: Vec<_> = steps
                .iter()
                .enumerate()
                .map(|(i, code)| div().flex().min_w_0().gap_2().child(div().w(px(22.)).flex_none().text_color(accent).font_weight(FontWeight::SEMIBOLD).child(format!("{}.", i + 1))).child(div().flex_1().min_w_0().child(tx(cx, code))))
                .collect();
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(tx(cx, title)))
                .child(div().text_sm().text_color(muted).child(tx(cx, intro)))
                .children(steps)
        });
        div()
            .flex()
            .gap_6()
            .pb_6()
            .child(div().w(px(220.)).flex_none().flex().flex_col().gap_1().pr_3().border_r_1().border_color(line).child(div().text_xs().text_color(muted).pb_1().child(tx(cx, "GD_TASKS"))).children(list))
            .children(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tasks_and_steps_come_from_guide_js() {
        let all = tasks(GUIDE_JS);
        assert!(all.len() >= 5, "guide.js has its tasks");
        let (title, intro, steps) = &all[0];
        assert_eq!((title.as_str(), intro.as_str()), ("GD_VIDEO", "GD_VIDEO_INTRO"));
        assert_eq!(steps.first().map(String::as_str), Some("GD_VIDEO_1"));
        assert!(all.iter().all(|t| !t.2.is_empty() && t.2.iter().all(|s| s.starts_with(&t.0))), "each step code belongs to its task");
    }
}
