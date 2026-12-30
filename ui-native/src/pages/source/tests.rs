use super::*;
use std::collections::HashSet;

#[test]
fn clip_range_matches_web_segments() {
    assert_eq!(clip_range("", "", false), "");
    assert_eq!(clip_range("0:10", "1:30", false), "0:10-1:30");
    assert_eq!(clip_range("", "30", false), "-30");
    assert_eq!(clip_range("", "", true), "0-30");
    assert_eq!(clip_range("1:05", "", true), "65-95");
    assert_eq!(clip_range("1:05", "1:20", true), "65-80");
    assert_eq!(clip_range("1:05", "2:30", true), "65-95");
}

#[test]
fn split_and_merge_rows_preserve_content() {
    let mut rows = vec![ReviewRow {
        start: "0.00".into(),
        end: "4.00".into(),
        source: "Hello world from here".into(),
        text: "Xin chao the gioi".into(),
        inputs: None,
    }];
    split_row(&mut rows, 0);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].start, "0.00");
    assert_eq!(rows[0].end, "2.00");
    assert_eq!(rows[1].start, "2.00");
    assert_eq!(rows[1].end, "4.00");

    merge_rows(&mut rows, 0);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].start, "0.00");
    assert_eq!(rows[0].end, "4.00");
    assert_eq!(rows[0].text, "Xin chao the gioi");
}

#[test]
fn wav_seconds_reads_byte_rate() {
    let mut buf = vec![0u8; 44 + 32_000];
    buf[28..32].copy_from_slice(&16_000u32.to_le_bytes());
    assert!((wav_seconds(&buf).unwrap() - 2.0).abs() < 1e-6);
    assert_eq!(wav_seconds(&[0u8; 10]), None);
}

#[test]
fn job_fields_and_url_body_match_video_api() {
    let mut v = VideoSettings::default();
    v.tgt = "en".into();
    v.src = "ja".into();
    v.dub = true;
    v.ocr = true;
    v.ocr_mode = "box".into();
    v.ocr_region = "0,0.667,1,0.333".into();
    v.vertical = "blur".into();
    v.logo_pos = "tr".into();
    v.logo_opacity = 80;
    v.tts = "piper".into();
    v.voice = "vi_VN-vais1000-medium".into();
    v.voice_profile = "myvoice".into();
    v.speakers = 2;
    v.speaker_voices = vec!["sapi".into(), "piper:v1".into()];
    v.formats = vec!["srt".into(), "ass".into()];
    v.review = true;
    v.denoise = true;
    v.bilingual = true;
    v.fit = true;
    v.voice_fx = r#"{"params":{"semitones":4}}"#.into();

    let style = SubStyle {
        size: "24".into(),
        color: "#ffd23f".into(),
        pos: "top".into(),
        box_on: true,
        box_color: "#112233".into(),
        opacity: 75,
        extra: Map::new(),
    };
    let mut common = CommonSettings::default();
    common.refine = "openai".into();
    common.rmodel = "gpt-4o-mini".into();
    common.rkey = "k".into();
    common.gloss = "A => B".into();

    let map = build_job_fields(&v, &style, &common, r"D:\Out", "tap-01", "Be natural", "0-30");
    assert_eq!(map["tgt"], "en");
    assert_eq!(map["src"], "ja");
    assert_eq!(map["tts"], "xtts");
    assert_eq!(map["voice"], "myvoice");
    assert_eq!(map["formats"], "srt,ass");
    assert_eq!(map["speaker_voices"], "1=sapi,2=piper:v1");

    v.tts = "vieneu".into();
    v.speaker_voices = vec!["vieneu:An".into(), "xtts:Binh".into()];
    let map = build_job_fields(&v, &style, &common, r"D:\Out", "tap-01", "Be natural", "0-30");
    assert_eq!(map["tts"], "vieneu"); // a trained voice keeps a cloning engine
    assert_eq!(map["speaker_voices"], "1=vieneu:An,2=xtts:Binh");
    assert!(is_clone_engine("xtts") && !is_clone_engine("piper"));
    assert!(is_clone_engine("vieneu-rust"));
    v.tts = "vieneu-rust".into();
    assert_eq!(build_job_fields(&v, &style, &common, r"D:\Out", "tap-01", "Be natural", "0-30")["tts"], "vieneu-rust", "a trained voice keeps the Rust engine");
    // the Rust engine is a valid stored engine and comes back from JSON
    assert_eq!(VideoSettings::from_json(&json!({"tts": "vieneu-rust"})).tts, "vieneu-rust");
    assert_eq!(default_clone_engine("vi", true), "vieneu");
    assert_eq!(default_clone_engine("vi", false), "xtts");
    assert_eq!(default_clone_engine("en", true), "xtts");
    assert_eq!(map["sub_size"], 24);
    assert_eq!((map["asr_engine"].clone(), map["asr_model"].clone()), (json!("local"), json!("")));
    v.asr_model = " whisper-large-v3 ".into();
    assert_eq!(build_job_fields(&v, &style, &common, "", "", "", "")["asr_model"], "", "the model goes only with the API engine");
    v.asr_engine = "api".into();
    assert_eq!(build_job_fields(&v, &style, &common, "", "", "", "")["asr_model"], "whisper-large-v3");
    let back = VideoSettings::from_json(&v.to_json());
    assert_eq!((back.asr_engine.as_str(), back.asr_model.as_str()), ("api", " whisper-large-v3 "));
    assert_eq!(VideoSettings::from_json(&json!({"asr_engine": "cloud"})).asr_engine, "local");
    assert_eq!(map["translate_engine"], "local");
    v.translate_engine = "ai".into();
    assert_eq!(build_job_fields(&v, &style, &common, "", "", "", "")["translate_engine"], "ai");
    assert_eq!(map["sub_color"], "#ffd23f");
    assert_eq!(map["sub_top"], true);
    assert_eq!(map["sub_bg"], "#112233");
    assert_eq!(map["sub_bg_opacity"], 0.75);
    assert_eq!(map["logo_pos"], "tr");
    assert_eq!(map["logo_opacity"], 0.8);
    assert_eq!(map["ocr_region"], "0,0.667,1,0.333");
    assert_eq!(map["vertical"], "blur");
    assert_eq!(map["export_dir"], r"D:\Out");
    assert_eq!(map["export_name"], "tap-01");
    assert_eq!(map["clip"], "0-30");
    assert_eq!(map["agents"], r#"["Be natural"]"#);

    let url_body = build_url_body(map, "https://example.com/v.mp4");
    assert_eq!(url_body["url"], "https://example.com/v.mp4");
    assert_eq!(url_body["src"], "ja");
}

#[test]
fn presets_roundtrip_matches_web_format() {
    let mut map = BTreeMap::new();
    let mut v = VideoSettings::default();
    v.vertical = "crop".into();
    v.speakers = 3;
    let style = SubStyle { size: "20".into(), color: "#00e5ff".into(), pos: "top".into(), box_on: true, box_color: "#000000".into(), opacity: 50, extra: Map::new() };
    map.insert("shorts".into(), PresetEntry { v: v.clone(), style: style.clone() });
    let json_str = serialize_presets(&map);
    let back = parse_presets(&json_str);
    assert_eq!(back["shorts"].v, v);
    assert_eq!(back["shorts"].style, style);
}

/// The 2.1 `.ass` style fields the web editor stores on `vt-style` survive a save from this window and reach a job.
#[test]
fn sub_style_keeps_web_ass_fields_on_roundtrip_and_job() {
    let stored = json!({
        "font": "Be Vietnam Pro", "size": "24", "color": "#ffffff", "align": 8, "marginV": "12",
        "bold": true, "italic": false, "outline": "3", "outlineColor": "#ff0000", "shadow": "2",
        "spacing": "1", "box": false, "boxColor": "#000000", "opacity": "60", "effect": "highlight", "hiColor": "#00ff00"
    });
    let mut s = SubStyle::from_json(&stored);
    s.color = "#112233".into();
    let back = s.to_json();
    for k in ["font", "align", "marginV", "bold", "italic", "outline", "outlineColor", "shadow", "spacing", "effect", "hiColor"] {
        assert_eq!(back[k], stored[k], "kept {k}");
    }
    assert_eq!(back["color"], "#112233");
    let map = build_job_fields(&VideoSettings::default(), &s, &CommonSettings::default(), "", "", "", "");
    assert_eq!(map["sub_font"], "Be Vietnam Pro");
    assert_eq!(map["sub_align"], 8);
    assert_eq!(map["sub_top"], true);
    assert_eq!(map["sub_margin_v"], 12);
    assert_eq!(map["sub_bold"], true);
    assert_eq!(map["sub_outline"], 3);
    assert_eq!(map["sub_outline_color"], "#ff0000");
    assert_eq!(map["sub_shadow"], 2);
    assert_eq!(map["sub_spacing"], 1);
    assert_eq!(map["sub_effect"], "highlight");
    assert_eq!(map["sub_highlight_color"], "#00ff00");
    // an old 2.0.1 shape with only `pos` lands on align 8/2 like migrateStyle
    let top = SubStyle::from_json(&json!({"pos": "top", "size": "20"}));
    assert_eq!(build_job_fields(&VideoSettings::default(), &top, &CommonSettings::default(), "", "", "", "")["sub_align"], 8);
    let bottom = SubStyle::from_json(&json!({"size": "20"}));
    assert_eq!(build_job_fields(&VideoSettings::default(), &bottom, &CommonSettings::default(), "", "", "", "")["sub_align"], 2);
}

/// Saving `vt-video` or a preset from this window keeps what the web stored and this window does not know.
#[test]
fn stored_settings_keep_unknown_keys_and_web_engines() {
    let stored = json!({"tts": "api", "translate_engine": "ai", "future_key": {"a": 1}, "model": "medium"});
    let v = VideoSettings::from_json(&stored);
    assert_eq!((v.tts.as_str(), v.translate_engine.as_str()), ("api", "ai"));
    let back = v.to_json();
    assert_eq!(back["future_key"], json!({"a": 1}));
    assert_eq!((back["tts"].clone(), back["translate_engine"].clone(), back["model"].clone()), (json!("api"), json!("ai"), json!("medium")));
    assert_eq!(VideoSettings::from_json(&json!({"translate_engine": "cloud"})).translate_engine, "local");
}

#[test]
fn ai_engines_need_a_provider_and_a_source_language() {
    let mut v = VideoSettings::default();
    assert_eq!(ai_check(&v, ""), None);
    v.translate_engine = "ai".into();
    assert_eq!(ai_check(&v, ""), Some((2, "AI_ENGINE_NEEDS_PROVIDER")));
    assert_eq!(ai_check(&v, "openai"), None);
    v.translate_engine = "local".into();
    v.tts = "api".into();
    assert_eq!(ai_check(&v, ""), None, "the AI voice counts only with dubbing");
    v.dub = true;
    assert_eq!(ai_check(&v, ""), Some((3, "AI_ENGINE_NEEDS_PROVIDER")));
    v.asr_engine = "api".into();
    assert_eq!(ai_check(&v, ""), Some((2, "AI_ENGINE_NEEDS_PROVIDER")));
    assert_eq!(ai_check(&v, "openai"), Some((2, "AI_STT_NEEDS_SOURCE_LANGUAGE")));
    v.src = "en".into();
    assert_eq!(ai_check(&v, "openai"), None);
}

#[test]
fn the_export_folder_is_written_over_a_fresh_copy() {
    let old: Map<String, Value> = serde_json::from_str(r#"{"refine":"old","exp":"a"}"#).unwrap();
    let got = with_export_dir(Some(r#"{"refine":"new","rkey":"k","gloss":"g"}"#), &old, r"D:\out");
    assert_eq!(Value::Object(got), json!({"refine": "new", "gloss": "g", "exp": r"D:\out"}));
    assert_eq!(with_export_dir(None, &old, "b")["refine"], "old");
}

#[test]
fn default_form_builds_the_same_request() {
    let map = build_job_fields(&VideoSettings::default(), &SubStyle::default(), &CommonSettings::default(), "", "", "", "");
    let want = json!({
        "tgt": "vi", "src": "", "model": "small", "ocr_mode": "erase", "ocr_region": "", "vertical": "", "logo_pos": "",
        "logo_opacity": 1.0, "sub": true, "dub": false, "ocr": false, "keep_bg": true, "expressive": true, "tts": "sapi",
        "voice": "", "formats": "srt", "bilingual": false, "denoise": false, "song": false, "translate_engine": "local", "asr_engine": "local", "asr_model": "", "review": false, "speakers": 1, "voice_fx": "",
        "speaker_voices": "", "sub_size": 0, "sub_color": "", "sub_top": false, "sub_bg": "", "sub_bg_opacity": 0.6,
        "fit_dub": false, "accents": true, "refine": "", "refine_model": "", "refine_url": "", "refine_key": "",
        "export_dir": "", "export_name": "", "glossary": "", "clip": "",
    });
    let mut want = want;
    for (k, v) in [
        ("sub_align", json!(2)), ("sub_font", json!("")), ("sub_margin_v", Value::Null), ("sub_bold", json!(false)),
        ("sub_italic", json!(false)), ("sub_outline", json!(2)), ("sub_outline_color", json!("")),
        ("sub_shadow", json!(1)), ("sub_spacing", json!(0)), ("sub_effect", json!("")), ("sub_highlight_color", json!("")),
    ] {
        want.as_object_mut().unwrap().insert(k.into(), v);
    }
    assert_eq!(Value::Object(map.clone()), want);
    let url_body = build_url_body(map, " https://e.com/v ");
    assert_eq!(url_body["url"], "https://e.com/v");
    assert_eq!(url_body["src"], Value::Null);
    assert_eq!(url_body["voice"], Value::Null);
}

/// stands in for `tx_with`: the code, then its arguments
fn fake(code: &str, args: &[&str]) -> String {
    if args.is_empty() { code.to_string() } else { format!("{code}({})", args.join("|")) }
}

#[test]
fn estimate_line_rules() {
    let one = [PathBuf::from("a.mp4")];
    let two = [PathBuf::from("a.mp4"), PathBuf::from("b.mp4")];
    assert_eq!(estimate_target(SrcMode::File, &one, "", " ", ""), Some(PathBuf::from("a.mp4")));
    assert_eq!(estimate_target(SrcMode::File, &two, "", "", ""), None);
    assert_eq!(estimate_target(SrcMode::File, &one, "", "1:00", ""), None);
    assert_eq!(estimate_target(SrcMode::Local, &[], " D:\\v.mp4 ", "", ""), Some(PathBuf::from("D:\\v.mp4")));
    assert_eq!(estimate_target(SrcMode::Local, &[], " ", "", ""), None);
    assert_eq!(estimate_target(SrcMode::Local, &[], "x", "", "2:30"), None);
    assert_eq!(estimate_target(SrcMode::Link, &one, "x", "", ""), None);
    assert_eq!(estimate_minutes(10.0), 1);
    assert_eq!(estimate_minutes(90.0), 2);
    assert_eq!(estimate_minutes(89.0), 1);
    assert_eq!(estimate_minutes(600.0), 10);
    let mut m = Map::new();
    m.insert("model".into(), json!("small"));
    m.insert("dub".into(), json!(true));
    m.insert("tts".into(), json!("sapi"));
    m.insert("ocr".into(), json!(false));
    assert_eq!(estimate_path(&m, 12.5), "/api/estimate?minutes=12.5&model=small&dub=true&tts=sapi&ocr=false");
    m.insert("dub".into(), json!(false));
    assert_eq!(estimate_path(&m, 2.0), "/api/estimate?minutes=2&model=small&dub=false&tts=&ocr=false");
}

#[test]
fn sheet_summaries_follow_the_values() {
    let t: Words = &fake;
    assert_eq!(sum_clip(" ", "", t), "SHEET_WHOLE_VIDEO");
    assert_eq!(sum_clip("", "2:30", t), "SHEET_CLIP(0:00|2:30)");
    assert_eq!(sum_clip("1:00", "", t), "SHEET_CLIP(1:00|SHEET_TO_END)");

    let two = [PathBuf::from("C:\\a\\phim m\u{1ed9}t.mp4"), PathBuf::from("b.mp4")];
    assert_eq!(sum_source(SrcMode::File, &[], "", "", t), "SHEET_NO_FILE_YET");
    assert_eq!(sum_source(SrcMode::File, &two[..1], "", "", t), "phim m\u{1ed9}t.mp4");
    assert_eq!(sum_source(SrcMode::File, &two, "", "", t), "SHEET_N_FILES(2)");
    assert_eq!(sum_source(SrcMode::Link, &two, " ", "", t), "SHEET_NO_LINK_YET");
    assert_eq!(sum_source(SrcMode::Link, &[], " https://x ", "", t), "https://x");
    assert_eq!(sum_source(SrcMode::Local, &[], "", "", t), "SHEET_NO_PATH_YET");
    assert_eq!(sum_source(SrcMode::Local, &[], "", r" D:\v.mp4 ", t), r"D:\v.mp4");

    let mut v = VideoSettings::default();
    assert_eq!(sum_lang("AUTO", "VI", &v, t), "SHEET_LANG_SUM(AUTO|VI|small)");
    assert_eq!(sum_features(&v, t), "TRANSLATE_TEXT_SRT, BURN_TEXT_ONTO_VIDEO");
    assert_eq!(sum_output(&v, "", t), "KEEP_THE_ORIGINAL_FRAME");
    assert_eq!(sum_subs(&v, t), ".srt, SHEET_REVIEW_OFF");

    v.denoise = true;
    v.song = true;
    v.text = false;
    v.sub = false;
    v.vertical = "crop".into();
    v.logo_pos = "br".into();
    v.formats = vec!["srt".into(), "ass".into()];
    v.bilingual = true;
    v.review = true;
    assert_eq!(sum_lang("AUTO", "VI", &v, t), "SHEET_LANG_SUM(AUTO|VI|small), SHEET_DENOISE, SHEET_SONG");
    assert_eq!(sum_features(&v, t), "CHOOSE_AT_LEAST_ONE_FEATURE");
    assert_eq!(sum_output(&v, " t\u{1ead}p {name} ", t), "VERTICAL_9_16_CROP_CENTER, Logo: BOTTOM_RIGHT_CORNER, t\u{1ead}p {name}");
    assert_eq!(sum_subs(&v, t), ".srt, .ass, SHEET_BILINGUAL, SHEET_REVIEW_ON");
    v.formats.clear();
    assert_eq!(sum_subs(&v, t), "SHEET_BILINGUAL, SHEET_REVIEW_ON");
}

#[test]
fn cut_text_splits_vietnamese_on_char_boundaries() {
    const HELLO: &str = "Xin ch\u{e0}o th\u{1ebf} gi\u{1edb}i";
    let (a, b) = cut_text(HELLO, 0.5);
    assert_eq!(format!("{a} {b}"), HELLO);
    let (a, b) = cut_text("\u{1ed7}\u{1ed7}\u{1ed7}\u{1ed7}", 0.5); // no space: cut between characters, never inside one
    assert_eq!((a.as_str(), b.as_str()), ("\u{1ed7}\u{1ed7}", "\u{1ed7}\u{1ed7}"));
}

#[test]
fn language_codes_are_unique_and_valid() {
    let mut seen = HashSet::new();
    for &(code, _) in LANGS {
        assert!((2..=3).contains(&code.len()), "code length: {code}");
        assert!(code.bytes().all(|b| b.is_ascii_lowercase()), "code chars: {code}");
        assert!(seen.insert(code), "duplicate code: {code}");
    }
}
