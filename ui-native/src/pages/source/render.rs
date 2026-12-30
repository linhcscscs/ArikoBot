//! Render: page body, sheet rows, preset/source/language cards.
use super::*;

impl Source {
    /// The inside of a sheet row: the controls only, the row draws the frame and the title.
    pub(super) fn body() -> gpui::Div {
        div().flex().flex_col().gap_2()
    }

    /// One row of the job sheet: a header with number, title and the summary (or the error), the controls below when unfolded.
    pub(super) fn sheet_row(&self, n: usize, title: &str, sum: String, body: Option<AnyElement>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted_bg, muted, danger, panel) = (theme.muted, theme.muted_foreground, theme.danger, theme.secondary);
        let open = self.rows_open[n - 1];
        let error = self.error.clone().filter(|_| self.bad_row == Some(n));
        let line = if error.is_some() { danger } else { theme.border };
        let title = tx(cx, title);
        let header = div()
            .id(SharedString::from(format!("vrow-{n}")))
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .cursor_pointer()
            .child(
                div()
                    .size(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(muted_bg)
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(n.to_string()),
            )
            .child(div().flex_none().text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(if error.is_some() { danger } else { muted })
                    .child(error.clone().unwrap_or(sum)),
            )
            .child(div().flex_none().text_color(muted).child(if open { "\u{25be}" } else { "\u{25b8}" }))
            .on_click(cx.listener(move |page, _, _, cx| {
                page.rows_open[n - 1] = !page.rows_open[n - 1];
                cx.notify();
            }));
        div()
            .flex()
            .flex_col()
            .rounded_md()
            .bg(panel)
            .border_1()
            .border_color(line)
            .child(header)
            .children(body.filter(|_| open).map(|b| {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_3()
                    .pb_3()
                    .children(error.map(|e| div().text_sm().text_color(danger).child(e)))
                    .child(b)
            }))
    }

    pub(super) fn preset_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent) = (theme.border, theme.muted, theme.primary);
        let active_key = self.presets.contains_key(&self.preset_name).then(|| self.preset_name.clone());
        let trigger_label: SharedString = active_key.clone().map(Into::into).unwrap_or_else(|| "— preset —".into());
        let can_save = !self.preset_name.trim().is_empty();
        let can_delete = active_key.is_some();
        let open = self.open == Some(OpenMenu::Preset);

        let dropdown = open.then(|| {
            let mut items = Vec::new();
            items.push(
                div()
                    .id("preset-item-none")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(active_key.is_none(), |d| d.bg(picked).text_color(accent))
                    .child("— preset —")
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.preset_name.clear();
                        page.inputs_dirty = true;
                        page.open = None;
                        cx.notify();
                    })),
            );
            for key in self.presets.keys() {
                let k = key.clone();
                let on = active_key.as_deref() == Some(k.as_str());
                items.push(
                    div()
                        .id(SharedString::from(format!("preset-item-{k}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(SharedString::from(k.clone()))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            if let Some(p) = page.presets.get(&k).cloned() {
                                page.preset_name = k.clone();
                                page.v = p.v;
                                page.style = p.style;
                                page.ensure_speaker_voices();
                                page.inputs_dirty = true;
                                page.open = None;
                                page.save_last(cx);
                                page.save_style(cx);
                                if page.v.dub {
                                    page.load_changer_info(cx);
                                }
                                cx.notify();
                            }
                        })),
                );
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(items)
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(chip("preset-pick".into(), trigger_label, open, cx).on_click(cx.listener(|page, _, _, cx| {
                        page.open = if page.open == Some(OpenMenu::Preset) { None } else { Some(OpenMenu::Preset) };
                        cx.notify();
                    })))
                    .child(div().w(px(200.)).child(Input::new(&self.preset_name_input).small()))
                    .child(
                        Button::new("preset-save")
                            .label(tx(cx, "SAVE"))
                            .disabled(!can_save)
                            .on_click(cx.listener(|page, _, _, cx| {
                                let key = page.preset_name.trim().to_string();
                                if key.is_empty() {
                                    return;
                                }
                                page.presets.insert(key.clone(), PresetEntry { v: page.v.clone(), style: page.style.clone() });
                                page.preset_name = key;
                                page.inputs_dirty = true;
                                page.save_presets(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("preset-delete")
                            .label(tx(cx, "DELETE"))
                            .disabled(!can_delete)
                            .on_click(cx.listener(|page, _, _, cx| {
                                if page.presets.remove(&page.preset_name).is_some() {
                                    page.preset_name.clear();
                                    page.inputs_dirty = true;
                                    page.save_presets(cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("preset-default")
                            .label(tx(cx, "DEFAULT_2"))
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.v = VideoSettings::default();
                                page.preset_name.clear();
                                page.inputs_dirty = true;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    ),
            )
            .children(dropdown)
    }

    pub(super) fn source_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let seg_btns: Vec<_> = [
            (SrcMode::File, "src-mode-file", "UPLOAD_FILE"),
            (SrcMode::Link, "src-mode-link", "PASTE_LINK"),
            (SrcMode::Local, "src-mode-local", "FILE_ON_THIS_MACHINE"),
        ]
        .into_iter()
        .map(|(mode, id, code)| {
            chip(id.into(), tx(cx, code), self.src_mode == mode, cx).on_click(cx.listener(move |page, _, _, cx| {
                page.src_mode = mode;
                page.error = None;
                cx.notify();
            }))
        })
        .collect();

        let mode_body = match self.src_mode {
            SrcMode::File => {
                let summary: SharedString = if self.upload_files.is_empty() {
                    tx(cx, "CHOOSE_A_VIDEO_FILE")
                } else {
                    self.upload_files
                        .iter()
                        .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()))
                        .collect::<Vec<_>>()
                        .join(", ")
                        .into()
                };
                let empty = self.upload_files.is_empty();
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("src-pick-upload")
                                    .label(tx(cx, "CHOOSE"))
                                    .on_click(cx.listener(|page, _, _, cx| page.pick_upload_files(cx))),
                            )
                            .when(!empty, |d| {
                                d.child(
                                    Button::new("src-clear-upload")
                                        .label(tx(cx, "CLOSE"))
                                        .on_click(cx.listener(|page, _, _, cx| {
                                            page.upload_files.clear();
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(div().flex_1().min_w_0().text_sm().when(empty, |d| d.text_color(muted)).child(summary)),
                    )
                    .child(div().text_xs().text_color(muted).child(tx(cx, "CHOOSE_SEVERAL_FILES_BATCH_PROCESS_SAME")))
                    .into_any_element()
            }
            SrcMode::Link => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(Input::new(&self.url_input).small().w_full())
                .child(div().text_xs().text_color(muted).child(tx(cx, "SERVER_DOWNLOADS_THEN_TRANSLATES_DIRECT_FILES")))
                .into_any_element(),
            SrcMode::Local => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(Input::new(&self.local_input).small().w_full()))
                        .child(
                            Button::new("src-pick-local")
                                .label(tx(cx, "CHOOSE"))
                                .on_click(cx.listener(|page, _, _, cx| page.pick_local_video(cx))),
                        ),
                )
                .child(div().text_xs().text_color(muted).child(tx(cx, "USE_FILE_MACHINE_DIRECTLY_NO_RE")))
                .into_any_element(),
        };

        Self::body()
            .child(div().flex().flex_wrap().gap_2().children(seg_btns))
            .child(mode_body)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .pt_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(160.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, "FROM_EMPTY_START_OF_VIDEO")))
                            .child(Input::new(&self.from_input).small().w_full()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(160.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, "TO_EMPTY_END_OF_VIDEO")))
                            .child(Input::new(&self.to_input).small().w_full()),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(tx_with(cx, "SECONDS_MINUTES_SECONDS_PREVIEW_30_SECONDS", &[".trich"])))
    }

    pub(super) fn language_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.muted, theme.primary, theme.muted_foreground);

        let tgt_open = self.open == Some(OpenMenu::TargetLang);
        let src_open = self.open == Some(OpenMenu::SourceLang);

        let lang_panel = match self.open {
            Some(OpenMenu::TargetLang) | Some(OpenMenu::SourceLang) => {
                let is_src = src_open;
                let current = if is_src { self.v.src.as_str() } else { self.v.tgt.as_str() };
                let prefix = if is_src { "src" } else { "tgt" };
                let items: Vec<_> = if is_src {
                    std::iter::once(&AUTO).chain(LANGS.iter()).collect()
                } else {
                    LANGS.iter().collect()
                };
                let btns: Vec<_> = items
                    .into_iter()
                    .map(|&(code, label)| {
                        let on = code == current;
                        div()
                            .id(SharedString::from(format!("lang-{prefix}-{code}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_sm()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(label.show(cx))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                if is_src {
                                    page.v.src = code.into();
                                } else {
                                    page.v.tgt = code.into();
                                }
                                page.open = None;
                                page.save_last(cx);
                                cx.notify();
                            }))
                    })
                    .collect();
                Some(div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(btns))
            }
            _ => None,
        };

        let models: Vec<_> = MODELS
            .iter()
            .map(|&m| {
                chip(SharedString::from(format!("model-{m}")), m.into(), self.v.model == m, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.model = m.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let engines: Vec<_> = [("local", "ASR_ENGINE_LOCAL"), ("api", "ASR_ENGINE_API")]
            .into_iter()
            .map(|(k, code)| {
                chip(SharedString::from(format!("asr-{k}")), tx(cx, code), self.v.asr_engine == k, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.asr_engine = k.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();
        let mt_engines: Vec<_> = [("local", "TRANSLATE_ENGINE_LOCAL"), ("ai", "TRANSLATE_ENGINE_AI")]
            .into_iter()
            .map(|(k, code)| {
                chip(SharedString::from(format!("mt-{k}")), tx(cx, code), self.v.translate_engine == k, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.translate_engine = k.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();
        // what leaves the machine and where (AiEngine.jsx AiSends)
        let ai_sends = |what: &str, cx: &App| match self.common.refine.as_str() {
            "" => tx_with(cx, "AI_ENGINE_PICK_PROVIDER", &[&tx(cx, "SY_TRANSLATION")]),
            refine => {
                let name = PROVIDERS.iter().find(|(p, _)| *p == refine).map(|(_, l)| tx(cx, l).to_string()).unwrap_or_else(|| refine.to_string());
                let to = if self.common.rurl.is_empty() { name } else { format!("{name} · {}", self.common.rurl) };
                tx_with(cx, "AI_ENGINE_SENDS", &[&tx(cx, what), &to])
            }
        };
        let (asr_sends, mt_sends) = (ai_sends("AI_SENDS_AUDIO", cx), ai_sends("AI_SENDS_SUBTITLE_TEXT", cx));

        Self::body()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().text_color(muted).child(tx(cx, "TRANSLATE_TO")))
                            .child(
                                chip("pick-tgt-lang".into(), lang_label(&self.v.tgt, cx), tgt_open, cx).on_click(cx.listener(
                                    |page, _, _, cx| {
                                        page.open = if page.open == Some(OpenMenu::TargetLang) { None } else { Some(OpenMenu::TargetLang) };
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().text_color(muted).child(tx(cx, "SOURCE_LANGUAGE")))
                            .child(
                                chip("pick-src-lang".into(), lang_label(&self.v.src, cx), src_open, cx).on_click(cx.listener(
                                    |page, _, _, cx| {
                                        page.open = if page.open == Some(OpenMenu::SourceLang) { None } else { Some(OpenMenu::SourceLang) };
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .children(lang_panel)
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(div().text_sm().text_color(muted).child(tx(cx, "SPEECH_RECOGNITION_MODEL")))
                    .children(models),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(div().text_sm().text_color(muted).child(tx(cx, "SPEECH_RECOGNITION_ENGINE")))
                    .children(engines),
            )
            .when(self.v.asr_engine == "api", |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(tx(cx, "ASR_API_MODEL")))
                        .child(div().w(px(220.)).child(Input::new(&self.asr_model_input).small().w_full())),
                )
                .child(div().text_xs().text_color(muted).child(asr_sends))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(div().text_sm().text_color(muted).child(tx(cx, "TRANSLATE_ENGINE")))
                    .children(mt_engines),
            )
            .when(self.v.translate_engine == "ai", |d| {
                d.child(div().text_xs().text_color(muted).child(mt_sends)).child(div().text_xs().text_color(muted).child(tx(cx, "AI_TRANSLATE_REPLACES_REFINE")))
            })
            .child(
                Checkbox::new("opt-denoise")
                    .checked(self.v.denoise)
                    .label(tx(cx, "REDUCE_NOISE_BEFORE_RECOGNITION"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.v.denoise = *on;
                        page.save_last(cx);
                        cx.notify();
                    })),
            )
            .child(
                Checkbox::new("opt-song")
                    .checked(self.v.song)
                    .label(tx(cx, "SONG_SKIP_SPEECH_FILTER"))
                    .on_click(cx.listener(|page, on: &bool, _, cx| {
                        page.v.song = *on;
                        page.save_last(cx);
                        cx.notify();
                    })),
            )
    }
}

impl Render for Source {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.seen = Some(Instant::now());
        // opened again: Settings (or the web) may have changed the AI provider, key, glossary or folder meanwhile
        let back = kit::shown_again(&mut self.visit, cx);
        // the overview chose files or a link (setSource / setVideoPatch in the web)
        match kit::take_handoff(cx) {
            Some(kit::Handoff::Files(files)) => {
                self.src_mode = SrcMode::File;
                self.upload_files = files;
            }
            Some(kit::Handoff::Link(url)) => {
                self.src_mode = SrcMode::Link;
                self.url = url;
                self.inputs_dirty = true;
            }
            None => {}
        }
        self.sync_estimate(cx);
        if !self.init_started {
            self.start_init(cx);
        } else if back {
            self.load_prefs(cx);
        }
        self.sync_inputs(window, cx);
        self.sync_review_inputs(window, cx);
        // without the `separate` part the server refuses a dub that keeps the music: the option goes off (parts.jsx)
        if self.v.keep_bg && need::missing("separate", cx) {
            self.v.keep_bg = false;
            self.save_last(cx);
        }

        let theme = cx.theme();
        let (accent, muted, danger) = (theme.primary, theme.muted_foreground, theme.danger);
        let can_submit = self.setup_ready && !self.busy();

        let setup_banner = (!self.setup_ready && !self.setup_message.is_empty()).then(|| {
            div()
                .p_2()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .text_sm()
                .text_color(muted)
                .child(self.setup_message.clone())
        });

        // while a batch is being sent its line takes the run bar's place; the outcome shows below the bar
        let sending_line = self.batch.as_ref().and_then(|b| b.sending.clone());
        let batch_banner = self.batch.as_ref().filter(|b| b.sending.is_none()).map(|b| {
            let color = if b.ok { accent } else { danger };
            div().p_2().rounded_md().border_1().border_color(theme.border).text_sm().text_color(color).child(b.text.clone())
        });
        let line = theme.border;

        let t = |code: &str, args: &[&str]| tx_with(cx, code, args).to_string();
        let clip = sum_clip(&self.from, &self.to, &t);
        let sums = [
            format!("{}, {clip}", sum_source(self.src_mode, &self.upload_files, &self.url, &self.local_path, &t)),
            sum_lang(&lang_label(&self.v.src, cx), &lang_label(&self.v.tgt, cx), &self.v, &t),
            sum_features(&self.v, &t),
            sum_output(&self.v, &self.out_name, &t),
            sum_subs(&self.v, &t),
        ];
        let run_line = sending_line.unwrap_or_else(|| {
            let mut s = format!("{}, {clip}", t("SHEET_RUNS_HERE", &[]));
            if self.src_mode == SrcMode::File && self.upload_files.len() > 1 {
                s = format!("{s}, {}", t("SHEET_N_FILES", &[&self.upload_files.len().to_string()]));
            }
            s += ".";
            match self.est_seconds.filter(|_| self.est_len.is_some()) {
                Some(Some(sec)) => s = format!("{s} {}.", t("ESTIMATE_ABOUT", &[&estimate_minutes(sec).to_string()])),
                Some(None) => s = format!("{s} {}.", t("ESTIMATE_NONE", &[])),
                None => {}
            }
            s
        });
        let [s1, s2, s3, s4, s5] = sums;
        let open = self.rows_open;

        // a folded row builds no controls
        let b1 = open[0].then(|| self.source_card(cx).into_any_element());
        let b2 = open[1].then(|| self.language_card(cx).into_any_element());
        let b3 = open[2].then(|| {
            let dub = self.v.dub.then(|| self.dub_card(cx));
            Self::body().child(self.features_card(cx)).children(dub).into_any_element()
        });
        let b4 = open[3].then(|| Self::body().child(self.output_image_card(cx)).child(self.export_card(cx)).into_any_element());
        let b5 = open[4].then(|| Self::body().child(self.formats_review_card(cx)).child(self.subtitle_style_card(cx)).into_any_element());
        let rows = [
            self.sheet_row(1, "SHEET_ROW_SOURCE", s1, b1, cx).into_any_element(),
            self.sheet_row(2, "SHEET_ROW_LANG", s2, b2, cx).into_any_element(),
            self.sheet_row(3, "SHEET_ROW_FEATURES", s3, b3, cx).into_any_element(),
            self.sheet_row(4, "SHEET_ROW_OUTPUT", s4, b4, cx).into_any_element(),
            self.sheet_row(5, "SHEET_ROW_SUBS", s5, b5, cx).into_any_element(),
        ];

        let job_view = self
            .job
            .as_ref()
            .map(|j| self.render_job_card(j, "src-job", |page, id, cx| page.cancel_job(id, cx), cx));
        let review_view = self.review.as_ref().map(|r| self.review_panel(r, cx));
        let page_error = self.error.clone().filter(|_| self.bad_row.is_none());

        // the sheet scrolls; the run bar stays pinned at the foot of the window (main.rs gives this page no scroll area)
        let sheet = div()
            .id("video-sheet")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .pb_4()
            .pr_1()
            .children(setup_banner)
            .child(self.preset_bar(cx))
            .child(div().flex().flex_col().gap_2().children(rows))
            .children(batch_banner)
            .children(job_view)
            .children(review_view);
        let sheet = match kit::shot_scroll(cx) {
            Some(handle) => sheet.track_scroll(&handle),
            None => sheet,
        };
        let run_bar = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .py_3()
            .border_t_1()
            .border_color(line)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().min_w(px(200.)).text_sm().text_color(muted).child(run_line))
                    .child(
                        Button::new("trial-job")
                            .label(tx(cx, "PREVIEW_30_SECONDS"))
                            .disabled(!can_submit)
                            .on_click(cx.listener(|page, _, _, cx| page.submit(true, cx))),
                    )
                    .child(
                        Button::new("start-job")
                            .primary()
                            .label(tx(cx, if self.sending { "SENDING" } else { "START_TRANSLATING" }))
                            .disabled(!can_submit)
                            .on_click(cx.listener(|page, _, _, cx| page.submit(false, cx))),
                    ),
            )
            .children(page_error.map(|e| div().text_sm().text_color(danger).child(e)));
        div().flex_1().min_h_0().flex().flex_col().child(sheet).child(run_bar)
    }
}
