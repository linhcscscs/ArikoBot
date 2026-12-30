//! Render: output image, subtitle style, formats review, export, job card, review panel.
use super::*;

impl Source {
    pub(super) fn output_image_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);

        let frames = [
            ("", tx(cx, "KEEP_THE_ORIGINAL_FRAME")),
            ("blur", tx(cx, "VERTICAL_9_16_FULL_PICTURE_BLURRED")),
            ("crop", tx(cx, "VERTICAL_9_16_CROP_CENTER")),
        ];
        let frame_chips: Vec<_> = frames
            .into_iter()
            .map(|(code, lbl)| {
                chip(SharedString::from(format!("vert-{code}")), lbl, self.v.vertical == code, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.vertical = code.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let logo_positions = [
            ("", tx(cx, "DO_NOT_INSERT")),
            ("tl", tx(cx, "TOP_LEFT_CORNER")),
            ("tr", tx(cx, "TOP_RIGHT_CORNER")),
            ("bl", tx(cx, "BOTTOM_LEFT_CORNER")),
            ("br", tx(cx, "BOTTOM_RIGHT_CORNER")),
        ];
        let logo_chips: Vec<_> = logo_positions
            .into_iter()
            .map(|(code, lbl)| {
                chip(SharedString::from(format!("logo-pos-{code}")), lbl, self.v.logo_pos == code, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.logo_pos = code.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let logo_details = (!self.v.logo_pos.is_empty()).then(|| {
            let status_suffix = format!(
                " {}",
                tx(cx, if self.has_logo { "ALREADY_SET_CHOOSE_ANOTHER_IMAGE_REPLACE" } else { "NONE_YET_3" })
            );
            let logo_label = tx_with(cx, "LOGO_IMAGE_TRANSPARENT_PNG_LOOKS_BEST", &[&status_suffix]);
            let clarity_label = tx_with(cx, "CLARITY", &[&format!("{}%", self.v.logo_opacity)]);
            let opacity_ctrl = self.opacity_bar(
                "logo-opacity-bar",
                self.v.logo_opacity,
                10,
                100,
                self.logo_bar_bounds.clone(),
                |page, val, cx| {
                    page.v.logo_opacity = val;
                    page.save_last(cx);
                    cx.notify();
                },
                cx,
            );
            div()
                .flex()
                .flex_col()
                .gap_2()
                .pt_1()
                .child(div().text_xs().text_color(muted).child(clarity_label))
                .child(opacity_ctrl)
                .child(div().text_xs().text_color(muted).child(logo_label))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            Button::new("logo-upload")
                                .label(tx(cx, if self.logo_uploading { "SENDING" } else { "CHOOSE" }))
                                .disabled(self.logo_uploading)
                                .on_click(cx.listener(|page, _, _, cx| page.pick_logo_file(cx))),
                        )
                        .children(self.logo_image.clone().map(|logo| img(logo).h(px(40.)).max_w(px(140.)))),
                )
                .children(self.logo_error.clone().map(|e| div().text_xs().text_color(danger).child(e)))
        });

        Self::body()
            .child(div().text_xs().text_color(muted).child(tx(cx, "FRAME")))
            .child(div().flex().flex_wrap().gap_2().children(frame_chips))
            .child(div().text_xs().text_color(muted).child(tx(cx, "N_1080_1920_VERTICAL_FRAME_SHORTS_REELS")))
            .child(div().pt_1().text_xs().text_color(muted).child("Logo / watermark"))
            .child(div().flex().flex_wrap().gap_2().children(logo_chips))
            .children(logo_details)
    }

    pub(super) fn color_picker_row(
        &self,
        id_prefix: &'static str,
        current: &str,
        input: &Entity<InputState>,
        swatches: &'static [&'static str],
        on_pick: impl Fn(&mut Source, &'static str, &mut Context<Source>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = cx.theme();
        let (line, accent) = (theme.border, theme.primary);
        let parsed = parse_hex_color(current);

        let swatch_btns: Vec<_> = swatches
            .iter()
            .enumerate()
            .map(|(i, &hex)| {
                let color_u32 = parse_hex_color(hex).unwrap_or(0xffffff);
                let on = current.eq_ignore_ascii_case(hex);
                div()
                    .id(SharedString::from(format!("{id_prefix}-sw-{i}")))
                    .size(px(22.))
                    .rounded_md()
                    .bg(rgb(color_u32))
                    .border_2()
                    .border_color(if on { accent } else { line })
                    .cursor_pointer()
                    .on_click(cx.listener(move |page, _, _, cx| on_pick(page, hex, cx)))
            })
            .collect();

        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .size(px(24.))
                    .rounded_md()
                    .border_1()
                    .border_color(line)
                    .when_some(parsed, |d, c| d.bg(rgb(c))),
            )
            .child(div().w(px(110.)).child(Input::new(input).small()))
            .children(swatch_btns)
    }

    pub(super) fn subtitle_style_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;

        let text_color_row = self.color_picker_row(
            "sub-text-color",
            &self.style.color,
            &self.sub_color_input,
            TEXT_SWATCHES,
            |page, hex, cx| {
                page.style.color = hex.into();
                page.inputs_dirty = true;
                page.save_style(cx);
                cx.notify();
            },
            cx,
        );

        let bg_color_row = self.color_picker_row(
            "sub-bg-color",
            &self.style.box_color,
            &self.sub_bg_color_input,
            BG_SWATCHES,
            |page, hex, cx| {
                page.style.box_color = hex.into();
                page.inputs_dirty = true;
                page.save_style(cx);
                cx.notify();
            },
            cx,
        );

        let opacity_label = tx_with(cx, "OPACITY", &[&format!("{}%", self.style.opacity)]);
        let opacity_ctrl = self.opacity_bar(
            "sub-bg-opacity-bar",
            self.style.opacity,
            0,
            100,
            self.sub_bg_bar_bounds.clone(),
            |page, val, cx| {
                page.style.opacity = val;
                page.save_style(cx);
                cx.notify();
            },
            cx,
        );

        kit::card(cx, Some(tx(cx, "ON_VIDEO_SUBTITLE_STYLE")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        div()
                            .w(px(170.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, "FONT_SIZE_EMPTY_DEFAULT")))
                            .child(Input::new(&self.sub_size_input).small().w_full()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, "POSITION")))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        chip("sub-pos-bottom".into(), tx(cx, "BOTTOM"), self.style.pos != "top", cx).on_click(
                                            cx.listener(|page, _, _, cx| {
                                                page.style.pos.clear();
                                                page.style.extra.insert("align".into(), json!(2));
                                                page.save_style(cx);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        chip("sub-pos-top".into(), tx(cx, "TOP"), self.style.pos == "top", cx).on_click(cx.listener(
                                            |page, _, _, cx| {
                                                page.style.pos = "top".into();
                                                page.style.extra.insert("align".into(), json!(8));
                                                page.save_style(cx);
                                                cx.notify();
                                            },
                                        )),
                                    ),
                            ),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "TEXT_COLOR")))
            .child(text_color_row)
            .child(
                div().pt_1().child(
                    Checkbox::new("sub-box")
                        .checked(self.style.box_on)
                        .label(tx(cx, "DRAW_BACKGROUND_BEHIND_BURNED_SUBTITLES"))
                        .on_click(cx.listener(|page, on: &bool, _, cx| {
                            page.style.box_on = *on;
                            page.save_style(cx);
                            cx.notify();
                        })),
                ),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "BACKGROUND_COLOR")))
            .child(bg_color_row)
            .child(div().text_xs().text_color(muted).child(opacity_label))
            .child(opacity_ctrl)
    }

    pub(super) fn formats_review_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let fmt_checks: Vec<_> = SUB_FORMATS
            .iter()
            .map(|&f| {
                let checked = self.v.formats.iter().any(|x| x == f);
                let label: SharedString = if f == "txt" {
                    format!(".txt {}", tx(cx, "SPEECH_ONLY")).into()
                } else {
                    format!(".{f}").into()
                };
                Checkbox::new(SharedString::from(format!("fmt-{f}")))
                    .checked(checked)
                    .label(label)
                    .on_click(cx.listener(move |page, on: &bool, _, cx| {
                        if *on {
                            if !page.v.formats.iter().any(|x| x == f) {
                                page.v.formats.push(f.into());
                            }
                        } else {
                            page.v.formats.retain(|x| x != f);
                        }
                        page.save_last(cx);
                        cx.notify();
                    }))
            })
            .collect();

        Self::body()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .children(fmt_checks)
                    .child(
                        Checkbox::new("opt-review")
                            .checked(self.v.review)
                            .label(tx(cx, "REVIEW_EDIT_SUBTITLES_BEFORE_EXPORT"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.review = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("opt-bilingual")
                            .checked(self.v.bilingual)
                            .label(tx(cx, "BILINGUAL_ORIGINAL_BELOW_THE_TRANSLATION"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.bilingual = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    ),
            )
    }

    pub(super) fn export_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let dir_hint = if self.export_root.is_empty() {
            tx(cx, "SUBFOLDER_CUSTOM_PATH_JOBS_RUN_FROM")
        } else {
            tx_with(cx, "NAME_SUBFOLDER_CREATED", &[&self.export_root])
        };

        let pattern = if !self.out_name.trim().is_empty() {
            self.out_name.trim()
        } else {
            self.common.name.as_str()
        };
        let example_suffix = if pattern.is_empty() {
            String::new()
        } else {
            format!(" {}", tx_with(cx, "EXAMPLE", &[&name_preview(pattern)]))
        };
        let name_hint = tx_with(
            cx,
            "TYPE_PROPER_NAMES_E_G_USE",
            &[tx(cx, "EPISODE_01").as_ref(), "{name} {lang} {date} {time}", &example_suffix],
        );

        Self::body()
            .child(div().text_xs().text_color(muted).child(tx(cx, "OUTPUT_FOLDER")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.export_dir_input).small().w_full()))
                    .child(
                        Button::new("src-pick-export-dir")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_export_folder(cx))),
                    ),
            )
            .child(div().text_xs().text_color(muted).child(dir_hint))
            .child(div().pt_1().text_xs().text_color(muted).child(tx(cx, "OUTPUT_FILE_NAME")))
            .child(Input::new(&self.out_name_input).small().w_full())
            .child(div().text_xs().text_color(muted).child(name_hint))
    }

    pub(super) fn render_job_card(
        &self,
        job: &Value,
        id_prefix: &'static str,
        on_cancel: impl Fn(&mut Source, String, &mut Context<Source>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = cx.theme();
        let (line, muted, accent) = (theme.border, theme.muted_foreground, theme.primary);
        let id = text(job, "id").to_string();
        let status = text(job, "status");
        let live = status == "queued" || status == "running";
        let summary = job_step_summary(job, cx);
        let pct = job["percent"].as_f64().map(|p| p.clamp(0.0, 100.0) as f32);

        let files: Vec<_> = job["files"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(kind, name)| {
                let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&id), encode(name.as_str()?)));
                Some(
                    Button::new(SharedString::from(format!("{id_prefix}-file-{id}-{kind}")))
                        .link()
                        .label(file_label(cx, kind))
                        .on_click(move |_, _, cx| cx.open_url(&link)),
                )
            })
            .collect();

        let exported: Vec<String> = job["exported"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let exported_note = (!exported.is_empty()).then(|| {
            let joined = format!("\n{}", exported.join("\n"));
            tx_with(cx, "EXPORTED_TO_COMPUTER", &[&joined])
        });

        let cancel_id = id.clone();
        let progress_bar = live.then(|| {
            let bar = Progress::new(SharedString::from(format!("{id_prefix}-prog-{id}")));
            match pct {
                Some(v) => bar.value(v),
                None => bar.loading(true),
            }
        });

        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(theme.secondary)
            .border_1()
            .border_color(line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_sm().when(status == "done", |d| d.text_color(accent)).child(summary))
                            .children(progress_bar),
                    )
                    .when(live && !id.is_empty(), |d| {
                        d.child(
                            Button::new(SharedString::from(format!("{id_prefix}-cancel")))
                                .label(tx(cx, "CANCEL"))
                                .on_click(cx.listener(move |page, _, _, cx| on_cancel(page, cancel_id.clone(), cx))),
                        )
                    }),
            )
            .when(!files.is_empty(), |d| d.child(div().flex().flex_wrap().gap_2().children(files)))
            .children(exported_note.map(|n| div().text_xs().text_color(muted).child(n)))
    }

    pub(super) fn review_panel(&self, review: &ReviewState, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, danger) = (theme.border, theme.muted_foreground, theme.danger);
        let row_count = review.rows.len();
        let has_dub = review.dub;
        let render_busy = self.render_busy();
        let review_job_id = review.job_id.clone();

        let table_rows: Vec<_> = review
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let inputs = row.inputs.as_ref()?;
                let can_merge = i + 1 < row_count;
                let can_say = !row.text.trim().is_empty();
                let playing_this = self.say_row == Some(i);
                let heard = review.heard.get(&i).cloned();

                Some(
                    div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .py_1()
                        .border_b_1()
                        .border_color(line)
                        .child(div().w(px(74.)).flex_shrink_0().child(Input::new(&inputs.start).small()))
                        .child(div().w(px(74.)).flex_shrink_0().child(Input::new(&inputs.end).small()))
                        .child(div().flex_1().min_w(px(120.)).text_xs().text_color(muted).child(row.source.clone()))
                        .child(div().flex_1().min_w(px(160.)).child(Input::new(&inputs.text).small().w_full()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .flex()
                                        .gap_1()
                                        .child(
                                            Button::new(SharedString::from(format!("rev-split-{i}")))
                                                .label(tx(cx, "SPLIT"))
                                                .on_click(cx.listener(move |page, _, _, cx| {
                                                    page.stop_say(cx); // the rows move: the playing mark would land on another line
                                                    if let Some(r) = page.review.as_mut() {
                                                        r.heard.clear();
                                                        split_row(&mut r.rows, i);
                                                        cx.notify();
                                                    }
                                                })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!("rev-merge-{i}")))
                                                .label(tx(cx, "MERGE"))
                                                .disabled(!can_merge)
                                                .on_click(cx.listener(move |page, _, _, cx| {
                                                    page.stop_say(cx);
                                                    if let Some(r) = page.review.as_mut() {
                                                        r.heard.clear();
                                                        merge_rows(&mut r.rows, i);
                                                        cx.notify();
                                                    }
                                                })),
                                        ),
                                )
                                .when(has_dub, |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                Button::new(SharedString::from(format!("rev-say-{i}")))
                                                    .when(playing_this, |b| b.primary())
                                                    .label(tx(cx, if playing_this { "STOP" } else { "LISTEN" }))
                                                    .disabled(!can_say)
                                                    .on_click(cx.listener(move |page, _, _, cx| page.say_review_line(i, cx))),
                                            )
                                            .children(heard.map(|h| div().text_xs().text_color(muted).child(h))),
                                    )
                                }),
                        ),
                )
            })
            .collect();

        let render_job_view = review.render_job.as_ref().map(|j| {
            let rj = review_job_id.clone();
            self.render_job_card(j, "rev-render", move |page, id, cx| page.cancel_render_job(rj.clone(), id, cx), cx)
        });

        kit::card(cx, Some(tx(cx, "EDIT_SUBTITLES_THEN_EXPORT_VIDEO")))
            .child(div().text_xs().text_color(muted).child(tx(cx, "EDIT_TRANSLATION_TIMESTAMPS_SECONDS_LEAVE_TRANSLATION")))
            .when(review.loading, |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "DOWNLOADING"))))
            .children(review.load_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .when(!table_rows.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .pb_1()
                        .border_b_1()
                        .border_color(line)
                        .text_xs()
                        .text_color(muted)
                        .child(div().w(px(74.)).flex_shrink_0().child(tx(cx, "START")))
                        .child(div().w(px(74.)).flex_shrink_0().child(tx(cx, "END")))
                        .child(div().flex_1().min_w(px(120.)).child(tx(cx, "ORIGINAL_TEXT")))
                        .child(div().flex_1().min_w(px(160.)).child(tx(cx, "TRANSLATION")))
                        .child(div().w(px(140.)).flex_shrink_0()),
                )
                .children(table_rows)
                .child(
                    div().pt_2().flex().child(
                        Button::new("rev-render-go")
                            .primary()
                            .label(tx(cx, if review.render_sending { "SENDING" } else { "EXPORT_VIDEO_FROM_EDITED_VERSION" }))
                            .disabled(render_busy)
                            .on_click(cx.listener(|page, _, _, cx| page.submit_review_render(cx))),
                    ),
                )
            })
            .children(review.render_error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .children(render_job_view)
    }
}
