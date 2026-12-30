//! Actions: load/save/sync of prefs, config, voices and form inputs.
use super::*;

impl Source {
    pub(super) fn start_init(&mut self, cx: &mut Context<Self>) {
        if self.init_started {
            return;
        }
        self.init_started = true;
        self.load_prefs(cx);
        self.load_config(cx);
        self.load_voices(cx);
        self.load_logo(cx);
        self.start_setup_poll(cx);
    }

    pub(super) fn load_prefs(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            let Ok(prefs) = answer else { return };
            page.prefs_loaded = true;
            page.common = parse_common_settings(&prefs);
            if !page.user_touched_export_dir {
                page.export_dir = page.common.exp.clone();
            }
            if let Some(raw) = prefs["values"]["vt-presets"].as_str() {
                page.presets = parse_presets(raw);
            }
            if let Some(raw) = prefs["values"]["vt-skills"].as_str() {
                page.skills = parse_skills(raw);
            }
            if !page.user_touched_video {
                if let Some(raw) = prefs["values"]["vt-video"].as_str() {
                    if let Ok(val) = serde_json::from_str::<Value>(raw) {
                        page.v = VideoSettings::from_json(&val);
                    }
                }
            }
            if !page.user_touched_style {
                if let Some(raw) = prefs["values"]["vt-style"].as_str() {
                    if let Ok(val) = serde_json::from_str::<Value>(raw) {
                        page.style = SubStyle::from_json(&val);
                    }
                }
            }
            page.ensure_speaker_voices();
            page.inputs_dirty = true;
            if page.v.dub {
                page.load_changer_info(cx);
            }
        });
    }

    /// Called from render: probes the file's length once per file and asks the server once per distinct query.
    pub(super) fn sync_estimate(&mut self, cx: &mut Context<Self>) {
        let target = estimate_target(self.src_mode, &self.upload_files, &self.local_path, &self.from, &self.to);
        if target != self.est_file {
            self.est_file = target.clone();
            self.est_len = None;
            self.est_key.clear();
            self.est_seconds = None;
            if let Some(file) = target {
                cx.spawn(async move |this, cx| {
                    let probe = file.clone();
                    let len = cx
                        .background_spawn(async move {
                            let exe = media::ffmpeg_path().ok()?;
                            probe.is_file().then(|| media::probe_duration(&exe, &probe)).flatten()
                        })
                        .await;
                    this.update(cx, |page, cx| {
                        if page.est_file.as_ref() == Some(&file) {
                            page.est_len = len;
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
        let Some(len) = self.est_len else { return };
        let skill_text = resolve_skill_text(&self.v, &self.skills, cx);
        let fields = build_job_fields(&self.v, &self.style, &self.common, &self.export_dir, &self.out_name, &skill_text, "");
        let key = estimate_path(&fields, len / 60.0);
        if key != self.est_key {
            self.est_key = key.clone();
            self.est_seconds = None;
            request(cx, Method::Get, key.clone(), move |page, answer, _| {
                if let (true, Ok(a)) = (page.est_key == key, answer) {
                    page.est_seconds = Some(a["seconds"].as_f64());
                }
            });
        }
    }

    pub(super) fn load_config(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/config", |page, answer, _| {
            if let Ok(cfg) = answer {
                page.export_root = cfg["exportRoot"].as_str().unwrap_or_default().to_string();
            }
        });
    }

    pub(super) fn load_voices(&mut self, cx: &mut Context<Self>) {
        request(cx, Method::Get, "/api/library/installed", |page, answer, _| {
            if let Ok(val) = answer {
                page.piper_voices = val
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| {
                        let name = v["name"].as_str().filter(|s| !s.is_empty())?.to_string();
                        let label = v["label"].as_str().unwrap_or_default().to_string();
                        Some(PiperVoice { name, label })
                    })
                    .collect();
                page.ensure_speaker_voices();
            }
        });
        request(cx, Method::Get, "/api/voices", |page, answer, _| {
            if let Ok(val) = answer {
                page.voice_profiles = val
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| {
                        let name = p["name"].as_str().filter(|s| !s.is_empty())?.to_string();
                        let minutes = match &p["minutes"] {
                            Value::Number(n) => n.to_string(),
                            Value::String(s) => s.clone(),
                            _ => "0".into(),
                        };
                        Some(VoiceProfile { name, minutes })
                    })
                    .collect();
            }
        });
    }

    pub(super) fn load_changer_info(&mut self, cx: &mut Context<Self>) {
        if self.changer_loaded {
            return;
        }
        self.changer_loaded = true;
        request(cx, Method::Get, "/api/changer/info", |page, answer, _| {
            if let Ok(info) = answer {
                if !info["missing"].as_bool().unwrap_or(false) {
                    page.voice_fx_options = parse_changer_options(&info);
                }
            } else {
                page.changer_loaded = false;
            }
        });
    }

    pub(super) fn load_logo(&mut self, cx: &mut Context<Self>) {
        request_bytes(cx, "/api/logo", |page, answer, _| match answer {
            Ok(bytes) if !bytes.is_empty() => {
                page.has_logo = true;
                page.logo_image = detect_logo_image(bytes);
            }
            Ok(_) => {
                page.has_logo = false;
                page.logo_image = None;
            }
            Err(_) => {}
        });
    }

    pub(super) fn save_pref(&self, key: &str, value: String, cx: &mut Context<Self>) {
        if !self.prefs_loaded {
            return;
        }
        kit::put_pref(cx, key, value, |_, _, _| {});
    }

    pub(super) fn save_last(&mut self, cx: &mut Context<Self>) {
        self.user_touched_video = true;
        self.save_pref("vt-video", self.v.to_json().to_string(), cx);
    }

    pub(super) fn save_style(&mut self, cx: &mut Context<Self>) {
        self.user_touched_style = true;
        self.save_pref("vt-style", self.style.to_json().to_string(), cx);
    }

    pub(super) fn save_presets(&self, cx: &mut Context<Self>) {
        self.save_pref("vt-presets", serialize_presets(&self.presets), cx);
    }

    pub(super) fn save_export_dir(&mut self, cx: &mut Context<Self>) {
        if !self.prefs_loaded {
            return;
        }
        self.common.exp = self.export_dir.trim().to_string();
        // only the export folder changes: the rest of `vt-settings` is read fresh, as Settings or the web saved it
        request(cx, Method::Get, "/api/prefs", |page, answer, cx| {
            let Ok(prefs) = answer else { return };
            let obj = with_export_dir(prefs["values"]["vt-settings"].as_str(), &page.common.raw_settings, page.export_dir.trim());
            page.common.raw_settings = obj.clone();
            page.save_pref("vt-settings", Value::Object(obj).to_string(), cx);
        });
    }

    pub(super) fn ensure_speaker_voices(&mut self) {
        let n = self.v.speakers.clamp(1, 6) as usize;
        if n < 2 {
            return;
        }
        while self.v.speaker_voices.len() < n {
            let i = self.v.speaker_voices.len();
            let default_voice = if !self.piper_voices.is_empty() {
                format!("piper:{}", self.piper_voices[i % self.piper_voices.len()].name)
            } else {
                "sapi".into()
            };
            self.v.speaker_voices.push(default_voice);
        }
    }

    pub(super) fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.inputs_dirty {
            return;
        }
        self.inputs_dirty = false;
        let sync = |entity: &Entity<InputState>, desired: &str, window: &mut Window, cx: &mut Context<Self>| {
            if entity.read(cx).value().as_ref() != desired {
                entity.update(cx, |s, cx| s.set_value(desired.to_string(), window, cx));
            }
        };
        sync(&self.preset_name_input, &self.preset_name, window, cx);
        sync(&self.local_input, &self.local_path, window, cx);
        sync(&self.url_input, &self.url, window, cx);
        sync(&self.from_input, &self.from, window, cx);
        sync(&self.to_input, &self.to, window, cx);
        sync(&self.piper_voice_input, &self.v.voice, window, cx);
        sync(&self.asr_model_input, &self.v.asr_model, window, cx);
        sync(&self.sub_size_input, &self.style.size, window, cx);
        sync(&self.sub_color_input, &self.style.color, window, cx);
        sync(&self.sub_bg_color_input, &self.style.box_color, window, cx);
        sync(&self.export_dir_input, &self.export_dir, window, cx);
        sync(&self.out_name_input, &self.out_name, window, cx);
    }

    pub(super) fn sync_review_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row_count) = self.review.as_ref().map(|r| r.rows.len()) else {
            return;
        };
        for idx in 0..row_count {
            if self.review.as_ref().is_some_and(|r| r.rows[idx].inputs.is_some()) {
                continue;
            }
            let (start_val, end_val, text_val) = {
                let r = &self.review.as_ref().unwrap().rows[idx];
                (r.start.clone(), r.end.clone(), r.text.clone())
            };
            let start_in = cx.new(|cx| InputState::new(window, cx).default_value(start_val));
            let end_in = cx.new(|cx| InputState::new(window, cx).default_value(end_val));
            let text_in = cx.new(|cx| InputState::new(window, cx).default_value(text_val));
            let subs = vec![
                cx.subscribe(&start_in, move |page: &mut Source, input, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        if let Some(row) = page.review.as_mut().and_then(|r| r.rows.get_mut(idx)) {
                            row.start = input.read(cx).value().to_string();
                        }
                    }
                }),
                cx.subscribe(&end_in, move |page: &mut Source, input, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        if let Some(row) = page.review.as_mut().and_then(|r| r.rows.get_mut(idx)) {
                            row.end = input.read(cx).value().to_string();
                        }
                    }
                }),
                cx.subscribe(&text_in, move |page: &mut Source, input, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        if let Some(row) = page.review.as_mut().and_then(|r| r.rows.get_mut(idx)) {
                            row.text = input.read(cx).value().to_string();
                            cx.notify();
                        }
                    }
                }),
            ];
            if let Some(row) = self.review.as_mut().and_then(|r| r.rows.get_mut(idx)) {
                row.inputs = Some(ReviewRowInputs { start: start_in, end: end_in, text: text_in, _subs: subs });
            }
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.sending || self.job.as_ref().is_some_and(kit::job_live) || self.batch.as_ref().is_some_and(|b| b.sending.is_some())
    }

    pub(super) fn render_busy(&self) -> bool {
        self.review.as_ref().is_some_and(|r| {
            r.render_sending
                || r.render_job
                    .as_ref()
                    .is_some_and(|j| matches!(text(j, "status").as_ref(), "queued" | "running"))
        })
    }

    pub(super) fn apply_job(&mut self, job: Value, cx: &mut Context<Self>) {
        let status = text(&job, "status");
        if status == "error" {
            self.error = kit::job_error(&job, cx);
        } else {
            self.error = None;
        }
        let load_review = status == "done"
            && job["files"]["json"].as_str().is_some_and(|n| n.ends_with(".segments.json"))
            && self.review.as_ref().is_none_or(|r| r.job_id != text(&job, "id").as_ref());
        let job_id = text(&job, "id").to_string();
        let json_name = job["files"]["json"].as_str().unwrap_or_default().to_string();
        let dub = job["dub"].as_bool().unwrap_or(false);
        self.job = Some(job);
        if load_review && !job_id.is_empty() && !json_name.is_empty() {
            self.open_review(job_id, json_name, dub, cx);
        }
    }

    pub(super) fn open_review(&mut self, job_id: String, json_name: String, dub: bool, cx: &mut Context<Self>) {
        self.stop_say(cx);
        self.review = Some(ReviewState {
            job_id: job_id.clone(),
            dub,
            rows: Vec::new(),
            loading: true,
            load_error: None,
            heard: HashMap::new(),
            render_sending: false,
            render_job: None,
            render_error: None,
            render_poll_token: 0,
            render_poll_fails: 0,
        });
        let path = format!("/api/jobs/{}/files/{}", encode(&job_id), encode(&json_name));
        let expected_id = job_id;
        request(cx, Method::Get, path, move |page, answer, _| {
            let Some(review) = page.review.as_mut().filter(|r| r.job_id == expected_id) else {
                return;
            };
            review.loading = false;
            match answer {
                Ok(data) => {
                    review.rows = data["segments"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|seg| ReviewRow {
                            start: format!("{:.2}", seg["start"].as_f64().unwrap_or(0.0)),
                            end: format!("{:.2}", seg["end"].as_f64().unwrap_or(0.0)),
                            source: seg["source"].as_str().unwrap_or_default().to_string(),
                            text: seg["text"].as_str().unwrap_or_default().to_string(),
                            inputs: None,
                        })
                        .collect();
                    review.load_error = None;
                }
                Err(e) => review.load_error = Some(e),
            }
        });
    }
}
