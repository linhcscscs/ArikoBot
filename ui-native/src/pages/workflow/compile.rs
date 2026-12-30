//! Compile: graph -> server job (SkillTexts, agent order, compile, server_job_json).
use super::*;

// --------------------------------------------------------------------- compile (workflow.js compile)

/// A trained voice needs a cloning engine: XTTS unless the block already chose one (`compile` in workflow.js).
pub(super) fn dub_engine(tts: &str, profile: &str) -> String {
    if profile.is_empty() || tts == "xtts" || tts == "vieneu" || tts == "vieneu-rust" { tts } else { "xtts" }.to_string()
}

#[derive(Debug)]
pub(super) enum Compiled {
    Video { src: WfNode, cfg: Map<String, Value>, over: Map<String, Value> },
    Voice { src: WfNode, cfg: Map<String, Value> },
}

/// `clipRange(from, to, false)` from segments.js.
pub(super) fn clip_plain(from: &str, to: &str) -> String {
    let (f, t) = (from.trim(), to.trim());
    if f.is_empty() && t.is_empty() {
        String::new()
    } else {
        format!("{f}-{t}")
    }
}

/// Skill instruction texts, ready for compile: builtin names are language strings, so this is built with `cx`
/// in hand and then captured by value (`skillText` + the `*` → `def.agent` rule in workflow.js).
pub(super) struct SkillTexts {
    pub(super) map: HashMap<String, String>,
    pub(super) def_agent: String,
}

impl SkillTexts {
    pub(super) fn build(skills: &SkillsData, cx: &App) -> Self {
        let mut map: HashMap<String, String> = HashMap::new();
        for (id, _, _, code) in BUILTIN_SKILLS {
            map.insert((*id).to_string(), tx(cx, code).to_string());
        }
        for s in &skills.mine {
            map.insert(s.id.clone(), s.text.clone());
        }
        SkillTexts { map, def_agent: skills.def_agent.clone() }
    }

    pub(super) fn text(&self, raw: &str) -> String {
        let id = if raw == "*" { self.def_agent.as_str() } else { raw };
        self.map.get(id).cloned().unwrap_or_default()
    }
}

/// `agentText(node, skills)`: the chosen skill plus the node's own command.
pub(super) fn agent_text(node: &WfNode, st: &SkillTexts) -> String {
    let head = st.text(node.config.get("skill").and_then(Value::as_str).unwrap_or_default());
    let instruction = node.config.get("instruction").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let mut parts: Vec<String> = Vec::new();
    if !head.is_empty() {
        parts.push(head);
    }
    if !instruction.is_empty() {
        parts.push(instruction);
    }
    parts.join("\n\n")
}

/// Agents run in order of their distance from the source along the graph (`agentOrder`): the longest way counts,
/// so an agent fed by another agent always runs after it.
pub(super) fn agent_order<'a>(edges: &[Edge], src_id: &str, agents: Vec<&'a WfNode>) -> Vec<&'a WfNode> {
    let mut depth: HashMap<&str, usize> = HashMap::new();
    depth.insert(src_id, 0);
    let mut q: VecDeque<&str> = VecDeque::from([src_id]);
    while let Some(x) = q.pop_front() {
        let d = depth[x];
        if d >= edges.len() {
            continue; // a loop in imported JSON ends here
        }
        for e in edges.iter().filter(|e| e.from == x) {
            if depth.get(e.to.as_str()).is_none_or(|old| *old < d + 1) {
                depth.insert(e.to.as_str(), d + 1);
                q.push_back(e.to.as_str());
            }
        }
    }
    let mut out = agents;
    out.sort_by_key(|n| *depth.get(n.id.as_str()).unwrap_or(&0));
    out
}

pub(super) fn cfg_str(cfg: &Map<String, Value>, k: &str) -> String {
    cfg.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

pub(super) fn cfg_bool(cfg: &Map<String, Value>, k: &str) -> bool {
    cfg.get(k).and_then(Value::as_bool).unwrap_or(false)
}

/// JS `+value` for the loose numeric config fields (strings in the pref).
pub(super) fn cfg_num(cfg: &Map<String, Value>, k: &str) -> f64 {
    match cfg.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0.0),
        Some(Value::Bool(b)) => i64::from(*b) as f64,
        _ => 0.0,
    }
}

/// `compile(g, skills, hasAi)` — the whole video graph folded into one job (spec §2).
pub(super) fn compile(nodes: &[WfNode], edges: &[Edge], st: &SkillTexts, has_ai: bool) -> Result<Compiled, WfError> {
    let srcs: Vec<&WfNode> = nodes.iter().filter(|n| n.r#type.starts_with("source_")).collect();
    if srcs.len() != 1 {
        return Err(WfError { code: "EXACTLY_ONE_SOURCE_NODE_FILE_LINK", arg: None });
    }
    let src = srcs[0];
    let r = reach(edges, &src.id, true);
    let used: Vec<&WfNode> = nodes.iter().filter(|n| r.contains(&n.id)).collect();
    let of = |t: &str| used.iter().copied().filter(|n| n.r#type == t).collect::<Vec<&WfNode>>();
    let agents = of("agent");
    let actions: Vec<&&WfNode> = used.iter().filter(|n| ["translate", "subs", "burn", "ocr", "frame", "dub", "voice"].contains(&n.r#type.as_str())).collect();
    if actions.is_empty() {
        return Err(WfError { code: "CONNECT_SOURCE_AT_LEAST_ONE_PROCESSING", arg: None });
    }
    for n in &used {
        if let Some(need) = node_def(&n.r#type).and_then(|d| d.needs) {
            let before = reach(edges, &n.id, false);
            if !used.iter().any(|m| m.r#type == need && before.contains(&m.id)) {
                return Err(WfError { code: "NEEDS_TRANSLATE_NODE_CONNECTED_BEFORE", arg: Some(n.r#type.clone()) });
            }
        }
    }
    for a in &agents {
        let t = agent_text(a, st);
        if t.is_empty() || t.chars().count() > MAX_AGENT {
            return Err(WfError { code: "AI_AGENT_NODE_NEEDS_SKILL_COMMAND", arg: None });
        }
    }
    if !agents.is_empty() && !has_ai {
        return Err(WfError { code: "AI_AGENT_NEEDS_PROVIDER_ANTHROPIC_OPENAI", arg: None });
    }
    if let Some(v) = of("voice").first() {
        if actions.len() > 1 {
            return Err(WfError { code: "VOICE_TRAINING_RUNS_OWN_REMOVE_OTHER", arg: None });
        }
        if cfg_str(&v.config, "name").is_empty() {
            return Err(WfError { code: "NAME_THE_VOICE_TO_TRAIN", arg: None });
        }
        return Ok(Compiled::Voice { src: src.clone(), cfg: v.config.clone() });
    }
    let tr = of("translate").first().map(|n| n.config.clone()).unwrap_or_default();
    let dub = of("dub").first().map(|n| n.config.clone());
    let ex = of("export").first().map(|n| n.config.clone());
    let burn = of("burn").first().map(|n| n.config.clone());
    let frame = of("frame").first().map(|n| n.config.clone());
    let ocrs = of("ocr");
    let subs_list = of("subs");

    // `Math.min(100, Math.max(0, +(burn?.box_opacity ?? 60) || 0)) / 100`
    let opacity = {
        let raw = match burn.as_ref().and_then(|b| b.get("box_opacity")) {
            None | Some(Value::Null) => 60.0,
            Some(_) => cfg_num(burn.as_ref().unwrap(), "box_opacity"),
        };
        let n = if raw.is_nan() { 0.0 } else { raw };
        n.max(0.0).min(100.0) / 100.0
    };

    let mut formats: Vec<&str> = Vec::new();
    for s in &subs_list {
        if let Some(arr) = s.config.get("formats").and_then(Value::as_array) {
            for f in arr.iter().filter_map(Value::as_str) {
                if !formats.contains(&f) {
                    formats.push(f);
                }
            }
        }
    }

    let mut cfg = Map::new();
    cfg.insert("tgt".into(), json!(cfg_str(&tr, "tgt")));
    cfg.insert("src".into(), json!(cfg_str(&tr, "src")));
    cfg.insert("model".into(), json!(cfg_str(&tr, "model")));
    cfg.insert("denoise".into(), json!(cfg_bool(&tr, "denoise")));
    cfg.insert("song".into(), json!(cfg_bool(&tr, "song")));
    cfg.insert("clip".into(), json!(clip_plain(&cfg_str(&tr, "from"), &cfg_str(&tr, "to"))));
    // graphs saved before these fields have none (workflow.js:217)
    cfg.insert("translate_engine".into(), json!(cfg_str(&tr, "translate_engine").if_empty("local")));
    cfg.insert("asr_engine".into(), json!(cfg_str(&tr, "asr_engine").if_empty("local")));
    let asr_model = if cfg_str(&tr, "asr_engine") == "api" { cfg_str(&tr, "asr_model").trim().to_string() } else { String::new() };
    cfg.insert("asr_model".into(), json!(asr_model));
    cfg.insert("ocr_region".into(), json!(ocrs.first().map(|n| cfg_str(&n.config, "region")).unwrap_or_default()));
    cfg.insert("vertical".into(), json!(frame.as_ref().map(|c| cfg_str(c, "vertical")).unwrap_or_default()));
    cfg.insert("logo_pos".into(), json!(frame.as_ref().map(|c| cfg_str(c, "logo_pos")).unwrap_or_default()));
    cfg.insert("logo_opacity".into(), json!(1));
    cfg.insert("sub".into(), json!(burn.is_some()));
    cfg.insert("sub_bg".into(), json!(burn.as_ref().filter(|b| cfg_bool(b, "box")).map(|b| cfg_str(b, "box_color")).unwrap_or_default()));
    cfg.insert("sub_bg_opacity".into(), json!(opacity));
    cfg.insert("dub".into(), json!(dub.is_some()));
    cfg.insert("ocr".into(), json!(!ocrs.is_empty()));
    cfg.insert("ocr_mode".into(), json!(ocrs.first().map(|n| cfg_str(&n.config, "ocr_mode")).unwrap_or_default().if_empty("erase")));
    cfg.insert("formats".into(), json!(if formats.is_empty() { "srt".to_string() } else { formats.join(",") }));
    cfg.insert("bilingual".into(), json!(subs_list.iter().any(|s| cfg_bool(&s.config, "bilingual"))));
    cfg.insert("tts".into(), json!("sapi"));
    cfg.insert("voice".into(), json!(""));
    cfg.insert("expressive".into(), json!(true));
    cfg.insert("keep_bg".into(), json!(true));
    cfg.insert("speakers".into(), json!(1));
    cfg.insert("speaker_voices".into(), json!(""));

    if let Some(d) = &dub {
        let profile = cfg_str(d, "voice_profile");
        let tts = cfg_str(d, "tts");
        cfg.insert("tts".into(), json!(dub_engine(&tts, &profile)));
        cfg.insert("voice".into(), json!(if !profile.is_empty() { profile } else if tts == "piper" || tts == "api" { cfg_str(d, "voice") } else { String::new() }));
        cfg.insert("expressive".into(), json!(cfg_bool(d, "expressive")));
        cfg.insert("keep_bg".into(), json!(cfg_bool(d, "keep_bg")));
        let fx = cfg_str(d, "voice_fx");
        if !fx.is_empty() {
            cfg.insert("voice_fx".into(), json!(fx));
        }
        let speakers = cfg_num(d, "speakers") as i64; // `+dub.speakers || 1`
        let speakers = if speakers == 0 { 1 } else { speakers };
        cfg.insert("speakers".into(), json!(speakers));
        cfg.insert("speaker_voices".into(), json!(if speakers > 1 { cfg_str(d, "speaker_voices").trim().to_string() } else { String::new() }));
    }

    let uses_ai = cfg["translate_engine"] == "ai" || cfg["asr_engine"] == "api" || dub.is_some() && cfg["tts"] == "api";
    if uses_ai && !has_ai {
        return Err(WfError { code: "AI_ENGINE_NEEDS_PROVIDER", arg: None });
    }
    if cfg["asr_engine"] == "api" && cfg["src"] == "" {
        return Err(WfError { code: "AI_STT_NEEDS_SOURCE_LANGUAGE", arg: None });
    }
    if !agents.is_empty() {
        let ordered = agent_order(edges, &src.id, agents.clone());
        let texts: Vec<String> = ordered.iter().map(|a| agent_text(a, st)).collect();
        cfg.insert("agents".into(), json!(serde_json::to_string(&texts).unwrap_or_default()));
    }

    // a node's own folder / name pattern wins over the common settings (workflow.js:200)
    let mut over = Map::new();
    if let Some(e) = &ex {
        let dir = cfg_str(e, "dir");
        let name = cfg_str(e, "name");
        if !dir.is_empty() {
            over.insert("export_dir".into(), json!(dir));
        }
        if !name.is_empty() {
            over.insert("export_name".into(), json!(name));
        }
    }
    Ok(Compiled::Video { src: src.clone(), cfg, over })
}

pub(super) trait IfEmpty {
    fn if_empty(self, d: &str) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, d: &str) -> String {
        if self.is_empty() {
            d.to_string()
        } else {
            self
        }
    }
}

/// `serverJob(g, skills, common)` (workflow.js:125): the video part of a server workflow as stored job settings.
/// `None` = no media nodes at all, exactly when the web stores no `job`. Compile failures are kept as
/// `{error: <sentence in the current language>}`, the same shape Flows.cs reports back to the editor.
pub(super) fn server_job_json(f: &WfFlow, st: &SkillTexts, common: &Map<String, Value>, err_text: &dyn Fn(&WfError) -> String) -> Option<Value> {
    let nodes: Vec<WfNode> = f.nodes.iter().filter(|n| is_media(&n.r#type)).cloned().collect();
    if nodes.is_empty() {
        return None;
    }
    let ids: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let edges: Vec<Edge> = f.edges.iter().filter(|e| ids.contains(e.from.as_str()) && ids.contains(e.to.as_str())).cloned().collect();
    let has_ai = common.get("refine").is_some_and(|v| !v.is_null() && v.as_bool() != Some(false) && v.as_str() != Some(""));
    let p = match compile(&nodes, &edges, st, has_ai) {
        Ok(p) => p,
        Err(e) => return Some(json!({ "error": err_text(&e) })),
    };
    let (src, cfg, over) = match &p {
        Compiled::Video { src, cfg, over } => (src, cfg.clone(), over.clone()),
        Compiled::Voice { src, cfg } => {
            if src.r#type == "source_file" {
                return Some(json!({ "error": err_text(&WfError { code: "SERVER_WORKFLOW_TAKES_NO_UPLOADED_FILE", arg: None }) }));
            }
            let link = src.r#type == "source_link";
            let raw = if link { cfg_str(&src.config, "url") } else { cfg_str(&src.config, "path") };
            let source = if raw.trim().is_empty() { (if link { "{{url}}" } else { "{{path}}" }).to_string() } else { raw.trim().to_string() };
            return Some(json!({ "kind": "voice", "source": source, "settings": cfg }));
        }
    };
    if src.r#type == "source_file" {
        // an uploaded file cannot exist on the server side (workflow.js:131)
        return Some(json!({ "error": err_text(&WfError { code: "SERVER_WORKFLOW_TAKES_NO_UPLOADED_FILE", arg: None }) }));
    }
    let link = src.r#type == "source_link";
    let raw = if link { cfg_str(&src.config, "url") } else { cfg_str(&src.config, "path") };
    let source = if raw.trim().is_empty() { (if link { "{{url}}" } else { "{{path}}" }).to_string() } else { raw.trim().to_string() };

    let mut settings = cfg;
    for (k, v) in common {
        settings.insert(k.clone(), v.clone());
    }
    for (k, v) in over {
        settings.insert(k, v);
    }
    settings.remove("refine_key"); // the key stays in the settings, never in a workflow
    if settings.get("src").is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
        settings.insert("src".into(), Value::Null);
    }
    if settings.get("voice").is_some_and(|v| v.as_str().is_none_or(str::is_empty)) {
        settings.insert("voice".into(), Value::Null);
    }
    Some(json!({ "kind": "video", "source": source, "settings": settings }))
}

/// The `{accents, refine, …}` map `common()` in context.jsx builds; `with_key` adds `refine_key` (client jobs send it).
pub(super) fn common_map(c: &CommonSettings, with_key: bool) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("accents".into(), json!(c.accents));
    m.insert("refine".into(), json!(c.refine));
    m.insert("refine_model".into(), json!(c.rmodel));
    m.insert("refine_url".into(), json!(c.rurl));
    if with_key {
        m.insert("refine_key".into(), json!(c.rkey));
    }
    m.insert("export_dir".into(), json!(c.exp));
    m.insert("export_name".into(), json!(c.name));
    m.insert("glossary".into(), json!(c.gloss));
    m
}

pub(super) fn fields_to_form(map: &Map<String, Value>) -> Vec<(String, String)> {
    map.iter()
        .filter_map(|(k, v)| match v {
            Value::Null => None,
            Value::Bool(b) => Some((k.clone(), b.to_string())),
            Value::Number(n) => Some((k.clone(), n.to_string())),
            Value::String(s) => Some((k.clone(), s.clone())),
            other => Some((k.clone(), other.to_string())),
        })
        .collect()
}

/// `2026-12-21T08:30:00+07:00` → `2026-12-21 08:30` (the history row's cut, same as post.rs).
pub(super) fn fmt_started(raw: &str) -> String {
    raw.chars().take(16).collect::<String>().replace('T', " ")
}
