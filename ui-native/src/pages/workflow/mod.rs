//! Workflow page (GPUI-17, porting `modules/auto/WorkflowPage.jsx` + `workflow/WorkflowNode.jsx` + `workflow/RunList.jsx`):
//! a node canvas where blocks are placed and wired together. The graph logic mirrors `frontend/src/lib/workflow.js`
//! exactly, so a flow saved here opens unchanged in the web editor and in the server engine (`Flows.cs`).
//!
//! v1+v2 (this file): canvas pan, node drag, drag-a-wire from port to port, click a wire to cut it, palette add,
//! data-driven property panel, `vt-workflow` pref roundtrip with the freshly compiled `job` of every server flow,
//! video-only run through `/api/jobs*`, server run + history + stop, trigger enable, import/export JSON,
//! duplicate/delete flow.
//! v3: undo/redo per workflow, keyboard (Tab, arrows, Delete, C / Enter wiring, Esc), "connect to…", zoom
//! (Ctrl+wheel, − / + / ⤢) with a first view that fits the whole flow.
//! Not here yet: palette search, drag-from-palette, hover-to-delete wires (clicking near a wire cuts it).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use gpui::{
    AnyElement, AnyView, App, Bounds, Context, Entity, Focusable as _, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, PromptLevel,
    ScrollEvent, SharedString, Subscription, Window, canvas, div, point, prelude::*, px, rgb, rgba,
};
use gpui_component::{
    ActiveTheme, Disableable as _, Sizable as _,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
};
use serde_json::{json, Map, Value};
use crate::kit::{self, encode, from_server, request, text, tx, tx_with, Method, HIDDEN};
use crate::pages::agent::file_url;
use crate::pages::source::{parse_common_settings, parse_skills, BUILTIN_SKILLS, CommonSettings, LANGS, MODELS, SKILL_MAX, SkillsData};

mod actions;
mod canvas;
mod compile;
mod defs;
mod history;
mod io;
mod render;
mod state;
#[cfg(test)]
mod tests;

use self::canvas::*;
use self::compile::*;
use self::defs::*;
use self::history::*;
use self::io::*;
use self::state::*;

pub fn new(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Workflow>| {
        let name_in = cx.new(|cx| InputState::new(window, cx).placeholder(tx(cx, "WORKFLOW_NAME")));
        let name_sub = cx.subscribe(&name_in, |p: &mut Workflow, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) && !p.syncing {
                let (name, was_cut) = kit::cut(&input.read(cx).value(), 80);
                p.name_cut |= was_cut; // the box must not keep showing what is not saved
                if let Some(f) = p.wf.flow_mut() {
                    f.name = name;
                }
                p.schedule_save(cx);
                cx.notify();
            }
        });
        let mut page = Workflow {
            wf: Wf { current: String::new(), flows: Vec::new() },
            prefs: None,
            prefs_tried: None,
            visit: 0,
            seen: None,
            ticking: false,
            loading: false,
            skills: SkillsData::default(),
            common: CommonSettings::default(),
            sel: None,
            drag: None,
            wire_to: None,
            pan: (-PALETTE_W, 0.), // the canvas starts beside the palette that floats over its left edge
            bounds: Rc::new(Cell::new(Bounds::default())),
            wires: Rc::new(RefCell::new(Vec::new())),
            msg: None,
            error: None,
            palette: true,
            fitted: false,
            zoom: 1.,
            hist: HashMap::new(),
            last_edit: String::new(),
            drag_from: None,
            link: None,
            focus: cx.focus_handle(),
            shot_done: false,
            files: HashMap::new(),
            texts: HashMap::new(),
            areas: HashMap::new(),
            panel_for: None,
            syncing: false,
            name_cut: false,
            _input_subs: Vec::new(),
            name_in,
            name_for: String::new(),
            _name_sub: name_sub,
            runs: Vec::new(),
            runs_busy: false,
            run_asked: false,
            last_runs_poll: None,
            runs_for: String::new(),
            job: None,
            job_id: String::new(),
            sending: false,
            poll_token: 0,
            poll_fails: 0,
            save_token: 0,
            saved_flows: Vec::new(),
            saved_before: None,
            ask_run: None,
        };
        page.load_prefs(cx);
        page
    })
    .into()
}
