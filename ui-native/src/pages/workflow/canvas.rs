//! Canvas: zoom/pan/port/bezier geometry, canvas mouse/key handling, canvas area render.
use super::*;

// --------------------------------------------------------------------- zoom (screen = world × zoom − pan)

pub(super) const ZOOM_MIN: f32 = 0.4;

pub(super) const ZOOM_MAX: f32 = 1.5;

/// `zoomBy`: tenths, between 40 % and 150 %.
pub(super) fn zoom_step(z: f32, d: f32) -> f32 {
    (((z + d) * 10.).round() / 10.).clamp(ZOOM_MIN, ZOOM_MAX)
}

pub(super) fn to_world(s: (f32, f32), pan: (f32, f32), z: f32) -> (f32, f32) {
    ((s.0 + pan.0) / z, (s.1 + pan.1) / z)
}

pub(super) fn to_screen(w: (f32, f32), pan: (f32, f32), z: f32) -> (f32, f32) {
    (w.0 * z - pan.0, w.1 * z - pan.1)
}

/// The pan that keeps the world point under `anchor` (canvas pixels) in place while the zoom goes from z0 to z1.
pub(super) fn zoom_pan(anchor: (f32, f32), pan: (f32, f32), z0: f32, z1: f32) -> (f32, f32) {
    let w = to_world(anchor, pan, z0);
    (w.0 * z1 - anchor.0, w.1 * z1 - anchor.1)
}

/// Zoom (never above 100 %) and pan that show the box `min..max` in a `cw × ch` canvas whose left `reserve`
/// pixels (the open palette) or top `top` pixels (the folded one) are covered: centred across, 16 px below `top`.
pub(super) fn fit_view(min: (f32, f32), max: (f32, f32), cw: f32, ch: f32, reserve: f32, top: f32) -> (f32, (f32, f32)) {
    let (aw, ah) = (cw - reserve - 32., ch - top - 32.);
    let (sw, sh) = ((max.0 - min.0).max(1.), (max.1 - min.1).max(1.));
    let z = (aw / sw).min(ah / sh).min(1.).max(ZOOM_MIN);
    (z, (min.0 * z - reserve - 16. - ((aw - sw * z) / 2.).max(0.), min.1 * z - top - 16.))
}

// --------------------------------------------------------------------- port geometry

/// Output port anchor of a node in world coordinates; `side` picks between the two outputs of an `if` (workflow.js:86).
pub(super) fn out_port(n: &WfNode, side: u8) -> (f32, f32) {
    (n.x as f32 + W, n.y as f32 + HEAD / 2. + f32::from(side) * 30.)
}

pub(super) fn in_port(n: &WfNode) -> (f32, f32) {
    (n.x as f32, n.y as f32 + HEAD / 2.)
}

/// The cubic curve the web draws (`curve` in WorkflowPage.jsx): control points pushed sideways.
pub(super) fn curve_dx(ax: f32, bx: f32) -> f32 {
    ((bx - ax).abs() / 2.).max(50.)
}

/// Samples the wire into `steps` points so it is stroked as a plain polyline (`PathBuilder::line_to`):
/// the safe drawing route on the Windows backend (spec §10 risk 1) — no curvature API needed, and the same
/// points serve as the wire hit-test data.
pub(super) fn bezier_points(a: (f32, f32), b: (f32, f32), steps: usize) -> Vec<(f32, f32)> {
    let dx = curve_dx(a.0, b.0);
    let c1 = (a.0 + dx, a.1);
    let c2 = (b.0 - dx, b.1);
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1. - t;
            (
                u * u * u * a.0 + 3. * u * u * t * c1.0 + 3. * u * t * t * c2.0 + t * t * t * b.0,
                u * u * u * a.1 + 3. * u * u * t * c1.1 + 3. * u * t * t * c2.1 + t * t * t * b.1,
            )
        })
        .collect()
}

pub(super) fn dist_sq(p: (f32, f32), q: (f32, f32)) -> f32 {
    (p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1)
}

pub(super) fn seg_dist_sq(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len2 = vx * vx + vy * vy;
    if len2 <= 0.0 {
        return dist_sq(p, a);
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0., 1.);
    dist_sq(p, (a.0 + t * vx, a.1 + t * vy))
}

// --------------------------------------------------------------------- rendering

/// A small bordered toggle used by the palette, the select fields and the flow list (the chip idiom of watch.rs).
pub(super) fn chip(id: String, label: SharedString, on: bool, picked: gpui::Hsla, line: gpui::Hsla, ink: gpui::Hsla) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(line)
        .cursor_pointer()
        .text_xs()
        .when(on, |d| d.bg(picked).text_color(ink))
        .child(label)
}

impl Workflow {
    // ----------------------------------------------------------------- canvas pointer handling

    /// World coordinates of a pointer position inside the canvas bounds (screen = world × zoom − pan; spec §2).
    pub(super) fn world_at(&self, pos: Point<Pixels>) -> (f32, f32) {
        let b = self.bounds.get();
        to_world((f32::from(pos.x - b.origin.x), f32::from(pos.y - b.origin.y)), self.pan, self.zoom)
    }

    /// Zoom by `d` keeping the point under `anchor` (canvas pixels) still; `None` = the middle of the canvas.
    pub(super) fn zoom_by(&mut self, d: f32, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let size = self.bounds.get().size;
        let anchor = anchor.unwrap_or((f32::from(size.width) / 2., f32::from(size.height) / 2.));
        let z1 = if d == 0. { 1. } else { zoom_step(self.zoom, d) };
        self.pan = zoom_pan(anchor, self.pan, self.zoom, z1);
        self.zoom = z1;
        cx.notify();
    }

    /// The whole flow in view, never above 100 %: beside the palette when it fits there, else with the palette folded.
    pub(super) fn fit(&mut self) {
        let size = self.bounds.get().size;
        let (cw, ch) = (f32::from(size.width), f32::from(size.height));
        let Some(f) = self.flow().filter(|f| !f.nodes.is_empty() && cw > 0.) else { return };
        let min = f.nodes.iter().fold((f32::MAX, f32::MAX), |m, n| (m.0.min(n.x as f32), m.1.min(n.y as f32)));
        let max = f.nodes.iter().fold((f32::MIN, f32::MIN), |m, n| (m.0.max(n.x as f32 + W), m.1.max(n.y as f32 + NODE_H)));
        let (mut z, mut pan) = if self.palette { fit_view(min, max, cw, ch, PALETTE_W, 0.) } else { fit_view(min, max, cw, ch, 0., PALETTE_TOP) };
        if z < 1. && self.palette {
            self.palette = false;
            (z, pan) = fit_view(min, max, cw, ch, 0., PALETTE_TOP);
        }
        self.zoom = z;
        self.pan = pan;
    }

    /// Pan just enough to show a block that the keyboard moved or focused (the web's `scrollIntoView`).
    pub(super) fn reveal(&mut self, id: &str) {
        let Some(n) = self.flow().and_then(|f| f.node(id)) else { return };
        let size = self.bounds.get().size;
        let (cw, ch) = (f32::from(size.width), f32::from(size.height));
        let z = self.zoom;
        let (x, y) = to_screen((n.x as f32, n.y as f32), self.pan, z);
        let (w, h) = (W * z, NODE_H * z);
        if x < 16. {
            self.pan.0 += x - 16.;
        } else if x + w > cw - 16. {
            self.pan.0 += x + w - cw + 16.;
        }
        if y < 16. {
            self.pan.1 += y - 16.;
        } else if y + h > ch - 16. {
            self.pan.1 += y + h - ch + 16.;
        }
    }

    /// The first text box of a block's panel: Enter goes there (a click on the canvas takes the keys back).
    pub(super) fn first_box(&self, id: &str, cx: &App) -> Option<gpui::FocusHandle> {
        let fields = self.flow()?.node(id).and_then(|n| node_def(&n.r#type))?.fields;
        fields.iter().find_map(|f| {
            let key = format!("{id}:{}", f.k);
            match f.kind {
                Kind::Text => self.texts.get(&key).map(|e| e.read(cx).focus_handle(cx)),
                Kind::Area => self.areas.get(&key).map(|e| e.read(cx).focus_handle(cx)),
                _ => None,
            }
        })
    }

    /// Keys without a mouse (`nodeKey` in WorkflowPage.jsx): Tab walks the blocks, arrows move the focused one
    /// (Shift: further), Delete removes it, C starts a wire (Shift+C: the False output), Enter on a target ends it
    /// (on an already wired target: removes the wire), Esc cancels; Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z undo and redo.
    /// Only while the page itself holds the focus: a text box keeps its own keys and its own undo.
    pub(super) fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let k = &ev.keystroke;
        let (m, key) = (k.modifiers, k.key.to_lowercase());
        if m.control || m.platform {
            if !m.alt && (key == "z" || key == "y") {
                cx.stop_propagation();
                self.step(key == "z" && !m.shift, cx);
            }
            return;
        }
        if m.alt {
            return;
        }
        let Some(f) = self.flow() else { return };
        if key == "tab" {
            if let Some(next) = focus_step(&f.nodes, self.sel.as_deref(), m.shift) {
                cx.stop_propagation();
                self.reveal(&next);
                self.sel = Some(next);
                cx.notify();
            }
            return;
        }
        let Some(id) = self.sel.clone().filter(|id| f.node(id).is_some()) else { return };
        let d = if m.shift { 50. } else { 10. };
        let mv = match key.as_str() {
            "left" => Some((-d, 0.)),
            "right" => Some((d, 0.)),
            "up" => Some((0., -d)),
            "down" => Some((0., d)),
            _ => None,
        };
        let outs = f.node(&id).and_then(|n| node_def(&n.r#type)).map_or(0, |d| d.outs);
        let first_other = f.nodes.iter().find(|n| n.id != id).map(|n| n.id.clone());
        let title = f.node(&id).map(|n| type_title(&n.r#type, cx)).unwrap_or_default();
        match (key.as_str(), mv) {
            (_, Some((dx, dy))) => {
                self.edit(&format!("{id}:move"), |f| f.nodes.iter_mut().filter(|n| n.id == id).for_each(|n| nudge(n, dx, dy)));
                self.reveal(&id);
                self.schedule_save(cx);
            }
            ("delete", _) => {
                self.link = None;
                self.delete_node(&id, cx);
                self.sel = first_other;
            }
            ("escape", _) => {
                self.link = None;
                self.msg = None;
            }
            ("enter", _) => {
                if let Some((from, side)) = self.link.take() {
                    self.msg = None;
                    if self.flow().is_some_and(|f| f.node(&from).is_some()) {
                        self.toggle_connect(from, id, side, cx);
                    }
                } else if let Some(first) = self.first_box(&id, cx) {
                    window.focus(&first, cx);
                }
            }
            ("c", _) if outs > 0 => {
                let side = u8::from(m.shift && outs > 1);
                self.link = Some((id, side));
                self.msg = Some((true, tx_with(cx, "CONNECTING_FROM_ENTER_ON_TARGET_ESC_CANCELS", &[&title]).to_string()));
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Hit-test instead of the web's `elementFromPoint`: port dots first, then node boxes (header buttons, drag,
    /// select), then wires (click to cut), then the background starts a pan (spec §2).
    pub(super) fn on_canvas_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx); // takes the keys back from a text box
        let world = self.world_at(ev.position);
        // decide the gesture while only reading the model, then act on it (GPUI wants self free for edits)
        enum Hit {
            Wire(String, u8),
            Del(String),
            Dup(String),
            Move(String, f32, f32),
            Cut,
        }
        let hit = match self.flow() {
            None => return,
            Some(f) => {
                let mut hit = None;
                for n in f.nodes.iter().rev() {
                    let Some(d) = node_def(&n.r#type) else { continue };
                    for side in 0..d.outs {
                        if dist_sq(world, out_port(n, side)) < PORT_HIT * PORT_HIT {
                            hit = Some(Hit::Wire(n.id.clone(), side));
                            break;
                        }
                    }
                    if hit.is_some() {
                        break;
                    }
                }
                if hit.is_none() {
                    'nodes: for n in f.nodes.iter().rev() {
                        let (nx, ny) = (n.x as f32, n.y as f32);
                        if world.0 >= nx && world.0 <= nx + W && world.1 >= ny && world.1 <= ny + NODE_H {
                            if world.1 <= ny + HEAD {
                                if world.0 >= nx + W - 20. {
                                    hit = Some(Hit::Del(n.id.clone()));
                                    break 'nodes;
                                }
                                if world.0 >= nx + W - 38. {
                                    hit = Some(Hit::Dup(n.id.clone()));
                                    break 'nodes;
                                }
                            }
                            hit = Some(Hit::Move(n.id.clone(), world.0 - nx, world.1 - ny));
                            break 'nodes;
                        }
                    }
                }
                hit.unwrap_or(Hit::Cut)
            }
        };
        match hit {
            Hit::Wire(id, side) => {
                self.drag = Some(Drag::Wire { from: id, side });
                self.wire_to = Some(world);
                cx.notify();
            }
            Hit::Del(id) => self.delete_node(&id, cx),
            Hit::Dup(id) => self.copy_node(&id, cx),
            Hit::Move(id, dx, dy) => {
                self.sel = Some(id.clone());
                self.drag_from = self.snap();
                self.drag = Some(Drag::Node { id, dx, dy });
                cx.notify();
            }
            Hit::Cut => {
                if self.cut_edge_near(world) {
                    self.save_now(cx, None);
                    cx.notify();
                    return;
                }
                let start = (f32::from(ev.position.x), f32::from(ev.position.y));
                self.drag = Some(Drag::Pan { start, pan0: self.pan });
                self.sel = None;
                cx.notify();
            }
        }
    }

    pub(super) fn on_canvas_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(kind) = self.drag.as_ref().map(Drag::kind) else { return };
        if !ev.dragging() {
            return;
        }
        match kind {
            DragKind::Node => {
                let world = self.world_at(ev.position);
                if let (Some(Drag::Node { id, dx, dy }), Some(f)) = (&self.drag, self.wf.flow_mut()) {
                    if let Some(n) = f.nodes.iter_mut().find(|n| n.id == *id) {
                        n.x = (world.0 - dx).max(0.).round() as f64;
                        n.y = (world.1 - dy).max(0.).round() as f64;
                    }
                }
            }
            DragKind::Wire => {
                let world = self.world_at(ev.position);
                self.wire_to = Some(world);
            }
            DragKind::Pan => {
                if let Some(Drag::Pan { start, pan0 }) = &self.drag {
                    let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
                    self.pan = (pan0.0 - (x - start.0), pan0.1 - (y - start.1));
                }
            }
        }
        cx.notify();
    }

    pub(super) fn on_canvas_up(&mut self, ev: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        self.wire_to = None;
        match drag {
            Drag::Wire { from, side } => {
                let world = self.world_at(ev.position);
                let target = self.flow().and_then(|f| {
                    f.nodes.iter().rev().find(|n| {
                        let Some(d) = node_def(&n.r#type) else { return false };
                        if d.ins == 0 || n.id == from {
                            return false;
                        }
                        dist_sq(world, in_port(n)) < PORT_HIT * PORT_HIT
                            || (world.0 >= n.x as f32 && world.0 <= n.x as f32 + W && world.1 >= n.y as f32 && world.1 <= n.y as f32 + NODE_H)
                    })
                });
                let tid = target.map(|t| t.id.clone());
                if let Some(tid) = tid {
                    self.try_connect(from, tid, side, cx);
                    return;
                }
                cx.notify();
            }
            Drag::Node { .. } | Drag::Pan { .. } => {
                // a press without a move is no undo step
                if let Some(before) = self.drag_from.take() {
                    self.commit(before, "");
                }
                self.save_now(cx, None);
                cx.notify();
            }
        }
    }
}

impl Workflow {
    pub(super) fn canvas_area(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        if !self.fitted && self.bounds.get().size.width > px(0.) && self.prefs.is_some() {
            self.fitted = true;
            self.fit(); // the first view shows the whole flow (view only, the saved flow is untouched)
        }
        let theme = cx.theme();
        let (line, muted, accent, danger, ring, warn) = (theme.border, theme.muted_foreground, theme.primary, theme.danger, theme.ring, theme.warning);
        let (pan, z) = (self.pan, self.zoom);
        let screen = |p: (f32, f32)| to_screen(p, pan, z);
        // rebuild the wire list (screen coordinates) before handing it to the paint closure
        let mut ws: Vec<([f32; 4], bool)> = Vec::new();
        if let Some(f) = self.flow() {
            for e in &f.edges {
                let (Some(a), Some(b)) = (f.node(&e.from), f.node(&e.to)) else { continue };
                let (a, b) = (screen(out_port(a, e.port)), screen(in_port(b)));
                ws.push(([a.0, a.1, b.0, b.1], false));
            }
        }
        if let Some(Drag::Wire { from, side }) = self.drag.as_ref() {
            if let (Some(wt), Some(f)) = (self.wire_to, self.flow()) {
                if let Some(n) = f.node(from.as_str()) {
                    let (a, b) = (screen(out_port(n, *side)), screen(wt));
                    ws.push(([a.0, a.1, b.0, b.1], true));
                }
            }
        }
        *self.wires.borrow_mut() = ws;
        let focused = self.focus.is_focused(window);
        let link_from = self.link.as_ref().map(|(id, _)| id.clone());

        let bounds = self.bounds.clone();
        let wires = self.wires.clone();
        let edge_color: Hsla = cx.theme().muted_foreground; // seen on the light and the dark canvas
        let wire_surface = canvas(
            move |b, _, _| bounds.set(b),
            move |b, _, window, _| {
                // paint_path takes window coordinates; the wire ends are relative to the canvas like the nodes
                let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
                for ([ax, ay, bx, by], temp) in wires.borrow().iter().copied() {
                    // the bow scales with the drawing (curve_dx is in world units)
                    let pts: Vec<(f32, f32)> = bezier_points((ax / z, ay / z), (bx / z, by / z), 16).into_iter().map(|p| (p.0 * z, p.1 * z)).collect();
                    let mut path = PathBuilder::stroke(px((if temp { 2.5 } else { 2. }) * z.max(0.5)));
                    path.move_to(point(px(pts[0].0 + ox), px(pts[0].1 + oy)));
                    for p in &pts[1..] {
                        path.line_to(point(px(p.0 + ox), px(p.1 + oy)));
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, if temp { accent } else { Hsla { a: 0.9, ..edge_color } });
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let node_els: Vec<_> = self
            .flow()
            .map(|f| f.nodes.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|n| {
                let d = node_def(&n.r#type);
                let title = type_title(&n.r#type, cx);
                let color: Hsla = rgb(hex_rgb(type_color(&n.r#type))).into();
                let selected = self.sel.as_deref() == Some(n.id.as_str());
                let st = self.status_of(&n.id);
                let status = st.as_ref().and_then(|s| s["status"].as_str().map(str::to_string));
                let border: Hsla = match status.as_deref() {
                    Some("running") | Some("queued") => accent,
                    Some("ok") => rgb(0x22c55e).into(),
                    Some("error") => danger,
                    Some("skipped") => muted,
                    _ => color,
                };
                let mark: SharedString = match status.as_deref() {
                    Some("error") => "✕".into(),
                    Some("running") | Some("queued") => "…".into(),
                    Some("ok") => format!("✓ {}", st.and_then(|s| s["items"].as_i64()).unwrap_or(0)).into(),
                    Some("skipped") => "–".into(),
                    _ => "".into(),
                };
                let outs = d.map_or(0, |d| d.outs);
                let ins = d.map_or(0, |d| d.ins);
                let summary = self.node_summary(&n, cx);
                let icon = type_icon(&n.r#type);
                // every size is scaled by hand (GPUI has no transform), from the same world numbers the hit-test uses
                let s = |v: f32| px(v * z);
                let (x, y) = screen((n.x as f32, n.y as f32));
                // keyboard focus (the page holds the keys) and the block a keyboard wire starts from: a ring outside the box
                let halo = if link_from.as_deref() == Some(n.id.as_str()) { Some(warn) } else if focused && selected { Some(ring) } else { None };
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(s(W))
                    .h(s(NODE_H))
                    .rounded_md()
                    .border_2()
                    .border_color(if selected { accent } else { border })
                    .bg(cx.theme().secondary)
                    .when_some(halo, |d, c| d.child(div().absolute().left(px(-6.)).top(px(-6.)).w(s(W) + px(8.)).h(s(NODE_H) + px(8.)).rounded_lg().border_2().border_color(c)))
                    .child(
                        div()
                            .h(s(HEAD))
                            .rounded_t_md()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(s(4.))
                            .px(s(8.))
                            .text_size(s(14.))
                            .bg(rgba((hex_rgb(type_color(&n.r#type)) << 8) | 0x33)) // a tint of the node colour: readable under the theme text in light and dark
                            .child(div().child(icon))
                            .child(div().flex_1().min_w_0().overflow_hidden().child(title))
                            .when(!mark.is_empty(), |d| d.child(div().text_size(s(12.)).child(mark)))
                            .child(div().w(s(16.)).text_center().cursor_pointer().child("⧉"))
                            .child(div().w(s(16.)).text_center().cursor_pointer().child("×")),
                    )
                    .child(div().flex().flex_col().gap(s(4.)).px(s(8.)).py(s(4.)).max_h(s(NODE_H - HEAD - 4.)).overflow_hidden().text_size(s(12.)).text_color(muted).children(summary.into_iter().map(|l| div().truncate().child(l))))
                    // port dots: known offsets, so the canvas hit-test matches the drawing (workflow.js:86)
                    .when(ins > 0, |d| d.child(div().absolute().left(px(-5.)).top(s(HEAD / 2.) - px(5.)).size(px(10.)).rounded_full().border_1().border_color(line).bg(accent)))
                    .when(outs > 0, |d| d.child(div().absolute().left(s(W) - px(5.)).top(s(HEAD / 2.) - px(5.)).size(px(10.)).rounded_full().border_1().border_color(line).bg(color)))
                    .when(outs > 1, |d| d.child(div().absolute().left(s(W) - px(5.)).top(s(HEAD / 2. + 30.) - px(5.)).size(px(10.)).rounded_full().border_1().border_color(line).bg(rgb(0xeab308))))
            })
            .collect();

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .cursor_pointer()
            .child(wire_surface)
            .children(node_els)
            .on_mouse_down(MouseButton::Left, cx.listener(|page, ev: &MouseDownEvent, window, cx| page.on_canvas_down(ev, window, cx)))
            .on_scroll(cx.listener(|page, ev: &ScrollEvent, _, cx| {
                // Ctrl + wheel zooms around the pointer, like the web canvas
                let dy = f32::from(ev.delta.pixel_delta(px(16.)).y);
                if ev.modifiers.control && dy != 0. {
                    let o = page.bounds.get().origin;
                    page.zoom_by(if dy > 0. { 0.1 } else { -0.1 }, Some((f32::from(ev.position.x - o.x), f32::from(ev.position.y - o.y))), cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|page, ev: &MouseMoveEvent, _, cx| page.on_canvas_move(ev, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|page, ev: &MouseUpEvent, _, cx| page.on_canvas_up(ev, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|page, ev: &MouseUpEvent, _, cx| page.on_canvas_up(ev, cx)))
    }
}
