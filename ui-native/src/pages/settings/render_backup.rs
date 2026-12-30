//! Render: backup, translated, keys/accounts, glossary, prefetch, export cards.
use super::*;

impl SettingsPage {
    pub(super) fn section_present(inspect: Option<&Value>, key: &str) -> bool {
        inspect.and_then(|v| v["sections"].as_array()).map(|a| a.iter().any(|s| s.as_str() == Some(key))).unwrap_or(false)
    }

    pub(super) fn backup_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);

        let out_parts: Vec<_> = PARTS
            .iter()
            .map(|(k, code)| {
                let on = self.bk_out.contains(*k);
                let label = if code.is_empty() { (*k).to_string() } else { tx(cx, code).to_string() };
                let text = Self::toggle_row(label, on);
                let key = (*k).to_string();
                div()
                    .id(SharedString::from(format!("settings-bk-out-{key}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(text)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if !page.bk_out.remove(&key) {
                            page.bk_out.insert(key.clone());
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let out_need_pass = self.bk_out.contains("secrets");

        let groups: Vec<_> = FILE_GROUPS
            .iter()
            .filter_map(|(group, code)| {
                let mine: Vec<Value> = self.bk_files.iter().filter(|i| i["group"].as_str() == Some(*group)).cloned().collect();
                if mine.is_empty() {
                    return None;
                }
                let ids: Vec<String> = mine.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).collect();
                let chosen: usize = ids.iter().filter(|id| self.bk_out_files.contains(*id)).count();
                let bytes: f64 = mine.iter().map(|i| i["size"].as_f64().unwrap_or(0.0)).sum();
                let word = if code.is_empty() { (*group).to_string() } else { tx(cx, code).to_string() };
                let head = tx_with(cx, "ITEMS", &[&word, &chosen.to_string(), &ids.len().to_string(), &mb(bytes)]);
                let all_on = chosen == ids.len();
                let rows: Vec<_> = mine
                    .iter()
                    .filter_map(|i| {
                        let id = i["id"].as_str()?.to_string();
                        let name = from_server(cx, i["nameCode"].as_str(), None, &text(i, "name")).to_string();
                        let size = mb(i["size"].as_f64().unwrap_or(0.0));
                        let on = self.bk_out_files.contains(&id);
                        let label = Self::toggle_row(format!("{name} ({size})"), on);
                        Some(
                            div()
                                .id(SharedString::from(format!("settings-bk-file-{id}")))
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(on, |d| d.bg(picked).text_color(accent))
                                .child(label)
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    if !page.bk_out_files.remove(&id) {
                                        page.bk_out_files.insert(id.clone());
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .collect();
                let ids_toggle = ids.clone();
                let gid = (*group).to_string();
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(div().text_sm().text_color(muted).child(head))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("settings-bk-all-{gid}")))
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(line)
                                        .cursor_pointer()
                                        .when(all_on, |d| d.bg(picked).text_color(accent))
                                        .child(Self::toggle_row(tx(cx, "ALL").to_string(), all_on))
                                        .on_click(cx.listener(move |page, _, _, cx| {
                                            let list = ids_toggle.clone();
                                            if page.bk_out_files.len() > 0 && list.iter().all(|id| page.bk_out_files.contains(id)) {
                                                for id in list {
                                                    page.bk_out_files.remove(&id);
                                                }
                                            } else {
                                                for id in list {
                                                    page.bk_out_files.insert(id);
                                                }
                                            }
                                            cx.notify();
                                        })),
                                )
                                .children(rows),
                        ),
                )
            })
            .collect();

        let inspect = self.bk_inspect.clone();
        let in_parts: Vec<_> = PARTS
            .iter()
            .filter(|(k, _)| Self::section_present(inspect.as_ref(), k))
            .map(|(k, code)| {
                let on = self.bk_in.contains(*k);
                let label = if code.is_empty() { (*k).to_string() } else { tx(cx, code).to_string() };
                let text = Self::toggle_row(label, on);
                let key = (*k).to_string();
                div()
                    .id(SharedString::from(format!("settings-bk-in-{key}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(text)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if !page.bk_in.remove(&key) {
                            page.bk_in.insert(key.clone());
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let in_rows: Vec<_> = inspect
            .as_ref()
            .and_then(|v| v["items"].as_array().cloned())
            .map(|a| {
                a.iter()
                    .filter_map(|i| {
                        let id = i["id"].as_str()?.to_string();
                        let name = from_server(cx, i["nameCode"].as_str(), None, &text(i, "name")).to_string();
                        let size = mb(i["size"].as_f64().unwrap_or(0.0));
                        let on = self.bk_in_files.contains(&id);
                        // an item holding program-like files says so before it is ticked (BackupCard.jsx:22)
                        let programs = match i["programs"].as_u64().unwrap_or(0) {
                            0 => String::new(),
                            n => format!(" {}", tx_with(cx, "PROGRAM_LIKE_FILES", &[&n.to_string()])),
                        };
                        Some(
                            div()
                                .id(SharedString::from(format!("settings-bk-infile-{id}")))
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(on, |d| d.bg(picked).text_color(accent))
                                .child(Self::toggle_row(format!("{name} ({size}){programs}"), on))
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    if !page.bk_in_files.remove(&id) {
                                        page.bk_in_files.insert(id.clone());
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let in_agents = Self::section_present(inspect.as_ref(), "agents");
        let in_secrets = Self::section_present(inspect.as_ref(), "secrets");
        let rights = self.bk_rights;
        let busy = self.bk_busy.clone();
        let msg_lines: Vec<Div> = self
            .bk_msg
            .clone()
            .map(|(ok, m)| {
                m.lines()
                    .map(move |l| {
                        div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(l.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let can_export = (!self.bk_out.is_empty() || !self.bk_out_files.is_empty()) && busy.is_none();
        let can_import = (!self.bk_in.is_empty() || !self.bk_in_files.is_empty()) && busy.is_none();
        let path_empty = self.bk_path.trim().is_empty();

        Self::card_shell(tx(cx, "BACKUP_AND_MIGRATION"), cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "CHOOSE_ITEMS_TO_EXPORT")))
            .child(div().flex().flex_wrap().gap_2().children(out_parts))
            .when(out_need_pass, |d| d.child(div().w(px(260.)).child(Input::new(&self.bk_pass_in).small().content_type(InputContentType::Password).w_full())))
            .children(groups)
            .child(
                Button::new("settings-bk-export")
                    .label(tx(cx, "EXPORT_FILE"))
                    .disabled(!can_export)
                    .on_click(cx.listener(|page, _, _, cx| page.export_backup(cx))),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "IMPORT_FROM_ZIP_JSON_FILE")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(160.)).child(Input::new(&self.bk_path_in).small().w_full()))
                    .child(
                        Button::new("settings-bk-pick")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_backup_file(cx))),
                    )
                    .child(
                        Button::new("settings-bk-open")
                            .label(tx(cx, "READ_FILE"))
                            .disabled(busy.is_some() || path_empty)
                            .on_click(cx.listener(|page, _, _, cx| page.inspect_backup(cx))),
                    ),
            )
            .when(inspect.is_some(), |d| {
                d.child(div().flex().flex_wrap().gap_2().children(in_parts)).child(div().flex().flex_wrap().gap_2().children(in_rows)).when(in_agents, |x| {
                    x.child(
                        div()
                            .id("settings-bk-rights")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(line)
                            .cursor_pointer()
                            .when(rights, |d| d.bg(picked).text_color(accent))
                            .child(Self::toggle_row(tx(cx, "ALSO_RESTORE_AGENT_PERMISSIONS_LIMITS_ONLY").to_string(), rights))
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.bk_rights = !page.bk_rights;
                                cx.notify();
                            })),
                    )
                }).when(in_secrets, |d| d.child(div().w(px(260.)).child(Input::new(&self.bk_in_pass_in).small().content_type(InputContentType::Password).w_full()))).child(
                    Button::new("settings-bk-import")
                        .primary()
                        .label(tx(cx, "IMPORT"))
                        .disabled(!can_import)
                        .on_click(cx.listener(|page, _, window, cx| page.import_backup(window, cx))),
                )
            })
            .children(busy.map(|b| div().text_sm().text_color(muted).child(b)))
            .children(msg_lines)
            .child(div().text_sm().text_color(muted).child(tx(cx, "EXPORT_GOES_OUTPUT_FOLDER_DATA_ONLY")))
    }

    pub(super) fn translated_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground);
        let on = self.accents;
        Self::card_shell(tx(cx, "TRANSLATED_TEXT"), cx)
            .child(
                div()
                    .id("settings-accents")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(Self::toggle_row(tx(cx, "WITH_DIACRITICS").to_string(), on))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.accents = !page.accents;
                        page.settings_touched = true;
                        page.save_common(cx);
                        cx.notify();
                    })),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "UNTICK_WRITE_SUBTITLES_VIDEO_TEXT_IMAGE")))
    }

    pub(super) fn keys_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (picked, accent, muted, danger) = (theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let active = self.refine.clone();
        let chips: Vec<_> = std::iter::once(("", tx(cx, "DO_NOT_USE")))
            .chain(PROVIDERS.iter().map(|(id, label)| (*id, tx(cx, label))))
            .map(|(id, label)| {
                let on = active == id;
                let mine = id.to_string();
                div()
                    .id(SharedString::from(format!("settings-refine-{}", if id.is_empty() { "none" } else { id })))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(label)
                    .on_click(cx.listener(move |page, _, _, cx| page.set_refine(&mine, cx)))
            })
            .collect();
        let detail = (!self.refine.is_empty()).then(|| {
            let row = |label: SharedString, input: &Entity<InputState>| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(220.)).text_sm().text_color(muted).child(label))
                    .child(div().flex_1().min_w(px(140.)).child(Input::new(input).small().w_full()))
            };
            let row_pw = |label: SharedString, input: &Entity<InputState>| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(220.)).text_sm().text_color(muted).child(label))
                    .child(div().flex_1().min_w(px(140.)).child(Input::new(input).small().content_type(InputContentType::Password).w_full()))
            };
            // an account in use is edited on its own box below (TranslationPage.jsx)
            let loose = racct_of(&self.raw_settings).is_empty();
            div()
                .flex()
                .flex_col()
                .gap_2()
                .when(loose, |d| d.child(row(tx(cx, "MODEL_EMPTY_DEFAULT"), &self.rmodel_in)).child(row(tx(cx, "BASE_URL_OPTIONAL"), &self.rurl_in)))
                .child(row_pw(tx(cx, "API key"), &self.rkey_in))
                .child(
                div().text_sm().text_color(muted).child(tx(cx, "STORED_ENCRYPTED_ON_THIS_MACHINE")),
            )
        });
        let word_text = tx(cx, "TEXT").to_string();
        Self::card_shell(tx(cx, "IMPROVE_WORDING_WITH_EXTERNAL_AI"), cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "PROVIDER")))
            .child(div().flex().flex_wrap().gap_2().children(chips))
            .children(detail)
            .child(self.accounts_box(cx))
            .children(self.settings_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(div().text_sm().text_color(muted).child(tx_with(cx, "AFTER_RAW_TRANSLATION_ONLY_NO_IMAGES", &[word_text.as_str()])))
    }

    /// Named AI accounts (TranslationPage.jsx Accounts + AccountSwitch): the one in use, then one box per account.
    pub(super) fn accounts_box(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let racct = racct_of(&self.raw_settings).to_string();
        let chip = |key: String, label: SharedString, on: bool| {
            div()
                .id(SharedString::from(key))
                .px_3()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(line)
                .cursor_pointer()
                .when(on, |d| d.bg(picked).text_color(accent))
                .child(label)
        };
        let switch: Vec<_> = std::iter::once((String::new(), tx(cx, "DO_NOT_USE")))
            .chain(self.accounts.iter().map(|a| (a["id"].as_str().unwrap_or_default().to_string(), account_name(a, cx))))
            .map(|(id, label)| {
                let on = id == racct;
                chip(format!("settings-acct-pick-{}", if id.is_empty() { "none" } else { id.as_str() }), label, on)
                    .on_click(cx.listener(move |page, _, _, cx| page.use_account((!id.is_empty()).then_some(id.as_str()), cx)))
            })
            .collect();
        let row = |label: SharedString, value: AnyElement| {
            div().flex().items_center().gap_2().child(div().w(px(220.)).text_sm().text_color(muted).child(label)).child(div().flex_1().min_w(px(140.)).child(value))
        };
        let boxes: Vec<Div> = self
            .accounts
            .iter()
            .map(|a| {
                let id = a["id"].as_str().unwrap_or_default().to_string();
                let field = |k: &str| a[k].as_str().unwrap_or_default().to_string();
                let on = id == racct;
                let open = self.acct_open.as_deref() == Some(id.as_str());
                let name = account_name(a, cx);
                let has_key = self.keys.get(&format!("acct:{id}")).and_then(Value::as_str).is_some_and(|k| !k.is_empty());
                let head_id = id.clone();
                let head = div()
                    .id(SharedString::from(format!("settings-acct-open-{id}")))
                    .cursor_pointer()
                    .text_color(accent)
                    .child(if on { format!("{name} · {}", tx(cx, "IN_USE")) } else { name.to_string() })
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.acct_open = if page.acct_open.as_deref() == Some(head_id.as_str()) { None } else { Some(head_id.clone()) };
                        page.acct_dirty = true;
                        cx.notify();
                    }));
                let provider = field("refine");
                let body = if open {
                    let providers: Vec<_> = PROVIDERS
                        .iter()
                        .map(|(pid, label)| {
                            chip(format!("settings-acct-refine-{id}-{pid}"), tx(cx, label), provider == *pid).on_click(cx.listener(move |page, _, _, cx| {
                                page.edit_open(&[("refine", pid.to_string()), ("rurl", String::new()), ("rmodel", String::new())], cx);
                                page.acct_dirty = true;
                            }))
                        })
                        .collect();
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(row(tx(cx, "NAME"), Input::new(&self.acct_name_in).small().w_full().into_any_element()))
                        .child(row(tx(cx, "PROVIDER"), div().flex().flex_wrap().gap_1().children(providers).into_any_element()))
                        .child(row(tx(cx, "MODEL_EMPTY_DEFAULT"), Input::new(&self.acct_model_in).small().w_full().into_any_element()))
                        .child(row(tx(cx, "BASE_URL_OPTIONAL"), Input::new(&self.acct_url_in).small().w_full().into_any_element()))
                        .child(row(tx(cx, "API key"), Input::new(&self.acct_key_in).small().content_type(InputContentType::Password).w_full().into_any_element()))
                } else {
                    let shown = |v: String| div().text_sm().child(v).into_any_element();
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(row(tx(cx, "PROVIDER"), div().text_sm().child(provider_label(&provider, cx)).into_any_element()))
                        .child(row(tx(cx, "MODEL_EMPTY_DEFAULT"), shown(field("rmodel"))))
                        .child(row(tx(cx, "BASE_URL_OPTIONAL"), shown(field("rurl"))))
                        .child(row(tx(cx, "API key"), shown(if has_key { KEY_MASK.to_string() } else { String::new() })))
                };
                let tried = self.acct_tried.get(&id);
                let busy = matches!(tried, Some(None));
                let said_line = tried.map(|r| match r {
                    None => div().text_sm().text_color(muted).child(tx(cx, "ACC_TESTING")),
                    Some(r) => {
                        let (code, arg) = tested_code(r);
                        div().text_sm().text_color(if code == "ACC_RESULT_OK" { accent } else { danger }).child(tx_with(cx, code, &[arg.as_str()]))
                    }
                });
                let (use_id, test_id, del_id, del_name) = (id.clone(), id.clone(), id.clone(), name.to_string());
                let buttons = div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new(SharedString::from(format!("settings-acct-use-{id}")))
                            .small()
                            .label(if on { tx(cx, "IN_USE") } else { tx(cx, "ACC_USE") })
                            .disabled(on)
                            .on_click(cx.listener(move |page, _, _, cx| page.use_account(Some(use_id.as_str()), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("settings-acct-test-{id}")))
                            .small()
                            .label(tx(cx, "ACC_TEST"))
                            .disabled(busy)
                            .on_click(cx.listener(move |page, _, _, cx| page.test_account(test_id.clone(), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("settings-acct-del-{id}")))
                            .small()
                            .label(tx(cx, "DELETE"))
                            .on_click(cx.listener(move |page, _, window, cx| page.delete_account(del_id.clone(), del_name.clone(), window, cx))),
                    );
                div().flex().flex_col().gap_2().p_3().rounded_md().border_1().border_color(line).child(head).child(body).child(buttons).children(said_line)
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().text_color(muted).child(tx(cx, "ACC_SWITCH")))
            .child(div().flex().flex_wrap().gap_2().children(switch))
            .children(boxes)
            .child(Button::new("settings-acct-add").small().label(tx(cx, "ACC_ADD")).on_click(cx.listener(|page, _, _, cx| page.add_account(cx))))
            .child(div().text_sm().text_color(muted).child(tx(cx, "ACC_HINT")))
    }

    pub(super) fn glossary_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        Self::card_shell(tx(cx, "GLOSSARY"), cx)
            .child(div().h(px(110.)).w_full().child(Textarea::new(&self.gloss_in).h(px(110.))))
            .child(div().text_sm().text_color(muted).child(tx(cx, "REPLACE_EXACT_PHRASES_CASE_INSENSITIVE_VIDEO")))
    }

    /// Một hàng chọn ngôn ngữ cho trang prefetch (which: 0 = gốc, 1 = đích), gồm cả "tự nhận".
    pub(super) fn pf_lang_chips(&self, cx: &mut Context<Self>, which: u8) -> Vec<AnyElement> {
        let theme = cx.theme();
        let (line, picked, accent) = (theme.border, theme.secondary, theme.primary);
        let current = if which == 0 { self.pf_src.clone() } else { self.pf_tgt.clone() };
        let list: Vec<(&'static str, SharedString)> = std::iter::once(("", lang_label("", cx)))
            .chain(LANGS.iter().map(|(code, name)| (*code, name.show(cx))))
            .collect();
        list.into_iter()
            .map(move |(cc, label)| {
                let on = current == cc;
                div()
                    .id(SharedString::from(format!("settings-pf{which}-{cc}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(label)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if which == 0 {
                            page.pf_src = cc.to_string();
                        } else {
                            page.pf_tgt = cc.to_string();
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect()
    }

    pub(super) fn prefetch_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground);
        let src = self.pf_lang_chips(cx, 0);
        let tgt = self.pf_lang_chips(cx, 1);
        let model = self.pf_model.clone();
        let models: Vec<_> = MODELS
            .iter()
            .map(|m| {
                let on = *m == model;
                let name = (*m).to_string();
                div()
                    .id(SharedString::from(format!("settings-pfmodel-{name}")))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(name)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.pf_model = m.to_string();
                        cx.notify();
                    }))
            })
            .collect();
        let body = json!({ "src": self.pf_src, "tgt": self.pf_tgt, "model": self.pf_model });

        Self::card_shell(tx(cx, "PRE_DOWNLOAD_MODELS_OFFLINE_USE"), cx)
            .child(div().flex().flex_wrap().gap_1().children(src))
            .child(div().flex().flex_wrap().gap_1().children(tgt))
            .child(div().flex().flex_wrap().gap_1().children(models))
            .child(
                Button::new("settings-prefetch")
                    .primary()
                    .label(tx(cx, "SAVE_TO_THIS_COMPUTER"))
                    .disabled(self.aux_busy())
                    .on_click(cx.listener(move |page, _, _, cx| page.start_aux(AuxKind::Prefetch, Method::Post(body.clone()), "/api/prefetch".into(), cx))),
            )
            .children(self.aux_panel(AuxKind::Prefetch, cx))
            .child(div().text_sm().text_color(muted).child(tx(cx, "DOWNLOAD_ONCE_WHILE_ONLINE_AFTER_LANGUAGE")))
    }

    pub(super) fn export_card(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let root: SharedString = if self.export_root.is_empty() { "…".into() } else { self.export_root.clone().into() };
        let preview = name_preview(&self.name);
        Self::card_shell(tx(cx, "FILE_EXPORT_PATTERN"), cx)
            .child(div().text_sm().text_color(muted).child(tx(cx, "SUBFOLDER_CUSTOM_PATH_JOBS_RUN_FROM")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(140.)).child(Input::new(&self.exp_in).small().w_full()))
                    .child(
                        Button::new("settings-pick-exp")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_folder(FolderField::Sub, cx))),
                    ),
            )
            .child(div().text_sm().text_color(muted).child(tx_with(cx, "NAME_SUBFOLDER_CREATED", &[root.as_ref()])))
            .child(div().text_sm().text_color(muted).child(tx(cx, "OUTPUT_FILE_NAMING_PATTERN_DEFAULT_EVERY")))
            .child(div().w(px(320.)).child(Input::new(&self.name_in).small().w_full()))
            .child(div().text_sm().text_color(muted).child(tx_with(
                cx,
                "USE_ORIGINAL_FILE_NAME_TARGET_LANGUAGE",
                &["{name}", "{lang}", "{type}", "{date}", "{time}", "{job}", &preview],
            )))
    }
}
