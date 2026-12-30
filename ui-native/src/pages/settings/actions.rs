//! Actions: prefs/common/keys/accounts, language/theme/features, folders/limits/modules.
use super::*;

impl SettingsPage {
    pub(super) fn module_job_live(&self) -> bool {
        self.module_job
            .as_ref()
            .map(|j| matches!(text(j, "status").as_ref(), "queued" | "running"))
            .unwrap_or(false)
    }

    pub(super) fn module_busy(&self) -> bool {
        self.module_sending || self.module_job_live()
    }

    pub(super) fn aux_busy(&self) -> bool {
        self.aux.as_ref().is_some_and(|a| a.busy || a.live())
    }

    pub(super) fn apply_config(&mut self, cfg: &Value, overwrite_form: bool) {
        let parsed = parse_config(cfg);
        self.data_dir = parsed.data_dir;
        if overwrite_form || !self.folders_dirty {
            self.export_root = parsed.export_root;
            self.import_root = parsed.import_root;
            self.auto_export = parsed.auto_export;
            self.folders_dirty = false;
        }
        self.folders_loaded = true;
    }

    pub(super) fn load_missing(&mut self, cx: &mut Context<Self>) {
        if !self.lang_synced {
            self.load_prefs(cx);
        }
        if !self.folders_loaded {
            self.load_config(cx);
        }
        if self.limits.is_none() {
            self.load_limits(cx);
        }
        if self.modules.is_none() {
            self.load_modules(cx);
        }
    }

    /// The cards only the .NET server answers; asked once when the page opens.
    pub(super) fn load_deep(&mut self, cx: &mut Context<Self>) {
        self.load_libraries(cx);
        self.load_update(cx);
        self.load_portal(cx);
        self.load_backup_files(cx);
    }

    pub(super) fn apply_prefs(&mut self, prefs: &Value, cx: &mut Context<Self>) {
        if !self.theme_touched {
            let t = parse_theme(prefs);
            if t != self.theme {
                self.theme = t.to_string();
                theme::apply(t, cx);
            }
        }
        if !self.hidden_synced {
            self.hidden_synced = true;
            if let Some(raw) = prefs["values"]["vt-hidden"].as_str() {
                kit::set_hidden(parse_hidden(raw), cx);
            }
        }
        if !self.settings_touched {
            self.keys = prefs["keys"].as_object().cloned().unwrap_or_default();
            self.accounts = parse_accounts(prefs["values"]["vt-accounts"].as_str().unwrap_or_default());
            self.acct_dirty = true;
            if let Some(raw) = prefs["values"]["vt-settings"].as_str() {
                if let Ok(Value::Object(mut obj)) = serde_json::from_str::<Value>(raw) {
                    if let Some(id) = adopt_account(&obj, &self.accounts) {
                        obj.insert("racct".into(), json!(id));
                    }
                    self.accents = obj.get("accents").and_then(Value::as_bool).unwrap_or(true);
                    self.refine = obj.get("refine").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.rmodel = obj.get("rmodel").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.rurl = obj.get("rurl").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.exp = obj.get("exp").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.name = obj.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.gloss = obj.get("gloss").and_then(Value::as_str).unwrap_or_default().to_string();
                    self.rkey = key_for(&self.keys, racct_of(&obj), &self.refine, &self.rurl);
                    self.settings_seen = obj.clone();
                    self.raw_settings = obj;
                    self.inputs_dirty = true;
                }
            }
        }
    }

    pub(super) fn load_prefs(&mut self, cx: &mut Context<Self>) {
        if self.loading_prefs {
            return;
        }
        self.loading_prefs = true;
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            page.loading_prefs = false;
            match answer {
                Ok(prefs) => {
                    page.lang_synced = true;
                    page.lang_error = None;
                    if !page.lang_touched && !kit::language_picked(cx) {
                        if let Some(code) = parse_pref_language(&prefs) {
                            kit::set_language(code, cx);
                        }
                    }
                    page.apply_prefs(&prefs, cx);
                }
                Err(e) => page.lang_error = Some(e),
            }
        });
    }

    pub(super) fn save_pref(&mut self, key: &str, value: String, cx: &mut Context<Self>) {
        kit::put_pref(cx, key, value, |page, answer, _| {
            page.settings_error = answer.err();
        });
    }

    /// Writes one preference from a fresh read: the web may have changed it since this page read it once, and the
    /// server deletes the key of an account missing from `vt-accounts` (Prefs.cs), so an old copy must never go back.
    /// `make` turns the fresh preferences into the `PUT /api/prefs` body; a failed read writes nothing.
    pub(super) fn write_fresh(&mut self, make: impl FnOnce(&mut Self, &Value, &mut Context<Self>) -> Value + 'static, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/prefs", move |page, answer, cx| match answer {
            Ok(prefs) => {
                let body = make(page, &prefs, cx);
                request(cx, Method::Put(body), "/api/prefs", |page, answer, _| {
                    page.settings_error = answer.err();
                });
            }
            Err(e) => page.settings_error = Some(e),
        });
    }

    /// `vt-settings` as saved now with only the fields edited on this page set (see `settings_write`); the page then
    /// shows the result, so a field changed elsewhere appears here instead of being written back over.
    pub(super) fn common_body(&mut self, prefs: &Value) -> String {
        let mine = settings_body(&self.raw_settings, self.accents, &self.refine, &self.rmodel, &self.rurl, &self.exp, &self.name, &self.gloss);
        let obj = settings_write(prefs["values"]["vt-settings"].as_str(), &self.settings_seen, mine.as_object().unwrap_or(&Map::new()));
        let s = |k: &str| obj.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        self.accents = obj.get("accents").and_then(Value::as_bool).unwrap_or(true);
        (self.refine, self.rmodel, self.rurl, self.exp, self.name, self.gloss) = (s("refine"), s("rmodel"), s("rurl"), s("exp"), s("name"), s("gloss"));
        self.rkey = key_for(&self.keys, racct_of(&obj), &self.refine, &self.rurl);
        self.inputs_dirty = true;
        self.settings_seen = obj.clone();
        self.raw_settings = obj.clone();
        Value::Object(obj).to_string()
    }

    pub(super) fn save_common(&mut self, cx: &mut Context<Self>) {
        self.write_fresh(|page, prefs, _| json!({ "values": { "vt-settings": page.common_body(prefs) } }), cx);
    }

    pub(super) fn save_key(&mut self, cx: &mut Context<Self>) {
        // the account in use owns the key box (accounts.js keySlot)
        let slot = key_slot(racct_of(&self.raw_settings), &self.refine, &self.rurl);
        let key = self.rkey.clone();
        self.put_key(slot, key, cx);
    }

    /// Stores one key slot ('' deletes it, the mask keeps it); a box showing that slot is refilled.
    pub(super) fn put_key(&mut self, slot: String, key: String, cx: &mut Context<Self>) {
        self.keys.insert(slot.clone(), json!(key));
        if !self.refine.is_empty() && slot == key_slot(racct_of(&self.raw_settings), &self.refine, &self.rurl) && self.rkey != key {
            self.rkey = key.clone();
            self.key_dirty = true;
        }
        self.acct_dirty = true;
        request(cx, Method::Put(key_put_body(&slot, &key)), "/api/prefs", |page, answer, _| {
            page.settings_error = answer.err();
        });
    }

    /// The list goes with the keys typed for the accounts made here, so no write in between can drop a key whose
    /// account the server does not list yet (Prefs.cs keeps a key the same request gives).
    pub(super) fn save_accounts(&mut self, cx: &mut Context<Self>) {
        self.write_fresh(
            |page, prefs, cx| {
                let fresh = parse_accounts(prefs["values"]["vt-accounts"].as_str().unwrap_or_default());
                page.accounts = merge_accounts(&page.accounts, &fresh, &page.acct_added, &page.acct_edited, &page.acct_deleted);
                page.acct_dirty = true;
                cx.notify();
                let keys: Map<String, Value> = page
                    .acct_added
                    .iter()
                    .map(|id| format!("acct:{id}"))
                    .filter_map(|slot| page.keys.get(&slot).filter(|k| k.as_str().is_some_and(|k| !k.is_empty())).map(|k| (slot, k.clone())))
                    .collect();
                json!({ "values": { "vt-accounts": Value::Array(page.accounts.clone()).to_string() }, "keys": keys })
            },
            cx,
        );
    }

    /// Puts an account in use, or none (no AI): the settings carry its provider, address and model (accounts.js applyAccount).
    pub(super) fn use_account(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        let a = id.and_then(|id| find_account(&self.accounts, id)).cloned();
        let refetch = typed_key_without_account(&self.raw_settings, &self.keys, &self.refine, &self.rurl);
        let (racct, refine, rurl, rmodel) = account_fields(a.as_ref());
        self.raw_settings.insert("racct".into(), json!(racct));
        self.refine = refine;
        self.rurl = rurl;
        self.rmodel = rmodel;
        self.rkey = key_for(&self.keys, racct_of(&self.raw_settings), &self.refine, &self.rurl);
        self.key_dirty = true;
        self.settings_touched = true;
        self.inputs_dirty = true;
        if !refetch {
            self.save_common(cx);
            cx.notify();
            return;
        }
        // the app may move that key to the account picked or keep it as a new account (Prefs.cs Merge): show what it did
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            let prefs = match answer {
                Ok(prefs) => prefs,
                Err(e) => {
                    page.settings_error = Some(e);
                    return;
                }
            };
            let body = page.common_body(&prefs);
            page.put_common_then_reread(body, cx);
        });
        cx.notify();
    }

    pub(super) fn put_common_then_reread(&mut self, body: String, cx: &mut Context<Self>) {
        request(cx, Method::Put(json!({ "values": { "vt-settings": body } })), "/api/prefs", |page, answer, cx| {
            page.settings_error = answer.err();
            if page.settings_error.is_some() {
                return;
            }
            request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
                let Ok(prefs) = answer else { return };
                page.keys = prefs["keys"].as_object().cloned().unwrap_or_default();
                page.accounts = parse_accounts(prefs["values"]["vt-accounts"].as_str().unwrap_or_default());
                page.rkey = key_for(&page.keys, racct_of(&page.raw_settings), &page.refine, &page.rurl);
                page.key_dirty = true;
                page.acct_dirty = true;
                cx.notify();
            });
        });
        cx.notify();
    }

    /// An edit of the open account; a new provider or address drops its saved key (context.jsx changeAccount).
    pub(super) fn edit_open(&mut self, patch: &[(&str, String)], cx: &mut Context<Self>) {
        let Some(id) = self.acct_open.clone() else { return };
        let slot = format!("acct:{id}");
        let had_key = self.keys.get(&slot).and_then(Value::as_str).is_some_and(|k| !k.is_empty());
        let Some(moved) = edit_account(&mut self.accounts, &id, patch) else { return };
        self.acct_edited.insert(id.clone());
        self.settings_touched = true;
        self.save_accounts(cx);
        if racct_of(&self.raw_settings) == id {
            self.use_account(Some(id.as_str()), cx);
        }
        if moved && had_key {
            self.put_key(slot, String::new(), cx);
        }
        cx.notify();
    }

    pub(super) fn add_account(&mut self, cx: &mut Context<Self>) {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let id = new_account_id(&self.accounts, seed);
        self.accounts.push(json!({ "id": id, "name": "", "refine": "openai", "rurl": "", "rmodel": "" }));
        self.acct_added.insert(id.clone());
        self.settings_touched = true;
        self.save_accounts(cx);
        self.acct_open = Some(id);
        self.acct_dirty = true;
        cx.notify();
    }

    pub(super) fn test_account(&mut self, id: String, cx: &mut Context<Self>) {
        self.acct_tried.insert(id.clone(), None);
        // waits behind the pref writes still on their way (kit::in_pref_lane), as the web's flush()
        request(cx, Method::Post(json!({ "account": id })), "/api/prefs/test", move |page, answer, _| {
            page.acct_tried.insert(id, Some(answer.unwrap_or_else(|_| json!({ "result": "unreachable" }))));
        });
        cx.notify();
    }

    pub(super) fn delete_account(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let prompt = window.prompt(PromptLevel::Warning, &tx_with(cx, "ACC_DELETE_CONFIRM", &[name.as_str()]), None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| page.remove_account(&id, cx)).ok();
        })
        .detach();
    }

    /// Deleting the account in use leaves no AI in use; its key goes with it (context.jsx deleteAccount).
    pub(super) fn remove_account(&mut self, id: &str, cx: &mut Context<Self>) {
        self.accounts.retain(|a| a["id"] != id);
        self.acct_deleted.insert(id.to_string());
        self.settings_touched = true;
        self.save_accounts(cx);
        if racct_of(&self.raw_settings) == id {
            self.use_account(None, cx);
        }
        if self.acct_open.as_deref() == Some(id) {
            self.acct_open = None;
        }
        self.acct_tried.remove(id);
        self.put_key(format!("acct:{id}"), String::new(), cx);
        cx.notify();
    }

    pub(super) fn choose_language(&mut self, code: &'static str, cx: &mut Context<Self>) {
        self.lang_touched = true;
        self.lang_synced = true;
        self.lang_error = None;
        kit::pick_language(code, cx);
        request(cx, Method::Put(language_pref_body(code)), "/api/prefs", |page, answer, _| {
            page.lang_error = answer.err();
        });
    }

    pub(super) fn choose_theme(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.theme_touched = true;
        self.theme = id.to_string();
        theme::apply(id, cx);
        self.save_pref("vt-theme", id.to_string(), cx);
        cx.notify();
    }

    pub(super) fn toggle_feature(&mut self, code: &'static str, cx: &mut Context<Self>) {
        let id = kit::feature_id(code);
        let mut list: HashSet<String> = kit::hidden_list(cx).into_iter().collect();
        if !list.remove(&id) {
            list.insert(id);
        }
        let mut sorted: Vec<String> = list.into_iter().collect();
        sorted.sort();
        kit::set_hidden(sorted.clone(), cx);
        let id = kit::feature_id(code);
        let hide = sorted.contains(&id);
        self.hidden_wants.insert(id, hide);
        self.write_fresh(
            move |page, prefs, cx| {
                let list = fresh_hidden(prefs["values"]["vt-hidden"].as_str(), &page.hidden_wants);
                kit::set_hidden(list.clone(), cx);
                json!({ "values": { "vt-hidden": Value::Array(list.into_iter().map(|s| json!(s)).collect()).to_string() } })
            },
            cx,
        );
        cx.notify();
    }

    pub(super) fn load_config(&mut self, cx: &mut Context<Self>) {
        if self.loading_config {
            return;
        }
        self.loading_config = true;
        request(cx, Method::Get, "/api/config", |page, answer, cx| {
            page.loading_config = false;
            match answer {
                Ok(cfg) => {
                    page.apply_config(&cfg, false);
                    page.folders_error = None;
                    if !page.lang_touched && !page.lang_synced && !kit::language_picked(cx) {
                        if let Some(code) = parse_config_language(&cfg) {
                            kit::set_language(code, cx);
                        }
                    }
                }
                Err(e) => page.folders_error = Some(e),
            }
        });
    }

    pub(super) fn pick_folder(&mut self, field: FolderField, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    let chosen = path.to_string_lossy().into_owned();
                    this.update(cx, |page, cx| {
                        match field {
                            FolderField::Export => page.export_root = chosen,
                            FolderField::Import => page.import_root = chosen,
                            FolderField::Sub => {
                                page.exp = chosen;
                                page.settings_touched = true;
                                page.inputs_dirty = true;
                                page.save_common(cx);
                                cx.notify();
                                return;
                            }
                        }
                        page.folders_dirty = true;
                        page.folders_saved = false;
                        page.folders_error = None;
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.folders_error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    pub(super) fn pick_backup_file(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.bk_path = path.to_string_lossy().into_owned();
                        page.bk_inspect = None;
                        page.bk_msg = None;
                        page.inputs_dirty = true;
                        cx.notify();
                    })
                    .ok();
                }
            }
            _ => {}
        })
        .detach();
    }

    pub(super) fn save_folders(&mut self, reset: bool, cx: &mut Context<Self>) {
        if self.folders_saving {
            return;
        }
        let body = if reset {
            folders_body("", "", false)
        } else {
            folders_body(&self.export_root, &self.import_root, self.auto_export)
        };
        self.folders_saving = true;
        self.folders_saved = false;
        self.folders_error = None;
        cx.notify();
        request(cx, Method::Put(body), "/api/config", |page, answer, _| {
            page.folders_saving = false;
            match answer {
                Ok(cfg) => {
                    page.apply_config(&cfg, true);
                    page.folders_saved = true;
                    page.folders_error = None;
                }
                Err(e) => page.folders_error = Some(e),
            }
        });
    }

    pub(super) fn load_limits(&mut self, cx: &mut Context<Self>) {
        if self.loading_limits {
            return;
        }
        self.loading_limits = true;
        request(cx, Method::Get, "/api/limits", |page, answer, _| {
            page.loading_limits = false;
            match answer {
                Ok(val) => {
                    if let Some(parsed) = parse_limits(&val) {
                        page.limits = Some(parsed);
                        page.limits_error = None;
                    }
                }
                Err(e) => page.limits_error = Some(e),
            }
        });
    }

    pub(super) fn update_limits(&mut self, change: impl FnOnce(&mut ResourceLimits), cx: &mut Context<Self>) {
        if self.limits_saving {
            return;
        }
        let Some(state) = self.limits.as_mut() else {
            return;
        };
        let mut next = state.limits;
        let before = next;
        change(&mut next);
        state.limits = next;
        self.limits_saving = true;
        self.limits_error = None;
        cx.notify();
        request(cx, Method::Put(limits_body(next)), "/api/limits", move |page, answer, _| {
            page.limits_saving = false;
            match answer {
                Ok(val) => {
                    if let Some(parsed) = parse_limits(&val) {
                        page.limits = Some(parsed);
                    }
                    page.limits_error = None;
                }
                Err(e) => {
                    // the server kept the old values: show those, not the refused ones
                    if let Some(state) = page.limits.as_mut() {
                        state.limits = before;
                    }
                    page.limits_error = Some(e);
                }
            }
        });
    }

    pub(super) fn load_modules(&mut self, cx: &mut Context<Self>) {
        if self.loading_modules {
            return;
        }
        self.loading_modules = true;
        // a server without this API (plain Python) asks nothing, as on the web
        request(cx, Method::Get, "/api/modules/chosen", |page, answer, _| {
            page.chosen = answer.ok().and_then(|v| v["chosen"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()));
        });
        request(cx, Method::Get, "/api/modules", |page, answer, cx| {
            page.loading_modules = false;
            match answer {
                Ok(val) => {
                    if let Some(list) = parse_modules(&val) {
                        // a finished job: what it freed, and whether a part it needed is left unused
                        if std::mem::take(&mut page.module_finished) {
                            if let Some((id, requires)) = page.module_act.take() {
                                page.module_freed = list.iter().find(|m| m.id == id).map(|m| m.freed);
                                if page.module_removing {
                                    page.module_unused = unused_after(&requires, &list);
                                }
                            }
                        }
                        page.modules = Some(list);
                        page.modules_error = None;
                        page.next_gone(cx);
                    }
                }
                Err(e) => page.modules_error = Some(e),
            }
        });
    }

    pub(super) fn start_module_job(&mut self, method: Method, path: String, removing: bool, cx: &mut Context<Self>) {
        self.module_sending = true;
        self.module_removing = removing;
        self.module_freed = None;
        self.module_unused = None;
        self.module_finished = false;
        self.module_job = None;
        self.module_job_error = None;
        self.poll_token += 1;
        self.poll_fails = 0;
        cx.notify();

        request(cx, method, path, |page, answer, cx| {
            page.module_sending = false;
            match answer {
                Ok(val) => {
                    let id = text(&val, "id").to_string();
                    if id.is_empty() {
                        page.load_modules(cx);
                    } else {
                        page.module_job = Some(json!({ "id": id, "status": "running" }));
                        page.watch_module_job(id, cx);
                    }
                }
                Err(e) => page.module_job_error = Some(e),
            }
        });
    }

    /// Starts the download of every chosen part an update dropped; the next one starts when the parts list is read again.
    pub(super) fn restore_gone(&mut self, cx: &mut Context<Self>) {
        self.gone_queue = gone_parts(self.chosen.as_deref(), self.modules.as_deref().unwrap_or_default());
        self.chosen = None;
        request(cx, Method::Post(json!({ "id": "" })), "/api/modules/chosen", |_, _, _| {}); // answered, as FirstRun.jsx `forget`
        self.next_gone(cx);
    }

    pub(super) fn next_gone(&mut self, cx: &mut Context<Self>) {
        if self.module_busy() {
            return;
        }
        let list = self.modules.as_deref().unwrap_or_default();
        // a part an earlier one required came with it
        self.gone_queue.retain(|id| list.iter().any(|m| m.id == *id && !m.installed));
        if self.gone_queue.is_empty() {
            return;
        }
        let id = self.gone_queue.remove(0);
        let needs_license = self.needs_license(&id);
        self.install_module(id, needs_license, cx);
    }

    pub(super) fn install_module(&mut self, id: String, needs_license: bool, cx: &mut Context<Self>) {
        if self.module_busy() {
            return;
        }
        let agreed = self.agreed.contains(&id);
        if needs_license && !agreed {
            self.module_job_error = Some(tx(cx, "MUST_ACCEPT_LICENSE_BEFORE_DOWNLOADING").to_string());
            cx.notify();
            return;
        }
        self.module_act = Some((id.clone(), Vec::new()));
        self.start_module_job(Method::Post(install_module_body(&id, agreed)), "/api/modules".into(), false, cx);
    }

    /// `DELETE /api/modules/{id}`; a part another one needs answers 409 `PART_NEEDED_BY_REMOVE_THAT_FIRST`, shown as it is.
    pub(super) fn begin_remove(&mut self, id: String, cx: &mut Context<Self>) {
        if self.module_busy() {
            return;
        }
        let requires = self.modules.iter().flatten().find(|m| m.id == id).map(|m| m.requires.clone()).unwrap_or_default();
        let path = format!("/api/modules/{}", encode(&id));
        self.module_act = Some((id, requires));
        self.start_module_job(Method::Delete, path, true, cx);
    }

    pub(super) fn open_leftover(&mut self, path: String, cx: &mut Context<Self>) {
        request(cx, Method::Post(json!({ "path": path })), "/api/modules/cleanup/open", |page, answer, _| {
            if let Err(e) = answer {
                page.modules_error = Some(e);
            }
        });
    }

    pub(super) fn retry_leftovers(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Post(json!({ "path": "" })), "/api/modules/cleanup", |page, answer, cx| match answer {
            Ok(_) => page.load_modules(cx),
            Err(e) => page.modules_error = Some(e),
        });
    }

    pub(super) fn remove_module(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.module_busy() {
            return;
        }
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let shown_name = said(cx, &name);
        let prompt = window.prompt(
            PromptLevel::Warning,
            &tx_with(cx, "DELETE_ALONG_DOWNLOADED_MODEL_WILL_NEED", &[shown_name.as_ref()]),
            None,
            &[buttons[0].as_ref(), buttons[1].as_ref()],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| page.begin_remove(id, cx)).ok();
        })
        .detach();
    }

    pub(super) fn watch_module_job(&mut self, id: String, cx: &mut Context<Self>) {
        self.poll_token += 1;
        let token = self.poll_token;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                if page.poll_token != token || !page.module_job_live() {
                    return false;
                }
                let path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, path, move |page, answer, cx| {
                    if page.poll_token != token {
                        return;
                    }
                    match answer {
                        Ok(job) => {
                            page.poll_fails = 0;
                            let status = text(&job, "status");
                            if status == "error" {
                                page.module_job_error = Some(
                                    from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), &text(&job, "error")).to_string(),
                                );
                            } else {
                                page.module_job_error = None;
                            }
                            page.module_job = Some(job);
                            if status == "done" || status == "error" {
                                page.module_finished = status == "done";
                                page.load_modules(cx);
                            }
                        }
                        Err(e) => {
                            page.module_job_error = Some(e);
                            page.poll_fails += 1;
                            if page.poll_fails >= POLL_FAILS {
                                page.poll_token += 1; // the timer ends at its next tick
                                // no one will update the job any more: do not keep the buttons locked for ever
                                page.module_job = None;
                                page.load_modules(cx);
                            }
                        }
                    }
                });
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    pub(super) fn cancel_module_job(&mut self, id: String, cx: &mut Context<Self>) {
        let token = self.poll_token;
        let path = format!("/api/jobs/{}", encode(&id));
        request(cx, Method::Delete, format!("{path}?cancel=true"), move |page, answer, cx| {
            if let Err(e) = answer {
                page.module_job_error = Some(e);
                return;
            }
            request(cx, Method::Get, path, move |page, answer, cx| {
                if page.poll_token != token {
                    return;
                }
                match answer {
                    Ok(job) => {
                        if text(&job, "status") == "error" {
                            if !job["error"].as_str().unwrap_or_default().is_empty() || job["errorCode"].as_str().is_some() {
                                page.module_job_error = Some(
                                    from_server(cx, job["errorCode"].as_str(), job["errorArgs"].as_array().map(Vec::as_slice), &text(&job, "error")).to_string(),
                                );
                            }
                        }
                        page.module_job = Some(job);
                        page.load_modules(cx);
                    }
                    Err(e) => page.module_job_error = Some(e),
                }
            });
        });
    }
}

impl SettingsPage {
    pub(super) fn set_refine(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == self.refine {
            return;
        }
        self.refine = id.to_string();
        self.rmodel = String::new();
        self.rurl = String::new();
        // another provider is no longer the account in use: its key must not follow (context.jsx `set`)
        self.raw_settings.insert("racct".into(), json!(""));
        self.settings_touched = true;
        self.inputs_dirty = true;
        self.save_common(cx);
        self.rkey = key_for(&self.keys, "", &self.refine, &self.rurl);
        cx.notify();
    }
}
