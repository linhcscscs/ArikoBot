//! Render: features & dub cards, speaker voice label, opacity bar.
use super::*;

impl Source {
    pub(super) fn features_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, picked, accent, muted, bg) = (theme.border, theme.muted, theme.primary, theme.muted_foreground, theme.background);

        let cur_skill_id = resolve_skill_id(&self.v, &self.skills).to_string();
        let skill_open = self.open == Some(OpenMenu::Skill);

        let skill_panel = skill_open.then(|| {
            let mut rows: Vec<AnyElement> = Vec::new();
            rows.push(
                div()
                    .id("skill-opt-none")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(cur_skill_id.is_empty(), |d| d.bg(picked).text_color(accent))
                    .child(tx(cx, "NO_SKILL"))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.v.skill = Some(String::new());
                        page.open = None;
                        page.save_last(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            for &(role_key, role_code) in ROLE_ORDER {
                let mut group_items = Vec::new();
                for &(bid, brole, name_code, _) in BUILTIN_SKILLS {
                    if brole == role_key {
                        let on = cur_skill_id == bid;
                        group_items.push(
                            div()
                                .id(SharedString::from(format!("skill-opt-{bid}")))
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .text_sm()
                                .when(on, |d| d.bg(picked).text_color(accent))
                                .child(tx(cx, name_code))
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    page.v.skill = Some(bid.into());
                                    page.open = None;
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        );
                    }
                }
                for u in self.skills.mine.iter().filter(|u| u.role == role_key) {
                    let uid = u.id.clone();
                    let on = cur_skill_id == uid;
                    group_items.push(
                        div()
                            .id(SharedString::from(format!("skill-opt-{uid}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_sm()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(SharedString::from(u.name.clone()))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.v.skill = Some(uid.clone());
                                page.open = None;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    );
                }
                if !group_items.is_empty() {
                    rows.push(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(muted).child(tx(cx, role_code)))
                            .child(div().flex().flex_wrap().gap_1().children(group_items))
                            .into_any_element(),
                    );
                }
            }
            div().flex().flex_col().gap_2().p_2().rounded_md().border_1().border_color(line).children(rows)
        });

        let ocr_section = self.v.ocr.then(|| {
            let region_bounds = self.region_bounds.clone();
            let rect = parse_region(&self.v.ocr_region);
            let region_canvas = div()
                .id("ocr-region-box")
                .relative()
                .w(px(REGION_W))
                .h(px(REGION_H))
                .rounded_md()
                .bg(bg)
                .border_1()
                .border_color(line)
                .overflow_hidden()
                .cursor_pointer()
                .child(canvas(move |b, _, _| region_bounds.set(b), |_, _, _, _| {}).absolute().inset_0().size_full())
                .when_some(rect, |d, [x, y, w, h]| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(x * REGION_W))
                            .top(px(y * REGION_H))
                            .w(px(w * REGION_W))
                            .h(px(h * REGION_H))
                            .border_2()
                            .border_color(accent)
                            .bg(accent.opacity(0.2)),
                    )
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|page, ev: &MouseDownEvent, _, cx| {
                        let b = page.region_bounds.get();
                        if b.size.width > px(0.) && b.size.height > px(0.) {
                            let x = ((ev.position.x - b.origin.x) / b.size.width).clamp(0.0, 1.0);
                            let y = ((ev.position.y - b.origin.y) / b.size.height).clamp(0.0, 1.0);
                            page.region_drag = Some((x, y));
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_move(cx.listener(|page, ev: &MouseMoveEvent, _, cx| {
                    if ev.dragging() && page.region_drag.is_some() {
                        page.apply_region_drag(ev.position);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|page, ev: &MouseUpEvent, _, cx| {
                        if page.region_drag.is_some() {
                            page.apply_region_drag(ev.position);
                            page.region_drag = None;
                            page.save_last(cx);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|page, ev: &MouseUpEvent, _, cx| {
                        if page.region_drag.is_some() {
                            page.apply_region_drag(ev.position);
                            page.region_drag = None;
                            page.save_last(cx);
                            cx.notify();
                        }
                    }),
                );

            div()
                .flex()
                .flex_col()
                .gap_2()
                .pt_2()
                .child(div().text_xs().text_color(muted).child(tx(cx, "ON_VIDEO_TEXT_REPLACEMENT_STYLE")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            chip("ocr-mode-erase".into(), tx(cx, "REMOVE_OLD_TEXT_AND_REWRITE"), self.v.ocr_mode == "erase", cx)
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.v.ocr_mode = "erase".into();
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            chip("ocr-mode-box".into(), tx(cx, "COVER_ORIGINAL_TEXT_OVERLAY_BOX"), self.v.ocr_mode == "box", cx)
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.v.ocr_mode = "box".into();
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        ),
                )
                .child(div().text_xs().text_color(muted).child(tx(cx, "TEXT_AREA_TRANSLATE_DRAG_FRAME_NONE")))
                .child(region_canvas)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("ocr-region-bottom")
                                .label(tx(cx, "LOWER_THIRD_SUBTITLES"))
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.v.ocr_region = "0,0.667,1,0.333".into();
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("ocr-region-whole")
                                .label(tx(cx, "WHOLE_FRAME"))
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.v.ocr_region.clear();
                                    page.save_last(cx);
                                    cx.notify();
                                })),
                        )
                        .when(!self.v.ocr_region.is_empty(), |d| {
                            d.child(div().text_xs().text_color(muted).child(self.v.ocr_region.clone()))
                        }),
                )
        });

        Self::body()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(
                        Checkbox::new("feat-text")
                            .checked(self.v.text)
                            .label(tx(cx, "TRANSLATE_TEXT_SRT"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.text = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("feat-sub")
                            .checked(self.v.sub)
                            .label(tx(cx, "BURN_TEXT_ONTO_VIDEO"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.sub = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("feat-dub")
                            .checked(self.v.dub)
                            .label(tx(cx, "DUBBING"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.dub = *on;
                                if page.v.dub {
                                    page.load_changer_info(cx);
                                }
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("feat-ocr")
                            .checked(self.v.ocr)
                            .label(tx(cx, "TRANSLATE_ON_VIDEO_TEXT"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.ocr = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pt_2()
                    .child(div().text_xs().text_color(muted).child(tx(cx, "SKILL_AI_SUBTITLE_POLISHING_NEEDS_EXTERNAL")))
                    .child(
                        div().flex().child(
                            chip("pick-skill".into(), skill_label(&cur_skill_id, &self.skills, cx), skill_open, cx).on_click(
                                cx.listener(|page, _, _, cx| {
                                    page.open = if page.open == Some(OpenMenu::Skill) { None } else { Some(OpenMenu::Skill) };
                                    cx.notify();
                                }),
                            ),
                        ),
                    )
                    .children(skill_panel),
            )
            .children(self.v.ocr.then(|| need::note("ocr", cx)).flatten())
            .children(ocr_section)
    }

    pub(super) fn dub_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let no_music = need::missing("separate", cx);
        let music_note = need::note("separate", cx);
        let (xtts_note, vieneu_note, vieneu_rust_note) = (need::note("xtts", cx), need::note("vieneu", cx), need::note("vieneu-rust", cx));
        let first_clone = default_clone_engine(&self.v.tgt, vieneu_installed(cx));
        let theme = cx.theme();
        let (line, picked, accent, muted) = (theme.border, theme.muted, theme.primary, theme.muted_foreground);

        let engines: [(&str, SharedString); 5] = [
            ("sapi", tx(cx, "WINDOWS_VOICE_SAPI")),
            ("piper", "Piper (import model .onnx)".into()),
            ("xtts", tx(cx, "XTTS_VOICE_CLONING_NO_VIETNAMESE")),
            ("vieneu", tx(cx, "VIENEU_ONNX_ENGINE")),
            ("vieneu-rust", tx(cx, "VIENEU_RUST_ENGINE")),
        ];
        let engine_chips: Vec<_> = engines
            .into_iter()
            .map(|(code, label)| {
                chip(SharedString::from(format!("dub-tts-{code}")), label, self.v.tts == code, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.tts = code.into();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let piper_open = self.open == Some(OpenMenu::PiperVoice);
        let piper_panel = (piper_open && !self.piper_voices.is_empty()).then(|| {
            let items: Vec<_> = self
                .piper_voices
                .iter()
                .map(|pv| {
                    let name = pv.name.clone();
                    let text_label: SharedString = if pv.label.is_empty() || pv.label == pv.name {
                        pv.name.clone().into()
                    } else {
                        format!("{} ({})", pv.name, pv.label).into()
                    };
                    let on = self.v.voice == name;
                    div()
                        .id(SharedString::from(format!("dub-piper-opt-{name}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(text_label)
                        .on_click(cx.listener(move |page, _, _, cx| {
                            page.v.voice = name.clone();
                            page.inputs_dirty = true;
                            page.open = None;
                            page.save_last(cx);
                            cx.notify();
                        }))
                })
                .collect();
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(items)
        });

        let voice_files_summary: SharedString = if self.voice_files.is_empty() {
            tx(cx, "NONE")
        } else {
            self.voice_files
                .iter()
                .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()))
                .collect::<Vec<_>>()
                .join(", ")
                .into()
        };

        let profile_open = self.open == Some(OpenMenu::VoiceProfile);
        let profile_label: SharedString = if self.v.voice_profile.is_empty() {
            tx(cx, "NONE")
        } else {
            self.voice_profiles
                .iter()
                .find(|p| p.name == self.v.voice_profile)
                .map(|p| tx_with(cx, "MIN", &[&p.name, &p.minutes]))
                .unwrap_or_else(|| SharedString::from(self.v.voice_profile.clone()))
        };
        let profile_panel = profile_open.then(|| {
            let mut items = Vec::new();
            items.push(
                div()
                    .id("dub-prof-none")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_sm()
                    .when(self.v.voice_profile.is_empty(), |d| d.bg(picked).text_color(accent))
                    .child(tx(cx, "NONE"))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.v.voice_profile.clear();
                        page.open = None;
                        page.save_last(cx);
                        cx.notify();
                    })),
            );
            for p in &self.voice_profiles {
                let pname = p.name.clone();
                let on = self.v.voice_profile == pname;
                items.push(
                    div()
                        .id(SharedString::from(format!("dub-prof-{pname}")))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(on, |d| d.bg(picked).text_color(accent))
                        .child(tx_with(cx, "MIN", &[&p.name, &p.minutes]))
                        .on_click(cx.listener(move |page, _, _, cx| {
                            // a trained voice clones on the engine picked above; none picked yet: the default for the target
                            if !is_clone_engine(&page.v.tts) {
                                page.v.tts = default_clone_engine(&page.v.tgt, vieneu_installed(cx)).into();
                            }
                            page.v.voice_profile = pname.clone();
                            page.open = None;
                            page.save_last(cx);
                            cx.notify();
                        })),
                );
            }
            div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(items)
        });

        let voice_fx_section = (!self.voice_fx_options.is_empty()).then(|| {
            let fx_open = self.open == Some(OpenMenu::VoiceFx);
            let fx_label: SharedString = if self.v.voice_fx.is_empty() {
                tx(cx, "NONE")
            } else {
                self.voice_fx_options
                    .iter()
                    .find(|o| o.value == self.v.voice_fx)
                    .map(|o| {
                        if o.ai_prefix {
                            format!("{} {}", tx(cx, "AI_VOICE"), o.label).into()
                        } else {
                            SharedString::from(o.label.clone())
                        }
                    })
                    .unwrap_or_else(|| tx(cx, "NONE"))
            };
            let fx_panel = fx_open.then(|| {
                let mut items = Vec::new();
                items.push(
                    div()
                        .id("dub-fx-none")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_sm()
                        .when(self.v.voice_fx.is_empty(), |d| d.bg(picked).text_color(accent))
                        .child(tx(cx, "NONE"))
                        .on_click(cx.listener(|page, _, _, cx| {
                            page.v.voice_fx.clear();
                            page.open = None;
                            page.save_last(cx);
                            cx.notify();
                        })),
                );
                for (i, opt) in self.voice_fx_options.iter().enumerate() {
                    let val = opt.value.clone();
                    let lbl: SharedString = if opt.ai_prefix {
                        format!("{} {}", tx(cx, "AI_VOICE"), opt.label).into()
                    } else {
                        SharedString::from(opt.label.clone())
                    };
                    let on = self.v.voice_fx == val;
                    items.push(
                        div()
                            .id(SharedString::from(format!("dub-fx-{i}")))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .text_sm()
                            .when(on, |d| d.bg(picked).text_color(accent))
                            .child(lbl)
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.v.voice_fx = val.clone();
                                page.open = None;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    );
                }
                div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(items)
            });
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_xs().text_color(muted).child(tx(cx, "CHANGE_THE_VOICE_WHEN_SPEAKING")))
                .child(
                    div().flex().child(
                        chip("dub-fx-pick".into(), fx_label, fx_open, cx).on_click(cx.listener(|page, _, _, cx| {
                            page.open = if page.open == Some(OpenMenu::VoiceFx) { None } else { Some(OpenMenu::VoiceFx) };
                            cx.notify();
                        })),
                    ),
                )
                .children(fx_panel)
        });

        let speaker_chips: Vec<_> = (1..=6u32)
            .map(|n| {
                let lbl: SharedString = if n == 1 { tx(cx, "N_1_SINGLE_VOICE") } else { n.to_string().into() };
                chip(SharedString::from(format!("dub-spk-{n}")), lbl, self.v.speakers == n, cx).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.v.speakers = n;
                        page.ensure_speaker_voices();
                        page.save_last(cx);
                        cx.notify();
                    },
                ))
            })
            .collect();

        let speaker_pickers = (self.v.speakers > 1).then(|| {
            let n = self.v.speakers.clamp(1, 6) as usize;
            let mut rows = Vec::new();
            for i in 0..n {
                let cur = self.v.speaker_voices.get(i).cloned().unwrap_or_default();
                let is_open = self.open == Some(OpenMenu::Speaker(i));
                let cur_label = self.speaker_voice_label(&cur, cx);
                let panel = is_open.then(|| {
                    let mut opts: Vec<(String, SharedString)> = vec![
                        (String::new(), tx(cx, "THE_SHARED_VOICE_ABOVE")),
                        ("sapi".into(), "Windows (SAPI)".into()),
                    ];
                    for p in &self.piper_voices {
                        let shown = if p.label.is_empty() { &p.name } else { &p.label };
                        opts.push((format!("piper:{}", p.name), format!("Piper · {shown}").into()));
                    }
                    // trained voices under every cloning engine, the default one first (VideoPage parts.jsx cloneKinds)
                    let mut clone_kinds: Vec<&str> = vec![first_clone];
                    clone_kinds.extend(["xtts", "vieneu", "vieneu-rust"].into_iter().filter(|k| *k != first_clone));
                    for kind in clone_kinds {
                        for p in &self.voice_profiles {
                            opts.push((format!("{kind}:{}", p.name), format!("{} · {}", clone_label(kind, cx), p.name).into()));
                        }
                    }
                    let btns: Vec<_> = opts
                        .into_iter()
                        .enumerate()
                        .map(|(k, (val, lbl))| {
                            let on = cur == val;
                            div()
                                .id(SharedString::from(format!("spk-{i}-opt-{k}")))
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .cursor_pointer()
                                .text_sm()
                                .when(on, |d| d.bg(picked).text_color(accent))
                                .child(lbl)
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    page.ensure_speaker_voices();
                                    if let Some(slot) = page.v.speaker_voices.get_mut(i) {
                                        *slot = val.clone();
                                    }
                                    page.open = None;
                                    page.save_last(cx);
                                    cx.notify();
                                }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().p_2().rounded_md().border_1().border_color(line).children(btns)
                });
                rows.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().text_xs().text_color(muted).child(tx_with(cx, "SPEAKER", &[&(i + 1).to_string()])))
                                .child(
                                    chip(SharedString::from(format!("spk-btn-{i}")), cur_label, is_open, cx).on_click(cx.listener(
                                        move |page, _, _, cx| {
                                            page.open = if page.open == Some(OpenMenu::Speaker(i)) { None } else { Some(OpenMenu::Speaker(i)) };
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        .children(panel),
                );
            }
            div().flex().flex_col().gap_2().pt_1().children(rows)
        });

        let import_label = tx_with(cx, "IMPORT_VOICE_ONNX_ONNX_JSON_PIPER", &[tx(cx, "ONLY_USED_WHEN_UPLOADING_FILE").as_ref()]);

        kit::card(cx, Some(tx(cx, "DUBBING")))
            .child(div().text_xs().text_color(muted).child("Engine"))
            .child(div().flex().flex_wrap().gap_2().children(engine_chips))
            .children(xtts_note)
            .children(vieneu_note)
            .children(vieneu_rust_note)
            .child(div().text_xs().text_color(muted).child(tx(cx, "PIPER_VOICE_NAME_AUTO_DOWNLOAD")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.piper_voice_input).small().w_full()))
                    .when(!self.piper_voices.is_empty(), |d| {
                        d.child(
                            chip("dub-piper-list-btn".into(), tx(cx, "CHOOSE"), piper_open, cx).on_click(cx.listener(
                                |page, _, _, cx| {
                                    page.open = if page.open == Some(OpenMenu::PiperVoice) { None } else { Some(OpenMenu::PiperVoice) };
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .children(piper_panel)
            .child(div().text_xs().text_color(muted).child(import_label))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("dub-pick-voice-files")
                            .label(tx(cx, "CHOOSE"))
                            .on_click(cx.listener(|page, _, _, cx| page.pick_voice_files(cx))),
                    )
                    .when(!self.voice_files.is_empty(), |d| {
                        d.child(
                            Button::new("dub-clear-voice-files")
                                .label(tx(cx, "CLOSE"))
                                .on_click(cx.listener(|page, _, _, cx| {
                                    page.voice_files.clear();
                                    cx.notify();
                                })),
                        )
                    })
                    .child(div().flex_1().min_w_0().text_sm().text_color(muted).child(voice_files_summary)),
            )
            .child(div().text_xs().text_color(muted).child(tx(cx, "TRAINED_VOICE_VOICES_TAB_USES_XTTS")))
            .child(
                div().flex().child(
                    chip("dub-prof-btn".into(), profile_label, profile_open, cx).on_click(cx.listener(|page, _, _, cx| {
                        page.open = if page.open == Some(OpenMenu::VoiceProfile) { None } else { Some(OpenMenu::VoiceProfile) };
                        cx.notify();
                    })),
                ),
            )
            .children(profile_panel)
            .children(voice_fx_section)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .pt_1()
                    .child(
                        Checkbox::new("dub-expressive")
                            .checked(self.v.expressive)
                            .label(tx(cx, "READ_WITH_INTONATION"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.expressive = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("dub-keep-bg")
                            .checked(self.v.keep_bg)
                            // the server refuses a dub that keeps music it cannot separate (MISSING_PART)
                            .disabled(no_music)
                            .label(tx(cx, "KEEP_BACKGROUND_MUSIC_AMBIENCE"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.keep_bg = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("dub-fit")
                            .checked(self.v.fit)
                            .label(tx(cx, "SHORTEN_OVERLONG_SENTENCES_FIT_SPEECH_NEEDS"))
                            .on_click(cx.listener(|page, on: &bool, _, cx| {
                                page.v.fit = *on;
                                page.save_last(cx);
                                cx.notify();
                            })),
                    ),
            )
            .children(music_note)
            .child(div().text_xs().text_color(muted).child(tx(cx, "READ_BY_ROLE_NUMBER_SPEAKERS_VIDEO")))
            .child(div().flex().flex_wrap().gap_2().children(speaker_chips))
            .children(speaker_pickers)
            .child(div().text_xs().text_color(muted).child(tx(cx, "APP_SEPARATES_SPEAKERS_LOCALLY_RUN_VOICE")))
    }

    pub(super) fn speaker_voice_label(&self, value: &str, cx: &App) -> SharedString {
        if value.is_empty() {
            return tx(cx, "THE_SHARED_VOICE_ABOVE");
        }
        if value == "sapi" {
            return "Windows (SAPI)".into();
        }
        if let Some(name) = value.strip_prefix("piper:") {
            let shown = self.piper_voices.iter().find(|p| p.name == name).filter(|p| !p.label.is_empty()).map(|p| p.label.as_str()).unwrap_or(name);
            return format!("Piper · {shown}").into();
        }
        for kind in ["xtts", "vieneu", "vieneu-rust"] {
            if let Some(name) = value.strip_prefix(&format!("{kind}:")) {
                return format!("{} · {name}", clone_label(kind, cx)).into();
            }
        }
        value.to_string().into()
    }

    pub(super) fn opacity_bar(
        &self,
        id: &'static str,
        value: u32,
        min: u32,
        max: u32,
        bounds_cell: Rc<Cell<Bounds<Pixels>>>,
        on_set: impl Fn(&mut Source, u32, &mut Context<Source>) + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = cx.theme();
        let (track, accent) = (theme.muted, theme.primary);
        let frac = ((value.saturating_sub(min)) as f32 / (max.saturating_sub(min)).max(1) as f32).clamp(0.0, 1.0);
        let bounds_for_click = bounds_cell.clone();

        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new(SharedString::from(format!("{id}-minus")))
                    .label("-10")
                    .on_click(cx.listener(move |page, _, _, cx| {
                        on_set(page, value.saturating_sub(10).clamp(min, max), cx);
                    })),
            )
            .child(
                div()
                    .id(id)
                    .relative()
                    .flex_1()
                    .min_w(px(120.))
                    .h(px(12.))
                    .rounded_md()
                    .bg(track)
                    .cursor_pointer()
                    .overflow_hidden()
                    .child(div().h_full().w(relative(frac)).bg(accent))
                    .child(canvas(move |b, _, _| bounds_cell.set(b), |_, _, _, _| {}).absolute().inset_0().size_full())
                    .on_click(cx.listener(move |page, ev: &ClickEvent, _, cx| {
                        let b = bounds_for_click.get();
                        if b.size.width > px(0.) {
                            let ratio = ((ev.position().x - b.origin.x) / b.size.width).clamp(0.0, 1.0);
                            let picked = (min as f32 + ratio * (max - min) as f32).round() as u32;
                            on_set(page, picked.clamp(min, max), cx);
                        }
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("{id}-plus")))
                    .label("+10")
                    .on_click(cx.listener(move |page, _, _, cx| {
                        on_set(page, value.saturating_add(10).clamp(min, max), cx);
                    })),
            )
    }
}
