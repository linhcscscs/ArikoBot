// --------------------------------------------------------------------- tests

use super::*;

fn st() -> SkillTexts {
    let mut map = HashMap::new();
    map.insert("b-agent-editor".to_string(), "polish the text".to_string());
    map.insert("u-x".to_string(), "other".to_string());
    SkillTexts { map, def_agent: "b-agent-editor".into() }
}

fn nodes_edges(v: Value) -> (Vec<WfNode>, Vec<Edge>) {
    clean_graph(&v)
}

fn defaults_json(ty: &str) -> Map<String, Value> {
    serde_json::from_str(node_def(ty).unwrap().defaults).unwrap()
}

/// The config keys of each block's `def: {...}` in frontend/src/lib/workflow.js, read from the JS source itself:
/// keys at depth 1, quoted strings skipped (values such as '{{url}}' hold braces).
fn web_defaults() -> Vec<(String, Vec<String>)> {
    let js = include_str!("../../../../frontend/src/lib/workflow.js");
    let head = regex::Regex::new(r"(?m)^  (\w+): \{ title:").unwrap();
    head.captures_iter(js)
        .map(|c| {
            let rest = &js[c.get(0).unwrap().end()..];
            let at = rest.find("def: {").expect("def of a block") + "def: ".len();
            let (mut depth, mut quote, mut keys, mut word) = (0, None::<char>, Vec::new(), String::new());
            for ch in rest[at..].chars() {
                if let Some(q) = quote {
                    if ch == q {
                        quote = None;
                    }
                    continue;
                }
                match ch {
                    '\'' | '"' => quote = Some(ch),
                    '{' | '[' => depth += 1,
                    '}' | ']' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    ':' if depth == 1 && !word.is_empty() => keys.push(std::mem::take(&mut word)),
                    c if depth == 1 && (c.is_alphanumeric() || c == '_') => word.push(c),
                    _ => word.clear(),
                }
            }
            keys.sort();
            (c[1].to_string(), keys)
        })
        .collect()
}

/// Guards the data-loss class: a key the web stores but this window does not know used to be dropped on save.
#[test]
fn block_defaults_match_the_web() {
    let web = web_defaults();
    assert!(web.len() >= 27, "parsed {} blocks", web.len());
    let mut ours: Vec<&str> = T.iter().map(|(k, _)| *k).collect();
    let mut theirs: Vec<&str> = web.iter().map(|(k, _)| k.as_str()).collect();
    ours.sort();
    theirs.sort();
    assert_eq!(ours, theirs, "block types");
    for (ty, keys) in &web {
        let mut mine: Vec<String> = defaults_json(ty).keys().cloned().collect();
        mine.sort();
        assert_eq!(&mine, keys, "default keys of {ty}");
    }
}

#[test]
fn the_bot_of_a_notify_block_survives_cleaning() {
    let (nodes, _) = nodes_edges(json!({"nodes": [{"id": "a", "type": "notify", "config": {"bot": "shop"}}]}));
    assert_eq!(nodes[0].config["bot"], "shop");
}

#[test]
fn a_run_says_sure_only_after_the_yes_to_a_cut_run() {
    assert_eq!(run_body(false), json!({}));
    assert_eq!(run_body(true), json!({ "sure": true }));
    assert!(run_needs_yes(Some("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS"), false));
    assert!(!run_needs_yes(Some("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS"), true), "never asked twice");
    assert!(!run_needs_yes(Some("TOO_MANY_RUNS_WORKFLOW_WAITING"), false));
    assert!(!run_needs_yes(None, false));
}

#[test]
fn a_run_error_names_its_block_by_title_not_by_type_id() {
    let said = |code: Option<&str>, args: Option<&[Value]>, fallback: &str| match code {
        Some(c) => format!("<{c}{}>", args.unwrap_or(&[]).iter().map(|a| format!(" {}", a.as_str().unwrap_or_default())).collect::<String>()),
        None => fallback.to_string(),
    };
    let words = |code: &str, args: &[&str]| format!("{code}({})", args.join("|"));
    // an HTTP block refused: a value put into the address would change its host
    let http = json!({ "status": "error", "error": "http: Giá trị…", "errorNode": "http", "errorCode": "VALUE_ADDRESS_CHANGED_SERVER_NOTHING_SENT" });
    assert_eq!(run_error(&http, said, words).as_deref(), Some("LABEL_VALUE(HTTP_REQUEST()|<VALUE_ADDRESS_CHANGED_SERVER_NOTHING_SENT>)"));
    // the history could not be read: no block, the name of the kept file is the parameter
    let lost = json!({ "status": "error", "error": "Không đọc…", "errorCode": "RUN_HISTORY_UNREADABLE_CHECK_SCHEDULE_BEFORE_RUNNING", "errorArgs": ["flow-runs.json.bad"] });
    assert_eq!(run_error(&lost, said, words).as_deref(), Some("<RUN_HISTORY_UNREADABLE_CHECK_SCHEDULE_BEFORE_RUNNING flow-runs.json.bad>"));
    // no code (an older server): its sentence already names the node
    assert_eq!(run_error(&json!({ "error": "http: x", "errorNode": "http" }), said, words).as_deref(), Some("http: x"));
    assert_eq!(run_error(&json!({ "status": "ok", "error": "" }), said, words), None);
}

#[test]
fn a_redirect_shows_where_it_points_however_long_the_body_is() {
    // Flows.cs Request: a 3xx is the block's result, `location` added last, after the item's own fields and the body
    let body = "<html><head><title>301 Moved Permanently</title></head><body><center><h1>301 Moved Permanently</h1></center><hr><center>nginx</center></body></html>".repeat(2);
    let sample = json!([{ "name": "clip.mp4", "status": 301, "body": body, "json": null, "location": "https://new.example/api/v2/clip" }]).to_string();
    let short = block_sample(&json!({ "sample": sample })).unwrap();
    assert!(short.starts_with(r#"[{"name":"clip.mp4","status":301"#), "{short}");
    assert!(short.ends_with(r#""location":"https://new.example/api/v2/clip"}]"#), "{short}");
    assert!(short.chars().count() <= 243, "{short}");
    assert_eq!(block_sample(&json!({ "sample": r#"[{"status":200}]"# })).as_deref(), Some(r#"[{"status":200}]"#));
    assert_eq!(block_sample(&json!({ "sample": "[]" })), None);
    assert_eq!(block_sample(&json!({ "status": "running" })), None);
}

#[test]
fn a_refused_run_list_keeps_the_runs_of_the_same_flow() {
    let live = vec![json!({ "id": "r1", "flow": "f1", "status": "running" })];
    let held = Err("File is in use, try again later".to_string()); // 503 FILE_USE_TRY_AGAIN_LATER
    assert_eq!(runs_after(live.clone(), "f1", "f1", held.clone()), live, "a live run must not vanish (the 1 s polling would stop)");
    assert!(runs_after(live.clone(), "f1", "f2", held).is_empty(), "another flow's runs are never shown");
    let fresh = json!([{ "id": "r2", "flow": "f1" }, { "id": "x", "flow": "f2" }]);
    assert_eq!(runs_after(live, "f1", "f1", Ok(fresh)), vec![json!({ "id": "r2", "flow": "f1" })]);
}

#[test]
fn a_save_merges_flow_by_flow_and_never_turns_a_trigger_back_on() {
    let flow = |id: &str, on: bool, x: f64| WfFlow {
        id: id.into(),
        name: id.to_uppercase(),
        enabled: on,
        nodes: vec![WfNode { id: "n1".into(), r#type: "t_schedule".into(), x, y: 0., config: Map::new() }],
        edges: Vec::new(),
    };
    let seen = vec![flow("a", true, 0.), flow("b", true, 0.), flow("c", true, 0.)];
    // here: a's block moved, c deleted, d made
    let mine = vec![flow("a", true, 50.), flow("b", true, 0.), flow("d", false, 0.)];
    // elsewhere: a and b switched off, b renamed, e made
    let mut fresh = vec![flow("a", false, 0.), flow("b", false, 0.), flow("c", true, 0.), flow("e", true, 0.)];
    fresh[1].name = "Renamed".into();
    let out = merge_flows(&seen, &mine, &fresh);
    let ids: Vec<&str> = out.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "e", "d"], "c deleted here goes, e made elsewhere stays, d made here is added");
    assert!(!out[0].enabled && out[0].nodes[0].x == 50., "a: off as stored, with the move made here");
    assert_eq!((out[1].enabled, out[1].name.as_str()), (false, "Renamed"), "b untouched here: as stored");
    // deleted elsewhere while edited here: stays deleted
    let out = merge_flows(&seen, &mine, &[flow("b", true, 0.)]);
    assert_eq!(out.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["b", "d"]);
}

#[test]
fn clean_store_wraps_old_graphs_and_seeds_the_sample() {
    // damaged or absent data → the sample graph as the single first flow
    let wf = clean_store(None);
    assert_eq!(wf.flows.len(), 1);
    assert_eq!(wf.flows[0].nodes.len(), 5);
    assert_eq!(wf.flows[0].edges.len(), 5);
    assert_eq!(wf.current, wf.flows[0].id);
    assert!(!wf.flows[0].enabled);

    // an old single-graph pref becomes the first named workflow
    let legacy = json!({"nodes": [{"id": "a", "type": "source_link", "x": 1, "y": 2, "config": {"url": "u"}}], "edges": []});
    let wf = clean_store(Some(&legacy));
    assert_eq!(wf.flows.len(), 1);
    assert_eq!(wf.flows[0].name, "Workflow 1");
    assert_eq!(wf.flows[0].nodes[0].id, "a");

    // ids must match ^\w{1,40}$, names cut to 80, at most 50 flows
    let many = json!({"flows": (0..60).map(|i| json!({"id": format!("bad id {i}!"), "name": "n".repeat(120), "enabled": i == 0, "nodes": [], "edges": []})).collect::<Vec<_>>()});
    let wf = clean_store(Some(&many));
    assert_eq!(wf.flows.len(), 50);
    assert_ne!(wf.flows[0].id, "bad id 0!"); // regenerated
    assert!(is_word(&wf.flows[0].id, 1, 40));
    assert_eq!(wf.flows[0].name.chars().count(), 80);
    assert!(wf.flows[0].enabled && !wf.flows[1].enabled);

    // a known current id survives, an unknown one falls back to the first flow
    let two = json!({"current": "nope", "flows": [{"id": "f1", "nodes": [], "edges": []}, {"id": "f2", "nodes": [], "edges": []}]});
    assert_eq!(clean_store(Some(&two)).current, "f1");
    let two = json!({"current": "f2", "flows": [{"id": "f1", "nodes": [], "edges": []}, {"id": "f2", "nodes": [], "edges": []}]});
    assert_eq!(clean_store(Some(&two)).current, "f2");
}

#[test]
fn clean_keeps_known_keys_of_the_right_type_only() {
    let g = json!({
        "nodes": [
            {"id": " n1!! ", "type": "translate", "x": -5, "y": "10.5", "config": {"tgt": 5, "src": "", "model": "medium", "denoise": "yes", "unknown": true}},
            {"id": "n2", "type": "subs", "x": 0, "y": 0, "config": {"formats": "srt", "bilingual": true}},
            {"id": "n3", "type": "t_webhook", "x": 0, "y": 0, "config": {"token": "short"}},
            {"id": "n4", "type": "t_webhook", "x": 0, "y": 0, "config": {"token": "a0a0a0a0b1b1b1b1c2c2c2c2d3d3d3"}},
            {"id": "n5", "type": "no_such", "x": 0, "y": 0, "config": {}},
            {"type": "wait", "x": 0, "y": 0, "config": {}}
        ],
        "edges": [["n1", "n1"], ["n1", "missing"], ["n3", "n4", 1], ["n4", "n3", 2]]
    });
    let (nodes, edges) = nodes_edges(g);
    assert_eq!(nodes.len(), 5, "unknown type dropped");
    let n1 = nodes.iter().find(|n| n.r#type == "translate").unwrap();
    assert_eq!(n1.id, "n1", "punctuation cut from the id");
    assert_eq!(n1.x, 0.0, "negative clamps to 0");
    assert_eq!(n1.y, 10.5, "numeric strings convert");
    assert_eq!(n1.config["tgt"], json!("vi"), "wrong-typed value falls back to the default");
    assert_eq!(n1.config["model"], json!("medium"));
    assert_eq!(n1.config["denoise"], json!(false), "a string is not a bool");
    assert!(!n1.config.contains_key("unknown"));
    let subs = nodes.iter().find(|n| n.r#type == "subs").unwrap();
    assert_eq!(subs.config["formats"], json!(["srt"]), "a string is not an array");
    let hook_short = nodes.iter().find(|n| n.id == "n3").unwrap();
    assert!(is_word(hook_short.config["token"].as_str().unwrap(), 24, 64), "short token is regenerated");
    let hook_ok = nodes.iter().find(|n| n.id == "n4").unwrap();
    assert_eq!(hook_ok.config["token"], json!("a0a0a0a0b1b1b1b1c2c2c2c2d3d3d3"), "valid 30-char token kept");
    assert_eq!(nodes[4].id, "undefined", "JS String(undefined) survives as the id of an id-less node");
    assert_eq!(edges.len(), 2, "self-loops and dead ends are dropped, the rest stays as written");
    assert_eq!(edges[0], Edge { from: "n3".into(), to: "n4".into(), port: 0 }, "a non-if source never keeps port 1");
    assert_eq!(edges[1], Edge { from: "n4".into(), to: "n3".into(), port: 0 }, "a number other than 1 means the true branch");
}

#[test]
fn edges_serde_keeps_the_if_false_branch() {
    let g = json!({
        "nodes": [
            {"id": "if1", "type": "if", "x": 0, "y": 0, "config": {}},
            {"id": "a", "type": "notify", "x": 0, "y": 0, "config": {}},
            {"id": "b", "type": "notify", "x": 0, "y": 0, "config": {}}
        ],
        "edges": [["if1", "a", 1], ["if1", "b", 0], ["if1", "b", 1]]
    });
    let (_, edges) = nodes_edges(g);
    assert_eq!(edges.len(), 3);
    assert_eq!(edges[0], Edge { from: "if1".into(), to: "a".into(), port: 1 });
    assert_eq!(edges[1].port, 0);
    let json_edges: Vec<Value> = edges.iter().map(edge_json).collect();
    assert_eq!(json_edges[0], json!(["if1", "a", 1]));
    assert_eq!(json_edges[1], json!(["if1", "b"]));
    // only a strict number 1 selects the false branch (JS `e[2] === 1`)
    let weird = json!({"nodes": [{"id":"if1","type":"if","x":0,"y":0,"config":{}},{"id":"a","type":"if","x":0,"y":0,"config":{}}], "edges": [["if1","a","1"], ["if1","a",true]]});
    let (_, edges) = nodes_edges(weird);
    assert!(edges.iter().all(|e| e.port == 0));
}

#[test]
fn connect_dedupes_and_blocks_loops() {
    let wf = clean_store(Some(&json!({
        "nodes": [
            {"id": "s", "type": "source_link", "x": 0, "y": 0, "config": {}},
            {"id": "t", "type": "translate", "x": 0, "y": 0, "config": {}},
            {"id": "i", "type": "if", "x": 0, "y": 0, "config": {}},
            {"id": "z", "type": "wait", "x": 0, "y": 0, "config": {}},
            {"id": "m", "type": "t_folder", "x": 0, "y": 0, "config": {}}
        ],
        "edges": [["s", "t"]]
    })));
    let mut f = wf.flows.into_iter().next().unwrap();
    add_edge(&mut f, "s", "t", 0).unwrap();
    assert_eq!(f.edges.len(), 1, "duplicate connections are silently ignored");
    add_edge(&mut f, "t", "t", 0).unwrap();
    assert_eq!(f.edges.len(), 1, "self-connect refused");
    // t -> s would close the cycle s -> t
    assert_eq!(add_edge(&mut f, "t", "s", 0), Err(WfError { code: "CONNECTION_WOULD_CREATE_LOOP", arg: None }));
    assert_eq!(f.edges.len(), 1);
    // ports: only `if` has port 1, and a second connect on the same port dedupes
    add_edge(&mut f, "i", "z", 1).unwrap();
    add_edge(&mut f, "i", "z", 1).unwrap();
    assert_eq!(f.edges.iter().filter(|e| e.port == 1).count(), 1);
    // a trigger node has no input port: refused even when there is no loop
    // (source_link has ins = 1, exactly like the web table, since triggers feed it)
    let before = f.edges.len();
    add_edge(&mut f, "z", "m", 0).unwrap();
    assert_eq!(f.edges.len(), before);
}

#[test]
fn compile_carries_the_ai_engines_and_checks_them_like_the_web() {
    let (nodes, edges) = nodes_edges(sample_graph());
    let Compiled::Video { cfg, .. } = compile(&nodes, &edges, &st(), false).unwrap() else { panic!() };
    assert_eq!((cfg["translate_engine"].clone(), cfg["asr_engine"].clone()), (json!("local"), json!("local")), "old graphs default to local");
    let graph = |tr: Value, dub: Value| {
        nodes_edges(json!({"nodes": [
            {"id": "s", "type": "source_link", "config": {"url": "x"}},
            {"id": "t", "type": "translate", "config": tr},
            {"id": "d", "type": "dub", "config": dub}
        ], "edges": [["s", "t"], ["t", "d"]]}))
    };
    let (n, e) = graph(json!({"translate_engine": "ai"}), json!({"tts": "sapi"}));
    assert_eq!(compile(&n, &e, &st(), false).unwrap_err().code, "AI_ENGINE_NEEDS_PROVIDER");
    let Compiled::Video { cfg, .. } = compile(&n, &e, &st(), true).unwrap() else { panic!() };
    assert_eq!(cfg["translate_engine"], json!("ai"));
    let (n, e) = graph(json!({"asr_engine": "api", "src": ""}), json!({"tts": "sapi"}));
    assert_eq!(compile(&n, &e, &st(), true).unwrap_err().code, "AI_STT_NEEDS_SOURCE_LANGUAGE");
    // asr_model: trimmed with the AI engine, empty otherwise and in graphs saved before it (workflow_lib_test.mjs:45-47)
    let asr = |tr: Value| {
        let (n, e) = graph(tr, json!({"tts": "sapi"}));
        let Compiled::Video { cfg, .. } = compile(&n, &e, &st(), true).unwrap() else { panic!() };
        cfg["asr_model"].clone()
    };
    assert_eq!(asr(json!({"asr_engine": "api", "src": "en", "asr_model": " whisper-large-v3 "})), json!("whisper-large-v3"));
    assert_eq!(asr(json!({"asr_engine": "local", "asr_model": "whisper-large-v3"})), json!(""));
    assert_eq!(asr(json!({"asr_engine": "api", "src": "en"})), json!(""));
    let def = node_def("translate").unwrap();
    let field = def.fields.iter().find(|f| f.k == "asr_model").unwrap();
    let cfg = |v: Value| v.as_object().cloned().unwrap();
    assert!(field_shown(field, &cfg(json!({"asr_engine": "api"}))) && !field_shown(field, &cfg(json!({"asr_engine": "local"}))));
    let (n, e) = graph(json!({}), json!({"tts": "api", "voice": "alloy"}));
    assert_eq!(compile(&n, &e, &st(), false).unwrap_err().code, "AI_ENGINE_NEEDS_PROVIDER");
    let Compiled::Video { cfg, .. } = compile(&n, &e, &st(), true).unwrap() else { panic!() };
    assert_eq!((cfg["tts"].clone(), cfg["voice"].clone()), (json!("api"), json!("alloy")), "api keeps the typed voice name");
}

#[test]
fn compile_of_the_sample_matches_the_web_shape() {
    let (nodes, edges) = nodes_edges(sample_graph());
    let p = compile(&nodes, &edges, &st(), false).expect("sample compiles");
    let Compiled::Video { src, cfg, over } = p else { panic!("sample is a video job") };
    assert_eq!(src.id, "n1");
    assert_eq!(cfg["tgt"], json!("vi"));
    assert_eq!(cfg["src"], json!(""));
    assert_eq!(cfg["model"], json!("small"));
    assert_eq!(cfg["denoise"], json!(false));
    assert_eq!(cfg["clip"], json!(""));
    assert_eq!(cfg["formats"], json!("srt,vtt"), "subs formats union, first-seen order");
    assert_eq!(cfg["bilingual"], json!(false));
    assert_eq!(cfg["sub"], json!(true), "a burn node means burned subtitles");
    assert_eq!(cfg["sub_bg"], json!(""), "box off means no background");
    assert_eq!(cfg["sub_bg_opacity"], json!(0.6), "\"60\" percent as a fraction");
    assert_eq!(cfg["dub"], json!(false));
    assert_eq!(cfg["ocr"], json!(false));
    assert_eq!(cfg["ocr_mode"], json!("erase"));
    assert_eq!(cfg["tts"], json!("sapi"));
    assert_eq!(cfg["voice"], json!(""));
    assert_eq!(cfg["speakers"], json!(1));
    assert_eq!(cfg["logo_opacity"], json!(1));
    assert!(!cfg.contains_key("agents"));
    assert!(over.is_empty(), "empty export dir/name produce no override");
}

#[test]
fn compile_two_node_video_chain_and_export_override() {
    let (nodes, edges) = nodes_edges(json!({
        "nodes": [
            {"id": "n1", "type": "source_link", "x": 0, "y": 0, "config": {"url": "https://x"}},
            {"id": "n2", "type": "translate", "x": 0, "y": 0, "config": {"tgt": "en", "src": "ja", "model": "medium", "denoise": true, "from": "0:10", "to": ""}},
            {"id": "n3", "type": "export", "x": 0, "y": 0, "config": {"dir": "phim", "name": ""}}
        ],
        "edges": [["n1", "n2"], ["n2", "n3"]]
    }));
    let p = compile(&nodes, &edges, &st(), false).unwrap();
    let Compiled::Video { cfg, over, .. } = p else { panic!() };
    assert_eq!(cfg["tgt"], json!("en"));
    assert_eq!(cfg["denoise"], json!(true));
    assert_eq!(cfg["clip"], json!("0:10-"), "a from-only clip keeps the dash");
    assert_eq!(over["export_dir"], json!("phim"));
    assert!(!over.contains_key("export_name"));
}

#[test]
fn an_agent_fed_by_another_runs_after_it() {
    // translate -> A -> B plus translate -> B: B sits two steps deep, not one (workflow.js agentOrder)
    let (nodes, edges) = nodes_edges(json!({"nodes": [
        {"id": "s", "type": "source_link", "config": {}},
        {"id": "t", "type": "translate", "config": {}},
        {"id": "b", "type": "agent", "config": {}},
        {"id": "a", "type": "agent", "config": {}}
    ], "edges": [["s", "t"], ["t", "b"], ["t", "a"], ["a", "b"]]}));
    let agents: Vec<&WfNode> = nodes.iter().filter(|n| n.r#type == "agent").collect();
    let order: Vec<&str> = agent_order(&edges, "s", agents).iter().map(|n| n.id.as_str()).collect();
    assert_eq!(order, ["a", "b"]);
    // a loop in imported JSON still ends
    let (nodes, edges) = nodes_edges(json!({"nodes": [{"id": "s", "type": "source_link", "config": {}}, {"id": "a", "type": "agent", "config": {}}, {"id": "b", "type": "agent", "config": {}}], "edges": [["s", "a"], ["a", "b"], ["b", "a"]]}));
    assert_eq!(agent_order(&edges, "s", nodes.iter().filter(|n| n.r#type == "agent").collect()).len(), 2);
}

#[test]
fn compile_errors_follow_the_web_order() {
    let (nodes, edges) = nodes_edges(json!({"nodes": [{"id": "a", "type": "source_link", "config": {}}, {"id": "b", "type": "source_link", "config": {}}], "edges": []}));
    assert_eq!(compile(&nodes, &edges, &st(), true).unwrap_err().code, "EXACTLY_ONE_SOURCE_NODE_FILE_LINK");

    let (nodes, edges) = nodes_edges(json!({"nodes": [{"id": "a", "type": "source_link", "config": {}}, {"id": "b", "type": "if", "config": {}}], "edges": [["a", "b"]]}));
    assert_eq!(compile(&nodes, &edges, &st(), true).unwrap_err().code, "CONNECT_SOURCE_AT_LEAST_ONE_PROCESSING");

    // subs without a translate upstream: the message names the block type as its argument
    let (nodes, edges) = nodes_edges(json!({"nodes": [{"id": "a", "type": "source_link", "config": {}}, {"id": "b", "type": "subs", "config": {}}], "edges": [["a", "b"]]}));
    let e = compile(&nodes, &edges, &st(), true).unwrap_err();
    assert_eq!(e.code, "NEEDS_TRANSLATE_NODE_CONNECTED_BEFORE");
    assert_eq!(e.arg.as_deref(), Some("subs"));

    // translate after the action does not count either (reach must come from upstream)
    let (nodes, edges) = nodes_edges(json!({"nodes": [
        {"id": "a", "type": "source_link", "config": {}},
        {"id": "b", "type": "subs", "config": {}},
        {"id": "c", "type": "translate", "config": {}}
    ], "edges": [["a", "b"], ["b", "c"]]}));
    assert_eq!(compile(&nodes, &edges, &st(), true).unwrap_err().code, "NEEDS_TRANSLATE_NODE_CONNECTED_BEFORE");

    // voice alone trains; voice plus another action errors
    let (nodes, edges) = nodes_edges(json!({"nodes": [
        {"id": "a", "type": "source_file", "config": {}},
        {"id": "b", "type": "voice", "config": {"name": "v", "lang": "vi", "ranges": "", "denoise": true, "isolate": false}}
    ], "edges": [["a", "b"]]}));
    assert!(matches!(compile(&nodes, &edges, &st(), true).unwrap(), Compiled::Voice { .. }));
    let mut nodes2 = nodes.clone();
    let mut edges2 = edges.clone();
    nodes2.push(WfNode { id: "c".into(), r#type: "translate".into(), x: 0., y: 0., config: defaults_json("translate") });
    edges2.push(Edge { from: "a".into(), to: "c".into(), port: 0 });
    assert_eq!(compile(&nodes2, &edges2, &st(), true).unwrap_err().code, "VOICE_TRAINING_RUNS_OWN_REMOVE_OTHER");

    // an agent needs skill text or a command, and an AI provider
    let (nodes, edges) = nodes_edges(json!({"nodes": [
        {"id": "a", "type": "source_link", "config": {}},
        {"id": "t", "type": "translate", "config": {}},
        {"id": "g", "type": "agent", "config": {"instruction": "", "skill": ""}}
    ], "edges": [["a", "t"], ["t", "g"]]}));
    assert_eq!(compile(&nodes, &edges, &st(), true).unwrap_err().code, "AI_AGENT_NODE_NEEDS_SKILL_COMMAND");
    let (nodes, edges) = nodes_edges(json!({"nodes": [
        {"id": "a", "type": "source_link", "config": {}},
        {"id": "t", "type": "translate", "config": {}},
        {"id": "g", "type": "agent", "config": {"instruction": "be nice", "skill": "*"}}
    ], "edges": [["a", "t"], ["t", "g"]]}));
    assert_eq!(compile(&nodes, &edges, &st(), false).unwrap_err().code, "AI_AGENT_NEEDS_PROVIDER_ANTHROPIC_OPENAI");
    let Compiled::Video { cfg, .. } = compile(&nodes, &edges, &st(), true).unwrap() else { panic!() };
    let want = serde_json::to_string(&["polish the text\n\nbe nice".to_string()]).unwrap();
    assert_eq!(cfg["agents"], json!(want), "agents travel as a JSON string; * resolves the agent default");
}

#[test]
fn server_job_bakes_the_video_part_and_drops_the_key() {
    let f = clean_store(Some(&json!({
        "nodes": [
            {"id": "t", "type": "t_folder", "x": 0, "y": 0, "config": {"folder": "D:\\x", "ext": "mp4"}},
            {"id": "s", "type": "source_link", "x": 0, "y": 0, "config": {"url": ""}},
            {"id": "tr", "type": "translate", "x": 0, "y": 0, "config": {"tgt": "vi", "src": "", "model": "small", "denoise": false, "from": "", "to": ""}},
            {"id": "e", "type": "export", "x": 0, "y": 0, "config": {"dir": "ra", "name": ""}}
        ],
        "edges": [["t", "s"], ["s", "tr"], ["tr", "e"]]
    })))
    .flows
    .into_iter()
    .next()
    .unwrap();
    let common = common_map(&CommonSettings::default(), false);
    let job = server_job_json(&f, &st(), &common, &|e| e.show_stub()).expect("media nodes present");
    assert_eq!(job["kind"], json!("video"));
    assert_eq!(job["source"], json!("{{url}}"), "an empty link field falls back to the trigger data");
    assert_eq!(job["settings"]["formats"], json!("srt"));
    assert_eq!(job["settings"]["tgt"], json!("vi"));
    assert_eq!(job["settings"]["export_dir"], json!("ra"), "the node's own folder beats the common one");
    assert_eq!(job["settings"]["src"], Value::Null);
    assert_eq!(job["settings"]["voice"], Value::Null);
    assert!(job["settings"].get("refine_key").is_none());

    // an uploaded file cannot run on the server
    let f = clean_store(Some(&json!({
        "nodes": [
            {"id": "w", "type": "wait", "x": 0, "y": 0, "config": {}},
            {"id": "s", "type": "source_file", "x": 0, "y": 0, "config": {}},
            {"id": "tr", "type": "translate", "x": 0, "y": 0, "config": {}}
        ],
        "edges": [["s", "tr"], ["w", "s"]]
    })))
    .flows
    .into_iter()
    .next()
    .unwrap();
    let job = server_job_json(&f, &st(), &common, &|e| e.show_stub()).unwrap();
    assert_eq!(job["error"], "SERVER_WORKFLOW_TAKES_NO_UPLOADED_FILE");
    // …and neither can a voice trained from one (workflow.js:131 checks before the kind)
    let f = clean_store(Some(&json!({
        "nodes": [
            {"id": "w", "type": "wait", "x": 0, "y": 0, "config": {}},
            {"id": "s", "type": "source_file", "x": 0, "y": 0, "config": {}},
            {"id": "v", "type": "voice", "x": 0, "y": 0, "config": {"name": "v", "lang": "vi"}}
        ],
        "edges": [["s", "v"], ["w", "s"]]
    })))
    .flows
    .into_iter()
    .next()
    .unwrap();
    assert_eq!(server_job_json(&f, &st(), &common, &|e| e.show_stub()).unwrap()["error"], "SERVER_WORKFLOW_TAKES_NO_UPLOADED_FILE");

    // a graph with no media nodes stores no job at all …
    let f = clean_store(Some(&json!({"nodes": [{"id": "t", "type": "t_manual", "config": {}}], "edges": []}))).flows.into_iter().next().unwrap();
    assert!(server_job_json(&f, &st(), &common, &|e| e.show_stub()).is_none());
    // …but it is still a server graph (t_manual is not a media type)
    assert!(on_server(&f));
}

#[test]
fn store_json_roundtrips_like_the_web_pref() {
    let wf = clean_store(None);
    let s = st();
    let common = common_map(&CommonSettings::default(), false);
    let text = store_json(&wf, &s, &common, &|e| e.show_stub());
    let parsed: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["current"], json!(wf.current));
    // a video-only graph stores no job
    assert!(parsed["flows"][0].get("job").is_none());
    // positions serialize as integers, exactly what the web writes
    assert_eq!(parsed["flows"][0]["nodes"][0]["x"], json!(20));
    assert_eq!(parsed["flows"][0]["edges"][0], json!(["n1", "n2"]));
    // re-loading the native pref gives the same graph back
    let again = clean_store(Some(&parsed));
    assert_eq!(again.flows[0].nodes.len(), 5);
    assert_eq!(again.flows[0].edges.len(), 5);
    assert_eq!(again.current, wf.current);

    // with a trigger the stored flow carries the compiled job the engine reads (Flows.cs:456)
    let mut wf = clean_store(None);
    wf.flow_mut().unwrap().nodes.push(new_node("t_schedule", "n9".into(), 0., 0.));
    wf.flow_mut().unwrap().edges.push(Edge { from: "n9".into(), to: "n1".into(), port: 0 });
    let text = store_json(&wf, &s, &common, &|e| e.show_stub());
    let parsed: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["flows"][0]["job"]["kind"], json!("video"));
    assert_eq!(parsed["flows"][0]["job"]["source"], json!("{{url}}"));

    // ids generated here look like the web's: prefix + lowercase hex, tokens 32 chars
    let id = uid("f", 6);
    assert!(id.starts_with('f') && id.chars().count() == 13);
    assert!(is_word(&uid("", 16), 32, 32));
    assert_ne!(uid("", 6), uid("", 6));
}

#[test]
fn reframe_block_and_link_to_post_template() {
    // a reframe block saved by the web survives the cleaner with its values; unknown values of the wrong type do not
    let (nodes, _) = nodes_edges(json!({"nodes": [{"id": "r", "type": "reframe", "x": 0, "y": 0, "config": {"size": "4:5", "mode": "pad", "color": "#ff0000", "bogus": 1, "retries": 2}}], "edges": []}));
    assert_eq!(nodes[0].config["size"], json!("4:5"));
    assert_eq!(nodes[0].config["mode"], json!("pad"));
    assert_eq!(nodes[0].config["file"], json!("{{video}}"));
    assert_eq!(nodes[0].config["retries"], json!("0"), "a number is not the string the default is");
    assert!(nodes[0].config.get("bogus").is_none());
    assert_eq!(defaults_json("reframe")["size"], json!("9:16"));

    // the template: same blocks and wires as workflow.js linkToPost, compiles, and cannot post by itself
    let (nodes, edges) = nodes_edges(link_to_post_graph());
    let types: Vec<&str> = nodes.iter().map(|n| n.r#type.as_str()).collect();
    assert_eq!(types, ["source_link", "translate", "dub", "export", "reframe", "social"]);
    assert_eq!(edges.len(), 5);
    assert_eq!(nodes[1].x, 300.);
    assert_eq!(nodes[5].x, 1420.);
    assert_eq!(nodes[4].config["mode"], json!("blur"));
    assert_eq!(nodes[5].config["platforms"], json!([]), "no platform ticked: the post block refuses to post");
    assert_eq!(nodes[5].config["privacy"], json!("private"));
    assert_eq!(nodes[5].config["video"], json!("{{video}}"));
    let f = WfFlow { id: "f".into(), name: "f".into(), enabled: false, nodes, edges };
    assert!(on_server(&f) && !listening(&f), "runs on the server, only from the Run button");
    let job = server_job_json(&f, &st(), &common_map(&CommonSettings::default(), false), &|e| e.show_stub()).expect("video part");
    assert!(job.get("error").is_none(), "{job}");
    assert_eq!(job["kind"], json!("video"));
    assert_eq!(job["source"], json!("{{url}}"));
    assert_eq!(job["settings"]["dub"], json!(true));
}

#[test]
fn port_geometry_and_wire_sampling() {
    let n = WfNode { id: "n1".into(), r#type: "source_link".into(), x: 20., y: 60., config: Map::new() };
    assert_eq!(out_port(&n, 0), (20. + W, 60. + 18.));
    assert_eq!(out_port(&n, 1), (20. + W, 60. + 48.));
    assert_eq!(in_port(&n), (20., 78.));
    let pts = bezier_points((0., 0.), (400., 100.), 16);
    assert_eq!(pts.len(), 17);
    assert_eq!(pts[0], (0., 0.));
    assert_eq!(pts[16], (400., 100.));
    assert_eq!(curve_dx(0., 20.), 50., "short spans still bow by at least 50");
    // a click on the middle of the wire lands within the cut radius, far away does not
    let mid = pts[8];
    assert!(seg_dist_sq(mid, pts[7], pts[9]) < 0.01);
    assert!(seg_dist_sq((0., 500.), pts[7], pts[9]) > WIRE_HIT * WIRE_HIT);
    // a click right on a port dot is inside the hit radius, further away than PORT_HIT is not
    let p = out_port(&n, 0);
    assert!(dist_sq(p, (p.0 + 8., p.1 - 8.)) < PORT_HIT * PORT_HIT);
    assert!(dist_sq(p, (p.0 + 13., p.1 + 3.)) > PORT_HIT * PORT_HIT);
}

#[test]
fn on_server_matches_the_media_table() {
    let media_only = clean_store(None).flows.into_iter().next().unwrap();
    assert!(!on_server(&media_only) && !listening(&media_only));
    for ty in ["t_manual", "if", "set", "http", "page", "ai", "voicefx", "reframe", "social", "notify", "write", "wait"] {
        let mut f = media_only.clone();
        f.nodes.push(new_node(ty, format!("x{ty}"), 0., 0.));
        assert!(on_server(&f), "{ty} forces a server run");
    }
    for ty in MEDIA {
        let mut f = media_only.clone();
        f.nodes.push(new_node(ty, format!("y{ty}"), 0., 0.));
        assert!(!on_server(&f), "{ty} is a media block");
    }
    let folder = clean_store(Some(&json!({"nodes": [{"id": "a", "type": "t_folder", "config": {"folder": "D:\\v", "ext": ""}}], "edges": []}))).flows.into_iter().next().unwrap();
    assert!(listening(&folder));
    let manual = clean_store(Some(&json!({"nodes": [{"id": "a", "type": "t_manual", "config": {}}], "edges": []}))).flows.into_iter().next().unwrap();
    assert!(!listening(&manual), "a manual-only trigger needs no enable switch");
}

#[test]
fn graph_edits_and_flow_helpers() {
    let mut wf = clean_store(None);
    let f = wf.flow_mut().unwrap();
    let before = f.nodes.len();
    let n = new_node("if", f.free_id(), 5.6, 7.2);
    assert_eq!(n.id, "n6");
    assert_eq!((n.x, n.y), (6.0, 7.0), "new nodes land on whole pixels like the web");
    f.nodes.push(n);
    assert_eq!(f.nodes.len(), before + 1);
    remove_node(f, "n2");
    assert!(f.nodes.iter().all(|n| n.id != "n2"));
    assert!(f.edges.iter().all(|e| e.from != "n2" && e.to != "n2"), "wires die with their node");
    // webhook nodes always start with a usable token
    let h = new_node("t_webhook", "h".into(), 0., 0.);
    assert!(is_word(h.config["token"].as_str().unwrap(), 24, 64));
}

#[test]
fn a_trained_voice_keeps_a_cloning_engine() {
    assert_eq!(dub_engine("sapi", ""), "sapi");
    assert_eq!(dub_engine("vieneu", ""), "vieneu");
    assert_eq!(dub_engine("sapi", "me"), "xtts", "SAPI cannot speak a trained voice");
    assert_eq!(dub_engine("piper", "me"), "xtts");
    assert_eq!(dub_engine("xtts", "me"), "xtts");
    assert_eq!(dub_engine("vieneu", "me"), "vieneu", "VieNeu + a trained voice must not turn into XTTS");
    assert_eq!(dub_engine("vieneu-rust", ""), "vieneu-rust");
    assert_eq!(dub_engine("vieneu-rust", "me"), "vieneu-rust", "VieNeu (Rust) + a trained voice stays on the Rust engine");
    assert_eq!(dub_engine("sapi", "me"), "xtts");
    // through compile, the path the saved server job takes
    let (nodes, edges) = nodes_edges(json!({
        "nodes": [
            {"id": "a", "type": "source_link", "config": {"url": "https://x"}},
            {"id": "b", "type": "translate", "config": {}},
            {"id": "c", "type": "dub", "config": {"tts": "vieneu", "voice_profile": "me"}}
        ],
        "edges": [["a", "b"], ["b", "c"]]
    }));
    let Ok(Compiled::Video { cfg, .. }) = compile(&nodes, &edges, &st(), false) else { panic!("compiles") };
    assert_eq!(cfg["tts"], "vieneu");
    assert_eq!(cfg["voice"], "me");
    let vieneu = node_def("dub").unwrap().fields.iter().find(|f| f.k == "tts").unwrap();
    assert!(matches!(vieneu.kind, Kind::Select(o) if o.iter().any(|o| o.value() == "vieneu")));
    assert!(matches!(vieneu.kind, Kind::Select(o) if o.iter().any(|o| o.value() == "vieneu-rust")), "the web engine list has VieNeu (Rust)");
}

fn snap_of(xs: &[f64]) -> Snap {
    (xs.iter().enumerate().map(|(i, x)| new_node("translate", format!("n{i}"), *x, 0.)).collect(), Vec::new())
}

#[test]
fn history_steps_coalesce_and_cap() {
    let mut h = History::default();
    let mut last = String::new();
    h.remember(&mut last, "", snap_of(&[0.]));
    h.remember(&mut last, "n1:url", snap_of(&[1.]));
    h.remember(&mut last, "n1:url", snap_of(&[2.]));
    assert_eq!(h.past.len(), 2, "typing in one box is one step");
    h.remember(&mut last, "n1:move", snap_of(&[3.]));
    h.remember(&mut last, "n1:move", snap_of(&[4.]));
    h.remember(&mut last, "", snap_of(&[5.]));
    h.remember(&mut last, "", snap_of(&[6.]));
    assert_eq!(h.past.len(), 5, "arrow moves coalesce, keyless edits (drags) never do");
    // undo hands back the newest snapshot and keeps the present for redo
    let back = h.step(true, snap_of(&[9.])).unwrap();
    assert_eq!(back.0[0].x, 6.);
    assert_eq!(h.future.len(), 1);
    let fwd = h.step(false, back).unwrap();
    assert_eq!(fwd.0[0].x, 9.);
    assert!(h.step(false, fwd.clone()).is_none(), "nothing left to redo");
    // a new edit drops the redo branch
    h.step(true, fwd).unwrap();
    h.remember(&mut last, "", snap_of(&[7.]));
    assert!(h.future.is_empty());
    let mut h = History::default();
    for i in 0..130 {
        h.remember(&mut last, "", snap_of(&[f64::from(i)]));
    }
    assert_eq!(h.past.len(), HISTORY_CAP);
    assert_eq!(h.past[0].0[0].x, 30., "the oldest steps fall off");
    assert!(History::default().step(true, snap_of(&[0.])).is_none());
}

#[test]
fn reload_prunes_history_of_changed_flows_only() {
    let flow = |id: &str, xs: &[f64]| WfFlow { id: id.into(), name: id.into(), enabled: false, nodes: snap_of(xs).0, edges: Vec::new() };
    let mut hist: HashMap<String, History> = HashMap::new();
    for id in ["a", "b", "c"] {
        hist.entry(id.into()).or_default().past.push(snap_of(&[0.]));
    }
    let old = vec![flow("a", &[1.]), flow("b", &[1.]), flow("c", &[1.])];
    // (a) identical reload keeps everything
    assert!(!prune_history(&mut hist, &old, &old.clone()));
    assert_eq!(hist.len(), 3);
    // (b) b changed, c removed, a identical (a name-only change is not an undo-covered change)
    let mut a2 = flow("a", &[1.]);
    a2.name = "renamed".into();
    let new = vec![a2, flow("b", &[2.])];
    assert!(prune_history(&mut hist, &old, &new));
    assert!(hist.contains_key("a"), "unchanged flow keeps its history");
    assert!(!hist.contains_key("b"), "changed flow loses it");
    assert!(!hist.contains_key("c"), "removed flow loses it");
}

#[test]
fn keyboard_order_moves_and_connect_choices() {
    let mut f = clean_store(None).flows.remove(0); // sample: n1 (20,60) n2 (300,40) n3 (580,20) n4 (580,330) n5 (860,100)
    assert_eq!(focus_order(&f.nodes), ["n1", "n2", "n3", "n4", "n5"]);
    assert_eq!(focus_step(&f.nodes, None, false).as_deref(), Some("n1"));
    assert_eq!(focus_step(&f.nodes, Some("n3"), false).as_deref(), Some("n4"), "same x: top first");
    assert_eq!(focus_step(&f.nodes, Some("n3"), true).as_deref(), Some("n2"));
    assert_eq!(focus_step(&f.nodes, Some("n5"), false), None);
    assert_eq!(focus_step(&f.nodes, Some("n1"), true), None);
    let n = &mut f.nodes[0];
    nudge(n, -50., 10.);
    assert_eq!((n.x, n.y), (0., 70.), "never left of the world");
    nudge(n, 9999., 9999.);
    assert_eq!((n.x, n.y), (2600. - f64::from(W), 1800. - f64::from(HEAD)));
    // connect to…: every other block with an input; wired ones are marked
    let t = targets(&f, "n1");
    assert_eq!(t.len(), 4);
    assert!(t.contains(&("n2".into(), 0, 2, true)) && t.contains(&("n5".into(), 0, 5, false)));
    // toggling: a second Enter on a wired target unwires, a loop is refused, a double is impossible
    assert!(toggle_edge(&mut f, "n1", "n5", 0).is_ok() && wired(&f, "n1", "n5", 0));
    assert!(toggle_edge(&mut f, "n1", "n5", 0).is_ok() && !wired(&f, "n1", "n5", 0));
    assert_eq!(toggle_edge(&mut f, "n5", "n1", 0).unwrap_err().code, "CONNECTION_WOULD_CREATE_LOOP");
    // a condition offers both outputs
    f.nodes.push(new_node("if", "c".into(), 0., 0.));
    let t = targets(&f, "c");
    assert!(t.iter().any(|x| x.1 == 1) && t.iter().any(|x| x.1 == 0));
    assert!(toggle_edge(&mut f, "c", "n5", 1).is_ok() && wired(&f, "c", "n5", 1) && !wired(&f, "c", "n5", 0));
}

#[test]
fn zoom_maths_round_trip_and_fit() {
    for (z, pan) in [(1., (0., 0.)), (0.6, (-236., 12.)), (1.5, (40., -8.))] {
        let w = (123.5, 456.25);
        let back = to_world(to_screen(w, pan, z), pan, z);
        assert!((back.0 - w.0).abs() < 1e-3 && (back.1 - w.1).abs() < 1e-3, "screen and world agree at {z}");
        // the port a wire is drawn from is the port the click finds
        let n = WfNode { id: "a".into(), r#type: "translate".into(), x: 300., y: 40., config: Map::new() };
        let p = to_world(to_screen(out_port(&n, 0), pan, z), pan, z);
        assert!(dist_sq(p, out_port(&n, 0)) < PORT_HIT * PORT_HIT);
    }
    assert_eq!(zoom_step(1., 0.1), 1.1);
    assert_eq!(zoom_step(0.4, -0.1), ZOOM_MIN);
    assert_eq!(zoom_step(1.5, 0.1), ZOOM_MAX);
    assert_eq!(zoom_step(0.83, 0.1), 0.9, "steps land on tenths");
    // zooming keeps the point under the pointer
    let (anchor, pan) = ((300., 200.), (-50., 10.));
    let pan1 = zoom_pan(anchor, pan, 1., 0.5);
    let a = to_world(anchor, pan, 1.);
    let b = to_world(anchor, pan1, 0.5);
    assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3);
    // the sample flow (20..1096 × 20..426) in a 900 × 600 canvas: shrunk to fit, whole flow inside
    let (min, max) = ((20., 20.), (1096., 426.));
    let (z, pan) = fit_view(min, max, 900., 600., 0., PALETTE_TOP);
    assert!(z < 1. && z >= ZOOM_MIN);
    let (l, t) = to_screen(min, pan, z);
    let (r, b) = to_screen(max, pan, z);
    assert!(l >= 15.9 && r <= 900. - 15.9 && t >= PALETTE_TOP + 15.9 && b <= 600., "{l} {r} {t} {b}");
    // a wide canvas never zooms above 100 % and keeps the flow right of the palette
    let (z, pan) = fit_view(min, max, 1800., 800., PALETTE_W, 0.);
    assert_eq!(z, 1.);
    assert!(to_screen(min, pan, z).0 >= PALETTE_W + 16.);
}

#[test]
fn started_times_and_form_fields() {
    assert_eq!(fmt_started("2026-12-21T08:30:05+07:00"), "2026-12-21 08:30");
    let m: Map<String, Value> = serde_json::from_str(r#"{"a":1,"b":true,"c":"","d":null,"e":"x"}"#).unwrap();
    let fields = fields_to_form(&m);
    let got: HashMap<&str, &str> = fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(got["a"], "1");
    assert_eq!(got["b"], "true");
    assert_eq!(got["c"], "");
    assert!(!got.contains_key("d"), "nulls never reach the form");
    assert_eq!(got["e"], "x");
}

#[cfg(test)]
impl WfError {
    /// tests: the raw code stands in for the translated sentence (which needs the language map)
    fn show_stub(&self) -> String {
        match self.arg.as_deref() {
            Some(a) => format!("{}:{a}", self.code),
            None => self.code.to_string(),
        }
    }
}
