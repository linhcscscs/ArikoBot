//! Actions: prefs/tick/save, node/edge edits, run & job watch, flow management, import/export.
use super::*;

// --------------------------------------------------------------------- page logic

impl Workflow {
    pub(super) fn flow(&self) -> Option<&WfFlow> {
        self.wf.flow()
    }

    pub(super) fn on_server(&self) -> bool {
        self.flow().is_some_and(on_server)
    }

    pub(super) fn listening(&self) -> bool {
        self.flow().is_some_and(listening)
    }

    /// `statusOf`: the newest run's per-node status drives the node border (RunList.jsx / WorkflowPage.jsx:66).
    pub(super) fn status_of(&self, node_id: &str) -> Option<Value> {
        self.runs.first().and_then(|r| r["nodes"].get(node_id).cloned())
    }

    pub(super) fn load_prefs(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.prefs_tried = Some(Instant::now());
        let stamp = self.save_token;
        request(cx, Method::Get, "/api/prefs", move |page, answer, cx| {
            page.loading = false;
            // an edit made while the answer was on its way is newer than the answer
            if let Some(prefs) = answer.ok().filter(|_| page.prefs.is_none() || page.save_token == stamp) {
                page.apply_prefs(&prefs, cx);
                cx.notify();
            }
        });
    }

    /// What render used to do alone: prefs (retried every 2 s, not every frame) and the run list.
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        if self.prefs.is_none() && self.prefs_tried.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.load_prefs(cx);
        }
        // runs: once per flow, then 1 s while a run is live, 5 s when an enabled flow listens (JSX:58–64)
        if self.on_server() {
            let working = self.runs.iter().any(|r| matches!(text(r, "status").as_ref(), "queued" | "running"));
            let changed = self.flow().is_some_and(|f| f.id != self.runs_for);
            let due = self.last_runs_poll.is_none_or(|t| t.elapsed() > if working { Duration::from_millis(1000) } else { Duration::from_millis(5000) });
            let keep_polling = working || (self.listening() && self.flow().is_some_and(|f| f.enabled));
            if !self.runs_busy && (changed || (due && keep_polling)) {
                self.poll_runs(cx);
            }
        }
    }

    /// Render alone never comes back by itself: this clock keeps the run list moving while the page is shown.
    pub(super) fn start_ticking(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let keep = this.update(cx, |page, cx| {
                if page.seen.is_none_or(|t| t.elapsed() > HIDDEN) {
                    page.ticking = false;
                    return false;
                }
                page.tick(cx);
                true
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    pub(super) fn apply_prefs(&mut self, prefs: &Value, _cx: &mut Context<Self>) {
        self.prefs = Some(prefs.clone());
        self.common = parse_common_settings(prefs);
        self.skills = parse_skills(prefs["values"]["vt-skills"].as_str().unwrap_or("{}"));
        let stored = prefs["values"]["vt-workflow"].as_str().and_then(|raw| serde_json::from_str::<Value>(raw).ok());
        let wf = clean_store(stored.as_ref());
        // a re-read keeps the flow and the node being looked at, when they still exist
        let open = std::mem::take(&mut self.wf.current);
        let mut wf = wf;
        if wf.flows.iter().any(|f| f.id == open) {
            wf.current = open;
        }
        let keep_sel = self.sel.take_if(|s| wf.flow().is_some_and(|f| f.node(s).is_some()));
        // history of a flow the server changed (or dropped) is stale: undo would write an older graph over the newer copy
        let changed = prune_history(&mut self.hist, &self.wf.flows, &wf.flows);
        if changed {
            self.last_edit.clear();
        }
        let current = wf.flow();
        if self.link.as_ref().is_some_and(|(id, _)| !current.is_some_and(|f| f.node(id).is_some())) {
            self.link = None;
        }
        if self.drag_from.is_some() && (changed || current.is_none()) {
            self.drag_from = None;
        }
        self.saved_flows = wf.flows.clone();
        self.wf = wf;
        self.sel = keep_sel;
        self.name_for = String::new();
    }

    /// PUT `vt-workflow` with the `job` of every server-run flow freshly compiled (spec §5: a stale job would
    /// silently run old settings, so it is recomputed at save time and never carried over).
    pub(super) fn save_now(&mut self, cx: &mut Context<Self>, after: Option<Box<dyn FnOnce(&mut Self, &mut Context<Self>)>>) {
        if self.prefs.is_none() {
            return; // the saved flows were not read yet: writing now would replace them with the empty sample
        }
        self.save_token += 1; // a prefs answer asked for before this write is older than it
        // over `vt-workflow` as stored now, flow by flow: a flow switched off, edited or deleted elsewhere is not put
        // back by this window unless it changed that very flow (and then only the fields it changed)
        kit::put_prefs_fresh(
            cx,
            |page: &mut Self, prefs, cx| {
                let stored = prefs["values"]["vt-workflow"].as_str().and_then(|raw| serde_json::from_str::<Value>(raw).ok());
                let fresh = stored.as_ref().map_or_else(|| page.saved_flows.clone(), |v| clean_store(Some(v)).flows);
                let wf = Wf { current: page.wf.current.clone(), flows: merge_flows(&page.saved_flows, &page.wf.flows, &fresh) };
                let st = SkillTexts::build(&page.skills, cx);
                let map = common_map(&page.common, false);
                let body = store_json(&wf, &st, &map, &|e| e.show(cx));
                page.saved_before = Some(page.saved_flows.clone());
                if wf.flows == page.wf.flows {
                    page.saved_flows = wf.flows;
                } else {
                    // something came from elsewhere: show it, as a re-read would
                    let mut shown = prefs.clone();
                    shown["values"]["vt-workflow"] = json!(body);
                    page.apply_prefs(&shown, cx);
                }
                Some(json!({ "values": { "vt-workflow": body } }))
            },
            move |page, answer, cx| match answer {
                Ok(_) => {
                    page.saved_before = None;
                    if let Some(done) = after {
                        done(page, cx);
                    }
                }
                Err(e) => {
                    if let Some(before) = page.saved_before.take() {
                        page.saved_flows = before; // the edit stays on screen and goes with the next save
                    }
                    page.run_asked = false; // a run waiting for this save is not started
                    page.error = Some(e);
                }
            },
        );
    }

    /// Coalesces bursts of keystrokes into one PUT, like the web's debounced `store` (500 ms).
    pub(super) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.save_token += 1;
        let token = self.save_token;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            this.update(cx, |page, cx| {
                if page.save_token == token {
                    page.save_now(cx, None);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn set_config(&mut self, node_id: &str, k: &str, v: Value, cx: &mut Context<Self>) {
        self.edit(&format!("{node_id}:{k}"), |f| {
            if let Some(n) = f.nodes.iter_mut().find(|n| n.id == node_id) {
                n.config.insert(k.to_string(), v);
            }
        });
        self.schedule_save(cx);
        cx.notify();
    }

    pub(super) fn add_node(&mut self, ty: &'static str, cx: &mut Context<Self>) {
        let Some(f) = self.flow() else { return };
        let i = f.nodes.len();
        // near the top left of the visible area, with a small cascade (JSX:231)
        let (x, y) = to_world((40., 40.), self.pan, self.zoom);
        let node = new_node(ty, f.free_id(), f64::from(x) + (i % 6) as f64 * 30., f64::from(y) + (i % 6) as f64 * 40.);
        let id = node.id.clone();
        self.edit("", |f| f.nodes.push(node));
        self.sel = Some(id);
        self.msg = None;
        self.save_now(cx, None);
        cx.notify();
    }

    pub(super) fn copy_node(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(f) = self.flow() else { return };
        let Some(n) = f.node(id) else { return };
        let mut added = new_node(&n.r#type, f.free_id(), n.x + 40., n.y + 40.);
        added.config = n.config.clone();
        if added.r#type == "t_webhook" {
            added.config.insert("token".into(), json!(uid("", 16)));
        }
        self.edit("", |f| f.nodes.push(added));
        self.save_now(cx, None);
        cx.notify();
    }

    pub(super) fn delete_node(&mut self, id: &str, cx: &mut Context<Self>) {
        self.edit("", |f| remove_node(f, id));
        if self.sel.as_deref() == Some(id) {
            self.sel = None;
        }
        self.files.remove(id);
        self.save_now(cx, None);
        cx.notify();
    }

    pub(super) fn try_connect(&mut self, a: String, b: String, side: u8, cx: &mut Context<Self>) {
        let result = self.edit("", |f| add_edge(f, &a, &b, side)).unwrap_or(Ok(()));
        match result {
            Ok(()) => {
                self.msg = None;
                self.save_now(cx, None);
            }
            Err(e) => self.msg = Some((false, e.show(cx))),
        }
        cx.notify();
    }

    /// The "connect to…" choice and Enter on a target: wire, or unwire when already wired.
    pub(super) fn toggle_connect(&mut self, a: String, b: String, side: u8, cx: &mut Context<Self>) {
        match self.edit("", |f| toggle_edge(f, &a, &b, side)).unwrap_or(Ok(())) {
            Ok(()) => {
                self.msg = None;
                self.save_now(cx, None);
            }
            Err(e) => self.msg = Some((false, e.show(cx))),
        }
        cx.notify();
    }

    pub(super) fn cut_edge_near(&mut self, world: (f32, f32)) -> bool {
        let Some(f) = self.flow() else { return false };
        let mut victim = None;
        for (i, e) in f.edges.iter().enumerate() {
            let (Some(a), Some(b)) = (f.node(&e.from), f.node(&e.to)) else { continue };
            let pts = bezier_points(out_port(a, e.port), in_port(b), 16);
            if pts.windows(2).any(|w| seg_dist_sq(world, w[0], w[1]) < WIRE_HIT * WIRE_HIT) {
                victim = Some(i);
                break;
            }
        }
        if let Some(i) = victim {
            self.edit("", |f| f.edges.remove(i));
            return true;
        }
        false
    }

    // ----------------------------------------------------------------- running

    /// `run()` from WorkflowPage.jsx:155 — server graphs go through `/api/flows/{id}/run` right after the pref
    /// write, video-only graphs compile to a client job (spec §4 table).
    pub(super) fn run(&mut self, cx: &mut Context<Self>) {
        self.msg = None;
        self.error = None;
        if self.sending || self.job.as_ref().is_some_and(kit::job_live) || self.run_asked {
            return;
        }
        let st = SkillTexts::build(&self.skills, cx);
        let map = common_map(&self.common, false);
        if self.on_server() {
            let Some(f) = self.flow() else { return };
            let id = f.id.clone();
            if let Some(j) = server_job_json(f, &st, &map, &|e| e.show(cx)) {
                if let Some(e) = j["error"].as_str() {
                    self.msg = Some((false, e.to_string()));
                    cx.notify();
                    return;
                }
            }
            if self.prefs.is_none() {
                return; // save_now writes nothing yet, so nothing would ever clear `run_asked`
            }
            self.run_asked = true;
            self.save_now(cx, Some(Box::new(move |page, cx| page.run_on_server(id, false, cx))));
            return;
        }
        let (nodes, edges) = match self.flow() {
            Some(f) => (f.nodes.clone(), f.edges.clone()),
            None => return,
        };
        let has_ai = !self.common.refine.is_empty();
        let p = match compile(&nodes, &edges, &st, has_ai) {
            Ok(p) => p,
            Err(e) => {
                self.msg = Some((false, e.show(cx)));
                cx.notify();
                return;
            }
        };
        match p {
            Compiled::Voice { src, cfg } => {
                if src.r#type != "source_file" || !self.files.contains_key(&src.id) {
                    self.msg = Some((false, tx(cx, "VOICE_TRAINING_NEEDS_SOURCE_NODE_FILE").to_string()));
                    cx.notify();
                    return;
                }
                let path = self.files[&src.id].clone();
                let fields = vec![
                    ("name".into(), cfg_str(&cfg, "name")),
                    ("lang".into(), cfg_str(&cfg, "lang")),
                    ("ranges".into(), cfg_str(&cfg, "ranges")),
                    ("denoise".into(), cfg_bool(&cfg, "denoise").to_string()),
                    ("isolate".into(), cfg_bool(&cfg, "isolate").to_string()),
                ];
                self.begin_job(Method::Multipart(fields, vec![("file".into(), path)]), "/api/voices", cx);
            }
            Compiled::Video { src, cfg, over } => {
                // `{...p.cfg, ...common(), ...p.override}` — the override wins last (JSX:166)
                let mut body = cfg;
                for (k, v) in common_map(&self.common, true) {
                    body.insert(k, v);
                }
                for (k, v) in over {
                    body.insert(k, v);
                }
                match src.r#type.as_str() {
                    "source_link" => {
                        let link = cfg_str(&src.config, "url");
                        if link.trim().is_empty() {
                            self.msg = Some((false, tx(cx, "ENTER_LINK_SOURCE_NODE").to_string()));
                            cx.notify();
                            return;
                        }
                        body.insert("url".into(), json!(link.trim()));
                        if body.get("src").is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
                            body.insert("src".into(), Value::Null);
                        }
                        if body.get("voice").is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
                            body.insert("voice".into(), Value::Null);
                        }
                        self.begin_job(Method::Post(Value::Object(body)), "/api/jobs/url", cx);
                    }
                    "source_local" => {
                        let path = cfg_str(&src.config, "path");
                        if path.trim().is_empty() {
                            self.msg = Some((false, tx(cx, "ENTER_PATH_SOURCE_NODE").to_string()));
                            cx.notify();
                            return;
                        }
                        let mut fields = fields_to_form(&body);
                        fields.push(("local_path".into(), path.trim().to_string()));
                        self.begin_job(Method::Form(fields), "/api/jobs", cx);
                    }
                    _ => {
                        let Some(path) = self.files.get(&src.id).cloned() else {
                            self.msg = Some((false, tx(cx, "CHOOSE_FILE_SOURCE_NODE").to_string()));
                            cx.notify();
                            return;
                        };
                        let fields = fields_to_form(&body);
                        self.begin_job(Method::Multipart(fields, vec![("file".into(), path)]), "/api/jobs", cx);
                    }
                }
            }
        }
    }

    /// `sure` only after the user's yes to LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS (the last run was cut after its post
    /// block began: running again may post twice).
    pub(super) fn run_on_server(&mut self, id: String, sure: bool, cx: &mut Context<Self>) {
        let path = format!("/api/flows/{}/run", encode(&id));
        self.runs_busy = true;
        kit::request_coded(cx, Method::Post(run_body(sure)), path, move |page, answer, cx| {
            page.runs_busy = false;
            page.run_asked = false;
            match answer {
                Ok(_) => page.last_runs_poll = None,
                Err((code, e)) if run_needs_yes(code.as_deref(), sure) => {
                    page.run_asked = true; // until the question is answered
                    page.ask_run = Some((e, id));
                }
                Err((_, e)) => page.msg = Some((false, e)), // 404 / 429 arrive as the server's own sentence
            }
            cx.notify();
        });
    }

    /// The question after a refused run: the server's sentence; only Run sends the run again with `sure`.
    pub(super) fn ask_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((said, id)) = self.ask_run.take() else { return };
        // Cancel first (the default): an Enter held or pressed twice after Run must not answer this question yes
        let buttons = [tx(cx, "CANCEL"), tx(cx, "RUN_WORKFLOW")];
        let prompt = window.prompt(PromptLevel::Warning, &said, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            let yes = prompt.await == Ok(1);
            this.update(cx, |page, cx| {
                if yes {
                    page.run_on_server(id, true, cx);
                } else {
                    page.run_asked = false;
                    page.msg = Some((false, said));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn poll_runs(&mut self, cx: &mut Context<Self>) {
        if self.runs_busy {
            return;
        }
        let Some(f) = self.flow() else { return };
        let id = f.id.clone();
        self.runs_busy = true;
        let path = format!("/api/flows/runs?flow={}", encode(&id));
        request(cx, Method::Get, path, move |page, answer, _| {
            page.runs_busy = false;
            page.last_runs_poll = Some(Instant::now());
            page.runs = runs_after(std::mem::take(&mut page.runs), &page.runs_for, &id, answer);
            page.runs_for = id;
        });
    }

    pub(super) fn stop_run(&mut self, id: String, cx: &mut Context<Self>) {
        let path = format!("/api/flows/runs/{}/stop", encode(&id));
        request(cx, Method::Post(json!({})), path, |page, answer, cx| {
            if let Err(e) = answer {
                page.msg = Some((false, e));
            }
            page.poll_runs(cx);
        });
    }

    pub(super) fn begin_job(&mut self, method: Method, path: &'static str, cx: &mut Context<Self>) {
        self.sending = true;
        self.job = None;
        self.job_id = String::new();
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

    pub(super) fn apply_job(&mut self, job: Value, cx: &mut Context<Self>) {
        let status = text(&job, "status");
        self.error = if status == "error" { kit::job_error(&job, cx) } else { None };
        self.job_id = text(&job, "id").to_string();
        self.job = Some(job);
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
                let path = format!("/api/jobs/{}", encode(&id));
                kit::poll(cx, path, move |page, answer, cx| {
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
                            if page.poll_fails >= 5 {
                                page.poll_token += 1;
                                page.job = None; // no one updates it any more: Run must not lock forever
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

    pub(super) fn cancel_job(&mut self, cx: &mut Context<Self>) {
        if self.job_id.is_empty() {
            return;
        }
        self.poll_token += 1;
        request(cx, Method::Delete, kit::cancel_path(&self.job_id), |page, answer, cx| {
            if let Err(e) = answer {
                page.error = Some(e);
            }
            page.job = None;
            cx.notify();
        });
    }

    // ----------------------------------------------------------------- flows (the many named graphs)

    pub(super) fn pick_flow(&mut self, id: String, cx: &mut Context<Self>) {
        self.wf.current = id;
        self.sel = None;
        self.last_edit.clear(); // block ids repeat across workflows
        self.link = None;
        self.last_runs_poll = None;
        cx.notify();
    }

    pub(super) fn add_flow(&mut self, cx: &mut Context<Self>) {
        if self.wf.flows.len() >= 50 {
            self.msg = Some((false, tx(cx, "AT_MOST_50_WORKFLOWS").to_string()));
            cx.notify();
            return;
        }
        let id = uid("f", 6);
        self.wf.flows.push(WfFlow { id: id.clone(), name: format!("Workflow {}", self.wf.flows.len() + 1), enabled: false, nodes: Vec::new(), edges: Vec::new() });
        self.pick_flow(id, cx);
        self.save_now(cx, None);
    }

    pub(super) fn duplicate_flow(&mut self, cx: &mut Context<Self>) {
        if self.wf.flows.len() >= 50 {
            self.msg = Some((false, tx(cx, "AT_MOST_50_WORKFLOWS").to_string()));
            cx.notify();
            return;
        }
        let Some(mut copy) = self.flow().cloned() else { return };
        copy.id = uid("f", 6);
        copy.name = format!("{} (2)", copy.name);
        copy.enabled = false;
        for n in &mut copy.nodes {
            if n.r#type == "t_webhook" {
                n.config.insert("token".into(), json!(uid("", 16)));
            }
        }
        let id = copy.id.clone();
        self.wf.flows.push(copy);
        self.pick_flow(id, cx);
        self.save_now(cx, None);
    }

    pub(super) fn delete_flow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = [tx(cx, "DELETE"), tx(cx, "CANCEL")];
        let question = tx(cx, "DELETE_THIS_WORKFLOW");
        let prompt = window.prompt(PromptLevel::Warning, &question, None, &[buttons[0].as_ref(), buttons[1].as_ref()], cx);
        cx.spawn(async move |this, cx| {
            if prompt.await != Ok(0) {
                return;
            }
            this.update(cx, |page, cx| {
                page.hist.remove(&page.wf.current);
                page.last_edit.clear();
                page.link = None;
                page.wf.flows.retain(|f| f.id != page.wf.current);
                // re-clean the rest, exactly the web's `open(old => cleanStore({flows: …}))`
                let m = json!({ "flows": page.wf.flows.iter().map(|f| flow_json(f, None)).collect::<Vec<_>>() });
                page.wf = clean_store(Some(&m));
                page.sel = None;
                page.last_runs_poll = None;
                page.save_now(cx, None);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn toggle_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(f) = self.wf.flow_mut() {
            f.enabled = on;
        }
        // the server re-reads the pref on every poll loop, so this takes effect right away
        self.save_now(cx, None);
        cx.notify();
    }

    pub(super) fn use_template(&mut self, graph: Value, cx: &mut Context<Self>) {
        let (nodes, edges) = clean_graph(&graph);
        self.edit("", |f| {
            f.nodes = nodes;
            f.edges = edges;
        });
        self.files.clear();
        self.msg = None;
        self.save_now(cx, None);
        cx.notify();
    }

    pub(super) fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.edit("", |f| {
            f.nodes.clear();
            f.edges.clear();
        });
        self.link = None;
        self.sel = None;
        self.files.clear();
        self.save_now(cx, None);
        cx.notify();
    }

    /// The web's `⤓`: a bare graph with the webhook token washed out — never export a live password.
    pub(super) fn export_json(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.flow() else { return };
        let nodes: Vec<Value> = f
            .nodes
            .iter()
            .map(|n| {
                let mut j = node_json(n);
                if n.r#type == "t_webhook" {
                    j["config"] = json!({ "token": "" });
                }
                j
            })
            .collect();
        let edges: Vec<Value> = f.edges.iter().map(edge_json).collect();
        let doc = json!({ "version": 2, "name": f.name, "edges": edges, "nodes": nodes });
        let text = serde_json::to_string_pretty(&doc).unwrap_or_else(|_| doc.to_string());
        let path = std::env::temp_dir().join("workflow.json");
        match std::fs::write(&path, text) {
            Ok(()) => cx.open_url(&file_url(&path)),
            Err(e) => self.msg = Some((false, e.to_string())),
        }
        cx.notify();
    }

    /// The web's `⤒`: clean through the same guards as a load, then neutralise what an outside file must not do
    /// (no local network from `http`, a fresh webhook token, triggers off).
    pub(super) fn import_json(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let chosen = match prompt.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = chosen else { return };
            let read = cx
                .background_spawn(async move {
                    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > 1_000_000 {
                        return Err("too-large".to_string());
                    }
                    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                    serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |page, cx| match read {
                Ok(data) if data["nodes"].is_array() => {
                    let (mut nodes, edges) = clean_graph(&data);
                    for n in &mut nodes {
                        if n.r#type == "http" {
                            n.config.insert("local".into(), json!(false));
                        }
                        if n.r#type == "t_webhook" {
                            n.config.insert("token".into(), json!(uid("", 16)));
                        }
                    }
                    let count = nodes.len();
                    page.edit("", |f| {
                        f.nodes = nodes;
                        f.edges = edges;
                        f.enabled = false;
                    });
                    page.link = None;
                    page.files.clear();
                    page.sel = None;
                    page.msg = Some((true, tx_with(cx, "IMPORTED_NODES_RESELECT_FILE_SOURCE_NODE", &[&count.to_string()]).to_string()));
                    page.save_now(cx, None);
                }
                Ok(_) => page.msg = Some((false, tx(cx, "MISSING_NODES").to_string())),
                Err(_) => page.msg = Some((false, tx(cx, "INVALID_WORKFLOW_JSON_FILE").to_string())),
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn pick_file(&mut self, node_id: String, cx: &mut Context<Self>) {
        kit::pick_file(cx, move |page, _, path| {
            page.files.insert(node_id, path);
        });
    }
}
