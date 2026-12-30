//! Render: aux panel, libraries/update/portal cards.
use super::*;

impl SettingsPage {
    pub(super) fn aux_panel(&self, kind: AuxKind, cx: &mut Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        let (line, accent, muted, danger) = (theme.border, theme.primary, theme.muted_foreground, theme.danger);
        let a = self.aux.as_ref().filter(|a| a.kind == kind)?;
        let body = if a.busy {
            div().text_sm().text_color(muted).child(tx(cx, "SENDING"))
        } else if let Some(err) = a.error.clone() {
            div().text_sm().text_color(danger).child(err)
        } else if a.live() {
            let state = if a.status == "queued" { tx(cx, "WAITING") } else { tx(cx, "RUNNING") };
            let mut summary = format!("{state}");
            if !a.step.is_empty() {
                summary.push_str(&format!(" — {}", a.step));
            }
            if a.percent > 0 {
                summary.push_str(&format!(" ({}%)", a.percent));
            }
            return Some(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .child(div().flex_1().text_sm().child(summary))
                    .child(Button::new("settings-aux-cancel").label(tx(cx, "CANCEL")).on_click(cx.listener(|page, _, _, cx| page.cancel_aux(cx)))),
            );
        } else if a.done {
            let msg = match kind {
                AuxKind::Lib => tx(cx, "DONE_NEXT_RUN_WILL_USE_LIBRARY"),
                AuxKind::Prefetch => tx(cx, "DOWNLOAD_COMPLETE"),
            };
            div().text_sm().text_color(accent).child(msg)
        } else {
            return None;
        };
        Some(div().p_2().rounded_md().border_1().border_color(line).child(body))
    }

    pub(super) fn libraries_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let data = self.lib.clone();
        let showing = data.as_ref().map(|d| text(d, "mode").to_string()).unwrap_or_else(|| if self.lib_mode.is_empty() { "app".into() } else { self.lib_mode.clone() });
        let current = data.as_ref().map(|d| text(d, "current").to_string()).unwrap_or_default();
        let custom = data.as_ref().map(|d| d["custom"].as_bool().unwrap_or(false)).unwrap_or(false);

        let mode_chips: Vec<_> = [("app", tx(cx, "APP_DOWNLOADED_INTO_APP_FOLDER")), ("machine", tx(cx, "MACHINE_USE_WHAT_ALREADY_HERE_DOWNLOAD"))]
            .into_iter()
            .map(|(id, label)| {
                let on = showing == id;
                div()
                    .id(SharedString::from(format!("settings-libmode-{id}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(label)
                    .on_click(cx.listener(move |page, _, _, cx| page.choose_lib_mode(id, cx)))
            })
            .collect();

        let packages: Vec<Value> = data.as_ref().and_then(|d| d["packages"].as_array().cloned()).unwrap_or_default();
        let bad: Vec<Value> = packages.iter().filter(|p| p["status"].as_str().unwrap_or("ok") != "ok").cloned().collect();
        let summary = if data.is_none() {
            None
        } else if !bad.is_empty() {
            let n = bad.len().to_string();
            let t = packages.len().to_string();
            Some((true, format!("{} {}", tx_with(cx, "PACKAGES_TO_DOWNLOAD", &[&n, &t]), if current == "machine" { tx(cx, "USING_THE_SYSTEM_LIBRARY") } else { tx(cx, "USING_THE_APPS_LIBRARY") })))
        } else {
            let t = packages.len().to_string();
            Some((false, format!("{} {}", tx_with(cx, "ALL_PACKAGES", &[&t]), if current == "machine" { tx(cx, "USING_THE_SYSTEM_LIBRARY") } else { tx(cx, "USING_THE_APPS_LIBRARY") })))
        };

        let rows: Vec<_> = bad
            .iter()
            .map(|p| {
                let st = match p["status"].as_str().unwrap_or("ok") {
                    "missing" => tx(cx, "MISSING"),
                    "old" => tx(cx, "OLDER_THAN_THE_TESTED_VERSION"),
                    "conflict" => tx(cx, "INCOMPATIBLE"),
                    _ => tx(cx, "COMPLETE"),
                };
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .py_1()
                    .text_sm()
                    .child(div().w_40().child(text(p, "name")))
                    .child(div().w_24().child(num_text(&p["installed"])))
                    .child(div().w_24().child(num_text(&p["tested"])))
                    .child(div().text_color(danger).child(st))
            })
            .collect();

        let change = data.as_ref().is_some_and(|d| text(d, "mode") != text(d, "current"));
        let bad_n = bad.len().to_string();
        let apply_label = if change && !bad.is_empty() {
            tx_with(cx, "DOWNLOAD_PACKAGES_THEN_SWITCH", &[&bad_n])
        } else if change {
            tx(cx, "MOVE_TO")
        } else {
            tx_with(cx, "DOWNLOAD_PACKAGES", &[&bad_n])
        };

        Self::card_shell(tx(cx, "PYTHON_LIBRARIES"), cx)
            .child(div().flex().flex_wrap().gap_2().children(mode_chips))
            .when(self.lib.is_none() && self.lib_error.is_none(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "CHECKING"))))
            .children(self.lib_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(summary.map(|(warn, line)| div().text_sm().when(warn, |x| x.text_color(danger)).child(line)))
            .children(rows)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("settings-lib-check")
                            .label(tx(cx, "CHECK_AGAIN"))
                            .disabled(self.lib_loading)
                            .on_click(cx.listener(|page, _, _, cx| page.load_libraries(cx))),
                    )
                    .when(data.is_some() && !custom && (change || !bad.is_empty()), |d| {
                        d.child(
                            Button::new("settings-lib-apply")
                                .primary()
                                .label(apply_label)
                                .disabled(self.aux_busy())
                                .on_click(cx.listener(|page, _, _, cx| page.apply_libraries(cx))),
                        )
                    }),
            )
            .children(self.aux_panel(AuxKind::Lib, cx))
            .child(div().text_sm().text_color(muted).child(tx(cx, "CHOOSING_MACHINE_REQUIRES_PYTHON_3_10")))
    }

    pub(super) fn update_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let up = self.up.clone();
        let state = up.as_ref().map(|u| text(u, "state")).unwrap_or_default();
        let auto = up.as_ref().map(|u| u["auto"].as_bool().unwrap_or(false)).unwrap_or(false);
        let has_token = up.as_ref().map(|u| u["hasToken"].as_bool().unwrap_or(false)).unwrap_or(false);
        let size = up.as_ref().map(|u| u["size"].as_u64().unwrap_or(0)).unwrap_or(0);

        let head = up.as_ref().map(|u| {
            let current = text(u, "current");
            let cur: SharedString = if current.is_empty() { tx(cx, "RUNNING_FROM_SOURCE") } else { current };
            let latest = text(u, "latest");
            match (!latest.is_empty()).then(|| {
                let date = fmt_date(text(u, "released").as_ref());
                tx_with(cx, "LATEST_RELEASED", &[latest.as_ref(), &date])
            }) {
                Some(t) => div().text_sm().child(format!("{cur} {t}")),
                None => div().text_sm().child(cur),
            }
        });

        let msg = up.as_ref().and_then(|u| {
            let code = u["messageCode"].as_str().filter(|s| !s.is_empty());
            let fallback = text(u, "message").to_string();
            if code.is_none() && fallback.is_empty() {
                return None;
            }
            Some(from_server(cx, code, u["messageArgs"].as_array().map(Vec::as_slice), &fallback).to_string())
        });

        let module_rows: Vec<_> = up
            .as_ref()
            .and_then(|u| u["modules"].as_array().cloned())
            .map(|a| {
                a.iter()
                    .map(|m| {
                        let id = text(m, "id").to_string();
                        let installed = m["installed"].as_bool().unwrap_or(false);
                        let update = m["update"].as_bool().unwrap_or(false);
                        let same = m["same"].as_bool().unwrap_or(false);
                        let optional = m["optional"].as_bool().unwrap_or(false);
                        let st: SharedString = if !installed {
                            if update { tx(cx, "NEW_PART_NEEDS_DOWNLOAD") } else { tx(cx, "NOT_INSTALLED_SKIPPED") }
                        } else if !update {
                            tx(cx, "ALREADY_UP_TO_DATE")
                        } else if same {
                            tx(cx, "RE_DOWNLOAD_GOES_PYTHON_LIBRARIES")
                        } else {
                            tx(cx, "UPDATE_AVAILABLE_2")
                        };
                        let add_id = id.clone();
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .py_1()
                            .text_sm()
                            .child(div().w_40().child(id))
                            .child(div().w_24().child(ceil_mb(m["size"].as_u64().unwrap_or(0))))
                            .child(div().flex_1().child(st))
                            .when(optional && !installed && !update && state != "downloading", |d| {
                                d.child(
                                    Button::new(SharedString::from(format!("settings-up-add-{add_id}")))
                                        .label(tx(cx, "ADD"))
                                        .on_click(cx.listener(move |page, _, _, cx| page.update_action(json!({ "do": "add", "id": add_id.clone() }), cx))),
                                )
                            })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let progress = match state.as_ref() {
            "downloading" => Some(tx_with(cx, "DOWNLOADING_AND_VERIFYING", &[&up.as_ref().map(|u| num_text(&u["percent"])).unwrap_or_default()])),
            "ready" => Some(tx(cx, "DOWNLOAD_COMPLETE_READY_TO_INSTALL")),
            _ if size > 0 => Some(tx_with(cx, "NEEDS_TO_BE_DOWNLOADED_2", &[&ceil_mb(size)])),
            _ => None,
        };
        let live = state == "checking" || state == "downloading";
        let token_extra: String = if has_token { format!(" {}", tx(cx, "SAVED_2")) } else { String::new() };

        Self::card_shell(tx(cx, "UPDATE"), cx)
            .children(head)
            .when(state == "current" && msg.is_none(), |d| d.child(div().text_sm().text_color(accent).child(tx(cx, "LATEST_VERSION"))))
            .children(msg.map(|m| div().text_sm().text_color(danger).child(m)))
            .children(self.up_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("settings-up-check")
                            .label(tx(cx, "CHECK_FOR_UPDATES"))
                            .disabled(live)
                            .on_click(cx.listener(|page, _, _, cx| page.update_action(json!({ "do": "check" }), cx))),
                    )
                    .when(up.as_ref().is_some_and(|u| matches!(text(u, "state").as_ref(), "available" | "error")) && size > 0, |d| {
                        d.child(
                            Button::new("settings-up-download")
                                .primary()
                                .label(tx(cx, "UPDATE"))
                                .on_click(cx.listener(|page, _, _, cx| page.update_action(json!({ "do": "download" }), cx))),
                        )
                    })
                    .when(state == "ready", |d| {
                        d.child(
                            Button::new("settings-up-apply")
                                .primary()
                                .label(tx(cx, "INSTALL_AND_RESTART"))
                                .on_click(cx.listener(|page, _, window, cx| page.install_update(window, cx))),
                        )
                    }),
            )
            .children(progress)
            .children(module_rows)
            .child(
                div()
                    .id("settings-up-auto")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(auto, |d| d.bg(picked).text_color(accent))
                    .child(Self::toggle_row(tx(cx, "PERIODICALLY_CHECK_UPDATES_NOTIFY_ONLY_NO").to_string(), auto))
                    .on_click(cx.listener(move |page, _, _, cx| page.save_update(json!({ "auto": !auto }), cx))),
            )
            .when(auto, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(tx(cx, "CHECK_EVERY_DAYS_DECIMALS_ALLOWED_E")))
                        .child(div().w(px(90.)).child(Input::new(&self.up_days_in).small()))
                        .child(
                            Button::new("settings-up-days")
                                .label(tx(cx, "SAVE"))
                                .on_click(cx.listener(|page, _, _, cx| {
                                    if let Ok(n) = page.up_days.trim().parse::<f64>() {
                                        if n > 0.0 {
                                            page.save_update(json!({ "days": n }), cx);
                                        }
                                    }
                                })),
                        ),
                )
            })
            .child(div().text_sm().text_color(muted).child(format!("{}{token_extra}", tx(cx, "READ_ONLY_GITHUB_TOKEN_PRIVATE_REPO"))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(160.)).child(Input::new(&self.up_token_in).small().content_type(InputContentType::Password).w_full()))
                    .child(
                        Button::new("settings-up-token")
                            .label(tx(cx, "SAVE_TOKEN"))
                            .disabled(self.up_token_field.trim().is_empty())
                            .on_click(cx.listener(|page, _, _, cx| page.save_update_token(cx))),
                    ),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "ONLY_CHANGED_PARTS_DOWNLOADED_VERIFIED_SHA")))
    }

    pub(super) fn portal_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);

        let Some(data) = self.portal.clone() else {
            return Self::card_shell(tx(cx, "REMOTE_USERS"), cx).child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_sm().text_color(muted).child(self.portal_error.clone().unwrap_or_default()))
                    .child(
                        Button::new("settings-portal-retry")
                            .label(tx(cx, "CHECK_AGAIN"))
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.portal_error = None;
                                page.load_portal(cx);
                            })),
                    ),
            );
        };

        let model_chips: Vec<_> = MODELS
            .iter()
            .map(|m| {
                let name = (*m).to_string();
                let on = name == self.p_model;
                div()
                    .id(SharedString::from(format!("settings-pmodel-{name}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(name)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.p_model = m.to_string();
                        page.portal_touched = true;
                        cx.notify();
                    }))
            })
            .collect();

        let guests: Vec<Value> = data["guests"].as_array().cloned().unwrap_or_default();
        let guest_rows: Vec<_> = guests
            .iter()
            .map(|g| {
                let id = text(g, "id").to_string();
                let name = text(g, "name");
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(div().flex_1().child(name.clone()))
                    .child(
                        Button::new(SharedString::from(format!("settings-guest-rev-{id}")))
                            .label(tx(cx, "REVOKE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.revoke_guest(id.clone(), name.to_string(), window, cx))),
                    )
            })
            .collect();

        let running = text(&data, "state").to_string();
        let perr = text(&data, "error").to_string();
        let cmd = format!("cloudflared tunnel --url http://127.0.0.1:{}", num_text(&data["settings"]["port"]));
        let code = self.new_code.clone();
        let enabled = self.p_enabled;
        let saving = self.portal_saving;

        Self::card_shell(tx(cx, "REMOTE_USERS"), cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "SEPARATE_PAGE_OTHER_PEOPLE_THEY_ONLY")))
            .child(
                div()
                    .id("settings-portal-on")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(enabled, |d| d.bg(picked).text_color(accent))
                    .child(Self::toggle_row(tx(cx, "LET_INVITED_PEOPLE_IN").to_string(), enabled))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.p_enabled = !page.p_enabled;
                        page.portal_touched = true;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div().flex().items_center().gap_2().child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "PORT"))).child(div().w(px(120.)).child(Input::new(&self.port_in).small())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "HTTPS_CERTIFICATE_PFX_OPTIONAL")))
                            .child(div().flex_1().min_w(px(140.)).child(Input::new(&self.cert_in).small().w_full())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "CERTIFICATE_PASSWORD")))
                            .child(div().w(px(180.)).child(Input::new(&self.cert_pw_in).small().content_type(InputContentType::Password).w_full())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "SIZE_PER_UPLOAD_MB")))
                            .child(div().w(px(120.)).child(Input::new(&self.mb_in).small())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "JOBS_PER_PERSON_PER_DAY")))
                            .child(div().w(px(120.)).child(Input::new(&self.day_in).small())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "KEEP_RESULTS_HOURS")))
                            .child(div().w(px(120.)).child(Input::new(&self.keep_in).small())),
                    )
                    .child(div().flex().items_center().gap_2().child(div().w(px(220.)).text_sm().text_color(muted).child(tx(cx, "SPEECH_MODEL"))).child(div().flex().flex_wrap().gap_2().children(model_chips))),
            )
            .child(
                div().flex().gap_2().child(
                    Button::new("settings-portal-save")
                        .primary()
                        .label(tx(cx, if saving { "SENDING" } else { "SAVE" }))
                        .disabled(saving)
                        .on_click(cx.listener(|page, _, _, cx| page.save_portal(cx))),
                ),
            )
            .when(!running.is_empty(), |d| d.child(div().text_sm().text_color(accent).child(tx_with(cx, "RUNNING_AT", &[running.as_str()]))))
            .when(!perr.is_empty(), |d| d.child(div().text_sm().text_color(danger).child(tx_with(cx, "COULD_NOT_OPEN", &[perr.as_str()]))))
            .child(div().text_sm().text_color(muted).child(tx_with(cx, "WITHOUT_CERTIFICATE_PAGE_ONLY_OPEN_COMPUTER", &[cmd.as_str()])))
            .child(div().text_sm().text_color(muted).child(tx(cx, "INVITE_CODES_ONE_PER_PERSON")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(120.)).child(Input::new(&self.guest_in).small().w_full()))
                    .child(
                        Button::new("settings-portal-invite")
                            .label(tx(cx, "CREATE_CODE"))
                            .on_click(cx.listener(|page, _, _, cx| page.invite_guest(cx))),
                    ),
            )
            .children(code.map(|c| div().text_sm().text_color(accent).child(tx_with(cx, "NEW_CODE_SHOWN_ONLY_ONCE", &[c.as_str()]))))
            .children(guest_rows)
            .children(self.portal_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
    }
}
