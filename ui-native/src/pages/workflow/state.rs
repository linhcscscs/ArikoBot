//! State: graph structs (WfNode/Edge/WfFlow/Wf/WfError), pure graph edits, drag, Workflow entity.
use super::*;

// --------------------------------------------------------------------- model

#[derive(Clone, Debug, PartialEq)]
pub(super) struct WfNode {
    pub(super) id: String,
    pub(super) r#type: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) config: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Edge {
    pub(super) from: String,
    pub(super) to: String,
    /// 0 = the single output or the true branch of an `if`; 1 = the false branch (the third JSON element).
    pub(super) port: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct WfFlow {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) enabled: bool,
    pub(super) nodes: Vec<WfNode>,
    pub(super) edges: Vec<Edge>,
}

#[derive(Clone, Debug)]
pub(super) struct Wf {
    pub(super) current: String,
    pub(super) flows: Vec<WfFlow>,
}

impl Wf {
    pub(super) fn flow(&self) -> Option<&WfFlow> {
        self.flows.iter().find(|f| f.id == self.current)
    }

    pub(super) fn flow_mut(&mut self) -> Option<&mut WfFlow> {
        self.flows.iter_mut().find(|f| f.id == self.current)
    }
}

impl WfFlow {
    pub(super) fn node(&self, id: &str) -> Option<&WfNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub(super) fn free_id(&self) -> String {
        let mut i = self.nodes.len() + 1;
        while self.nodes.iter().any(|n| n.id == format!("n{i}")) {
            i += 1;
        }
        format!("n{i}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct WfError {
    pub(super) code: &'static str,
    /// an extra piece the message fills in: the node type for NEEDS_TRANSLATE…
    pub(super) arg: Option<String>,
}

impl WfError {
    pub(super) fn show(&self, cx: &App) -> String {
        match self.arg.as_deref() {
            Some(t) => tx_with(cx, self.code, &[&type_title(t, cx)]).to_string(),
            None => tx(cx, self.code).to_string(),
        }
    }
}

/// `newNode(type, id, x, y)`: the type's defaults, rounded position, fresh webhook token.
pub(super) fn new_node(ty: &str, id: String, x: f64, y: f64) -> WfNode {
    let mut config: Map<String, Value> = serde_json::from_str(node_def(ty).map(|d| d.defaults).unwrap_or("{}")).unwrap_or_default();
    if ty == "t_webhook" {
        config.insert("token".into(), json!(uid("", 16)));
    }
    WfNode { id, r#type: ty.to_string(), x: x.max(0.).round(), y: y.max(0.).round(), config }
}

/// `addEdge` with all its guards: no self-loop, both ports exist, no duplicate (per port), no cycle.
/// Silent where the web silently returns; the loop case reports so the page can show the message.
pub(super) fn add_edge(flow: &mut WfFlow, a: &str, b: &str, side: u8) -> Result<(), WfError> {
    let (Some(from), Some(to)) = (flow.node(a), flow.node(b)) else { return Ok(()) };
    let ins = node_def(&to.r#type).map_or(0, |d| d.ins);
    let outs = node_def(&from.r#type).map_or(0, |d| d.outs);
    if a == b || ins == 0 || outs == 0 || side >= outs {
        return Ok(());
    }
    if flow.edges.iter().any(|e| e.from == a && e.to == b && e.port == side) {
        return Ok(());
    }
    if reach(&flow.edges, b, true).contains(a) {
        return Err(WfError { code: "CONNECTION_WOULD_CREATE_LOOP", arg: None });
    }
    flow.edges.push(Edge { from: a.into(), to: b.into(), port: side });
    Ok(())
}

pub(super) fn remove_node(flow: &mut WfFlow, id: &str) {
    flow.nodes.retain(|n| n.id != id);
    flow.edges.retain(|e| e.from != id && e.to != id);
}

pub(super) fn wired(flow: &WfFlow, a: &str, b: &str, side: u8) -> bool {
    flow.edges.iter().any(|e| e.from == a && e.to == b && e.port == side)
}

/// `toggleEdge`: an existing wire is removed, a new one goes through `add_edge` (no doubles, no loops).
pub(super) fn toggle_edge(flow: &mut WfFlow, a: &str, b: &str, side: u8) -> Result<(), WfError> {
    if wired(flow, a, b, side) {
        flow.edges.retain(|e| !(e.from == a && e.to == b && e.port == side));
        return Ok(());
    }
    add_edge(flow, a, b, side)
}

/// `targets(n)`: the "connect to…" list of a block — (target id, output side, 1-based number, already wired)
/// for every other block with an input, for each output of the block.
pub(super) fn targets(flow: &WfFlow, id: &str) -> Vec<(String, u8, usize, bool)> {
    let outs = flow.node(id).and_then(|n| node_def(&n.r#type)).map_or(0, |d| d.outs);
    (0..outs)
        .flat_map(|side| {
            flow.nodes.iter().enumerate().filter(move |(_, m)| m.id != id && node_def(&m.r#type).is_some_and(|d| d.ins > 0)).map(move |(i, m)| (m.id.clone(), side, i + 1, wired(flow, id, &m.id, side)))
        })
        .collect()
}

/// Tab order of the blocks: left to right, then top to bottom (the web sorts by x, then y).
pub(super) fn focus_order(nodes: &[WfNode]) -> Vec<String> {
    let mut order: Vec<&WfNode> = nodes.iter().collect();
    order.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    order.into_iter().map(|n| n.id.clone()).collect()
}

/// The block after (or before) `from` in tab order; the first one when nothing is focused yet.
pub(super) fn focus_step(nodes: &[WfNode], from: Option<&str>, back: bool) -> Option<String> {
    let order = focus_order(nodes);
    match from.and_then(|id| order.iter().position(|x| x == id)) {
        None => order.into_iter().next(),
        Some(i) if back => i.checked_sub(1).map(|j| order[j].clone()),
        Some(i) => order.get(i + 1).cloned(),
    }
}

/// An arrow-key move, kept inside the web's 2600 × 1800 world.
pub(super) fn nudge(n: &mut WfNode, dx: f64, dy: f64) {
    n.x = (n.x + dx).clamp(0., 2600. - f64::from(W));
    n.y = (n.y + dy).clamp(0., 1800. - f64::from(HEAD));
}

// --------------------------------------------------------------------- page state

#[derive(Clone, Copy, PartialEq)]
pub(super) enum DragKind {
    Node,
    Pan,
    Wire,
}

pub(super) enum Drag {
    Node { id: String, dx: f32, dy: f32 },
    Pan { start: (f32, f32), pan0: (f32, f32) },
    Wire { from: String, side: u8 },
}

impl Drag {
    pub(super) fn kind(&self) -> DragKind {
        match self {
            Drag::Node { .. } => DragKind::Node,
            Drag::Pan { .. } => DragKind::Pan,
            Drag::Wire { .. } => DragKind::Wire,
        }
    }
}

pub(super) struct Workflow {
    pub(super) wf: Wf,
    pub(super) prefs: Option<Value>,
    pub(super) loading: bool,
    pub(super) prefs_tried: Option<Instant>,
    pub(super) visit: u64,
    pub(super) seen: Option<Instant>,
    pub(super) ticking: bool,
    pub(super) skills: SkillsData,
    pub(super) common: CommonSettings,
    pub(super) sel: Option<String>,
    pub(super) drag: Option<Drag>,
    pub(super) wire_to: Option<(f32, f32)>,
    pub(super) pan: (f32, f32),
    pub(super) bounds: Rc<Cell<Bounds<Pixels>>>,
    /// wire ends in screen coordinates, rebuilt every render for the paint closure (spec §10 risk 1: polylines)
    pub(super) wires: Rc<RefCell<Vec<([f32; 4], bool)>>>,
    pub(super) msg: Option<(bool, String)>,
    pub(super) error: Option<String>,
    pub(super) palette: bool,
    /// the first view was fitted to the flow (view only, saved data untouched)
    pub(super) fitted: bool,
    /// canvas scale: screen = world × zoom − pan
    pub(super) zoom: f32,
    /// undo/redo per workflow id (memory only) and the key of the last edit, for coalescing
    pub(super) hist: HashMap<String, History>,
    pub(super) last_edit: String,
    /// the graph before the node drag in progress: one undo step per drag
    pub(super) drag_from: Option<Snap>,
    /// keyboard: the block (and output) a connection starts from, waiting for Enter on a target
    pub(super) link: Option<(String, u8)>,
    /// the page's own focus: keys reach the canvas only while no text box holds the focus
    pub(super) focus: gpui::FocusHandle,
    pub(super) shot_done: bool,
    /// node id → the file chosen for a `source_file` node; never written into the pref (spec §10 risk 4)
    pub(super) files: HashMap<String, PathBuf>,
    /// property panel widgets of the selected node ("node:field" → input), rebuilt when the node changes
    pub(super) texts: HashMap<String, Entity<InputState>>,
    pub(super) areas: HashMap<String, Entity<TextareaState>>,
    pub(super) panel_for: Option<String>,
    pub(super) syncing: bool,
    pub(super) name_cut: bool,
    pub(super) _input_subs: Vec<Subscription>,
    pub(super) name_in: Entity<InputState>,
    pub(super) name_for: String,
    pub(super) _name_sub: Subscription,
    pub(super) runs: Vec<Value>,
    pub(super) runs_busy: bool,
    /// a server run asked for and not answered yet (its save, its call or its question): a second Run is refused,
    /// or a double click would start the workflow twice and a post block post twice
    pub(super) run_asked: bool,
    pub(super) last_runs_poll: Option<Instant>,
    pub(super) runs_for: String,
    pub(super) job: Option<Value>,
    pub(super) job_id: String,
    pub(super) sending: bool,
    pub(super) poll_token: u64,
    pub(super) poll_fails: u32,
    pub(super) save_token: u64,
    /// the flows as last read or written: a save sends only the flows (and their fields) changed since
    pub(super) saved_flows: Vec<WfFlow>,
    /// `saved_flows` before the write on its way: put back if that write fails, or the next save would take the
    /// failed edit for the stored state and the server's old values would win without a word
    pub(super) saved_before: Option<Vec<WfFlow>>,
    /// a run refused because the last one was cut after posting began: the server's sentence and the flow, asked next frame
    pub(super) ask_run: Option<(String, String)>,
}
