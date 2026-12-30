//! Render: node summary, palette, property panel, runs card, dock, toolbar, page render.
use super::*;

impl Render for Workflow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // shown again after a while: Settings, Skills or the web may have changed what was read at startup
        if kit::shown_again(&mut self.visit, cx) && self.prefs.is_some() {
            self.load_prefs(cx);
        }
        self.seen = Some(Instant::now());
        self.ask_run(window, cx);
        self.tick(cx);
        self.start_ticking(cx);
        let sel_node = self.sel.clone().and_then(|id| self.flow().and_then(|f| f.node(&id)).cloned());
        let toolbar = self.toolbar(window, cx);
        // screenshots cannot press keys: `VT_SHOT=WORKFLOW,node=n2` shows block n2 focused (kit::shot)
        if !self.shot_done && self.fitted {
            self.shot_done = true;
            if let Some(id) = kit::shot("node").filter(|id| self.flow().is_some_and(|f| f.node(id).is_some())) {
                self.sel = Some(id);
                self.focus.focus(window, cx);
            }
        }
        let canvas = self.canvas_area(window, cx);
        let palette = self.palette(cx);
        let panel = sel_node.as_ref().map(|n| self.property_panel(n, window, cx));
        let dock = self.dock(cx);
        // the toolbar sits above the canvas, not over it: nodes near the top were drawn under it, and the palette's first rows too
        let board = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(div().absolute().inset_0().child(canvas))
            .child(palette)
            .children(panel)
            .children(dock.map(|d| {
                div()
                    .id("wf-dock")
                    .absolute()
                    .bottom_2()
                    .left(px(246.))
                    .right(px(316.))
                    .max_h(px(220.))
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().secondary)
                    .overflow_y_scroll()
                    .occlude()
                    .child(d)
            }));
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|page, ev: &KeyDownEvent, window, cx| page.on_key(ev, window, cx)))
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .child(toolbar)
            .child(board)
    }
}

impl Workflow {
    /// Two short config lines inside the node box (the web embeds the whole form; the panel holds it here).
    pub(super) fn node_summary(&self, n: &WfNode, cx: &App) -> Vec<SharedString> {
        let mut lines: Vec<SharedString> = Vec::new();
        if n.r#type == "source_file" {
            let name = self.files.get(&n.id).and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default();
            lines.push(if name.is_empty() { tx(cx, "CHOOSE_FILE_SOURCE_NODE") } else { name.into() });
        } else if n.r#type == "t_webhook" {
            lines.push(kit::url(&format!("/api/hooks/{}", cfg_str(&n.config, "token"))).into());
        } else if let Some(d) = node_def(&n.r#type) {
            for f in d.fields {
                if matches!(f.kind, Kind::Hook | Kind::File) || !field_shown(f, &n.config) {
                    continue;
                }
                let v = match n.config.get(f.k) {
                    // a choice shows its label, not the stored value ("local")
                    Some(Value::String(s)) if !s.is_empty() => match f.kind {
                        Kind::Select(opts) => opts.iter().find(|o| o.value() == s).map_or_else(|| s.clone(), |o| o.label(cx).to_string()),
                        _ => s.clone(),
                    },
                    Some(Value::Array(a)) if !a.is_empty() => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","),
                    Some(Value::Bool(true)) => "✓".to_string(),
                    _ => continue,
                };
                let shown: String = v.chars().take(40).collect();
                lines.push(format!("{}: {}", f.label.show(cx), shown).into());
                if lines.len() == 2 {
                    break;
                }
            }
        }
        lines
    }

    pub(super) fn palette(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, picked, ink) = (theme.border, theme.muted_foreground, theme.secondary, theme.primary);
        let groups: Vec<_> = GROUPS
            .iter()
            .map(|(title, types)| {
                let rows: Vec<_> = types
                    .iter()
                    .map(|ty| {
                        let d = node_def(ty).unwrap();
                        chip(format!("wf-pal-{ty}"), format!("{} {}", d.icon, d.title.show(cx)).into(), false, picked, line, ink)
                            .w_full()
                            .on_click(cx.listener(move |page, _, _, cx| page.add_node(ty, cx)))
                    })
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(muted).child(title.show(cx)))
                    .child(div().flex().flex_col().gap_1().children(rows))
            })
            .collect();
        div()
            .absolute()
            .left_2()
            .top_2()
            .when(self.palette, |d| d.bottom_2()) // folded: only the header, so the nodes beside it stay reachable
            .w(px(220.))
            .p_2()
            .rounded_lg()
            .border_1()
            .border_color(line)
            .bg(cx.theme().secondary)
            .occlude()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().child(tx(cx, "WORKFLOW_BLOCKS")))
                    .child(div().flex_1())
                    .child(Button::new("wf-pal-fold").label(if self.palette { "◀" } else { "▶" }).xsmall().on_click(cx.listener(|page, _, _, cx| {
                        page.palette = !page.palette;
                        cx.notify();
                    }))),
            )
            .when(self.palette, |d| d.child(div().id("wf-pal-scroll").flex().flex_col().gap_2().overflow_y_scroll().children(groups)))
    }

    pub(super) fn property_panel(&mut self, node: &WfNode, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, accent, picked) = (theme.border, theme.muted_foreground, theme.primary, theme.secondary);
        let node_id = node.id.clone();
        let title = type_title(&node.r#type, cx);
        let icon = type_icon(&node.r#type);

        // the text widgets live as long as their node is selected: rebuilt on switch, kept in step every render
        if self.panel_for.as_deref() != Some(node_id.as_str()) {
            self.panel_for = Some(node_id.clone());
            self.texts.clear();
            self.areas.clear();
            self._input_subs.clear();
        }
        // `WF_BLOCK_KEYS` is the web block's accessible name; here it sits under the block's title
        let index = self.flow().and_then(|f| f.nodes.iter().position(|n| n.id == node_id)).map_or(0, |i| i + 1);
        let keys = tx_with(cx, "WF_BLOCK_KEYS", &[&format!("{title} {index}")]);
        // "connect to…": every block with an input, both outputs of a condition; a wired one offers to unwire
        let two = node_def(&node.r#type).is_some_and(|d| d.outs > 1);
        let links: Vec<_> = self
            .flow()
            .map(|f| targets(f, &node_id))
            .unwrap_or_default()
            .into_iter()
            .map(|(to, side, i, on)| {
                let name = format!("{} {i}", self.flow().and_then(|f| f.node(&to)).map(|m| type_title(&m.r#type, cx)).unwrap_or_default());
                let branch = if two { format!("{} → ", tx(cx, if side == 1 { "FALSE" } else { "TRUE" })) } else { String::new() };
                let label = if on { tx_with(cx, "WF_DISCONNECT", &[&name]).to_string() } else { name };
                let from = node_id.clone();
                chip(format!("wf-link-{node_id}-{to}-{side}"), format!("{branch}{label}").into(), on, picked, line, accent)
                    .on_click(cx.listener(move |page, _, _, cx| page.toggle_connect(from.clone(), to.clone(), side, cx)))
            })
            .collect();
        let fields: &[Field] = node_def(&node.r#type).map(|d| d.fields).unwrap_or(&[]);
        let mut rows = Vec::new();
        for f in fields.iter().filter(|f| field_shown(f, &node.config)) {
            let key = format!("{node_id}:{}", f.k);
            let fk = f.k;
            let want = node.config.get(f.k).and_then(Value::as_str).unwrap_or_default().to_string();
            let body = match f.kind {
                Kind::Text => {
                    let nid = node_id.clone();
                    let e = match self.texts.get(&key) {
                        Some(e) => e.clone(),
                        None => {
                            let ph = f.ph.show(cx);
                            let st = cx.new(|cx| InputState::new(window, cx).placeholder(ph));
                            let sub = cx.subscribe(&st, move |p: &mut Workflow, input, ev: &InputEvent, cx| {
                                if matches!(ev, InputEvent::Change) && !p.syncing {
                                    p.set_config(&nid, fk, json!(input.read(cx).value().to_string()), cx);
                                }
                            });
                            self._input_subs.push(sub);
                            self.texts.insert(key.clone(), st.clone());
                            st
                        }
                    };
                    self.syncing = true;
                    if e.read(cx).value().as_ref() != want {
                        let w = want.clone();
                        e.update(cx, |s, cx| s.set_value(w, window, cx));
                    }
                    self.syncing = false;
                    div().w_full().child(Input::new(&e).small().w_full()).into_any_element()
                }
                Kind::Area => {
                    let nid = node_id.clone();
                    let e = match self.areas.get(&key) {
                        Some(e) => e.clone(),
                        None => {
                            let ph = f.ph.show(cx);
                            let st = cx.new(|cx| TextareaState::new(window, cx).placeholder(ph));
                            let sub = cx.subscribe(&st, move |p: &mut Workflow, input, ev: &InputEvent, cx| {
                                if matches!(ev, InputEvent::Change) && !p.syncing {
                                    p.set_config(&nid, fk, json!(input.read(cx).value().to_string()), cx);
                                }
                            });
                            self._input_subs.push(sub);
                            self.areas.insert(key.clone(), st.clone());
                            st
                        }
                    };
                    self.syncing = true;
                    if e.read(cx).value().as_ref() != want {
                        let w = want.clone();
                        e.update(cx, |s, cx| s.set_value(w, window, cx));
                    }
                    self.syncing = false;
                    div().h(px(84.)).w_full().child(Textarea::new(&e).small().w_full().h(px(84.))).into_any_element()
                }
                Kind::Select(opts) => {
                    let rows: Vec<_> = opts
                        .iter()
                        .map(|o| {
                            let v = o.value().to_string();
                            let label = o.label(cx);
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), label, want == v, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                page.set_config(&nid, fk, json!(v.clone()), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
                Kind::Langs { auto } => {
                    let mut opts: Vec<(String, SharedString)> = Vec::new();
                    if auto {
                        opts.push((String::new(), tx(cx, "AUTO_DETECT")));
                    }
                    opts.extend(LANGS.iter().map(|(code, lab)| ((*code).to_string(), lab.show(cx))));
                    let rows: Vec<_> = opts
                        .into_iter()
                        .map(|(v, label)| {
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), label, want == v, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                page.set_config(&nid, fk, json!(v.clone()), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
                Kind::Models => {
                    let rows: Vec<_> = MODELS
                        .iter()
                        .map(|m| {
                            let v = m.to_string();
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), v.clone().into(), want == v, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                page.set_config(&nid, fk, json!(v.clone()), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
                Kind::Checks(opts) => {
                    let chosen: Vec<String> =
                        node.config.get(f.k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
                    let rows: Vec<_> = opts
                        .iter()
                        .map(|o| {
                            let v = o.to_string();
                            let on = chosen.contains(&v);
                            let cur = chosen.clone();
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), v.clone().into(), on, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                let mut next = cur.clone();
                                if let Some(pos) = next.iter().position(|x| *x == v) {
                                    next.remove(pos);
                                } else {
                                    next.push(v.clone());
                                }
                                page.set_config(&nid, fk, json!(next), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
                Kind::Bool => {
                    let nid = node_id.clone();
                    Checkbox::new(format!("wf-{key}"))
                        .checked(cfg_bool(&node.config, f.k))
                        .label(f.label.show(cx))
                        .small()
                        .on_click(cx.listener(move |page, ev: &bool, _, cx| {
                            page.set_config(&nid, fk, json!(*ev), cx);
                        }))
                        .into_any_element()
                }
                Kind::Color => {
                    let rows: Vec<_> = COLOR_SWATCHES
                        .iter()
                        .map(|hex| {
                            let v = hex.to_string();
                            let nid = node_id.clone();
                            div()
                                .id(SharedString::from(format!("wf-{key}-{v}")))
                                .size(px(22.))
                                .rounded_md()
                                .border_2()
                                .border_color(if want == v { accent } else { line })
                                .bg(rgb(hex_rgb(&v)))
                                .cursor_pointer()
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    page.set_config(&nid, fk, json!(v.clone()), cx);
                                }))
                        })
                        .collect();
                    div().flex().items_center().gap_2().children(rows).child(div().text_xs().text_color(muted).child(want.clone())).into_any_element()
                }
                Kind::Hook => {
                    let full = kit::url(&format!("/api/hooks/{}", cfg_str(&node.config, "token")));
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().child(full.clone()))
                        .child(Button::new(format!("wf-{key}-copy")).label(tx(cx, "COPY_TO_CLIPBOARD")).xsmall().on_click(cx.listener(move |_, _, _, app| kit::copy(&full, app))))
                        .child(div().text_xs().text_color(muted).child(tx(cx, "CALL_GET_POST_JSON_WHILE_WORKFLOW")))
                        .into_any_element()
                }
                Kind::File => {
                    let chosen = self.files.get(&node_id).cloned();
                    let nid = node_id.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(Button::new(format!("wf-{key}-pick")).label(tx(cx, "CHOOSE")).xsmall().on_click(cx.listener(move |page, _, _, cx| page.pick_file(nid.clone(), cx))))
                        .when_some(chosen, |d, p| {
                            d.child(div().text_xs().text_color(accent).child(tx_with(cx, "SELECTED", &[&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()])))
                        })
                        .into_any_element()
                }
                Kind::Skill => {
                    let mut opts: Vec<(String, SharedString)> = vec![("*".to_string(), tx(cx, "DEFAULT_2"))];
                    for (id, role, name_code, _) in BUILTIN_SKILLS {
                        if *role == "agent" {
                            opts.push(((*id).to_string(), tx(cx, name_code)));
                        }
                    }
                    for s in self.skills.mine.iter().filter(|s| s.role == "agent") {
                        opts.push((s.id.clone(), s.name.clone().into()));
                    }
                    let cur = cfg_str(&node.config, "skill");
                    let rows: Vec<_> = opts
                        .into_iter()
                        .map(|(v, label)| {
                            let nid = node_id.clone();
                            chip(format!("wf-{key}-{v}"), label, cur == v, picked, line, accent).on_click(cx.listener(move |page, _, _, cx| {
                                page.set_config(&nid, fk, json!(v.clone()), cx);
                            }))
                        })
                        .collect();
                    div().flex().flex_wrap().gap_1().children(rows).into_any_element()
                }
            };
            let label = match f.kind {
                Kind::Bool => None,
                _ => Some(div().text_xs().text_color(muted).child(f.label.show(cx))),
            };
            rows.push(div().flex().flex_col().gap_1().children(label).child(body).into_any_element());
        }
        div()
            .id(SharedString::from(format!("wf-panel-scroll-{node_id}")))
            .absolute()
            .right_2()
            .top_2()
            .bottom_2()
            .w(px(300.))
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(line)
            .bg(cx.theme().secondary)
            .overflow_y_scroll()
            .occlude()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(format!("{icon} {title}")))
                    .child(div().text_xs().text_color(muted).child(format!("#{node_id}")))
                    .child(Button::new(format!("wf-panel-close-{node_id}")).label("×").xsmall().on_click(cx.listener(|page, _, _, cx| {
                        page.sel = None;
                        cx.notify();
                    }))),
            )
            .child(div().text_xs().text_color(muted).child(keys))
            .when(rows.is_empty(), |d| d.child(div().text_sm().text_color(muted).child(tx(cx, "NO_OPTIONS"))))
            .children(rows)
            .when(!links.is_empty(), |d| {
                d.child(div().flex().flex_col().gap_1().child(div().text_xs().text_color(muted).child(tx(cx, "WF_CONNECT_TO"))).child(div().flex().flex_wrap().gap_1().children(links)))
            })
    }

    pub(super) fn runs_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (line, muted, danger) = (theme.border, theme.muted_foreground, theme.danger);
        let mark = |s: &str| match s {
            "ok" => "✓",
            "error" => "✕",
            "skipped" => "–",
            _ => "…",
        };
        let rows: Vec<_> = self
            .runs
            .iter()
            .take(8)
            .enumerate()
            .map(|(idx, r)| {
                let status = text(r, "status");
                let why = match text(r, "trigger").as_ref() {
                    "manual" => tx(cx, "MANUAL").to_string(),
                    "schedule" => tx(cx, "SCHEDULED").to_string(),
                    "folder" => tx(cx, "NEW_FILE").to_string(),
                    other => other.to_string(),
                };
                let err = run_error(r, |code, args, fallback| from_server(cx, code, args, fallback).to_string(), |code, args| tx_with(cx, code, args).to_string());
                let rid = text(r, "id").to_string();
                let live = matches!(status.as_ref(), "queued" | "running");
                let mut block = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .py_1()
                    .border_b_1()
                    .border_color(line)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(div().child(format!("{} {}", mark(&status), fmt_started(&text(r, "started")))))
                            .child(div().text_xs().text_color(muted).child(why))
                            .when(live, |d| {
                                d.child(Button::new(format!("wf-stop-{rid}")).label(tx(cx, "STOP")).xsmall().on_click(cx.listener({
                                    let rid = rid.clone();
                                    move |page: &mut Workflow, _, _, cx| {
                                        let id = rid.clone();
                                        page.stop_run(id, cx);
                                    }
                                })))
                            }),
                    )
                    .children(err.map(|e| div().text_xs().text_color(danger).child(e)));
                if idx == 0 {
                    if let Some(map) = r["nodes"].as_object() {
                        let details: Vec<_> = map
                            .iter()
                            .map(|(id, ns)| {
                                let title = self
                                    .flow()
                                    .and_then(|f| f.node(id))
                                    .map(|n| format!("{} {}", type_icon(&n.r#type), type_title(&n.r#type, cx)))
                                    .unwrap_or_else(|| id.clone());
                                let tail = from_server(cx, ns["errorCode"].as_str(), ns["errorArgs"].as_array().map(Vec::as_slice), ns["error"].as_str().unwrap_or_default());
                                let tail = if tail.is_empty() { String::new() } else { format!(" · {tail}") };
                                let secs = format!("{:.1}", ns["ms"].as_f64().unwrap_or(0.0) / 1000.0);
                                // each block's own output under its line (RunList.jsx): the first sample alone could be any block's
                                div()
                                    .flex()
                                    .flex_col()
                                    .text_xs()
                                    .child(div().text_color(muted).child(tx_with(cx, "ITEMS_S", &[&mark(text(ns, "status").as_ref()), &title, &ns["items"].as_i64().unwrap_or(0).to_string(), &secs, &tail])))
                                    .children(block_sample(ns))
                                    .into_any_element()
                            })
                            .collect();
                        block = block.child(div().flex().flex_col().children(details));
                    }
                }
                block.into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_sm().child(tx(cx, "RUN_HISTORY")))
            .when(self.runs.is_empty(), |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "NO_RUNS_YET"))))
            .children(rows)
            .into_any_element()
    }

    pub(super) fn dock(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let (muted, accent, danger) = (theme.muted_foreground, theme.primary, theme.danger);
        let server = self.on_server();
        let empty_flow = self.flow().is_none_or(|f| f.nodes.is_empty());
        let mut col = div()
            .flex()
            .flex_col()
            .gap_1()
            .children(self.msg.clone().map(|(ok, m)| div().text_sm().when(ok, |d| d.text_color(accent)).when(!ok, |d| d.text_color(danger)).child(m)))
            .children(self.error.clone().map(|e| div().text_sm().text_color(danger).child(e)))
            .when(empty_flow, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "CONNECT_STEPS_BY_DRAG_DROP"))))
            .when(server, |d| d.child(div().text_xs().text_color(muted).child(tx(cx, "WORKFLOW_RUNS_SERVER_EVEN_BROWSER_CLOSED"))));
        if server {
            col = col.child(self.runs_card(cx));
        } else if let Some(job) = self.job.clone() {
                let status = text(&job, "status");
                let step = from_server(cx, job["stepCode"].as_str(), job["stepArgs"].as_array().map(Vec::as_slice), text(&job, "step").as_ref());
                let pct = job["percent"].as_f64().map(|p| format!(" · {}%", p.round() as i64)).unwrap_or_default();
                let line_txt: String = match status.as_ref() {
                    "queued" => tx(cx, "WAITING").to_string(),
                    "done" => tx(cx, "DONE_2").to_string(),
                    "error" => tx(cx, "ERROR_2").to_string(),
                    _ if !step.is_empty() => format!("{step}{pct}"),
                    _ => tx(cx, "RUNNING").to_string(),
                };
                col = col
                    .child(div().text_sm().child(line_txt))
                    .when(matches!(status.as_ref(), "queued" | "running"), |d| {
                        d.child(Button::new("wf-job-cancel").label(tx(cx, "CANCEL")).xsmall().on_click(cx.listener(|page, _, _, cx| page.cancel_job(cx))))
                    });
                let files: Vec<(String, String)> = job["files"]
                    .as_object()
                    .map(|o| o.iter().map(|(k, v)| (k.clone(), str_of(v))).filter(|(_, v)| !v.is_empty()).collect())
                    .unwrap_or_default();
                let jid = text(&job, "id").to_string();
                for (kind, name) in files {
                    let link = kit::url(&format!("/api/jobs/{}/files/{}", encode(&jid), encode(&name)));
                    col = col.child(
                        div()
                            .id(SharedString::from(format!("wf-file-{kind}-{name}")))
                            .text_sm()
                            .text_color(accent)
                            .cursor_pointer()
                            .child(kit::file_label(cx, &kind))
                            .on_click(move |_, _, app| app.open_url(&link)),
                    );
                }
            } else if self.msg.is_none() && self.error.is_none() && !empty_flow {
                return None; // nothing to say: no empty box (an empty flow keeps its hint)
            }
        Some(col.into_any_element())
    }

    pub(super) fn toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, muted, picked, ink, danger) = (theme.border, theme.muted_foreground, theme.secondary, theme.primary, theme.danger);
        // the name box follows the current flow when it changes (never while typing in it)
        if self.name_for != self.wf.current || self.name_cut {
            self.name_cut = false;
            let want = self.flow().map(|f| f.name.clone()).unwrap_or_default();
            self.name_for = self.wf.current.clone();
            self.syncing = true;
            self.name_in.update(cx, |s, cx| s.set_value(want, window, cx));
            self.syncing = false;
        }
        let flow_chips: Vec<_> = self
            .wf
            .flows
            .iter()
            .map(|f| {
                let id = f.id.clone();
                let on = id == self.wf.current;
                chip(format!("wf-flow-{id}"), format!("{}{}", if f.enabled { "● " } else { "" }, f.name).into(), on, picked, line, ink)
                    .on_click(cx.listener(move |page, _, _, cx| page.pick_flow(id.clone(), cx)))
            })
            .collect();
        let listening = self.listening();
        let enabled = self.flow().is_some_and(|f| f.enabled);
        let server = self.on_server();
        let busy_run = self.sending || self.job.as_ref().is_some_and(kit::job_live);
        let msg = self.msg.clone();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(line)
            .bg(cx.theme().background)
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .children(flow_chips)
                    .child(div().w(px(200.)).child(Input::new(&self.name_in).small().w_full()))
                    .child(Button::new("wf-new").label("＋").xsmall().on_click(cx.listener(|page, _, _, cx| page.add_flow(cx))))
                    .child(Button::new("wf-dup").label("⧉").xsmall().on_click(cx.listener(|page, _, _, cx| page.duplicate_flow(cx))))
                    .child(Button::new("wf-delf").label("🗑").xsmall().on_click(cx.listener(|page, _, window, cx| page.delete_flow(window, cx))))
                    .when(listening, |d| {
                        d.child(
                            Checkbox::new("wf-enabled")
                                .checked(enabled)
                                .label(tx(cx, "TRIGGERS_ON").replace("{0}", "").trim().to_string())
                                .small()
                                .on_click(cx.listener(|page, ev: &bool, _, cx| page.toggle_enabled(*ev, cx))),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("wf-run")
                            .label(tx(cx, "RUN_WORKFLOW"))
                            .primary()
                            .xsmall()
                            .disabled(if server { self.run_asked } else { busy_run || self.prefs.is_none() })
                            .on_click(cx.listener(|page, _, _, cx| page.run(cx))),
                    )
                    .child(Button::new("wf-template").label("✨").tooltip(tx(cx, "TEMPLATE_TRANSLATE_SUBTITLES")).xsmall().on_click(cx.listener(|page, _, _, cx| page.use_template(sample_graph(), cx))))
                    .child(
                        Button::new("wf-template-post")
                            .label(format!("✨ {}", tx(cx, "TEMPLATE_LINK_TO_POST")))
                            .xsmall()
                            .on_click(cx.listener(|page, _, _, cx| page.use_template(link_to_post_graph(), cx))),
                    )
                    .child(Button::new("wf-clear").label("⌫").xsmall().on_click(cx.listener(|page, _, _, cx| page.clear_all(cx))))
                    .child(Button::new("wf-undo").label(tx(cx, "UNDO")).tooltip("Ctrl+Z").xsmall().disabled(!self.can_step(true)).on_click(cx.listener(|page, _, _, cx| page.step(true, cx))))
                    .child(Button::new("wf-redo").label(tx(cx, "REDO")).tooltip("Ctrl+Y").xsmall().disabled(!self.can_step(false)).on_click(cx.listener(|page, _, _, cx| page.step(false, cx))))
                    .child(Button::new("wf-export").label("⤓").xsmall().on_click(cx.listener(|page, _, _, cx| page.export_json(cx))))
                    .child(Button::new("wf-import").label("⤒").xsmall().on_click(cx.listener(|page, _, _, cx| page.import_json(cx))))
                    .child(Button::new("wf-zoom-out").label("−").tooltip(tx(cx, "ZOOM_OUT")).xsmall().on_click(cx.listener(|page, _, _, cx| page.zoom_by(-0.1, None, cx))))
                    .child(Button::new("wf-zoom").label(format!("{}%", (self.zoom * 100.).round())).xsmall().on_click(cx.listener(|page, _, _, cx| page.zoom_by(0., None, cx))))
                    .child(Button::new("wf-zoom-in").label("+").tooltip(tx(cx, "ZOOM_IN")).xsmall().on_click(cx.listener(|page, _, _, cx| page.zoom_by(0.1, None, cx))))
                    .child(Button::new("wf-fit").label("⤢").xsmall().on_click(cx.listener(|page, _, _, cx| {
                        page.fit();
                        cx.notify();
                    })))
                    .when_some(msg, |d, (ok, m)| d.child(div().text_xs().when(ok, |x| x.text_color(ink)).when(!ok, |x| x.text_color(danger)).child(m)))
                    .child(div().flex_1())
                    .child(div().text_xs().text_color(muted).child(tx(cx, "WORKFLOW")))
            )
    }
}
