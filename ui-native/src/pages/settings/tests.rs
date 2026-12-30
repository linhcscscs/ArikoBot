use super::*;

#[test]
fn writes_go_over_a_fresh_copy() {
    let set = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<HashSet<String>>();
    // local: a edited here, b deleted in the browser (not made here), n made here; fresh: web added, gone deleted here
    let local = vec![json!({"id": "a", "name": "mine"}), json!({"id": "b"}), json!({"id": "n"}), json!({"id": "c", "name": "stale"})];
    let fresh = vec![json!({"id": "a", "name": "old"}), json!({"id": "web"}), json!({"id": "gone"}), json!({"id": "c", "name": "web edit"})];
    let merged = merge_accounts(&local, &fresh, &set(&["n"]), &set(&["a"]), &set(&["gone"]));
    assert_eq!(merged.iter().map(|a| a["id"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "web", "c", "n"], "b stays deleted");
    assert_eq!(merged[0]["name"], "mine", "this page's edit wins");
    assert_eq!(merged[2]["name"], "web edit", "an account not edited here keeps the saved copy");

    let seen: Map<String, Value> = serde_json::from_str(r#"{"racct":"a","refine":"openai","rmodel":"m","imp":"old"}"#).unwrap();
    let mut mine = seen.clone();
    mine.insert("rmodel".into(), json!("m2")); // the only edit here
    let got = settings_write(Some(r#"{"racct":"x","refine":"groq","rmodel":"m","imp":"new","rkey":"k"}"#), &seen, &mine);
    assert_eq!(Value::Object(got), json!({"racct": "x", "refine": "groq", "rmodel": "m2", "imp": "new"}), "only rmodel is written");
    mine.insert("racct".into(), json!("b"));
    assert_eq!(settings_write(Some(r#"{"racct":"x"}"#), &seen, &mine)["racct"], "b", "an account picked here is written");
    assert_eq!(settings_write(Some("not json"), &seen, &seen), seen);

    let wants = |list: &[(&str, bool)]| list.iter().map(|(k, v)| (k.to_string(), *v)).collect::<std::collections::HashMap<_, _>>();
    assert_eq!(fresh_hidden(Some(r#"["web","x"]"#), &wants(&[("x", false)])), ["web"]);
    assert_eq!(fresh_hidden(Some(r#"["web"]"#), &wants(&[("x", true), ("y", true)])), ["web", "x", "y"], "an earlier toggle is not lost");
    assert_eq!(fresh_hidden(None, &wants(&[("x", true)])), ["x"]);
}

#[test]
fn program_files_need_one_explicit_yes() {
    assert!(needs_program_consent(Some("BACKUP_HAS_PROGRAM_FILES"), &json!({"programs": false})));
    assert!(!needs_program_consent(Some("BACKUP_HAS_PROGRAM_FILES"), &json!({"programs": true})), "asked once only");
    assert!(!needs_program_consent(Some("OTHER"), &json!({"programs": false})));
    assert!(!needs_program_consent(None, &json!({})));
}
use crate::need::with_required;

#[test]
fn the_four_system_pages_share_every_card_once() {
    let all: Vec<Card> = PARTS_OF_SYSTEM.iter().flat_map(|p| p.iter().copied()).collect();
    assert_eq!(all.len(), 15, "the cards of the one settings page");
    for c in &all {
        assert_eq!(all.iter().filter(|x| *x == c).count(), 1, "{c:?}");
    }
    assert_eq!(PARTS_OF_SYSTEM[2], &[Card::Features]);
}

#[test]
fn parses_and_builds_language_prefs() {
    assert_eq!(parse_pref_language(&json!({ "values": { "vt-lang": "en" } })), Some("en"));
    assert_eq!(parse_pref_language(&json!({ "values": { "vt-lang": "xx" } })), None);
    assert_eq!(parse_config_language(&json!({ "language": "zh" })), None); // 'zh' is hidden in 2.0.1: a saved Chinese choice falls back
    assert_eq!(language_pref_body("vi"), json!({ "values": { "vt-lang": "vi" } }));
}

#[test]
fn parses_and_builds_folder_config() {
    let raw = json!({
        "exportRoot": r"D:\Exports",
        "importRoot": r"C:\Videos",
        "dataDir": r"C:\Data",
        "autoExport": true
    });
    assert_eq!(
        parse_config(&raw),
        FolderConfig {
            export_root: r"D:\Exports".into(),
            import_root: r"C:\Videos".into(),
            data_dir: r"C:\Data".into(),
            auto_export: true,
        }
    );
    assert_eq!(
        folders_body(r"D:\Exports", r"C:\Videos", true),
        json!({ "exportRoot": r"D:\Exports", "importRoot": r"C:\Videos", "autoExport": true })
    );
    assert_eq!(
        folders_body("", "", false),
        json!({ "exportRoot": "", "importRoot": "", "autoExport": false })
    );
}

#[test]
fn parses_clamps_and_serializes_limits() {
    let raw = json!({
        "limits": { "threads": 99, "maxJobs": 12, "lowPriority": true, "gpu": false },
        "cores": 8,
        "nvidia": true,
        "amd": false
    });
    let parsed = parse_limits(&raw).unwrap();
    assert_eq!(parsed.cores, 8);
    assert!(parsed.nvidia);
    assert!(!parsed.amd);
    assert_eq!(
        parsed.limits,
        ResourceLimits { threads: 8, max_jobs: 8, low_priority: true, gpu: false }
    );
    assert_eq!(
        limits_body(parsed.limits),
        json!({ "threads": 8, "maxJobs": 8, "lowPriority": true, "gpu": false })
    );
    assert_eq!(parse_limits(&json!({})), None);
}

#[test]
fn parses_modules_and_builds_install_body() {
    let raw = json!([
        {
            "id": "xtts",
            "name": "XTTS-v2",
            "about": "Voice cloning",
            "installed": false,
            "license": "Coqui CPML",
            "removable": false
        },
        {
            "id": "lama",
            "name": "LaMa",
            "about": "Inpainting",
            "installed": true,
            "license": "",
            "removable": true
        }
    ]);
    let list = parse_modules(&raw).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, "xtts");
    assert_eq!(list[0].license, "Coqui CPML");
    assert!(!list[0].installed);
    assert!(list[1].installed && list[1].removable);
    assert_eq!(install_module_body("xtts", true), json!({ "id": "xtts", "agree": true }));
    assert_eq!((list[0].disk, list[0].freed), (0, 0), "old servers send none of the new fields");
    assert!(list[0].requires.is_empty() && list[0].leftovers.is_empty());
}

fn part(id: &str, installed: bool, removable: bool, requires: &[&str], license: &str) -> ModuleItem {
    ModuleItem {
        id: id.into(),
        name: id.into(),
        about: String::new(),
        name_code: None,
        about_code: None,
        installed,
        license: license.into(),
        removable,
        disk: 0,
        requires: requires.iter().map(|r| r.to_string()).collect(),
        leftovers: Vec::new(),
        freed: 0,
    }
}

#[test]
fn parses_disk_requires_leftovers_and_freed() {
    let raw = json!([{
        "id": "a", "name": "A", "installed": true, "removable": true,
        "disk": 1234.6, "requires": ["b"], "usedBy": ["x"], "freed": 40,
        "leftovers": ["C:\\data\\a.bin", "C:\\data\\b.bin"]
    }]);
    let a = &parse_modules(&raw).unwrap()[0];
    assert_eq!(a.disk, 1235);
    assert_eq!(a.requires, ["b"]);
    assert_eq!(a.freed, 40);
    assert_eq!(a.leftovers, ["C:\\data\\a.bin", "C:\\data\\b.bin"]);
}

#[test]
fn chosen_parts_an_update_dropped_are_found() {
    let list = [part("xtts", false, false, &[], "Lic"), part("ocr", true, true, &[], ""), part("lama", false, false, &[], "")];
    let chosen = ["xtts".to_string(), "ocr".to_string(), "gone-from-list".to_string()];
    assert_eq!(gone_parts(Some(&chosen), &list), ["xtts"], "installed and unlisted parts are not asked again");
    assert!(gone_parts(None, &list).is_empty(), "never asked: nothing to restore");
    assert!(gone_parts(Some(&[]), &list).is_empty(), "answered basic only");
}

#[test]
fn install_takes_the_missing_required_parts_first() {
    let list = [part("c", false, false, &["b"], "Lic C"), part("b", false, false, &["a"], ""), part("a", true, true, &[], ""), part("z", false, false, &[], "")];
    let ids = |id: &str| with_required(id, &list).iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids("c"), ["b", "c"], "a is installed: not downloaded again");
    assert_eq!(ids("z"), ["z"]);
    assert!(with_required("c", &list).iter().any(|m| !m.license.is_empty()), "its licence counts");
    assert!(with_required("nope", &list).is_empty());
    let cyc = [part("p", false, false, &["q"], ""), part("q", false, false, &["p"], "")];
    assert_eq!(with_required("p", &cyc).len(), 2, "a loop does not hang");
}

#[test]
fn leftovers_box_is_hidden_when_empty_and_lists_each_path_once() {
    let mut list = vec![part("a", true, true, &[], ""), part("b", false, false, &[], "")];
    assert!(leftover_paths(&list).is_empty(), "empty: no box");
    list[0].leftovers = vec!["C:\\x\\1".into(), "C:\\x\\2".into()];
    list[1].leftovers = vec!["C:\\x\\2".into()];
    assert_eq!(leftover_paths(&list), ["C:\\x\\1", "C:\\x\\2"]);
}

#[test]
fn follow_up_question_after_removal() {
    // removed "video" which needed "ffx" and "gpu"
    let req = vec!["ffx".to_string(), "gpu".to_string()];
    let list = [
        part("ffx", true, true, &[], ""),
        part("gpu", true, true, &[], ""),
        part("other", true, true, &["gpu"], ""),
    ];
    assert_eq!(unused_after(&req, &list), Some("ffx".into()), "gpu still has a user");
    let list = [part("ffx", true, false, &[], ""), part("gpu", false, true, &[], "")];
    assert_eq!(unused_after(&req, &list), None, "not removable, or not installed: no question");
    let list = [part("ffx", true, true, &[], ""), part("other", false, false, &["ffx"], "")];
    assert_eq!(unused_after(&req, &list), Some("ffx".into()), "a part that is not installed does not need it");
    assert_eq!(unused_after(&[], &list), None);
}

#[test]
fn freed_line_rule() {
    assert_eq!(freed_shown(Some(40), false), Some(40));
    assert_eq!(freed_shown(Some(0), false), None, "a download that freed nothing says nothing");
    assert_eq!(freed_shown(Some(0), true), Some(0), "a removal says it, even 0");
    assert_eq!(freed_shown(None, true), None);
}

#[test]
fn key_edit_replaces_the_mask() {
    assert_eq!(key_edit("********", "********abc"), "abc");
    assert_eq!(key_edit("********", "abc********"), "abc");
    assert_eq!(key_edit("********", "abc"), "abc");
    assert_eq!(key_edit("********", "*******"), "");
    assert_eq!(key_edit("********", ""), "");
    assert_eq!(key_edit("********", "********"), "********");
    assert_eq!(key_edit("********", "****a****"), "a");
    assert_eq!(key_edit("********", "***abc*****"), "abc");
    assert_eq!(key_edit("abc", "abcd"), "abcd");
    assert_eq!(key_edit("abc", ""), "");
}

#[test]
fn themes_and_hidden_lists_parse() {
    assert_eq!(parse_theme(&json!({ "values": { "vt-theme": "cinema" } })), "cinema");
    assert_eq!(parse_theme(&json!({ "values": { "vt-theme": "nonsense" } })), "auto");
    assert_eq!(parse_theme(&json!({})), "auto");
    assert_eq!(parse_hidden(r#"["library","result"]"#), vec!["library".to_string(), "result".to_string()]);
    assert_eq!(parse_hidden("not json"), Vec::<String>::new());
}

#[test]
fn a_provider_shows_its_own_key_never_the_previous_one() {
    let keys: Map<String, Value> = serde_json::from_str(r#"{"openai|":"sk-a","openai|http://x":"sk-b"}"#).unwrap();
    assert_eq!(key_for(&keys, "", "openai", ""), "sk-a");
    assert_eq!(key_for(&keys, "", "openai", "http://x"), "sk-b");
    assert_eq!(key_for(&keys, "", "deepseek", ""), "", "another provider starts with no key");
    assert_eq!(key_for(&keys, "", "", ""), "");
}

#[test]
fn the_account_in_use_owns_the_key_box() {
    let keys: Map<String, Value> = serde_json::from_str(r#"{"openai|":"sk-a","acct:ab12":"********"}"#).unwrap();
    assert_eq!(key_slot("ab12", "openai", ""), "acct:ab12");
    assert_eq!(key_slot("", "openai", "http://x"), "openai|http://x");
    assert_eq!(key_for(&keys, "ab12", "openai", ""), "********");
    assert_eq!(key_for(&keys, "zz", "openai", ""), "", "an account without a key never borrows the provider's");
    assert_eq!(key_for(&keys, "ab12", "", ""), "", "no provider, no key");
    assert_eq!(key_put_body("acct:ab12", ""), json!({ "keys": { "acct:ab12": "" } }));
    assert_eq!(key_put_body("acct:ab12", "********"), json!({ "keys": { "acct:ab12": "********" } }));
}

#[test]
fn accounts_parse_and_switch_like_the_web() {
    let list = parse_accounts(r#"[{"id":"a1","name":"Work","refine":"openai","rurl":"","rmodel":"gpt"},{"name":"no id"},{"id":""},5,{"id":"b2","refine":"ollama"}]"#);
    assert_eq!(list.len(), 2);
    assert!(parse_accounts("not json").is_empty());
    let keys = json!({"openai|": "••••"}).as_object().cloned().unwrap();
    let none = Map::new();
    let in_use = json!({"racct": "a1"}).as_object().cloned().unwrap();
    assert!(typed_key_without_account(&none, &keys, "openai", ""), "a typed key with no account: re-read after the switch");
    assert!(!typed_key_without_account(&in_use, &keys, "openai", ""), "an account already in use: nothing to adopt");
    assert!(!typed_key_without_account(&none, &keys, "ollama", ""), "no key for that provider");
    assert!(!typed_key_without_account(&none, &keys, "", ""), "no AI");
    assert!(parse_accounts("").is_empty());
    assert!(parse_accounts(r#"{"id":"a1"}"#).is_empty());

    assert_eq!(account_fields(find_account(&list, "a1")), ("a1".into(), "openai".into(), "".into(), "gpt".into()));
    assert_eq!(account_fields(find_account(&list, "missing")), Default::default(), "none: no AI");
    assert_eq!(account_fields(find_account(&list, "b2")).3, "", "a missing field reads as empty");

    // the switch body: the account's fields and racct, unknown keys kept, no key
    let mut raw: Map<String, Value> = serde_json::from_str(r#"{"imp":"x","rkey":"s"}"#).unwrap();
    let (racct, refine, rurl, rmodel) = account_fields(find_account(&list, "a1"));
    raw.insert("racct".into(), json!(racct));
    let body = settings_body(&raw, true, &refine, &rmodel, &rurl, "", "", "");
    assert_eq!(body["racct"], json!("a1"));
    assert_eq!(body["refine"], json!("openai"));
    assert_eq!(body["rmodel"], json!("gpt"));
    assert_eq!(body["imp"], json!("x"));
    assert!(body.get("rkey").is_none());
    assert_eq!(racct_of(&raw), "a1");
    assert_eq!(racct_of(&Map::new()), "");
}

#[test]
fn old_settings_adopt_their_one_matching_account() {
    let list = parse_accounts(r#"[{"id":"a1","refine":"openai","rurl":"","rmodel":""},{"id":"b2","refine":"ollama","rurl":"http://h","rmodel":"q"}]"#);
    let s = |t: &str| serde_json::from_str::<Map<String, Value>>(t).unwrap();
    assert_eq!(adopt_account(&s(r#"{"refine":"ollama","rurl":"http://h","rmodel":"q"}"#), &list), Some("b2".into()));
    assert_eq!(adopt_account(&s(r#"{"refine":"openai"}"#), &list), Some("a1".into()));
    assert_eq!(adopt_account(&s(r#"{"refine":"openai","racct":""}"#), &list), None, "already chose");
    assert_eq!(adopt_account(&s(r#"{"refine":""}"#), &list), None, "no AI");
    assert_eq!(adopt_account(&s(r#"{"refine":"openai","rmodel":"x"}"#), &list), None, "no match");
    let two = parse_accounts(r#"[{"id":"a","refine":"openai"},{"id":"b","refine":"openai"}]"#);
    assert_eq!(adopt_account(&s(r#"{"refine":"openai"}"#), &two), None, "two matches: not guessed");
}

#[test]
fn a_new_provider_or_address_drops_the_accounts_key() {
    let mut list = parse_accounts(r#"[{"id":"a1","name":"","refine":"openai","rurl":"","rmodel":""}]"#);
    assert_eq!(edit_account(&mut list, "a1", &[("name", "Work".into())]), Some(false), "a name keeps the key");
    assert_eq!(list[0]["name"], json!("Work"));
    assert_eq!(edit_account(&mut list, "a1", &[("rmodel", "gpt".into())]), Some(false));
    assert_eq!(edit_account(&mut list, "a1", &[("rmodel", "gpt".into())]), None, "same value: nothing to save");
    assert_eq!(edit_account(&mut list, "a1", &[("rurl", "https://x".into())]), Some(true));
    assert_eq!(edit_account(&mut list, "a1", &[("refine", "openai".into()), ("rurl", "".into()), ("rmodel", "".into())]), Some(true));
    assert_eq!(list[0]["rmodel"], json!(""));
    assert_eq!(edit_account(&mut list, "a1", &[("refine", "groq".into()), ("rurl", "".into()), ("rmodel", "".into())]), Some(true));
    assert_eq!(list[0]["refine"], json!("groq"));
    assert_eq!(edit_account(&mut list, "zz", &[("name", "x".into())]), None, "unknown account");
}

#[test]
fn new_ids_are_eight_hex_and_unique() {
    let list = parse_accounts(r#"[{"id":"0000000a"}]"#);
    assert_eq!(new_account_id(&list, 0x0a), "0000000b");
    assert_eq!(new_account_id(&list, 0x1_0000_00ff), "000000ff");
    assert_eq!(new_account_id(&[], u32::MAX as u128).len(), 8);
}

#[test]
fn test_answers_map_to_the_webs_codes() {
    let c = |v: Value| tested_code(&v);
    assert_eq!(c(json!({ "result": "ok", "status": 0 })), ("ACC_RESULT_OK", String::new()));
    assert_eq!(c(json!({ "result": "wrong_key", "status": 401 })).0, "ACC_RESULT_WRONG_KEY");
    assert_eq!(c(json!({ "result": "no_quota", "status": 429 })).0, "ACC_RESULT_NO_QUOTA");
    assert_eq!(c(json!({ "result": "unreachable" })).0, "ACC_RESULT_UNREACHABLE");
    assert_eq!(c(json!({ "result": "address" })).0, "AI_ADDRESS_MUST_HTTPS_COMPUTER");
    assert_eq!(c(json!({ "result": "missing" })).0, "ACC_RESULT_MISSING");
    assert_eq!(c(json!({ "result": "failed", "status": 500 })), ("ACC_RESULT_FAILED", " (HTTP 500)".into()));
    assert_eq!(c(json!({ "result": "failed", "status": 0 })), ("ACC_RESULT_FAILED", String::new()));
    assert_eq!(c(json!({})).0, "ACC_RESULT_FAILED");
}

#[test]
fn settings_body_keeps_unknown_keys_and_drops_the_key() {
    let raw: Map<String, Value> = serde_json::from_str(r#"{"rkey":"secret","imp":"","extra":7}"#).unwrap();
    let got = settings_body(&raw, false, "ollama", "qwen", "http://a", "x", "{name}", "a=b");
    assert_eq!(got["rkey"], Value::Null);
    assert!(got.get("rkey").is_none());
    assert_eq!(got["extra"], json!(7));
    assert_eq!(got["accents"], json!(false));
    assert_eq!(got["gloss"], json!("a=b"));
}

#[test]
fn a_refusal_sentence_survives_the_reload_after_it() {
    assert_eq!(error_after_load(Some("changed elsewhere".into()), true).as_deref(), Some("changed elsewhere"));
    assert_eq!(error_after_load(Some("old".into()), false), None, "an ordinary read clears an old message");
    assert_eq!(error_after_load(None, true), None);
}

#[test]
fn portal_body_falls_back_to_server_defaults() {
    let body = portal_body_v(true, "abc", r"C:\a.pfx", "pw", "", "7", "0", "base", "s1");
    assert_eq!(body["seen"], json!("s1"), "the stamp read goes back: settings changed elsewhere are refused");
    assert_eq!(body["settings"]["port"], json!(8443));
    assert_eq!(body["settings"]["maxUploadMb"], json!(500));
    assert_eq!(body["settings"]["jobsPerDay"], json!(7));
    assert_eq!(body["settings"]["keepHours"], json!(24)); // like the web: 0 falls back to the default
    assert_eq!(body["certPassword"], json!("pw"));
    assert_eq!(portal_body_v(false, "8443", "", "", "", "", "", "small", "")["certPassword"], Value::Null);
}

#[test]
fn sizes_and_dates_read_like_the_web() {
    assert_eq!(mb(2_500_000_000.0), "2.5 GB");
    assert_eq!(mb(50_000.0), "0.1 MB");
    assert_eq!(mb(12_345_678.0), "12.3 MB");
    assert_eq!(ceil_mb(1), "1 MB");
    assert_eq!(ceil_mb(1_048_577), "2 MB");
    assert_eq!(fmt_date("2026-12-20T17:00:00+00:00"), "20/12/2026");
    assert_eq!(fmt_date("late"), "late");
    assert_eq!(num_text(&json!(8443.0)), "8443");
    assert_eq!(num_text(&json!("ab")), "ab");
    assert_eq!(num_text(&Value::Null), "");
}

#[test]
fn import_notes_split_into_one_or_many_parts() {
    let notes = json!([
        [{ "code": "COPIED_VOICE_MODEL_FILES", "args": ["3"], "text": "Đã chép 3 file giọng/model" }, { "code": "KEEPING_FILES_ALREADY_MACHINE", "args": ["2"], "text": "" }],
        { "code": "", "text": "Plain sentence" }
    ]);
    let out = split_notes(&notes);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].len(), 2);
    assert_eq!(out[1].len(), 1);
    assert_eq!(out[1][0]["text"], "Plain sentence");
    assert_eq!(split_notes(&json!(null)), Vec::<Vec<Value>>::new());
}

#[test]
fn aux_jobs_lock_while_live() {
    let mut a = AuxJob::new(AuxKind::Lib);
    assert!(a.busy && !a.live());
    a.busy = false;
    a.status = "running".into();
    assert!(a.live());
    a.done = true;
    assert!(!a.live());
}
