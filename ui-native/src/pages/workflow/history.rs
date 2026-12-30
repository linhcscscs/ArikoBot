//! History: undo/redo snapshots per flow, prune, and the Workflow snap/commit/edit/step methods.
use super::*;

// --------------------------------------------------------------------- undo history (WorkflowPage.jsx `hist`)

/// The part of a workflow that undo covers; the name and the trigger switch are not in it (as on the web).
pub(super) type Snap = (Vec<WfNode>, Vec<Edge>);

pub(super) const HISTORY_CAP: usize = 100;

#[derive(Default)]
pub(super) struct History {
    pub(super) past: Vec<Snap>,
    pub(super) future: Vec<Snap>,
}

impl History {
    /// `remember(key)` with `before` = the graph before the edit. Repeated edits with the same non-empty key
    /// (typing in one box, arrow moves of one block) make a single step.
    pub(super) fn remember(&mut self, last: &mut String, key: &str, before: Snap) {
        if !key.is_empty() && key == last.as_str() {
            return;
        }
        *last = key.to_string();
        self.past.push(before);
        if self.past.len() > HISTORY_CAP {
            self.past.remove(0);
        }
        self.future.clear();
    }

    /// `step(back)`: the graph to show instead of `now`, which moves onto the other stack.
    pub(super) fn step(&mut self, back: bool, now: Snap) -> Option<Snap> {
        let was = if back { self.past.pop() } else { self.future.pop() }?;
        if back { &mut self.future } else { &mut self.past }.push(now);
        Some(was)
    }
}

/// After a reload: drop the history of every flow that is gone or whose nodes/edges differ from `old`;
/// an identical flow keeps it (the page's own save comes back unchanged). True when any history was dropped.
pub(super) fn prune_history(hist: &mut HashMap<String, History>, old: &[WfFlow], new: &[WfFlow]) -> bool {
    let before = hist.len();
    let mut dropped = false;
    hist.retain(|id, _| {
        let same = match (old.iter().find(|f| &f.id == id), new.iter().find(|f| &f.id == id)) {
            (Some(a), Some(b)) => a.nodes == b.nodes && a.edges == b.edges,
            _ => false,
        };
        dropped |= !same;
        same
    });
    dropped || hist.len() != before
}

impl Workflow {
    // ----------------------------------------------------------------- edits

    pub(super) fn snap(&self) -> Option<Snap> {
        self.flow().map(|f| (f.nodes.clone(), f.edges.clone()))
    }

    /// One undo step from `before` to the graph now, when they differ (`remember` in WorkflowPage.jsx).
    pub(super) fn commit(&mut self, before: Snap, key: &str) {
        let Some(f) = self.wf.flow() else { return };
        if f.nodes == before.0 && f.edges == before.1 {
            return;
        }
        let id = f.id.clone();
        self.hist.entry(id).or_default().remember(&mut self.last_edit, key, before);
    }

    /// `edit(change, key)`: change the current graph and remember the old one for undo.
    pub(super) fn edit<R>(&mut self, key: &str, change: impl FnOnce(&mut WfFlow) -> R) -> Option<R> {
        let before = self.snap()?;
        let out = self.wf.flow_mut().map(change);
        self.commit(before, key);
        out
    }

    pub(super) fn can_step(&self, back: bool) -> bool {
        self.flow().and_then(|f| self.hist.get(&f.id)).is_some_and(|h| if back { !h.past.is_empty() } else { !h.future.is_empty() })
    }

    /// Undo (`back`) or redo; saved through the same path as an edit.
    pub(super) fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        self.last_edit.clear();
        let (Some(now), Some(id)) = (self.snap(), self.flow().map(|f| f.id.clone())) else { return };
        let Some((nodes, edges)) = self.hist.entry(id).or_default().step(back, now) else { return };
        if let Some(f) = self.wf.flow_mut() {
            f.nodes = nodes;
            f.edges = edges;
        }
        self.link = None;
        let Some(f) = self.wf.flow() else { return };
        if self.sel.as_ref().is_some_and(|s| f.node(s).is_none()) {
            self.sel = None;
        }
        self.save_now(cx, None);
        cx.notify();
    }
}
