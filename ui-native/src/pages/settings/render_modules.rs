//! Render: module job panel, leftovers, unused question, modules card.
use super::*;

impl SettingsPage {
    pub(super) fn module_job_panel(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        let (line, accent, muted, danger) = (theme.border, theme.primary, theme.muted_foreground, theme.danger);

        if let Some(err) = self.module_job_error.clone() {
            return Some(div().p_2().rounded_md().border_1().border_color(line).text_sm().text_color(danger).child(err));
        }
        if self.module_sending {
            return Some(div().p_2().rounded_md().border_1().border_color(line).text_sm().text_color(muted).child(tx(cx, "SENDING")));
        }
        let job = self.module_job.as_ref()?;
        let id = text(job, "id").to_string();
        let status = text(job, "status");
        if status == "done" {
            let mut msg = tx(cx, if self.module_removing { "DELETED" } else { "INSTALLED_READY_USE_NEXT_RUN" }).to_string();
            if let Some(f) = freed_shown(self.module_freed, self.module_removing) {
                msg = format!("{msg} {}", tx_with(cx, "SY_FREED_MB", &[&f.to_string()]));
            }
            return Some(div().p_2().rounded_md().border_1().border_color(line).text_sm().text_color(accent).child(msg));
        }
        let live = status == "queued" || status == "running";
        let state_text = match status.as_ref() {
            "queued" => tx(cx, "WAITING"),
            "running" => tx(cx, "RUNNING"),
            "error" => tx(cx, "ERROR_2"),
            _ => status.clone(),
        };
        let step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), &text(job, "step")).to_string();
        let percent = job["percent"].as_f64().map(|p| p.round() as u64).unwrap_or(0);
        let summary = if !step.is_empty() && percent > 0 {
            format!("{state_text} — {step} ({percent}%)")
        } else if !step.is_empty() {
            format!("{state_text} — {step}")
        } else {
            state_text.to_string()
        };
        let cancel_id = id.clone();
        Some(
            div()
                .flex()
                .items_center()
                .gap_3()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(line)
                .child(div().flex_1().text_sm().child(summary))
                .when(live && !id.is_empty(), |d| {
                    d.child(
                        Button::new("settings-mod-cancel")
                            .label(tx(cx, "CANCEL"))
                            .on_click(cx.listener(move |page, _, _, cx| page.cancel_module_job(cancel_id.clone(), cx))),
                    )
                }),
        )
    }

    /// Files a removal or update could not delete: full path, open its folder, try again. None when there are none.
    pub(super) fn leftovers_box(&self, cx: &mut Context<Self>) -> Option<Div> {
        let paths = leftover_paths(self.modules.as_deref().unwrap_or_default());
        if paths.is_empty() {
            return None;
        }
        let danger = cx.theme().danger;
        let muted = cx.theme().muted_foreground;
        let rows: Vec<_> = paths
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                let open = path.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_sm().child(path))
                    .child(
                        Button::new(SharedString::from(format!("settings-left-open-{i}")))
                            .label(tx(cx, "SY_OPEN_FOLDER"))
                            .on_click(cx.listener(move |page, _, _, cx| page.open_leftover(open.clone(), cx))),
                    )
            })
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(danger)
                .child(div().text_color(danger).child(tx(cx, "SY_DELETE_BY_HAND")))
                .child(div().text_sm().text_color(muted).child(tx(cx, "SY_DELETE_BY_HAND_ABOUT")))
                .children(rows)
                .child(
                    div().flex().child(
                        Button::new("settings-left-retry")
                            .label(tx(cx, "SY_TRY_DELETE_AGAIN"))
                            .on_click(cx.listener(|page, _, _, cx| page.retry_leftovers(cx))),
                    ),
                ),
        )
    }

    /// After a removal: "nothing needs X any more, remove it too?". Asked in the card (no dialog), never removed unasked.
    pub(super) fn unused_question(&self, cx: &mut Context<Self>) -> Option<Div> {
        let id = self.module_unused.clone()?;
        let part = self.modules.iter().flatten().find(|m| m.id == id)?;
        let line = cx.theme().border;
        let name = from_server(cx, part.name_code.as_deref(), None, &part.name);
        let ask = tx_with(cx, "SY_ALSO_REMOVE_UNUSED", &[name.as_ref()]);
        let busy = self.module_busy();
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(line)
                .child(div().flex_1().text_sm().child(ask))
                .child(
                    Button::new("settings-unused-yes")
                        .primary()
                        .label(tx(cx, "DELETE"))
                        .disabled(busy)
                        .on_click(cx.listener(move |page, _, _, cx| {
                            if let Some(id) = page.module_unused.take() {
                                page.begin_remove(id, cx);
                            }
                        })),
                )
                .child(
                    Button::new("settings-unused-no")
                        .label(tx(cx, "CANCEL"))
                        .on_click(cx.listener(|page, _, _, cx| {
                            page.module_unused = None;
                            cx.notify();
                        })),
                ),
        )
    }

    pub(super) fn modules_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, accent, muted, danger) = (theme.border, theme.primary, theme.muted_foreground, theme.danger);
        let busy = self.module_busy();

        let rows: Vec<_> = self
            .modules
            .as_ref()
            .into_iter()
            .flatten()
            .map(|m| {
                let id = m.id.clone();
                let raw_name = m.name.clone();
                let name = from_server(cx, m.name_code.as_deref(), None, &m.name);
                let about = from_server(cx, m.about_code.as_deref(), None, &m.about);
                let installed = m.installed;
                let removable = m.removable;
                // a part it needs comes along: its licence too
                let needs_license = self.needs_license(&id);
                let agreed = self.agreed.contains(&id);
                let disk_line: String = if installed {
                    if m.disk > 0 { tx_with(cx, "SY_DISK_MB", &[&m.disk.to_string()]).to_string() } else { String::new() }
                } else {
                    tx(cx, "SY_NOT_DOWNLOADED").to_string()
                };
                let needs_line: Option<String> = (!m.requires.is_empty()).then(|| {
                    let names: Vec<String> = m
                        .requires
                        .iter()
                        .map(|r| match self.modules.iter().flatten().find(|p| p.id == *r) {
                            Some(p) => from_server(cx, p.name_code.as_deref(), None, &p.name).to_string(),
                            None => r.clone(),
                        })
                        .collect();
                    format!("{} {}", tx(cx, "SY_NEEDS_PARTS"), names.join(", "))
                });

                let agree_toggle = self.licence_box(&id, cx);

                let action = if installed {
                    let del_id = id.clone();
                    let del_name = raw_name;
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(accent).child(tx(cx, "AVAILABLE")))
                        .when(removable, |d| {
                            d.child(
                                Button::new(SharedString::from(format!("settings-mod-del-{id}")))
                                    .label(tx(cx, "DELETE"))
                                    .on_click(cx.listener(move |page, _, window, cx| {
                                        page.remove_module(del_id.clone(), del_name.clone(), window, cx);
                                    })),
                            )
                        })
                } else {
                    let add_id = id.clone();
                    let can_download = !busy && (!needs_license || agreed);
                    div().flex().items_center().child(
                        Button::new(SharedString::from(format!("settings-mod-add-{id}")))
                            .when(can_download, |b| b.primary())
                            .label(tx(cx, "DOWNLOAD"))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.install_module(add_id.clone(), needs_license, cx);
                            })),
                    )
                };

                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(name)
                            .child(div().text_sm().text_color(muted).child(about))
                            .when(!disk_line.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(disk_line.clone())))
                            .children(needs_line.map(|l| div().text_sm().text_color(muted).child(l)))
                            .children(agree_toggle),
                    )
                    .child(action)
            })
            .collect();

        let job_view = self.module_job_panel(cx);
        let loading = self.modules.is_none() && self.modules_error.is_none();
        let gone = !gone_parts(self.chosen.as_deref(), self.modules.as_deref().unwrap_or_default()).is_empty();
        let gone_notice = gone.then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().text_color(danger).child(tx(cx, "PARTS_GONE_AFTER_UPDATE")))
                .child(div().flex().child(
                    Button::new("settings-mod-gone")
                        .primary()
                        .label(tx(cx, "DOWNLOAD_SELECTED"))
                        .disabled(busy)
                        .on_click(cx.listener(|page, _, _, cx| page.restore_gone(cx))),
                ))
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_sm().text_color(muted).child(tx(cx, "COMPONENTS")))
                    .child(
                        Button::new("settings-mod-refresh")
                            .label(tx(cx, "CHECK_AGAIN"))
                            .on_click(cx.listener(|page, _, _, cx| page.load_modules(cx))),
                    ),
            )
            .when(loading, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "CHECKING"))))
            .children(self.modules_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(gone_notice)
            .children(rows)
            .children(job_view)
            .children(self.unused_question(cx))
            .children(self.leftovers_box(cx))
            .child(div().text_sm().text_color(muted).child(tx(cx, "DOWNLOADING_REQUIRES_NETWORK_CONNECTION_SEPARATE_WINDOW")))
            .child(
                div().flex().items_center().gap_3().child(
                    Button::new("settings-quit-app")
                        .label(tx(cx, "QUIT_APP"))
                        .on_click(cx.listener(|page, _, window, cx| page.quit_app(window, cx))),
                ),
            )
            .when(self.quit_done, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "SHUT_DOWN_CAN_CLOSE_TAB"))))
    }
}
