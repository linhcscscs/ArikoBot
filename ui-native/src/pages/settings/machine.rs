//! Actions: app lifecycle, libraries, aux jobs, updates, portal, backup, programs.
use super::*;

impl SettingsPage {
    pub(super) fn quit_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "QUIT_APP"), tx(cx, "CANCEL")];
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx(cx, "SHUT_DOWN_AGENT_WORKFLOW_RUNNING_JOBS"),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |_, cx| {
                request(cx, Method::Post(json!({ "id": "" })), "/api/quit", |page, answer, _| match answer {
                    Ok(_) => {
                        page.quit_done = true;
                        page.modules_error = None;
                    }
                    Err(e) => page.modules_error = Some(e),
                });
            })
            .ok();
        })
        .detach();
    }

    // ---------- libraries ----------

    pub(super) fn load_libraries(&mut self, cx: &mut Context<Self>) {
        if self.lib_loading {
            return;
        }
        self.lib_loading = true;
        let path = if self.lib_mode.is_empty() { "/api/libraries".to_string() } else { format!("/api/libraries?mode={}", encode(&self.lib_mode)) };
        request(cx, Method::Get, path, |page, answer, _| {
            page.lib_loading = false;
            match answer {
                Ok(val) => {
                    page.lib = Some(val);
                    page.lib_error = None;
                }
                Err(e) => page.lib_error = Some(e),
            }
        });
    }

    pub(super) fn choose_lib_mode(&mut self, mode: &'static str, cx: &mut Context<Self>) {
        self.lib_mode = mode.to_string();
        self.lib = None;
        self.lib_error = None;
        cx.notify();
        self.load_libraries(cx);
    }

    pub(super) fn apply_libraries(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.lib.as_ref().map(|d| text(d, "mode").to_string()) else {
            return;
        };
        self.start_aux(AuxKind::Lib, Method::Post(json!({ "mode": mode })), "/api/libraries".into(), cx);
    }

    pub(super) fn start_aux(&mut self, kind: AuxKind, method: Method, path: String, cx: &mut Context<Self>) {
        if self.aux_busy() {
            return;
        }
        self.aux = Some(AuxJob::new(kind));
        self.aux_token += 1;
        let token = self.aux_token;
        cx.notify();
        request(cx, method, path, move |page, answer, cx| {
            if page.aux_token != token {
                return;
            }
            let Some(a) = page.aux.as_mut() else { return };
            a.busy = false;
            match answer {
                Ok(val) => {
                    let id = text(&val, "id").to_string();
                    if id.is_empty() {
                        a.done = true;
                    } else {
                        a.id = id.clone();
                        a.status = "running".into();
                        page.watch_aux(id, kind, token, cx);
                    }
                }
                Err(e) => a.error = Some(e),
            }
            cx.notify();
        });
    }

    pub(super) fn watch_aux(&mut self, id: String, kind: AuxKind, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                if page.aux_token != token || !page.aux.as_ref().is_some_and(|a| a.live()) {
                    return false;
                }
                let path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, path, move |page, answer, cx| {
                    if page.aux_token != token {
                        return;
                    }
                    let Some(a) = page.aux.as_mut() else { return };
                    match answer {
                        Ok(job) => {
                            a.fails = 0;
                            a.status = text(&job, "status").to_string();
                            a.step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), &text(&job, "step")).to_string();
                            a.percent = job["percent"].as_f64().map(|p| p.round() as u64).unwrap_or(0);
                            if a.status == "error" {
                                let said = from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), &text(&job, "error"));
                                a.error = Some(if said.is_empty() { tx(cx, "ERROR_2").to_string() } else { said.to_string() });
                                a.done = true;
                            } else if a.status == "done" {
                                a.done = true;
                            }
                            if a.done && kind == AuxKind::Lib {
                                page.load_libraries(cx);
                            }
                        }
                        Err(e) => {
                            a.fails += 1;
                            if a.fails >= POLL_FAILS {
                                a.error = Some(e);
                                a.done = true;
                            }
                        }
                    }
                    cx.notify();
                });
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    pub(super) fn cancel_aux(&mut self, cx: &mut Context<Self>) {
        let Some(a) = self.aux.as_ref().filter(|a| a.live()).map(|a| a.id.clone()) else {
            return;
        };
        self.aux_token += 1; // the watcher stops at its next tick
        request(cx, Method::Delete, kit::cancel_path(&a), |page, answer, cx| {
            if let Some(a) = page.aux.as_mut() {
                a.busy = false;
                a.done = true;
                a.status = "error".into();
                match answer {
                    Ok(_) => a.error = Some(said(cx, "Đã huỷ").to_string()),
                    Err(e) => a.error = Some(e),
                }
            }
        });
    }

    // ---------- updates ----------

    pub(super) fn up_live(value: &Value) -> bool {
        matches!(text(value, "state").as_ref(), "checking" | "downloading")
    }

    pub(super) fn load_update(&mut self, cx: &mut Context<Self>) {
        if self.up_loading {
            return;
        }
        self.up_loading = true;
        request(cx, Method::Get, "/api/update", |page, answer, cx| {
            page.up_loading = false;
            match answer {
                Ok(val) => {
                    let live = Self::up_live(&val);
                    page.up = Some(val);
                    page.up_error = None;
                    page.inputs_dirty = true;
                    if live {
                        page.up_token += 1;
                        let token = page.up_token;
                        page.poll_update(token, cx);
                    }
                }
                Err(e) => page.up_error = Some(e),
            }
        });
    }

    pub(super) fn poll_update(&mut self, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let again = this.update(cx, |page, cx| {
                if page.up_token != token {
                    return false;
                }
                kit::poll(cx, "/api/update", move |page, answer, _cx| {
                    if page.up_token != token {
                        return;
                    }
                    if let Ok(val) = answer {
                        let live = Self::up_live(&val);
                        page.up = Some(val);
                        page.inputs_dirty = true;
                        if !live {
                            page.up_token += 1; // the timer ends at its next tick
                        }
                    }
                });
                true
            });
            if !matches!(again, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    pub(super) fn update_action(&mut self, body: Value, cx: &mut Context<Self>) {
        request(cx, Method::Post(body), "/api/update", |page, answer, cx| {
            match answer {
                Ok(val) => {
                    let live = Self::up_live(&val);
                    page.up = Some(val);
                    page.up_error = None;
                    page.inputs_dirty = true;
                    if live {
                        page.up_token += 1;
                        let token = page.up_token;
                        page.poll_update(token, cx);
                    }
                }
                Err(e) => page.up_error = Some(e),
            }
        });
    }

    pub(super) fn save_update(&mut self, body: Value, cx: &mut Context<Self>) {
        request(cx, Method::Put(body), "/api/update", |page, answer, _| {
            match answer {
                Ok(val) => {
                    page.up = Some(val);
                    page.up_error = None;
                    page.inputs_dirty = true;
                }
                Err(e) => page.up_error = Some(e),
            }
        });
    }

    pub(super) fn save_update_token(&mut self, cx: &mut Context<Self>) {
        let token = self.up_token_field.trim().to_string();
        if token.is_empty() {
            return;
        }
        request(cx, Method::Put(json!({ "token": token })), "/api/update", |page, answer, _cx| {
            match answer {
                Ok(val) => {
                    page.up = Some(val);
                    page.up_error = None;
                    page.up_token_field = String::new();
                    page.inputs_dirty = true;
                }
                Err(e) => page.up_error = Some(e),
            }
        });
    }

    pub(super) fn install_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "INSTALL_AND_RESTART"), tx(cx, "CANCEL")];
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx(cx, "UPDATE_NOW_APP_WILL_CLOSE_REPLACE"),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| page.update_action(json!({ "do": "apply" }), cx)).ok();
        })
        .detach();
    }

    // ---------- portal ----------

    pub(super) fn load_portal(&mut self, cx: &mut Context<Self>) {
        if self.portal_loading {
            return;
        }
        self.portal_loading = true;
        request(cx, Method::Get, "/api/portal", |page, answer, _cx| {
            page.portal_loading = false;
            match answer {
                Ok(data) => {
                    page.portal = Some(data);
                    page.portal_error = error_after_load(page.portal_error.take(), std::mem::take(&mut page.portal_keep_error));
                    if !page.portal_touched {
                        page.sync_portal_form();
                        page.inputs_dirty = true;
                    }
                }
                Err(e) => page.portal_error = Some(e),
            }
        });
    }

    pub(super) fn sync_portal_form(&mut self) {
        let Some(data) = self.portal.as_ref() else {
            return;
        };
        let s = &data["settings"];
        self.p_enabled = s["enabled"].as_bool().unwrap_or(false);
        let model = text(s, "model").to_string();
        self.p_model = if model.is_empty() { "small".into() } else { model };
        self.p_port = num_text(&s["port"]);
        self.p_cert = text(s, "certPath").to_string();
        self.p_mb = num_text(&s["maxUploadMb"]);
        self.p_day = num_text(&s["jobsPerDay"]);
        self.p_keep = num_text(&s["keepHours"]);
        self.p_seen = text(data, "seen").to_string();
    }

    pub(super) fn portal_body(&self) -> Value {
        portal_body_v(self.p_enabled, &self.p_port, &self.p_cert, &self.p_pw, &self.p_mb, &self.p_day, &self.p_keep, &self.p_model, &self.p_seen)
    }

    pub(super) fn save_portal(&mut self, cx: &mut Context<Self>) {
        if self.portal_saving {
            return;
        }
        let body = self.portal_body();
        self.portal_saving = true;
        cx.notify();
        kit::request_coded(cx, Method::Put(body), "/api/portal", |page, answer, cx| {
            page.portal_saving = false;
            match answer {
                Ok(data) => {
                    page.p_seen = text(&data, "seen").to_string();
                    page.portal = Some(data);
                    page.portal_error = None;
                    page.portal_touched = false;
                    page.p_pw = String::new();
                    page.inputs_dirty = true;
                }
                Err((code, e)) => {
                    page.portal_error = Some(e);
                    if code.as_deref() == Some("RECORD_CHANGED_ELSEWHERE") {
                        // changed in another window (e.g. switched off): the form shows the stored settings, never saved over
                        page.portal_touched = false;
                        page.portal_keep_error = true; // the reload must not wipe the sentence: the save was not done
                        page.load_portal(cx);
                    }
                }
            }
        });
    }

    pub(super) fn invite_guest(&mut self, cx: &mut Context<Self>) {
        let name = self.guest_name.trim().to_string();
        if name.is_empty() {
            self.portal_error = Some(tx(cx, "GIVE_NAME_SO_KNOW_WHOSE_CODE").to_string());
            cx.notify();
            return;
        }
        self.portal_touched = true; // keep the typed form while the list reloads
        request(cx, Method::Post(json!({ "name": name })), "/api/portal/guests", |page, answer, cx| {
            match answer {
                Ok(val) => {
                    page.new_code = Some(text(&val, "code").to_string());
                    page.guest_name = String::new();
                    page.portal_touched = false;
                    page.load_portal(cx);
                }
                Err(e) => page.portal_error = Some(e),
            }
        });
    }

    pub(super) fn revoke_guest(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "REVOKE"), tx(cx, "CANCEL")];
        let shown = said(cx, &name);
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx_with(cx, "REVOKE_S_CODE_THEIR_JOBS_FILES", &[shown.as_ref()]),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                page.new_code = None;
                request(cx, Method::Delete, format!("/api/portal/guests/{}", encode(&id)), |page, answer, cx| {
                    if let Err(e) = answer {
                        page.portal_error = Some(e);
                        page.portal_keep_error = true; // the guest still has access: the reload must not wipe that
                    }
                    page.load_portal(cx);
                });
            })
            .ok();
        })
        .detach();
    }

    // ---------- backup ----------

    pub(super) fn load_backup_files(&mut self, cx: &mut Context<Self>) {
        if self.bk_loading {
            return;
        }
        self.bk_loading = true;
        request(cx, Method::Get, "/api/backup/files", |page, answer, _| {
            page.bk_loading = false;
            if let Ok(val) = answer {
                if let Some(arr) = val.as_array() {
                    page.bk_files = arr.clone();
                }
            }
        });
    }

    pub(super) fn export_backup(&mut self, cx: &mut Context<Self>) {
        if self.bk_busy.is_some() {
            return;
        }
        let sections: Vec<&str> = PARTS.iter().map(|(k, _)| *k).filter(|k| self.bk_out.contains(*k)).collect();
        let items: Vec<String> =
            self.bk_files.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).filter(|id| self.bk_out_files.contains(id)).collect();
        if sections.is_empty() && items.is_empty() {
            return;
        }
        let pass = self.bk_pass.clone();
        let body = json!({ "sections": sections, "password": if pass.is_empty() { Value::Null } else { json!(pass) }, "items": items });
        self.bk_busy = Some(tx(cx, "EXPORTING_MODELS_MAY_TAKE_FEW_MINUTES").to_string());
        self.bk_msg = None;
        cx.notify();
        request(cx, Method::Post(body), "/api/backup/export", |page, answer, cx| {
            page.bk_busy = None;
            match answer {
                Ok(val) => {
                    let size = mb(val["size"].as_f64().unwrap_or(0.0));
                    let path = text(&val, "path");
                    page.bk_msg = Some((true, tx_with(cx, "EXPORTED", &[size.as_str(), path.as_ref()]).to_string()));
                    page.bk_pass = String::new();
                    page.inputs_dirty = true;
                }
                Err(e) => page.bk_msg = Some((false, e)),
            }
        });
    }

    pub(super) fn inspect_backup(&mut self, cx: &mut Context<Self>) {
        let path = self.bk_path.trim().to_string();
        if path.is_empty() || self.bk_busy.is_some() {
            return;
        }
        self.bk_busy = Some(tx(cx, "CHECKING_FILE").to_string());
        self.bk_msg = None;
        self.bk_inspect = None;
        cx.notify();
        request(cx, Method::Post(json!({ "path": path })), "/api/backup/inspect", |page, answer, _| {
            page.bk_busy = None;
            match answer {
                Ok(val) => {
                    page.bk_in = val["sections"]
                        .as_array()
                        .map(|a| a.iter().filter_map(Value::as_str).filter(|s| *s != "secrets").map(str::to_string).collect())
                        .unwrap_or_default();
                    page.bk_in_files = val["items"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).collect())
                        .unwrap_or_default();
                    page.bk_inspect = Some(val);
                    page.bk_rights = false;
                    page.bk_in_pass = String::new();
                    page.inputs_dirty = true;
                }
                Err(e) => page.bk_msg = Some((false, e)),
            }
        });
    }

    pub(super) fn import_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bk_busy.is_some() {
            return;
        }
        let path = self.bk_path.trim().to_string();
        let sections: Vec<String> = PARTS.iter().map(|(k, _)| k.to_string()).filter(|k| self.bk_in.contains(k)).collect();
        let items: Vec<String> = self
            .bk_inspect
            .as_ref()
            .and_then(|v| v["items"].as_array().cloned())
            .map(|a| a.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).filter(|id| self.bk_in_files.contains(id)).collect())
            .unwrap_or_default();
        if sections.is_empty() && items.is_empty() {
            return;
        }
        let buttons = [tx(cx, "IMPORT"), tx(cx, "CANCEL")];
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx(cx, "ONLY_IMPORT_FILES_MADE_BY_SOMEONE"),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        let pass = self.bk_in_pass.clone();
        let rights = self.bk_rights;
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                let body = json!({
                    "path": path,
                    "sections": sections,
                    "password": if pass.is_empty() { Value::Null } else { json!(pass) },
                    "restoreRights": rights,
                    "items": items,
                    "programs": false,
                });
                page.send_import(body, cx);
            })
            .ok();
        })
        .detach();
    }

    /// `POST /api/backup/import`; a file holding program-like files is refused (BACKUP_HAS_PROGRAM_FILES) until
    /// the user says yes to the server's own sentence (BackupCard.jsx:59).
    pub(super) fn send_import(&mut self, body: Value, cx: &mut Context<Self>) {
        self.bk_busy = Some(tx(cx, "IMPORTING").to_string());
        self.bk_msg = None;
        cx.notify();
        let again = body.clone();
        kit::request_coded(cx, Method::Post(body), "/api/backup/import", move |page, answer, cx| {
                    page.bk_busy = None;
                    match answer {
                        Ok(val) => {
                            let mut lines = vec![tx(cx, "IMPORTED").to_string()];
                            let notes = if val["noteCodes"].is_array() {
                                format_notes(cx, &val["noteCodes"])
                            } else {
                                format_notes(cx, &val["notes"])
                            };
                            lines.extend(notes);
                            page.bk_msg = Some((true, lines.join("\n")));
                            page.bk_inspect = None;
                            page.reload_all(cx);
                        }
                        Err((code, e)) if needs_program_consent(code.as_deref(), &again) => page.bk_ask_programs = Some((e, again)),
                        Err((_, e)) => page.bk_msg = Some((false, e)),
                    }
                });
    }

    /// The second question of an import refused for program-like files; only an explicit yes sends `programs: true`.
    pub(super) fn ask_programs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((said, mut body)) = self.bk_ask_programs.take() else { return };
        // the file the answer is about comes first: the question must say which backup holds the programs
        let question = format!("{}\n\n{said}\n\n{}", body["path"].as_str().unwrap_or_default(), tx(cx, "IMPORT_PROGRAM_FILES_ANYWAY"));
        let buttons = [tx(cx, "IMPORT"), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            let yes = prompt.await == Ok(0);
            this.update(cx, |page, cx| {
                if yes {
                    body["programs"] = json!(true);
                    page.send_import(body, cx);
                } else {
                    page.bk_msg = Some((false, said));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// After an import everything on screen may be older than what the file carried.
    pub(super) fn reload_all(&mut self, cx: &mut Context<Self>) {
        self.lang_touched = false;
        self.lang_synced = false;
        self.theme_touched = false;
        self.hidden_synced = false;
        self.settings_touched = false;
        self.portal_touched = false;
        self.folders_loaded = false;
        self.limits = None;
        self.modules = None;
        self.lib = None;
        self.up = None;
        self.portal = None;
        self.bk_files = Vec::new();
        self.inputs_dirty = true;
        self.load_missing(cx);
        self.load_deep(cx);
    }

    pub(super) fn toggle_row(label: String, on: bool) -> SharedString {
        format!("{} {}", if on { "✓" } else { "☐" }, label).into()
    }

    /// Fills every text box with what the server or a file said; typing back does not bounce.
    pub(super) fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.key_dirty) && self.rkey_in.read(cx).value().as_ref() != self.rkey {
            let want = self.rkey.clone();
            self.rkey_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        if std::mem::take(&mut self.acct_dirty) {
            let a = self.acct_open.as_deref().and_then(|id| find_account(&self.accounts, id));
            let field = |k: &str| a.and_then(|a| a[k].as_str()).unwrap_or_default().to_string();
            let key = self.acct_open.as_ref().and_then(|id| self.keys.get(&format!("acct:{id}"))).and_then(Value::as_str).unwrap_or_default().to_string();
            let want = [(self.acct_name_in.clone(), field("name")), (self.acct_model_in.clone(), field("rmodel")), (self.acct_url_in.clone(), field("rurl")), (self.acct_key_in.clone(), key)];
            for (e, v) in want {
                if e.read(cx).value().as_ref() != v {
                    e.update(cx, |s, cx| s.set_value(v, window, cx));
                }
            }
        }
        if !self.inputs_dirty {
            return;
        }
        self.inputs_dirty = false;
        let sync = |e: &Entity<InputState>, desired: &str, window: &mut Window, cx: &mut Context<SettingsPage>| {
            if e.read(cx).value().as_ref() != desired {
                e.update(cx, |s, cx| s.set_value(desired.to_string(), window, cx));
            }
        };
        sync(&self.rmodel_in, &self.rmodel, window, cx);
        sync(&self.rurl_in, &self.rurl, window, cx);
        sync(&self.rkey_in, &self.rkey, window, cx);
        sync(&self.exp_in, &self.exp, window, cx);
        sync(&self.name_in, &self.name, window, cx);
        if self.gloss_in.read(cx).value().as_ref() != self.gloss {
            let want = self.gloss.clone();
            self.gloss_in.update(cx, |s, cx| s.set_value(want, window, cx));
        }
        sync(&self.up_days_in, &self.up_days_shown(), window, cx);
        sync(&self.up_token_in, &self.up_token_field, window, cx);
        sync(&self.port_in, &self.p_port, window, cx);
        sync(&self.cert_in, &self.p_cert, window, cx);
        sync(&self.cert_pw_in, &self.p_pw, window, cx);
        sync(&self.mb_in, &self.p_mb, window, cx);
        sync(&self.day_in, &self.p_day, window, cx);
        sync(&self.keep_in, &self.p_keep, window, cx);
        sync(&self.guest_in, &self.guest_name, window, cx);
        sync(&self.bk_pass_in, &self.bk_pass, window, cx);
        sync(&self.bk_path_in, &self.bk_path, window, cx);
        sync(&self.bk_in_pass_in, &self.bk_in_pass, window, cx);
    }

    /// The days box takes the server number only while nobody typed in it.
    pub(super) fn up_days_shown(&self) -> String {
        if self.up_days.is_empty() { self.up.as_ref().map(|u| num_text(&u["days"])).unwrap_or_default() } else { self.up_days.clone() }
    }
}
