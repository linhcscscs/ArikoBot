//! IO: id/parse/clean/merge helpers, run bodies, JSON (de)serialization, reachability.
use super::*;

/// `uid(prefix, bytes)` from workflow.js: random bytes as hex. Time and a counter mixed through splitmix64 —
/// ids and webhook tokens only need to be unpredictable between this app's own runs.
pub(super) fn uid(prefix: &str, bytes: usize) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mut state = time ^ COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);
    let mut out = String::with_capacity(prefix.len() + bytes * 2);
    out.push_str(prefix);
    for _ in 0..bytes {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        out.push_str(&format!("{:02x}", (z & 0xff) as u8));
    }
    out
}

/// JS `/^\w{min,max}$/` (ASCII word characters only).
pub(super) fn is_word(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) fn clean_node_id(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(20).collect()
}

/// JS `Math.max(0, +value || 0)` for canvas coordinates (`""`, `null`, garbage → 0).
pub(super) fn js_num(v: &Value) -> f64 {
    let n = match v {
        Value::Number(_) => v.as_f64().unwrap_or(0.0),
        Value::Bool(b) => i64::from(*b) as f64,
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    };
    if n.is_nan() {
        0.0
    } else {
        n.max(0.0)
    }
}

pub(super) fn str_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// JS `typeof v === typeof def[k] && Array.isArray(v) === Array.isArray(def[k])`
/// (null has typeof "object", so it only passes against an object default, which none here are).
pub(super) fn type_ok(v: &Value, d: &Value) -> bool {
    matches!(
        (v, d),
        (Value::String(_), Value::String(_)) | (Value::Bool(_), Value::Bool(_)) | (Value::Array(_), Value::Array(_)) | (Value::Number(_), Value::Number(_)) | (Value::Null, Value::Object(_))
    )
}

/// `clean(g)`: known types only, known config keys of the right type, edges between real nodes, the `if`
/// false-branch port kept, a fresh webhook token when the stored one is unusable. Guards imported JSON too.
pub(super) fn clean_graph(v: &Value) -> (Vec<WfNode>, Vec<Edge>) {
    let mut nodes: Vec<WfNode> = Vec::new();
    let empty: Vec<Value> = Vec::new();
    for (i, n) in v["nodes"].as_array().unwrap_or(&empty).iter().filter(|n| n["type"].as_str().is_some_and(|t| node_def(t).is_some())).take(60).enumerate() {
        let ty = n["type"].as_str().unwrap_or_default().to_string();
        let mut config: Map<String, Value> = serde_json::from_str(node_def(&ty).unwrap().defaults).unwrap_or_default();
        for (k, val) in n["config"].as_object().cloned().unwrap_or_default() {
            // unknown keys are dropped as on the web (clean() also caps their size); block_defaults_match_the_web
            // keeps this window's keys equal to the web's, so nothing the web stores is lost here
            if let Some(d) = config.get(&k) {
                if type_ok(&val, d) {
                    config.insert(k, val);
                }
            }
        }
        if ty == "t_webhook" && !config.get("token").and_then(Value::as_str).is_some_and(|t| is_word(t, 24, 64)) {
            config.insert("token".into(), json!(uid("", 16)));
        }
        // JS `String(n.id)` of a missing id is "undefined", of a JSON null "null" — both survive the cleaner
        let raw_id = match n.get("id") {
            None => "undefined".to_string(),
            Some(Value::Null) => "null".to_string(),
            Some(other) => str_of(other),
        };
        let id = clean_node_id(&raw_id);
        nodes.push(WfNode {
            id: if id.is_empty() { format!("i{i}") } else { id },
            r#type: ty,
            x: js_num(&n["x"]),
            y: js_num(&n["y"]),
            config,
        });
    }
    let ids: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let mut edges = Vec::new();
    for e in v["edges"].as_array().unwrap_or(&empty) {
        let [a, b, rest @ ..] = e.as_array().map(Vec::as_slice).unwrap_or(&[]) else { continue };
        let (Some(a), Some(b)) = (a.as_str(), b.as_str()) else { continue };
        if a == b || !ids.contains(a) || !ids.contains(b) {
            continue;
        }
        let from_if = nodes.iter().any(|n| n.id == a && n.r#type == "if");
        let port = if rest.first().is_some_and(|p| p.as_i64() == Some(1)) && from_if { 1 } else { 0 };
        edges.push(Edge { from: a.into(), to: b.into(), port });
    }
    (nodes, edges)
}

/// The graph the first run seeds: link → dịch → subs + burn → export (workflow.js `sample`).
pub(super) fn sample_graph() -> Value {
    json!({
        "nodes": [
            { "id": "n1", "type": "source_link", "x": 20, "y": 60, "config": { "url": "" } },
            { "id": "n2", "type": "translate", "x": 300, "y": 40, "config": { "tgt": "vi", "src": "", "model": "small", "denoise": false, "from": "", "to": "" } },
            { "id": "n3", "type": "subs", "x": 580, "y": 20, "config": { "formats": ["srt", "vtt"], "bilingual": false } },
            { "id": "n4", "type": "burn", "x": 580, "y": 330, "config": { "box": false, "box_color": "#000000", "box_opacity": "60" } },
            { "id": "n5", "type": "export", "x": 860, "y": 100, "config": { "dir": "", "name": "" } }
        ],
        "edges": [["n1", "n2"], ["n2", "n3"], ["n2", "n4"], ["n3", "n5"], ["n4", "n5"]]
    })
}

/// The second template (workflow.js `linkToPost`): link → dịch → lồng tiếng → export → 9:16 → đăng. No trigger, and the
/// post block starts with no platform ticked and YouTube private: nothing is published until the user chooses.
pub(super) fn link_to_post_graph() -> Value {
    let def = |ty: &str, change: Value| {
        let mut c: Value = serde_json::from_str(node_def(ty).map_or("{}", |d| d.defaults)).unwrap_or_default();
        if let (Some(c), Some(more)) = (c.as_object_mut(), change.as_object()) {
            c.extend(more.clone());
        }
        c
    };
    let ids = ["n1", "n2", "n3", "n4", "n5", "n6"];
    let kinds = [
        ("source_link", json!({})),
        ("translate", json!({})),
        ("dub", json!({})),
        ("export", json!({})),
        ("reframe", json!({ "mode": "blur" })),
        ("social", json!({ "privacy": "private" })),
    ];
    let nodes: Vec<Value> =
        kinds.into_iter().enumerate().map(|(i, (ty, change))| json!({ "id": ids[i], "type": ty, "x": 20 + 280 * i as i64, "y": if i == 0 { 60 } else { 40 }, "config": def(ty, change) })).collect();
    json!({ "nodes": nodes, "edges": [["n1", "n2"], ["n2", "n3"], ["n3", "n4"], ["n4", "n5"], ["n5", "n6"]] })
}

/// `cleanStore`: the stored form with many named workflows; a bare graph saved by an older version becomes the
/// first flow, damaged or missing data seeds the sample.
pub(super) fn clean_store(data: Option<&Value>) -> Wf {
    let list: Vec<Value> = match data {
        Some(d) if d["flows"].is_array() => d["flows"].as_array().cloned().unwrap_or_default().into_iter().take(50).collect(),
        Some(d) if d["nodes"].is_array() => vec![d.clone()],
        _ => vec![sample_graph()],
    };
    let mut flows: Vec<WfFlow> = Vec::new();
    for (i, f) in list.iter().enumerate() {
        let id = f["id"].as_str().filter(|s| is_word(s, 1, 40)).map(str::to_string).unwrap_or_else(|| uid("f", 6));
        let name_raw = match &f["name"] {
            Value::String(s) if !s.is_empty() => s.clone(),
            Value::Number(n) if n.to_string() != "0" => n.to_string(),
            _ => format!("Workflow {}", i + 1),
        };
        let name: String = name_raw.chars().take(80).collect();
        let enabled = f["enabled"].as_bool() == Some(true);
        let (nodes, edges) = clean_graph(f);
        flows.push(WfFlow { id, name, enabled, nodes, edges });
    }
    if flows.is_empty() {
        let (nodes, edges) = clean_graph(&sample_graph());
        flows.push(WfFlow { id: uid("f", 6), name: "Workflow 1".into(), enabled: false, nodes, edges });
    }
    let current = data
        .and_then(|d| d["current"].as_str())
        .filter(|c| flows.iter().any(|f| f.id == *c))
        .map(str::to_string)
        .unwrap_or_else(|| flows[0].id.clone());
    Wf { current, flows }
}

/// The flows to write: the stored ones (`fresh`) with this window's changes since it read `seen` (`mine`), by id —
/// a flow deleted here goes, one made here is added, one edited here takes only the fields edited (name, on/off,
/// the graph). A flow changed elsewhere and not here, or deleted elsewhere, stays as stored.
pub(super) fn merge_flows(seen: &[WfFlow], mine: &[WfFlow], fresh: &[WfFlow]) -> Vec<WfFlow> {
    let find = |list: &[WfFlow], id: &str| list.iter().find(|f| f.id == id).cloned();
    let mut out: Vec<WfFlow> = fresh
        .iter()
        .filter_map(|f| match (find(seen, &f.id), find(mine, &f.id)) {
            (Some(_), None) => None, // deleted here
            (Some(was), Some(now)) => {
                let mut f = f.clone();
                if now.name != was.name {
                    f.name = now.name;
                }
                if now.enabled != was.enabled {
                    f.enabled = now.enabled;
                }
                if now.nodes != was.nodes || now.edges != was.edges {
                    (f.nodes, f.edges) = (now.nodes, now.edges);
                }
                Some(f)
            }
            (None, Some(now)) => Some(now), // made here under an id the store also has now: this window's
            (None, None) => Some(f.clone()),
        })
        .collect();
    out.extend(mine.iter().filter(|m| !seen.iter().any(|s| s.id == m.id) && !fresh.iter().any(|f| f.id == m.id)).cloned());
    out
}

/// The body of `POST /api/flows/{id}/run`: `sure` only once the user said yes to running after a cut run.
pub(super) fn run_body(sure: bool) -> Value {
    if sure { json!({ "sure": true }) } else { json!({}) }
}

/// A run refused because the last one was cut after its post block began asks the user; a run already sent with
/// `sure` is never asked again.
pub(super) fn run_needs_yes(code: Option<&str>, sure: bool) -> bool {
    !sure && code == Some("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS")
}

/// The run list of flow `id` after a read of `/api/flows/runs`, the newest first (Flows.cs inserts at 0).
/// A refused read (503 FILE_USE_TRY_AGAIN_LATER while the history file is held; the plain Python server has no
/// engine) keeps quiet like RunList.jsx and keeps what was shown for this flow: emptied, a live run would vanish and
/// its 1 s polling stop.
pub(super) fn runs_after(old: Vec<Value>, old_for: &str, id: &str, answer: Result<Value, String>) -> Vec<Value> {
    match answer {
        Ok(v) => v.as_array().cloned().unwrap_or_default().into_iter().filter(|r| r["flow"].as_str() == Some(id)).collect(),
        Err(_) if old_for == id => old,
        Err(_) => Vec::new(),
    }
}

/// A run's error line (RunList.jsx `runError`): with a code, the block it stopped at by its title (`errorNode` is the
/// block's type). Without a code the server's sentence already starts with the node (Flows.cs SetError).
pub(super) fn run_error(r: &Value, said: impl Fn(Option<&str>, Option<&[Value]>, &str) -> String, words: impl Fn(&str, &[&str]) -> String) -> Option<String> {
    let (code, error) = (r["errorCode"].as_str(), r["error"].as_str().unwrap_or_default());
    if error.is_empty() && code.is_none() {
        return None;
    }
    let msg = said(code, r["errorArgs"].as_array().map(Vec::as_slice), error);
    Some(match r["errorNode"].as_str().filter(|s| !s.is_empty() && code.is_some()) {
        Some(node) => {
            let title = match node_def(node).map(|d| d.title) {
                Some(Txt::C(code)) => words(code, &[]),
                Some(Txt::F(fixed)) => fixed.to_string(),
                None => node.to_string(),
            };
            words("LABEL_VALUE", &[&title, &msg])
        }
        None => msg,
    })
}

/// What a block gave out, short enough for the run list: its start and its end. A block adds its own fields after
/// the item's (Flows.cs `With`), so the end is where an HTTP block's `location` of a 3xx answer is.
pub(super) fn block_sample(ns: &Value) -> Option<String> {
    let sample = ns["sample"].as_str().filter(|s| !s.is_empty() && *s != "[]")?;
    let all: Vec<char> = sample.chars().collect();
    if all.len() <= 240 {
        return Some(sample.to_string());
    }
    Some(format!("{} … {}", all[..140].iter().collect::<String>(), all[all.len() - 100..].iter().collect::<String>()))
}

// --------------------------------------------------------------------- (de)serialisation for the pref and the API

/// Integers go out without a decimal point so the text matches what the web writes.
pub(super) fn num_json(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

pub(super) fn node_json(n: &WfNode) -> Value {
    json!({ "id": n.id, "type": n.r#type, "x": num_json(n.x), "y": num_json(n.y), "config": n.config })
}

pub(super) fn edge_json(e: &Edge) -> Value {
    if e.port == 1 {
        json!([e.from, e.to, 1])
    } else {
        json!([e.from, e.to])
    }
}

pub(super) fn flow_json(f: &WfFlow, job: Option<&Value>) -> Value {
    let mut v = json!({
        "id": f.id,
        "name": f.name,
        "enabled": f.enabled,
        "nodes": f.nodes.iter().map(node_json).collect::<Vec<_>>(),
        "edges": f.edges.iter().map(edge_json).collect::<Vec<_>>(),
    });
    if let Some(j) = job {
        v["job"] = j.clone();
    }
    v
}

/// The `vt-workflow` pref text, exactly the shape web writes: `{current, flows:[…plus job when server-run…]}`.
pub(super) fn store_json(wf: &Wf, st: &SkillTexts, common: &Map<String, Value>, err_text: &dyn Fn(&WfError) -> String) -> String {
    let flows: Vec<Value> = wf
        .flows
        .iter()
        .map(|f| {
            let job = if on_server(f) { server_job_json(f, st, common, err_text) } else { None };
            flow_json(f, job.as_ref())
        })
        .collect();
    json!({ "current": wf.current, "flows": flows }).to_string()
}

/// `onServer`: any block outside the twelve media types makes the server run the workflow.
pub(super) fn on_server(f: &WfFlow) -> bool {
    f.nodes.iter().any(|n| !is_media(&n.r#type))
}

/// A schedule/folder/webhook trigger exists: the toolbar shows the enable checkbox and runs keep arriving.
pub(super) fn listening(f: &WfFlow) -> bool {
    f.nodes.iter().any(|n| n.r#type.starts_with("t_") && n.r#type != "t_manual")
}

// --------------------------------------------------------------------- graph edits

/// `reach(edges, from, forward)`: everything reachable through the wires, in one direction or the other.
pub(super) fn reach(edges: &[Edge], from: &str, forward: bool) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut q = vec![from.to_string()];
    while let Some(x) = q.pop() {
        for e in edges {
            let (here, next) = if forward { (&e.from, &e.to) } else { (&e.to, &e.from) };
            if *here == x && !seen.contains(next.as_str()) {
                seen.insert(next.clone());
                q.push(next.clone());
            }
        }
    }
    seen
}
