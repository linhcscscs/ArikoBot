//! Render: Part wrapper, card shell, language/theme/license/features/folders/limits cards.
use super::*;

impl Render for Part {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let part = self.part;
        self.page.update(cx, |page, _| page.part = part);
        self.page.clone()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
            self.load_missing(cx);
        }
        self.seen = Some(Instant::now());
        self.sync_inputs(window, cx);
        self.ask_programs(window, cx);

        // only the cards of the page shown are built: a card that reads the server does so when it is seen
        let mut cards: Vec<gpui::AnyElement> = Vec::new();
        for card in PARTS_OF_SYSTEM[self.part.min(3)] {
            cards.push(match card {
                Card::Language => self.language_card(cx).into_any_element(),
                Card::Theme => self.theme_card(cx).into_any_element(),
                Card::Translated => self.translated_card(cx).into_any_element(),
                Card::Keys => self.keys_card(cx).into_any_element(),
                Card::Glossary => self.glossary_card(cx).into_any_element(),
                Card::Prefetch => self.prefetch_card(cx).into_any_element(),
                Card::Export => self.export_card(cx).into_any_element(),
                Card::Features => self.features_card(cx).into_any_element(),
                Card::Folders => self.folders_card(cx).into_any_element(),
                Card::Libraries => self.libraries_card(cx).into_any_element(),
                Card::Modules => self.modules_card(cx).into_any_element(),
                Card::Limits => self.limits_card(cx).into_any_element(),
                Card::Update => self.update_card(cx).into_any_element(),
                Card::Portal => self.portal_card(cx).into_any_element(),
                Card::Backup => self.backup_card(cx).into_any_element(),
            });
        }
        div().flex().flex_col().gap_4().children(cards)
    }
}

impl SettingsPage {
    pub(super) fn card_shell(title: SharedString, cx: &App) -> Div {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .child(div().text_sm().text_color(theme.muted_foreground).child(title))
    }

    pub(super) fn language_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);
        let active = kit::language(cx);

        let chips: Vec<_> = LANGUAGES
            .iter()
            .map(|&(code, name)| {
                let on = code == active;
                div()
                    .id(SharedString::from(format!("settings-lang-{code}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .when(on, |d| d.bg(picked).text_color(accent))
                    .child(SharedString::from(name))
                    .on_click(cx.listener(move |page, _, _, cx| page.choose_language(code, cx)))
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().text_color(muted).child(tx(cx, "INTERFACE_LANGUAGE")))
            .child(div().flex().flex_wrap().gap_2().children(chips))
            .children(self.lang_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
    }

    pub(super) fn theme_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chips: Vec<_> = THEMES
            .iter()
            .map(|(id, code, colors)| {
                let on = *id == self.theme;
                let dots: Vec<_> = colors.iter().map(|c| div().size_3().mr_1().rounded_full().bg(gpui::rgb(*c))).collect();
                div()
                    .id(SharedString::from(format!("settings-theme-{id}")))
                    .flex()
                    .items_center()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .cursor_pointer()
                    .when(on, |d| d.bg(cx.theme().secondary).text_color(cx.theme().primary))
                    .children(dots)
                    .child(tx(cx, code))
                    .on_click(cx.listener(move |page, _, _, cx| page.choose_theme(id, cx)))
            })
            .collect();
        Self::card_shell(tx(cx, "THEME"), cx).child(div().flex().flex_wrap().gap_2().children(chips))
    }

    /// Is a licence to accept before this part downloads (its own or a required part's)?
    pub(super) fn needs_license(&self, id: &str) -> bool {
        let list = self.modules.as_deref().unwrap_or_default();
        list.iter().any(|m| m.id == id && !m.installed) && !licensed(id, list).is_empty()
    }

    /// Every licence that applies to a download and the one "I agree" for it; None when nothing needs accepting.
    /// Shared by the parts card and the features card.
    pub(super) fn licence_box(&self, id: &str, cx: &mut Context<Self>) -> Option<Div> {
        if !self.needs_license(id) {
            return None;
        }
        let (line, picked, accent, muted) = {
            let theme = cx.theme();
            (theme.border, theme.secondary, theme.primary, theme.muted_foreground)
        };
        let list = self.modules.as_deref().unwrap_or_default();
        let licences: Vec<(String, String)> = licensed(id, list)
            .iter()
            .map(|p| (from_server(cx, p.name_code.as_deref(), None, &p.name).to_string(), said(cx, &p.license).to_string()))
            .collect();
        let agreed = self.agreed.contains(id);
        let agree_id = id.to_string();
        let label: SharedString = format!("{} {}", if agreed { "✓" } else { "☐" }, tx(cx, "I_AGREE")).into();
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .children(licences.iter().map(|(n, l)| {
                    let shown: SharedString = if licences.len() > 1 { format!("{n}: {l}").into() } else { l.clone().into() };
                    div().text_sm().text_color(muted).child(shown)
                }))
                .child(
                    div()
                        .id(SharedString::from(format!("settings-mod-agree-{id}")))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(line)
                        .cursor_pointer()
                        .when(agreed, |d| d.bg(picked).text_color(accent))
                        .child(label)
                        .on_click(cx.listener(move |page, _, _, cx| {
                            if !page.agreed.remove(&agree_id) {
                                page.agreed.insert(agree_id.clone());
                            }
                            cx.notify();
                        })),
                ),
        )
    }

    /// Under a feature: "Needs: <part> (optional) · N MB on disk | not downloaded", Download / Delete for each part
    /// the feature names. The same install and remove as the parts card (FeaturesCard.jsx `need`).
    pub(super) fn feature_needs(&self, code: &'static str, cx: &mut Context<Self>) -> Option<Div> {
        let list = self.modules.as_deref()?;
        let shown = feature_parts(&needs_of(&kit::feature_id(code)), list);
        if shown.is_empty() {
            return None;
        }
        let (muted, accent) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.primary)
        };
        let busy = self.module_busy();
        let mut parts: Vec<Div> = Vec::new();
        for (m, optional) in shown {
            let name = from_server(cx, m.name_code.as_deref(), None, &m.name);
            let label = if optional { tx_with(cx, "SY_OPTIONAL_PART", &[name.as_ref()]) } else { name };
            let state = if m.installed { tx_with(cx, "SY_DISK_MB", &[&m.disk.to_string()]) } else { tx(cx, "SY_NOT_DOWNLOADED") };
            let id = m.id.clone();
            let raw_name = m.name.clone();
            let needs_license = self.needs_license(&id);
            let agreed = self.agreed.contains(&id);
            let button = if m.installed {
                m.removable.then(|| {
                    Button::new(SharedString::from(format!("settings-feat-del-{code}-{id}")))
                        .small()
                        .label(tx(cx, "DELETE"))
                        .disabled(busy)
                        .on_click(cx.listener(move |page, _, window, cx| page.remove_module(id.clone(), raw_name.clone(), window, cx)))
                })
            } else {
                Some(
                    Button::new(SharedString::from(format!("settings-feat-add-{code}-{id}")))
                        .small()
                        .when(!busy && (!needs_license || agreed), |b| b.primary())
                        .label(tx(cx, "DOWNLOAD"))
                        .on_click({
                            let id = id.clone();
                            cx.listener(move |page, _, _, cx| page.install_module(id.clone(), needs_license, cx))
                        }),
                )
            };
            let licence = self.licence_box(&m.id, cx);
            parts.push(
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
                            .child(div().text_sm().text_color(muted).child(format!("{label} · {state}")))
                            .children(button),
                    )
                    .children(licence),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .pl_3()
                .child(div().text_sm().text_color(accent).child(tx(cx, "SY_NEEDS_PARTS")))
                .children(parts),
        )
    }

    pub(super) fn features_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (muted, danger) = {
            let theme = cx.theme();
            (theme.muted_foreground, theme.danger)
        };
        let rows: Vec<_> = crate::pages::PAGES
            .iter()
            .map(|(code, _)| *code)
            .filter(|code| !kit::feature_fixed(code))
            .map(|code| {
                let on = !kit::hidden(code, cx);
                let label = Self::toggle_row(tx(cx, code).to_string(), on);
                let chip = div()
                    .id(SharedString::from(format!("settings-feature-{code}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .cursor_pointer()
                    .when(on, |d| d.bg(cx.theme().secondary).text_color(cx.theme().primary))
                    .when(!on, |d| d.text_color(muted))
                    .child(label)
                    .on_click(cx.listener(move |page, _, _, cx| page.toggle_feature(code, cx)));
                div().flex().flex_col().gap_1().child(div().flex().child(chip)).children(self.feature_needs(code, cx))
            })
            .collect();
        Self::card_shell(tx(cx, "MODULES_AND_FEATURES"), cx)
            .child(div().flex().flex_col().gap_2().children(rows))
            .children(self.settings_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(self.module_job_panel(cx))
            .children(self.unused_question(cx))
            .children(self.leftovers_box(cx))
            .child(div().text_sm().text_color(muted).child(tx(cx, "TURNING_OFF_ONLY_HIDES_TAB_BROWSER")))
    }

    pub(super) fn folders_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);

        let export_empty = self.export_root.is_empty();
        let export_label: SharedString = if export_empty { "…".into() } else { self.export_root.clone().into() };
        let import_empty = self.import_root.is_empty();
        let import_label: SharedString = if import_empty { r"C:\Videos".into() } else { self.import_root.clone().into() };
        let data_dir = if self.data_dir.is_empty() { "…" } else { self.data_dir.as_str() };
        let hint = tx_with(cx, "APPLIES_EVERY_BROWSER_OPENING_APP_MACHINE", &[data_dir]);

        let auto_on = self.auto_export;
        let auto_label: SharedString = format!("{} {}", if auto_on { "✓" } else { "☐" }, tx(cx, "AUTOMATICALLY_COPY_EVERY_RESULT_FOLDER")).into();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().text_color(muted).child(tx(cx, "FOLDER")))
            .child(div().text_sm().text_color(muted).child(tx(cx, "OUTPUT_FOLDER")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        Button::new("settings-pick-export")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_folder(FolderField::Export, cx))),
                    )
                    .child(div().flex_1().when(export_empty, |d| d.text_color(muted)).child(export_label)),
            )
            .child(
                div().flex().child(
                    div()
                        .id("settings-auto-export")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(line)
                        .cursor_pointer()
                        .when(auto_on, |d| d.bg(picked).text_color(accent))
                        .child(auto_label)
                        .on_click(cx.listener(|page, _, _, cx| {
                            page.auto_export = !page.auto_export;
                            page.folders_dirty = true;
                            page.folders_saved = false;
                            cx.notify();
                        })),
                ),
            )
            .child(div().text_sm().text_color(muted).child(tx(cx, "IMPORT_FOLDER_OPENED_WHEN_CLICK_CHOOSE")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        Button::new("settings-pick-import")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_folder(FolderField::Import, cx))),
                    )
                    .child(div().flex_1().when(import_empty, |d| d.text_color(muted)).child(import_label)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("settings-save-folders")
                            .primary()
                            .label(tx(cx, if self.folders_saving { "SENDING" } else { "SAVE_FOLDER" }))
                            .on_click(cx.listener(|page, _, _, cx| page.save_folders(false, cx))),
                    )
                    .child(
                        Button::new("settings-reset-folders")
                            .label(tx(cx, "RESET_TO_DEFAULT"))
                            .on_click(cx.listener(|page, _, _, cx| page.save_folders(true, cx))),
                    ),
            )
            .when(self.folders_saved, |d| d.child(div().text_sm().text_color(accent).child(tx(cx, "SAVED_READY_TO_USE"))))
            .children(self.folders_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .child(div().text_sm().text_color(muted).child(hint))
    }

    pub(super) fn limits_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, danger) = (theme.border, theme.secondary, theme.primary, theme.muted_foreground, theme.danger);

        let body = self.limits.as_ref().map(|state| {
            let cores_text = state.cores.to_string();
            let nvidia = if state.nvidia { " · card NVIDIA" } else { "" };
            let amd = if state.amd { " · card AMD" } else { "" };
            let hw = tx_with(cx, "THIS_MACHINE_HAS_CPU_THREADS", &[&cores_text, nvidia, amd]);

            let threads_label: SharedString = if state.limits.threads == 0 {
                tx(cx, "ALL")
            } else {
                state.limits.threads.to_string().into()
            };

            let threads_panel = self.threads_open.then(|| {
                let choices: Vec<_> = (0..=state.cores)
                    .map(|t| {
                        let label: SharedString = if t == 0 { tx(cx, "ALL") } else { t.to_string().into() };
                        let on = state.limits.threads == t;
                        div()
                            .id(SharedString::from(format!("settings-threads-{t}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(label)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.threads_open = false;
                                page.update_limits(|l| l.threads = t, cx);
                            }))
                    })
                    .collect();
                div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(choices)
            });

            let job_chips: Vec<_> = (1..=8u32)
                .map(|n| {
                    let on = state.limits.max_jobs == n;
                    div()
                        .id(SharedString::from(format!("settings-maxjobs-{n}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(line)
                        .cursor_pointer()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(SharedString::from(n.to_string()))
                        .on_click(cx.listener(move |page, _, _, cx| page.update_limits(|l| l.max_jobs = n, cx)))
                })
                .collect();

            let low_on = state.limits.low_priority;
            let low_label: SharedString = format!("{} {}", if low_on { "✓" } else { "☐" }, tx(cx, "LOW_PRIORITY_LESS_LAG_WHILE_DOING")).into();
            let gpu_on = state.limits.gpu;
            let gpu_label: SharedString = format!("{} {}", if gpu_on { "✓" } else { "☐" }, tx(cx, "USE_THE_GPU")).into();
            let has_amd = state.amd;

            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_sm().text_color(muted).child(hw))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(tx(cx, "CPU_THREADS_ALLOWED")))
                        .child(
                            div()
                                .id("settings-threads-btn")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(self.threads_open, |d| d.bg(picked).text_color(accent))
                                .child(threads_label)
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.threads_open = !page.threads_open;
                                    cx.notify();
                                })),
                        ),
                )
                .children(threads_panel)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(tx(cx, "CONCURRENT_JOBS")))
                        .children(job_chips),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            div()
                                .id("settings-low-priority")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(low_on, |d| d.bg(picked).text_color(accent))
                                .child(low_label)
                                .on_click(cx.listener(|page, _, _, cx| page.update_limits(|l| l.low_priority = !l.low_priority, cx))),
                        )
                        .child(
                            div()
                                .id("settings-use-gpu")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(line)
                                .cursor_pointer()
                                .when(gpu_on, |d| d.bg(picked).text_color(accent))
                                .child(gpu_label)
                                .on_click(cx.listener(|page, _, _, cx| page.update_limits(|l| l.gpu = !l.gpu, cx))),
                        ),
                )
                .when(has_amd, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "AMD_GPU_VIDEO_EXPORT_ACCELERATED_AMF"))))
                .child(div().text_sm().text_color(muted).child(tx(cx, "APPLIES_JOBS_STARTED_AFTER_CHANGE_RAM")))
        });

        let loading = self.limits.is_none() && self.limits_error.is_none();

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(line)
            .child(div().text_sm().text_color(muted).child(tx(cx, "RESOURCE_LIMITS")))
            .when(loading, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "CHECKING"))))
            .children(self.limits_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(body)
    }
}
