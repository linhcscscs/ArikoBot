//! Actions: file pickers, submit, job watch/cancel, review render, sound.
use super::*;

impl Source {
    pub(super) fn pick_local_video(&mut self, cx: &mut Context<Self>) {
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
                        page.local_path = path.to_string_lossy().into_owned();
                        page.inputs_dirty = true;
                        page.error = None;
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    pub(super) fn pick_upload_files(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if !paths.is_empty() {
                    this.update(cx, |page, cx| {
                        page.upload_files = paths;
                        page.error = None;
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    pub(super) fn pick_voice_files(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if !paths.is_empty() {
                    this.update(cx, |page, cx| {
                        page.voice_files = paths;
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    pub(super) fn pick_logo_file(&mut self, cx: &mut Context<Self>) {
        if self.logo_uploading {
            return;
        }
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
                        page.logo_uploading = true;
                        page.logo_error = None;
                        cx.notify();
                        request(cx, Method::Multipart(Vec::new(), vec![("file".into(), path)]), "/api/logo", |page, answer, cx| {
                            page.logo_uploading = false;
                            match answer {
                                Ok(_) => {
                                    page.logo_error = None;
                                    page.load_logo(cx);
                                }
                                Err(e) => page.logo_error = Some(e),
                            }
                        });
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.logo_error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    pub(super) fn pick_export_folder(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match prompt.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    this.update(cx, |page, cx| {
                        page.export_dir = path.to_string_lossy().into_owned();
                        page.user_touched_export_dir = true;
                        page.inputs_dirty = true;
                        page.save_export_dir(cx);
                        cx.notify();
                    })
                    .ok();
                }
            }
            Ok(Err(err)) => {
                this.update(cx, |page, cx| {
                    page.error = Some(err.to_string());
                    cx.notify();
                })
                .ok();
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    pub(super) fn submit(&mut self, trial: bool, cx: &mut Context<Self>) {
        if !self.setup_ready || self.busy() {
            return;
        }
        self.batch = None;
        self.open = None;
        self.bad_row = None;

        if !self.v.text && !self.v.sub && !self.v.dub && !self.v.ocr && self.v.vertical.is_empty() {
            return self.invalid(3, "CHOOSE_AT_LEAST_ONE_FEATURE", cx);
        }
        // the server refuses these too (JobsController), but only after the upload (VideoPage.jsx:90-92)
        if let Some((row, code)) = ai_check(&self.v, &self.common.refine) {
            return self.invalid(row, code, cx);
        }

        let clip = clip_range(&self.from, &self.to, trial);
        let skill_text = resolve_skill_text(&self.v, &self.skills, cx);
        let base_map = build_job_fields(&self.v, &self.style, &self.common, &self.export_dir, &self.out_name, &skill_text, &clip);

        match self.src_mode {
            SrcMode::Link => {
                if self.url.trim().is_empty() {
                    return self.invalid(1, "PASTE_VIDEO_LINK", cx);
                }
                let body = build_url_body(base_map, &self.url);
                self.begin_job_request(Method::Post(body), "/api/jobs/url", cx);
            }
            SrcMode::Local => {
                let local = self.local_path.trim().to_string();
                if local.is_empty() {
                    return self.invalid(1, "CHOOSE_A_VIDEO_FILE", cx);
                }
                let mut fields = fields_to_form(&base_map);
                fields.push(("local_path".into(), local));
                let method = if self.voice_files.is_empty() {
                    Method::Form(fields)
                } else {
                    let files: Vec<_> = self.voice_files.iter().map(|p| ("voice_files".into(), p.clone())).collect();
                    Method::Multipart(fields, files)
                };
                self.begin_job_request(method, "/api/jobs", cx);
            }
            SrcMode::File => {
                if self.upload_files.is_empty() {
                    return self.invalid(1, "CHOOSE_A_VIDEO_FILE", cx);
                }
                let fields = fields_to_form(&base_map);
                if self.upload_files.len() == 1 {
                    let mut files = vec![("file".into(), self.upload_files[0].clone())];
                    files.extend(self.voice_files.iter().map(|p| ("voice_files".into(), p.clone())));
                    self.begin_job_request(Method::Multipart(fields, files), "/api/jobs", cx);
                    return;
                }
                if self.v.review {
                    return self.invalid(5, "EDIT_BEFORE_EXPORT_WORKS_ONLY_ONE", cx);
                }
                self.error = None;
                self.job = None;
                self.review = None;
                self.stop_say(cx);
                self.poll_token += 1;
                let queue = self.upload_files.clone();
                let voice_files = self.voice_files.clone();
                self.send_batch_item(0, queue, fields, voice_files, Vec::new(), cx);
            }
        }
    }

    /// A validation error unfolds the row (1-5) that holds the bad field and shows the sentence there.
    pub(super) fn invalid(&mut self, row: usize, code: &str, cx: &mut Context<Self>) {
        self.error = Some(tx(cx, code).to_string());
        self.bad_row = Some(row);
        self.rows_open[row - 1] = true;
        cx.notify();
    }

    pub(super) fn send_batch_item(
        &mut self,
        idx: usize,
        queue: Vec<PathBuf>,
        fields: Vec<(String, String)>,
        voice_files: Vec<PathBuf>,
        mut bad: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let total = queue.len();
        if idx >= total {
            let ok_count = total.saturating_sub(bad.len());
            let joined = bad.join(" | ");
            let msg = tx_with(cx, "QUEUED_FILES", &[&ok_count.to_string(), &total.to_string(), &joined]).to_string();
            self.batch = Some(BatchStatus { sending: None, ok: bad.is_empty(), text: msg });
            cx.notify();
            return;
        }
        let path = queue[idx].clone();
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.batch = Some(BatchStatus {
            sending: Some(tx_with(cx, "SENDING_2", &[&(idx + 1).to_string(), &total.to_string(), &file_name]).to_string()),
            ok: false,
            text: String::new(),
        });
        cx.notify();

        let mut files = vec![("file".into(), path)];
        files.extend(voice_files.iter().map(|p| ("voice_files".into(), p.clone())));
        let next_fields = fields.clone();
        request(cx, Method::Multipart(fields, files), "/api/jobs", move |page, answer, cx| {
            if let Err(e) = answer {
                bad.push(format!("{file_name}: {e}"));
            }
            page.send_batch_item(idx + 1, queue, next_fields, voice_files, bad, cx);
        });
    }

    pub(super) fn begin_job_request(&mut self, method: Method, path: &'static str, cx: &mut Context<Self>) {
        self.sending = true;
        self.error = None;
        self.job = None;
        self.review = None;
        self.stop_say(cx);
        self.poll_token += 1;
        self.poll_fails = 0;
        cx.notify();

        request(cx, method, path, |page, answer, cx| {
            page.sending = false;
            match answer {
                Ok(job) => {
                    let id = text(&job, "id").to_string();
                    page.apply_job(job, cx);
                    if !id.is_empty() && page.job.as_ref().is_some_and(kit::job_live) {
                        page.watch_job(id, cx);
                    }
                }
                Err(e) => page.error = Some(e),
            }
        });
    }

    pub(super) fn watch_job(&mut self, id: String, cx: &mut Context<Self>) {
        self.poll_token += 1;
        let token = self.poll_token;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                if page.poll_token != token || !page.job.as_ref().is_some_and(kit::job_live) {
                    return false;
                }
                let job_path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, job_path, move |page, answer, cx| {
                    if page.poll_token != token {
                        return;
                    }
                    match answer {
                        Ok(job) => {
                            page.poll_fails = 0;
                            page.apply_job(job, cx);
                        }
                        Err(e) => {
                            page.error = Some(e);
                            page.poll_fails += 1;
                            if page.poll_fails >= POLL_FAILS {
                                page.poll_token += 1;
                                page.job = None; // no one updates it any more: the buttons must not lock forever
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

    pub(super) fn cancel_job(&mut self, id: String, cx: &mut Context<Self>) {
        let token = self.poll_token;
        let path = format!("/api/jobs/{}", encode(&id));
        request(cx, Method::Delete, format!("{path}?cancel=true"), move |page, answer, cx| {
            if let Err(e) = answer {
                page.error = Some(e);
                return;
            }
            request(cx, Method::Get, path, move |page, answer, cx| {
                if page.poll_token != token {
                    return;
                }
                match answer {
                    Ok(job) => page.apply_job(job, cx),
                    Err(e) => page.error = Some(e),
                }
            });
        });
    }

    pub(super) fn submit_review_render(&mut self, cx: &mut Context<Self>) {
        if self.render_busy() {
            return;
        }
        let Some(review) = self.review.as_mut() else {
            return;
        };
        let job_id = review.job_id.clone();
        let segments: Vec<Value> = review
            .rows
            .iter()
            .map(|r| {
                let start: f64 = r.start.trim().parse().unwrap_or(0.0);
                let end: f64 = r.end.trim().parse().unwrap_or(0.0);
                json!({ "start": start, "end": end, "source": r.source, "text": r.text })
            })
            .collect();
        review.render_sending = true;
        review.render_error = None;
        review.render_job = None;
        review.render_poll_token += 1;
        review.render_poll_fails = 0;
        let expected_id = job_id.clone();
        cx.notify();

        let path = format!("/api/jobs/{}/render", encode(&job_id));
        request(cx, Method::Post(json!({ "segments": segments })), path, move |page, answer, cx| {
            let Some(review) = page.review.as_mut().filter(|r| r.job_id == expected_id) else {
                return;
            };
            review.render_sending = false;
            match answer {
                Ok(job) => {
                    let render_id = text(&job, "id").to_string();
                    let status = text(&job, "status");
                    if status == "error" {
                        review.render_error = kit::job_error(&job, cx);
                    }
                    let live = status == "queued" || status == "running";
                    review.render_job = Some(job);
                    if live && !render_id.is_empty() {
                        page.watch_render_job(expected_id, render_id, cx);
                    }
                }
                Err(e) => review.render_error = Some(e),
            }
        });
    }

    pub(super) fn watch_render_job(&mut self, review_job_id: String, render_id: String, cx: &mut Context<Self>) {
        let Some(review) = self.review.as_mut().filter(|r| r.job_id == review_job_id) else {
            return;
        };
        review.render_poll_token += 1;
        let token = review.render_poll_token;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let keep = this.update(cx, |page, cx| {
                let Some(review) = page.review.as_ref().filter(|r| r.job_id == review_job_id) else {
                    return false;
                };
                let live = review
                    .render_job
                    .as_ref()
                    .is_some_and(|j| matches!(text(j, "status").as_ref(), "queued" | "running"));
                if review.render_poll_token != token || !live {
                    return false;
                }
                let path = format!("/api/jobs/{}", encode(&render_id));
                let rj = review_job_id.clone();
                kit::poll(cx, path, move |page, answer, cx| {
                    let Some(review) = page.review.as_mut().filter(|r| r.job_id == rj) else {
                        return;
                    };
                    if review.render_poll_token != token {
                        return;
                    }
                    match answer {
                        Ok(job) => {
                            review.render_poll_fails = 0;
                            if text(&job, "status") == "error" {
                                review.render_error = kit::job_error(&job, cx);
                            } else {
                                review.render_error = None;
                            }
                            review.render_job = Some(job);
                        }
                        Err(e) => {
                            review.render_error = Some(e);
                            review.render_poll_fails += 1;
                            if review.render_poll_fails >= POLL_FAILS {
                                review.render_poll_token += 1;
                                review.render_job = None; // same: Render must not stay locked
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

    pub(super) fn cancel_render_job(&mut self, review_job_id: String, render_id: String, cx: &mut Context<Self>) {
        let Some(token) = self.review.as_ref().filter(|r| r.job_id == review_job_id).map(|r| r.render_poll_token) else {
            return;
        };
        let path = format!("/api/jobs/{}", encode(&render_id));
        request(cx, Method::Delete, format!("{path}?cancel=true"), move |page, answer, cx| {
            if let Err(e) = answer {
                if let Some(r) = page.review.as_mut().filter(|r| r.job_id == review_job_id) {
                    r.render_error = Some(e);
                }
                return;
            }
            request(cx, Method::Get, path, move |page, answer, cx| {
                let Some(review) = page.review.as_mut().filter(|r| r.job_id == review_job_id) else {
                    return;
                };
                if review.render_poll_token != token {
                    return;
                }
                match answer {
                    Ok(job) => {
                        if text(&job, "status") == "error" {
                            review.render_error = job_error_text(&job, cx);
                        }
                        review.render_job = Some(job);
                    }
                    Err(e) => review.render_error = Some(e),
                }
            });
        });
    }

    pub(super) fn drop_sound_in_background(&self, sound: Sound, cx: &mut Context<Self>) {
        let guard = self.media_ops.start();
        cx.background_spawn(async move {
            let _guard = guard;
            drop(sound);
        })
        .detach();
    }

    pub(super) fn stop_say(&mut self, cx: &mut Context<Self>) {
        self.say_token = self.say_token.wrapping_add(1);
        self.say_cancel.store(true, Relaxed);
        self.say_row = None;
        if let Some(sound) = self.say_sound.take() {
            self.drop_sound_in_background(sound, cx);
        }
    }

    pub(super) fn say_review_line(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.say_row == Some(idx) {
            self.stop_say(cx);
            cx.notify();
            return;
        }
        let Some((job_id, line_text, slot)) = self.review.as_ref().and_then(|r| {
            let row = r.rows.get(idx)?;
            let start: f64 = row.start.trim().parse().unwrap_or(0.0);
            let end: f64 = row.end.trim().parse().unwrap_or(0.0);
            Some((r.job_id.clone(), row.text.clone(), (end - start).max(0.0)))
        }) else {
            return;
        };
        if line_text.trim().is_empty() {
            return;
        }
        self.stop_say(cx);
        self.seen = Some(Instant::now());
        self.say_row = Some(idx);
        let token = self.say_token;
        let cancel = Arc::new(AtomicBool::new(false));
        self.say_cancel = cancel.clone();
        if let Some(review) = self.review.as_mut() {
            review.heard.insert(idx, tx(cx, "READING").to_string());
        }
        self.watch_say(token, cx);
        cx.notify();

        let path = format!("/api/jobs/{}/say", encode(&job_id));
        let expected_id = job_id;
        request_post_bytes(cx, json!({ "text": line_text }), path, move |page, answer, cx| {
            if page.say_token != token {
                return;
            }
            let bytes = match answer {
                Ok(b) => b,
                Err((_, msg)) => {
                    page.say_token = page.say_token.wrapping_add(1);
                    page.say_row = None;
                    if let Some(r) = page.review.as_mut().filter(|r| r.job_id == expected_id) {
                        r.heard.insert(idx, msg);
                    }
                    return;
                }
            };
            if let Some(secs) = wav_seconds(&bytes) {
                let fast = if slot > 0.0 && secs > slot * 1.3 {
                    format!(" {}", tx(cx, "LONG_WILL_BE_READ_FAST"))
                } else {
                    String::new()
                };
                if let Some(r) = page.review.as_mut().filter(|r| r.job_id == expected_id) {
                    r.heard.insert(idx, format!("{secs:.1}s / {slot:.1}s{fast}"));
                }
            }
            let guard = page.media_ops.start();
            let cancel_bg = cancel.clone();
            cx.spawn(async move |this, cx| {
                let opened: Result<Option<Sound>, String> = cx
                    .background_spawn(async move {
                        let _guard = guard;
                        if cancel_bg.load(Relaxed) {
                            return Ok(None);
                        }
                        let exe = media::ffmpeg_path()?;
                        let sound = Sound::play_bytes_cancelable(&exe, bytes, &cancel_bg)?;
                        if cancel_bg.load(Relaxed) {
                            drop(sound);
                            return Ok(None);
                        }
                        Ok(Some(sound))
                    })
                    .await;
                let mut opened = Some(opened);
                let updated = this.update(cx, |page, cx| {
                    let Some(opened) = opened.take() else { return };
                    if page.say_token != token {
                        if let Ok(Some(sound)) = opened {
                            page.drop_sound_in_background(sound, cx);
                        }
                        return;
                    }
                    match opened {
                        Ok(Some(sound)) => page.say_sound = Some(sound),
                        Ok(None) => page.say_row = None,
                        Err(e) => {
                            page.say_token = page.say_token.wrapping_add(1);
                            page.say_row = None;
                            if !e.is_empty() {
                                if let Some(r) = page.review.as_mut().filter(|r| r.job_id == expected_id) {
                                    r.heard.insert(idx, tx(cx, &e).to_string());
                                }
                            }
                        }
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    if let Some(Ok(Some(sound))) = opened.take() {
                        let _ = cx.background_spawn(async move { drop(sound) }).await;
                    }
                }
            })
            .detach();
        });
    }

    pub(super) fn watch_say(&mut self, token: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let keep = this.update(cx, |page, cx| {
                if page.say_token != token {
                    return false;
                }
                let hidden = page.seen.is_none_or(|t| t.elapsed() > HIDDEN_PREVIEW);
                let done = page.say_sound.as_ref().is_some_and(Sound::finished);
                if done || hidden {
                    page.stop_say(cx);
                    cx.notify();
                    return false;
                }
                cx.notify();
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    pub(super) fn apply_region_drag(&mut self, pos: gpui::Point<Pixels>) {
        let Some((x0, y0)) = self.region_drag else {
            return;
        };
        let bounds = self.region_bounds.get();
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return;
        }
        let x1 = ((pos.x - bounds.origin.x) / bounds.size.width).clamp(0.0, 1.0);
        let y1 = ((pos.y - bounds.origin.y) / bounds.size.height).clamp(0.0, 1.0);
        let w = (x1 - x0).abs();
        let h = (y1 - y0).abs();
        if w > 0.02 && h > 0.02 {
            self.v.ocr_region = format!("{:.3},{:.3},{:.3},{:.3}", x0.min(x1), y0.min(y1), w, h);
        }
    }
}

impl kit::SetupPoll for Source {
    fn setup_polling_mut(&mut self) -> &mut bool {
        &mut self.setup_polling
    }

    fn check_setup(&mut self, cx: &mut Context<Self>) {
        kit::poll(cx, "/api/setup", |page, answer, cx| {
            let Ok(s) = answer else { return };
            let state = s["state"].as_str().unwrap_or_default();
            let ready = state == "ready";
            let msg = from_server(
                cx,
                s["messageCode"].as_str(),
                s["messageArgs"].as_array().map(Vec::as_slice),
                s["message"].as_str().unwrap_or_default(),
            );
            page.setup_ready = ready;
            page.setup_message = if ready {
                String::new()
            } else if state == "error" {
                format!("{} {msg}", tx(cx, "INSTALLATION_ERROR"))
            } else {
                msg.to_string()
            };
            if ready || state != "installing" {
                page.setup_polling = false;
            }
        });
    }
}
