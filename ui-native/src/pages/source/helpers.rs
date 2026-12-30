//! Pure helpers: parsing, formatting, estimates, job fields, summaries.
use super::*;

pub(super) fn parse_u32_val(v: Option<&Value>) -> Option<u32> {
    let v = v?;
    v.as_u64()
        .map(|n| n as u32)
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u32>().ok()))
}

pub(super) fn format_number(n: f64) -> String {
    if !n.is_finite() {
        return "0".into();
    }
    if (n - n.round()).abs() < 1e-9 {
        format!("{}", n.round() as i64)
    } else {
        let s = format!("{n:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Exact port of `toSec` in `frontend/src/lib/segments.js`.
pub(super) fn to_sec(t: &str) -> f64 {
    t.trim()
        .split(':')
        .fold(0.0, |sum, part| sum * 60.0 + part.trim().parse::<f64>().unwrap_or(0.0))
}

/// The one whole local file the run-time estimate is about (`f0` in `VideoPage.jsx`, plus the typed path); none when a link, several files or a clip range is set.
pub(super) fn estimate_target(mode: SrcMode, files: &[PathBuf], local: &str, from: &str, to: &str) -> Option<PathBuf> {
    if !from.trim().is_empty() || !to.trim().is_empty() {
        return None;
    }
    match mode {
        SrcMode::File if files.len() == 1 => Some(files[0].clone()),
        SrcMode::Local if !local.trim().is_empty() => Some(PathBuf::from(local.trim())),
        _ => None,
    }
}

/// `GET /api/estimate?...` from the same fields the job sends (model, dub, tts only when dubbing, ocr).
pub(super) fn estimate_path(fields: &Map<String, Value>, minutes: f64) -> String {
    let dub = fields.get("dub").and_then(Value::as_bool).unwrap_or(false);
    let ocr = fields.get("ocr").and_then(Value::as_bool).unwrap_or(false);
    let model = fields.get("model").and_then(Value::as_str).unwrap_or("small");
    let tts = if dub { fields.get("tts").and_then(Value::as_str).unwrap_or("") } else { "" };
    format!("/api/estimate?minutes={minutes}&model={}&dub={dub}&tts={}&ocr={ocr}", encode(model), encode(tts))
}

/// Minutes shown in `ESTIMATE_ABOUT`: rounded like the web (`Math.round`), at least 1.
pub(super) fn estimate_minutes(seconds: f64) -> u64 {
    ((seconds / 60.0).round() as u64).max(1)
}

/// Exact port of `clipRange` in `frontend/src/lib/segments.js`.
pub(super) fn clip_range(from: &str, to: &str, trial: bool) -> String {
    let f = from.trim();
    let t = to.trim();
    if !trial {
        return if !f.is_empty() || !t.is_empty() { format!("{f}-{t}") } else { String::new() };
    }
    let start = to_sec(f);
    let end = if !t.is_empty() { (start + 30.0).min(to_sec(t)) } else { start + 30.0 };
    format!("{}-{}", format_number(start), format_number(end))
}

/// Splits text near `fraction`, preferring whitespace boundary (or character boundary for CJK),
/// matching `cut` in `frontend/src/lib/segments.js`.
pub(super) fn cut_text(text: &str, fraction: f64) -> (String, String) {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    if chars.is_empty() {
        return (String::new(), String::new());
    }
    let target_char = ((chars.len() as f64) * fraction.clamp(0.0, 1.0)).round() as usize;
    let target_byte = chars.get(target_char).map(|(i, _)| *i).unwrap_or(text.len());

    let mut spaces = Vec::new();
    let mut in_space = false;
    for &(byte_idx, ch) in &chars {
        if ch.is_whitespace() {
            if !in_space {
                spaces.push(byte_idx);
                in_space = true;
            }
        } else {
            in_space = false;
        }
    }
    let split_at = if let Some(&best) = spaces.iter().min_by_key(|&&pos| pos.abs_diff(target_byte)) {
        best
    } else {
        target_byte
    };
    (text[..split_at].trim().to_string(), text[split_at..].trim().to_string())
}

/// Exact port of `splitRow` in `frontend/src/lib/segments.js`.
pub(super) fn split_row(rows: &mut Vec<ReviewRow>, idx: usize) {
    if idx >= rows.len() {
        return;
    }
    let start: f64 = rows[idx].start.trim().parse().unwrap_or(0.0);
    let end: f64 = rows[idx].end.trim().parse().unwrap_or(0.0);
    if !(end - start >= 0.4) {
        return;
    }
    let mid = (start + end) / 2.0;
    let frac = (mid - start) / (end - start);
    let (text_a, text_b) = cut_text(&rows[idx].text, frac);
    let (src_a, src_b) = cut_text(&rows[idx].source, frac);
    let orig_start = rows[idx].start.clone();
    let orig_end = rows[idx].end.clone();
    let mid_s = format!("{mid:.2}");
    rows[idx] = ReviewRow { start: orig_start, end: mid_s.clone(), source: src_a, text: text_a, inputs: None };
    rows.insert(idx + 1, ReviewRow { start: mid_s, end: orig_end, source: src_b, text: text_b, inputs: None });
    for row in rows.iter_mut().skip(idx) {
        row.inputs = None;
    }
}

/// Exact port of `mergeRows` in `frontend/src/lib/segments.js`.
pub(super) fn merge_rows(rows: &mut Vec<ReviewRow>, idx: usize) {
    if idx + 1 >= rows.len() {
        return;
    }
    let next = rows.remove(idx + 1);
    let join = |a: &str, b: &str| match (a.trim().is_empty(), b.trim().is_empty()) {
        (true, true) => String::new(),
        (false, true) => a.to_string(),
        (true, false) => b.to_string(),
        (false, false) => format!("{a} {b}"),
    };
    let cur = &mut rows[idx];
    cur.end = next.end;
    cur.source = join(&cur.source, &next.source);
    cur.text = join(&cur.text, &next.text);
    for row in rows.iter_mut().skip(idx) {
        row.inputs = None;
    }
}

/// Exact port of `wavSeconds` in `frontend/src/lib/segments.js`.
pub(super) fn wav_seconds(bytes: &[u8]) -> Option<f64> {
    if bytes.len() < 44 {
        return None;
    }
    let byte_rate = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);
    if byte_rate == 0 {
        return None;
    }
    Some((bytes.len().saturating_sub(44)) as f64 / byte_rate as f64)
}

pub(super) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

/// Exact port of `namePreview` in `frontend/src/lib/names.js`.
pub(crate) fn name_preview(pattern: &str) -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = sod / 3600;
    let min = (sod % 3600) / 60;
    let sec = sod % 60;
    let date = format!("{year:04}{month:02}{day:02}");
    let time = format!("{hour:02}{min:02}{sec:02}");
    let base = if pattern.is_empty() { "{name}.{lang}" } else { pattern };
    format!(
        "{}.srt",
        base.replace("{name}", "phim")
            .replace("{lang}", "vi")
            .replace("{type}", "srt")
            .replace("{date}", &date)
            .replace("{time}", &time)
            .replace("{job}", "a1b2c3d4e5f6")
    )
}

pub(super) fn parse_hex_color(hex: &str) -> Option<u32> {
    let h = hex.trim().strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

pub(super) fn parse_region(s: &str) -> Option<[f32; 4]> {
    let parts: Vec<f32> = s.split(',').filter_map(|p| p.trim().parse::<f32>().ok()).collect();
    if parts.len() == 4 && parts.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0) {
        Some([parts[0], parts[1], parts[2], parts[3]])
    } else {
        None
    }
}

pub(super) fn detect_logo_image(bytes: Vec<u8>) -> Option<Arc<Image>> {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
    }
    if bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes)));
    }
    None
}

pub(crate) fn lang_label(code: &str, cx: &App) -> SharedString {
    if code.is_empty() {
        return AUTO.1.show(cx);
    }
    LANGS.iter().find(|(c, _)| *c == code).map(|(_, name)| name.show(cx)).unwrap_or_else(|| code.to_string().into())
}

/// `cleanSkills` from lib/skills.js: kept are well-formed entries only (one of the three roles, name and text
/// are strings, text not blank), at most 100; id becomes `u-` + its `[\w-]` characters without a leading `u-`,
/// name is cut to 60 and text to `SKILL_MAX` characters. Accepts a plain list or an object holding `mine`.
pub(crate) fn clean_skills(list: &Value) -> Vec<UserSkill> {
    let items: &[Value] = list.as_array().or_else(|| list["mine"].as_array()).map(Vec::as_slice).unwrap_or(&[]);
    items
        .iter()
        .filter_map(|x| {
            let role = x["role"].as_str()?;
            if !matches!(role, "subtitle" | "crawl" | "agent") {
                return None;
            }
            let name = x["name"].as_str()?.to_string();
            let text = x["text"].as_str()?;
            if text.trim().is_empty() {
                return None;
            }
            // `String(x.id || '')` on the web: a number counts, null/0/object does not
            let raw_id = match &x["id"] {
                Value::String(s) => s.clone(),
                Value::Number(n) if n.to_string() != "0" => n.to_string(),
                _ => String::new(),
            };
            let clean: String = raw_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
            let id = format!("u-{}", clean.strip_prefix("u-").unwrap_or(&clean));
            Some(UserSkill { id, role: role.to_string(), name: name.chars().take(60).collect(), text: text.chars().take(SKILL_MAX).collect() })
        })
        .take(100)
        .collect()
}

/// `Date.now().toString(36)` from the web page; `clean_skills` adds the `u-` prefix.
pub(crate) fn now_id() -> String {
    let mut n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    if n == 0 {
        return "0".into();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

pub(crate) fn parse_skills(raw: &str) -> SkillsData {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return SkillsData::default();
    };
    let def_subtitle = val["def"]["subtitle"].as_str().unwrap_or_default().to_string();
    let def_agent = val["def"]["agent"].as_str().unwrap_or_default().to_string();
    SkillsData { mine: clean_skills(&val["mine"]), def_subtitle, def_agent }
}

pub(super) fn resolve_skill_id<'a>(v: &'a VideoSettings, skills: &'a SkillsData) -> &'a str {
    match v.skill.as_deref() {
        Some(id) => id,
        None => skills.def_subtitle.as_str(),
    }
}

pub(crate) fn resolve_skill_text(v: &VideoSettings, skills: &SkillsData, cx: &App) -> String {
    let id = resolve_skill_id(v, skills);
    if id.is_empty() {
        return String::new();
    }
    if let Some(&(_, _, _, text_code)) = BUILTIN_SKILLS.iter().find(|&&(bid, _, _, _)| bid == id) {
        return tx(cx, text_code).to_string();
    }
    skills.mine.iter().find(|s| s.id == id).map(|s| s.text.clone()).unwrap_or_default()
}

pub(super) fn skill_label(id: &str, skills: &SkillsData, cx: &App) -> SharedString {
    if id.is_empty() {
        return tx(cx, "NO_SKILL");
    }
    if let Some(&(_, _, name_code, _)) = BUILTIN_SKILLS.iter().find(|&&(bid, _, _, _)| bid == id) {
        return tx(cx, name_code);
    }
    skills
        .mine
        .iter()
        .find(|s| s.id == id)
        .map(|s| SharedString::from(s.name.clone()))
        .unwrap_or_else(|| tx(cx, "NO_SKILL"))
}

pub(super) fn parse_changer_options(info: &Value) -> Vec<VoiceFxOption> {
    let mut out = Vec::new();
    if let Some(presets) = info["presets"].as_array() {
        for p in presets.iter().skip(1) {
            let Some(name) = p["name"].as_str() else { continue };
            let params = p.get("params").cloned().unwrap_or_else(|| json!({}));
            out.push(VoiceFxOption {
                value: json!({ "params": params }).to_string(),
                label: name.to_string(),
                ai_prefix: false,
            });
        }
    }
    if let Some(voices) = info["voices"].as_array() {
        for name in voices.iter().filter_map(Value::as_str) {
            out.push(VoiceFxOption {
                value: json!({ "ai": name, "params": {} }).to_string(),
                label: name.to_string(),
                ai_prefix: true,
            });
        }
    }
    out
}

pub(crate) fn parse_presets(raw: &str) -> BTreeMap<String, PresetEntry> {
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw) else {
        return BTreeMap::new();
    };
    obj.into_iter()
        .map(|(k, val)| {
            let v = VideoSettings::from_json(&val["v"]);
            let style = SubStyle::from_json(&val["style"]);
            (k, PresetEntry { v, style })
        })
        .collect()
}

pub(super) fn serialize_presets(presets: &BTreeMap<String, PresetEntry>) -> String {
    let mut obj = Map::new();
    for (k, p) in presets {
        obj.insert(k.clone(), json!({ "v": p.v.to_json(), "style": p.style.to_json() }));
    }
    Value::Object(obj).to_string()
}

pub(crate) fn parse_common_settings(prefs: &Value) -> CommonSettings {
    let mut c = CommonSettings::default();
    if let Some(raw) = prefs["values"]["vt-settings"].as_str() {
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw) {
            if let Some(x) = obj.get("accents").and_then(Value::as_bool) {
                c.accents = x;
            }
            c.refine = obj.get("refine").and_then(Value::as_str).unwrap_or_default().into();
            c.rmodel = obj.get("rmodel").and_then(Value::as_str).unwrap_or_default().into();
            c.rurl = obj.get("rurl").and_then(Value::as_str).unwrap_or_default().into();
            c.exp = obj.get("exp").and_then(Value::as_str).unwrap_or_default().into();
            c.name = obj.get("name").and_then(Value::as_str).unwrap_or_default().into();
            c.imp = obj.get("imp").and_then(Value::as_str).unwrap_or_default().into();
            c.gloss = obj.get("gloss").and_then(Value::as_str).unwrap_or_default().into();
            c.raw_settings = obj;
        }
    }
    if !c.refine.is_empty() {
        let slot = format!("{}|{}", c.refine, c.rurl);
        c.rkey = prefs["keys"][&slot].as_str().unwrap_or_default().into();
    }
    c
}

/// Builds the full field map matching `jobFields(v, style, app)` + `clip` in `VideoPage.jsx` / `videoJob.js`.
/// The AI-engine checks of VideoPage.jsx:90-92 (the server refuses these too, but only after the upload):
/// the row to open and the sentence, or None.
pub(super) fn ai_check(v: &VideoSettings, refine: &str) -> Option<(usize, &'static str)> {
    if refine.is_empty() && (v.asr_engine == "api" || v.translate_engine == "ai") {
        return Some((2, "AI_ENGINE_NEEDS_PROVIDER"));
    }
    if refine.is_empty() && v.dub && v.tts == "api" {
        return Some((3, "AI_ENGINE_NEEDS_PROVIDER"));
    }
    (v.asr_engine == "api" && v.src.is_empty()).then_some((2, "AI_STT_NEEDS_SOURCE_LANGUAGE"))
}

/// The saved `vt-settings` (this page's old copy when unreadable) with only `exp` set, never the key.
pub(super) fn with_export_dir(fresh: Option<&str>, old: &Map<String, Value>, dir: &str) -> Map<String, Value> {
    let mut obj = match fresh.and_then(|raw| serde_json::from_str::<Value>(raw).ok()) {
        Some(Value::Object(obj)) => obj,
        _ => old.clone(),
    };
    obj.insert("exp".into(), json!(dir));
    obj.remove("rkey");
    obj
}

/// A cloning engine reads a trained voice (lib/needs.js `isCloneEngine`).
pub(super) fn is_clone_engine(tts: &str) -> bool {
    matches!(tts, "xtts" | "vieneu" | "vieneu-rust")
}

/// The cloning engine used when none was picked: VieNeu reads Vietnamese once installed, otherwise XTTS (`defaultCloneEngine`).
pub(super) fn default_clone_engine(tgt: &str, vieneu_installed: bool) -> &'static str {
    if tgt == "vi" && vieneu_installed { "vieneu" } else { "xtts" }
}

pub(super) fn clone_label(kind: &str, cx: &App) -> SharedString {
    match kind {
        "xtts" => "XTTS".into(),
        "vieneu-rust" => tx(cx, "VIENEU_RUST_ENGINE"),
        _ => tx(cx, "VIENEU_ONNX_ENGINE"),
    }
}

pub(super) fn vieneu_installed(cx: &mut App) -> bool {
    matches!(need::known(cx), need::Known::List(list) if list.iter().any(|m| m["id"] == "vieneu" && m["installed"].as_bool().unwrap_or(false)))
}

pub(crate) fn build_job_fields(
    v: &VideoSettings,
    style: &SubStyle,
    common: &CommonSettings,
    export_dir: &str,
    out_name: &str,
    skill_text: &str,
    clip: &str,
) -> Map<String, Value> {
    let sub_size = style.size.trim().parse::<i64>().unwrap_or(0);
    let sub_color = if style.color.eq_ignore_ascii_case("#ffffff") { String::new() } else { style.color.trim().to_string() };
    let sub_bg = if style.box_on { style.box_color.trim().to_string() } else { String::new() };
    let sub_bg_opacity = (style.opacity as f64) / 100.0;
    // the rest of the .ass style (videoJob.js `subFields` / `migrateStyle`): kept in `extra` by the web editor
    let ex = &style.extra;
    let ex_str = |k: &str| ex.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let ex_bool = |k: &str| ex.get(k).and_then(Value::as_bool).unwrap_or(false);
    let ex_num = |k: &str, d: f64| match ex.get(k) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(d),
        Some(Value::String(t)) => t.trim().parse::<f64>().unwrap_or(d),
        _ => d,
    };
    let aligned = match ex.get("align") {
        Some(Value::Number(n)) => Some(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(t)) if !t.trim().is_empty() => Some(t.trim().parse::<f64>().unwrap_or(f64::NAN)),
        _ => None,
    };
    let sub_align = match aligned {
        Some(a) if a != 0.0 => {
            if a.fract() == 0.0 && (1.0..=9.0).contains(&a) { a as i64 } else { 2 }
        }
        _ => if style.pos == "top" { 8 } else { 2 },
    };
    let sub_top = sub_align >= 7;
    let clamp = |x: f64, lo: f64, hi: f64| x.max(lo).min(hi);
    let num_val = |x: f64| if x.fract() == 0.0 { json!(x as i64) } else { json!(x) };
    let margin_v = match ex.get("marginV") {
        None | Some(Value::Null) => Value::Null,
        Some(v) => {
            let raw = match v {
                Value::Number(n) => n.as_f64(),
                Value::String(t) if t.trim().is_empty() => None,
                Value::String(t) => t.trim().parse::<f64>().ok(),
                _ => None,
            };
            match raw.filter(|x| x.is_finite()) {
                Some(x) => num_val(clamp(x.round(), 0.0, 35.0)),
                None => Value::Null,
            }
        }
    };

    let tts = if !v.voice_profile.is_empty() && !is_clone_engine(&v.tts) { "xtts" } else { v.tts.as_str() };
    let voice = if !v.voice_profile.is_empty() { v.voice_profile.as_str() } else { v.voice.as_str() };
    let formats = if v.formats.is_empty() { "srt".to_string() } else { v.formats.join(",") };
    let speakers = v.speakers.clamp(1, 6);
    let speaker_voices = if speakers > 1 {
        v.speaker_voices
            .iter()
            .take(speakers as usize)
            .enumerate()
            .filter_map(|(i, val)| (!val.is_empty()).then(|| format!("{}={val}", i + 1)))
            .collect::<Vec<_>>()
            .join(",")
    } else {
        String::new()
    };

    let final_export_name = if !out_name.trim().is_empty() { out_name.trim() } else { common.name.as_str() };

    let mut m = Map::new();
    m.insert("tgt".into(), json!(v.tgt));
    m.insert("src".into(), json!(v.src));
    m.insert("model".into(), json!(v.model));
    m.insert("ocr_mode".into(), json!(v.ocr_mode));
    m.insert("ocr_region".into(), json!(if v.ocr { v.ocr_region.as_str() } else { "" }));
    m.insert("vertical".into(), json!(v.vertical));
    m.insert("logo_pos".into(), json!(v.logo_pos));
    m.insert("logo_opacity".into(), json!((v.logo_opacity as f64) / 100.0));
    m.insert("sub".into(), json!(v.sub));
    m.insert("dub".into(), json!(v.dub));
    m.insert("ocr".into(), json!(v.ocr));
    m.insert("keep_bg".into(), json!(v.keep_bg));
    m.insert("expressive".into(), json!(v.expressive));
    m.insert("tts".into(), json!(tts));
    m.insert("voice".into(), json!(voice));
    m.insert("formats".into(), json!(formats));
    m.insert("bilingual".into(), json!(v.bilingual));
    m.insert("denoise".into(), json!(v.denoise));
    m.insert("song".into(), json!(v.song));
    m.insert("translate_engine".into(), json!(v.translate_engine));
    m.insert("asr_engine".into(), json!(v.asr_engine));
    // empty: the provider's own default (videoJob.js:29)
    m.insert("asr_model".into(), json!(if v.asr_engine == "api" { v.asr_model.trim() } else { "" }));
    m.insert("review".into(), json!(v.review));
    m.insert("speakers".into(), json!(speakers));
    m.insert("voice_fx".into(), json!(if v.dub { v.voice_fx.as_str() } else { "" }));
    m.insert("speaker_voices".into(), json!(speaker_voices));
    m.insert("sub_size".into(), json!(sub_size));
    m.insert("sub_color".into(), json!(sub_color));
    m.insert("sub_top".into(), json!(sub_top));
    m.insert("sub_align".into(), json!(sub_align));
    m.insert("sub_font".into(), json!(ex_str("font")));
    m.insert("sub_margin_v".into(), margin_v);
    m.insert("sub_bold".into(), json!(ex_bool("bold")));
    m.insert("sub_italic".into(), json!(ex_bool("italic")));
    m.insert("sub_outline".into(), num_val(clamp(ex_num("outline", 2.0), 0.0, 6.0)));
    m.insert("sub_outline_color".into(), json!(ex_str("outlineColor")));
    m.insert("sub_shadow".into(), num_val(clamp(ex_num("shadow", 1.0), 0.0, 6.0)));
    m.insert("sub_spacing".into(), num_val(clamp(ex_num("spacing", 0.0), 0.0, 10.0)));
    m.insert("sub_effect".into(), json!(ex_str("effect")));
    m.insert("sub_highlight_color".into(), json!(ex_str("hiColor")));
    m.insert("sub_bg".into(), json!(sub_bg));
    m.insert("sub_bg_opacity".into(), json!(sub_bg_opacity));
    m.insert("fit_dub".into(), json!(v.fit));
    m.insert("accents".into(), json!(common.accents));
    m.insert("refine".into(), json!(common.refine));
    m.insert("refine_model".into(), json!(common.rmodel));
    m.insert("refine_url".into(), json!(common.rurl));
    m.insert("refine_key".into(), json!(common.rkey));
    m.insert("export_dir".into(), json!(export_dir.trim()));
    m.insert("export_name".into(), json!(final_export_name));
    m.insert("glossary".into(), json!(common.gloss));
    m.insert("clip".into(), json!(clip));
    if !skill_text.is_empty() && !common.refine.is_empty() {
        m.insert("agents".into(), json!(serde_json::to_string(&[skill_text]).unwrap_or_default()));
    }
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

pub(super) fn build_url_body(mut map: Map<String, Value>, url: &str) -> Value {
    map.insert("url".into(), json!(url.trim()));
    if map.get("src").and_then(Value::as_str).is_some_and(str::is_empty) {
        map.insert("src".into(), Value::Null);
    }
    if map.get("voice").and_then(Value::as_str).is_some_and(str::is_empty) {
        map.insert("voice".into(), Value::Null);
    }
    Value::Object(map)
}

pub(super) fn job_step_summary(job: &Value, cx: &App) -> String {
    let step = from_server(
        cx,
        job["stepCode"].as_str(),
        job["stepArgs"].as_array().map(Vec::as_slice),
        job["step"].as_str().unwrap_or_default(),
    );
    let pct = job["percent"].as_f64();
    let step_secs = job["stepSeconds"].as_f64().unwrap_or(0.0);
    let mut parts = Vec::new();
    if !step.is_empty() {
        parts.push(step.to_string());
    }
    if let Some(p) = pct {
        parts.push(format!("{}%", p.round() as i64));
        if p >= 5.0 && p < 100.0 && step_secs > 0.0 {
            let left = step_secs * (100.0 - p) / p;
            let eta = if left < 60.0 {
                let s = left.round().max(1.0) as u64;
                tx_with(cx, "ABOUT_SECONDS_LEFT", &[&s.to_string()])
            } else {
                let m = (left / 60.0).round().max(1.0) as u64;
                tx_with(cx, "ABOUT_MINUTES_LEFT", &[&m.to_string()])
            };
            parts.push(eta.to_string());
        }
    }
    if parts.is_empty() {
        match text(job, "status").as_ref() {
            "queued" => tx(cx, "WAITING").to_string(),
            "running" => tx(cx, "RUNNING").to_string(),
            "done" => tx(cx, "DONE_2").to_string(),
            "error" => tx(cx, "ERROR_2").to_string(),
            other => other.to_string(),
        }
    } else {
        parts.join(" · ")
    }
}

/// Fills an i18n code with its arguments; `tx_with` in the page, a stand-in in tests.
pub(super) type Words<'a> = &'a dyn Fn(&str, &[&str]) -> String;

/// The one-line summaries of the five sheet rows, from the values themselves (the `sums` of VideoPage.jsx).
pub(super) fn sum_clip(from: &str, to: &str, t: Words) -> String {
    let (f, e) = (from.trim(), to.trim());
    if f.is_empty() && e.is_empty() {
        return t("SHEET_WHOLE_VIDEO", &[]);
    }
    let end = if e.is_empty() { t("SHEET_TO_END", &[]) } else { e.to_string() };
    t("SHEET_CLIP", &[if f.is_empty() { "0:00" } else { f }, &end])
}

pub(super) fn sum_source(mode: SrcMode, files: &[PathBuf], url: &str, local: &str, t: Words) -> String {
    match mode {
        SrcMode::File if files.len() > 1 => t("SHEET_N_FILES", &[&files.len().to_string()]),
        SrcMode::File => files
            .first()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| t("SHEET_NO_FILE_YET", &[])),
        SrcMode::Link if url.trim().is_empty() => t("SHEET_NO_LINK_YET", &[]),
        SrcMode::Link => url.trim().to_string(),
        SrcMode::Local if local.trim().is_empty() => t("SHEET_NO_PATH_YET", &[]),
        SrcMode::Local => local.trim().to_string(),
    }
}

pub(super) fn sum_lang(src_label: &str, tgt_label: &str, v: &VideoSettings, t: Words) -> String {
    let mut out = t("SHEET_LANG_SUM", &[src_label, tgt_label, &v.model]);
    if v.denoise {
        out = format!("{out}, {}", t("SHEET_DENOISE", &[]));
    }
    if v.song {
        out = format!("{out}, {}", t("SHEET_SONG", &[]));
    }
    out
}

pub(super) fn sum_features(v: &VideoSettings, t: Words) -> String {
    let on: Vec<String> = [(v.text, "TRANSLATE_TEXT_SRT"), (v.sub, "BURN_TEXT_ONTO_VIDEO"), (v.dub, "DUBBING"), (v.ocr, "TRANSLATE_ON_VIDEO_TEXT")]
        .into_iter()
        .filter(|(picked, _)| *picked)
        .map(|(_, code)| t(code, &[]))
        .collect();
    if on.is_empty() { t("CHOOSE_AT_LEAST_ONE_FEATURE", &[]) } else { on.join(", ") }
}

pub(super) fn sum_output(v: &VideoSettings, out_name: &str, t: Words) -> String {
    let frame = match v.vertical.as_str() {
        "blur" => "VERTICAL_9_16_FULL_PICTURE_BLURRED",
        "crop" => "VERTICAL_9_16_CROP_CENTER",
        _ => "KEEP_THE_ORIGINAL_FRAME",
    };
    let spot = match v.logo_pos.as_str() {
        "tl" => Some("TOP_LEFT_CORNER"),
        "tr" => Some("TOP_RIGHT_CORNER"),
        "bl" => Some("BOTTOM_LEFT_CORNER"),
        "br" => Some("BOTTOM_RIGHT_CORNER"),
        _ => None,
    };
    let mut parts = vec![t(frame, &[])];
    parts.extend(spot.map(|code| format!("Logo: {}", t(code, &[]))));
    if !out_name.trim().is_empty() {
        parts.push(out_name.trim().to_string());
    }
    parts.join(", ")
}

pub(super) fn sum_subs(v: &VideoSettings, t: Words) -> String {
    let mut parts = Vec::new();
    if !v.formats.is_empty() {
        parts.push(v.formats.iter().map(|f| format!(".{f}")).collect::<Vec<_>>().join(", "));
    }
    if v.bilingual {
        parts.push(t("SHEET_BILINGUAL", &[]));
    }
    parts.push(t(if v.review { "SHEET_REVIEW_ON" } else { "SHEET_REVIEW_OFF" }, &[]));
    parts.join(", ")
}
