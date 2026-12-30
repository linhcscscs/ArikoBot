//! Pure helpers: pref/config parsing, bodies, key & account utilities.
use super::*;

pub(super) fn parse_pref_language(prefs: &Value) -> Option<&'static str> {
    prefs["values"]["vt-lang"].as_str().and_then(normalize_language)
}

pub(super) fn parse_config_language(cfg: &Value) -> Option<&'static str> {
    cfg["language"].as_str().and_then(normalize_language)
}

pub(super) fn language_pref_body(code: &str) -> Value {
    json!({ "values": { "vt-lang": code } })
}

pub(super) fn parse_config(value: &Value) -> FolderConfig {
    FolderConfig {
        export_root: value["exportRoot"].as_str().unwrap_or_default().to_string(),
        import_root: value["importRoot"].as_str().unwrap_or_default().to_string(),
        data_dir: value["dataDir"].as_str().unwrap_or_default().to_string(),
        auto_export: value["autoExport"].as_bool().unwrap_or(false),
    }
}

pub(super) fn folders_body(export_root: &str, import_root: &str, auto_export: bool) -> Value {
    json!({
        "exportRoot": export_root,
        "importRoot": import_root,
        "autoExport": auto_export,
    })
}

pub(super) fn parse_limits(value: &Value) -> Option<LimitsState> {
    let limits = value.get("limits")?;
    if !limits.is_object() {
        return None;
    }
    let cores = value["cores"].as_u64().unwrap_or(1).clamp(1, 256) as u32;
    let threads = limits["threads"].as_u64().unwrap_or(0).min(cores as u64) as u32;
    let max_jobs = limits["maxJobs"].as_u64().unwrap_or(1).clamp(1, 8) as u32;
    let low_priority = limits["lowPriority"].as_bool().unwrap_or(false);
    let gpu = limits["gpu"].as_bool().unwrap_or(true);
    let nvidia = value["nvidia"].as_bool().unwrap_or(false);
    let amd = value["amd"].as_bool().unwrap_or(false);
    Some(LimitsState {
        limits: ResourceLimits { threads, max_jobs, low_priority, gpu },
        cores,
        nvidia,
        amd,
    })
}

pub(super) fn limits_body(limits: ResourceLimits) -> Value {
    json!({
        "threads": limits.threads,
        "maxJobs": limits.max_jobs,
        "lowPriority": limits.low_priority,
        "gpu": limits.gpu,
    })
}

/// The paths to delete by hand, one line each however many parts name them (`Leftovers` in ModulesCard.jsx).
/// The box is shown only when this is not empty.
pub(super) fn leftover_paths(list: &[ModuleItem]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in list.iter().flat_map(|m| &m.leftovers) {
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

/// After a removal: a part it needed that is installed, removable and needed by no installed part now.
/// Offered, never removed unasked (`remove` in ModulesCard.jsx).
pub(super) fn unused_after(requires: &[String], list: &[ModuleItem]) -> Option<String> {
    requires
        .iter()
        .filter_map(|r| list.iter().find(|p| p.id == *r))
        .find(|p| p.installed && p.removable && !list.iter().any(|o| o.installed && o.requires.contains(&p.id)))
        .map(|p| p.id.clone())
}

/// "Freed N MB" under a finished job: more than 0, or any removal whose part is still in the list (`PartsDone`).
pub(super) fn freed_shown(freed: Option<u64>, removing: bool) -> Option<u64> {
    freed.filter(|f| *f > 0 || removing)
}

/// The theme saved in prefs, "auto" when the word is unknown.
pub(super) fn parse_theme(prefs: &Value) -> &'static str {
    let raw = prefs["values"]["vt-theme"].as_str().unwrap_or("auto");
    THEMES.iter().map(|(id, _, _)| *id).find(|t| *t == raw).unwrap_or("auto")
}

/// The ids hidden from the menu (`vt-hidden`, the JSON array features.js stores).
pub(super) fn parse_hidden(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

/// A byte size the way BackupCard words it.
pub(super) fn mb(bytes: f64) -> String {
    if bytes >= 1e9 {
        format!("{:.1} GB", bytes / 1e9)
    } else {
        format!("{:.1} MB", (bytes / 1e6).max(0.1))
    }
}

/// An update module size the way UpdateDialog words it.
pub(super) fn ceil_mb(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_048_576).max(1))
}

/// An ISO date as dd/MM/yyyy (the web shows it with the vi locale).
pub(super) fn fmt_date(raw: &str) -> String {
    let (d, _) = raw.split_once('T').unwrap_or((raw, ""));
    let mut p = d.split('-');
    match (p.next(), p.next(), p.next()) {
        (Some(y), Some(m), Some(dd)) if y.len() == 4 => format!("{dd}/{m}/{y}"),
        _ => raw.to_string(),
    }
}

/// `noteCodes` from the import answer: every note split into its parts, pure so it can be tested.
pub(super) fn split_notes(val: &Value) -> Vec<Vec<Value>> {
    val.as_array()
        .map(|notes| notes.iter().map(|n| match n { Value::Array(parts) => parts.clone(), other => vec![other.clone()] }).collect())
        .unwrap_or_default()
}

/// The notes joined into sentences, the way BackupCard shows them.
/// A refused import asks once more only for program-like files, and only when it did not already carry the yes.
pub(super) fn needs_program_consent(code: Option<&str>, body: &Value) -> bool {
    code == Some("BACKUP_HAS_PROGRAM_FILES") && body["programs"] != json!(true)
}

pub(super) fn format_notes(cx: &App, val: &Value) -> Vec<String> {
    split_notes(val)
        .into_iter()
        .map(|parts| {
            parts
                .iter()
                .map(|p| {
                    let code = p["code"].as_str().filter(|s| !s.is_empty());
                    let args = p["args"].as_array().map(Vec::as_slice);
                    from_server(cx, code, args, p["text"].as_str().unwrap_or_default()).to_string()
                })
                .collect::<Vec<_>>()
                .join("")
        })
        .collect()
}

/// A JSON number as text, without a needless ".0".
pub(super) fn num_text(v: &Value) -> String {
    match v.as_f64() {
        Some(f) if f.fract() == 0.0 => (f as i64).to_string(),
        Some(f) => f.to_string(),
        None => v.as_str().unwrap_or_default().to_string(),
    }
}

/// The saved key of a `provider|url` slot; no provider, no key (context.jsx: `(chosen.refine && keys[slot]) || ''`).
/// The server's stand-in for a key that is set (Prefs.Mask): sending it back keeps the key.
pub(super) const KEY_MASK: &str = "********";

/// What to store when the key box goes from `old` to `new`: typing into the mask replaces it, never joins it.
pub(super) fn key_edit(old: &str, new: &str) -> String {
    if old != KEY_MASK || new == KEY_MASK {
        return new.to_string();
    }
    // stars left or right of what was typed are the mask's remains (all stars: clear the key)
    new.trim_matches('*').to_string()
}

pub(super) fn key_for(keys: &Map<String, Value>, racct: &str, refine: &str, rurl: &str) -> String {
    if refine.is_empty() {
        return String::new();
    }
    keys.get(&key_slot(racct, refine, rurl)).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// Where the key box reads and writes: the account in use, else the `provider|url` it was typed for (accounts.js keySlot).
pub(super) fn key_slot(racct: &str, refine: &str, rurl: &str) -> String {
    if racct.is_empty() { format!("{refine}|{rurl}") } else { format!("acct:{racct}") }
}

/// The `PUT /api/prefs` body that stores one key ('' deletes it, the mask keeps it).
pub(super) fn key_put_body(slot: &str, key: &str) -> Value {
    json!({ "keys": { slot: key } })
}

/// The account in use (`vt-settings.racct`); '' none.
pub(super) fn racct_of(settings: &Map<String, Value>) -> &str {
    settings.get("racct").and_then(Value::as_str).unwrap_or_default()
}

/// The chosen parts that are listed but no longer installed (an update replaced the Python runtime).
pub(super) fn gone_parts(chosen: Option<&[String]>, list: &[ModuleItem]) -> Vec<String> {
    chosen.unwrap_or_default().iter().filter(|id| list.iter().any(|m| m.id == **id && !m.installed)).cloned().collect()
}

/// A key typed while no account was in use: switching to an account lets the app move it or add an account (context.jsx pickAccount).
pub(super) fn typed_key_without_account(settings: &Map<String, Value>, keys: &Map<String, Value>, refine: &str, rurl: &str) -> bool {
    racct_of(settings).is_empty() && !key_for(keys, "", refine, rurl).is_empty()
}

/// `vt-accounts`: `[{id, name, refine, rurl, rmodel}]`, entries without an id dropped (accounts.js parseAccounts).
/// The fresh list with this page's changes only: an account deleted elsewhere stays gone unless it was made here,
/// an account edited here takes this page's copy, one made here and not saved yet is added, one deleted here goes.
pub(super) fn merge_accounts(local: &[Value], fresh: &[Value], added: &HashSet<String>, edited: &HashSet<String>, deleted: &HashSet<String>) -> Vec<Value> {
    let id = |a: &Value| a["id"].as_str().unwrap_or_default().to_string();
    let mine = |want: &str| local.iter().find(|a| id(a) == want);
    let kept = fresh.iter().filter(|a| !deleted.contains(&id(a))).map(|a| match mine(&id(a)) {
        Some(edit) if edited.contains(&id(a)) || added.contains(&id(a)) => edit.clone(),
        _ => a.clone(),
    });
    let new = local.iter().filter(|a| added.contains(&id(a)) && !deleted.contains(&id(a)) && !fresh.iter().any(|f| id(f) == id(a))).cloned();
    kept.chain(new).collect()
}

/// The fields of `vt-settings` this page owns.
pub(super) const SETTINGS_FIELDS: [&str; 8] = ["accents", "refine", "rmodel", "rurl", "exp", "name", "gloss", "racct"];

/// The saved `vt-settings` with only the fields this page changed since it last read or wrote them (`mine` differs
/// from `seen`); every other field, and the account in use when not picked here, stays as saved. Never the key.
pub(super) fn settings_write(fresh: Option<&str>, seen: &Map<String, Value>, mine: &Map<String, Value>) -> Map<String, Value> {
    let mut obj = match fresh.and_then(|raw| serde_json::from_str::<Value>(raw).ok()) {
        Some(Value::Object(obj)) => obj,
        _ => seen.clone(),
    };
    for k in SETTINGS_FIELDS {
        if mine.get(k) != seen.get(k) {
            match mine.get(k) {
                Some(v) => obj.insert(k.into(), v.clone()),
                None => obj.remove(k),
            };
        }
    }
    obj.remove("rkey");
    obj
}

/// The saved hidden list with every feature this page showed or hid set its way.
pub(super) fn fresh_hidden(fresh: Option<&str>, wants: &std::collections::HashMap<String, bool>) -> Vec<String> {
    let mut list: Vec<String> = fresh.map(parse_hidden).unwrap_or_default();
    list.retain(|x| !wants.contains_key(x));
    list.extend(wants.iter().filter(|(_, hide)| **hide).map(|(id, _)| id.clone()));
    list.sort();
    list
}

pub(super) fn parse_accounts(text: &str) -> Vec<Value> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(list)) => list.into_iter().filter(|a| a["id"].as_str().is_some_and(|id| !id.is_empty())).collect(),
        _ => Vec::new(),
    }
}

pub(super) fn find_account<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
    list.iter().find(|a| a["id"] == id)
}

/// (racct, refine, rurl, rmodel) the settings take with this account in use; none: no AI (accounts.js applyAccount).
pub(super) fn account_fields(a: Option<&Value>) -> (String, String, String, String) {
    let f = |k: &str| a.and_then(|a| a[k].as_str()).unwrap_or_default().to_string();
    (f("id"), f("refine"), f("rurl"), f("rmodel"))
}

/// Settings from before accounts (no racct) take the one account that matches them (accounts.js adopt).
pub(super) fn adopt_account(settings: &Map<String, Value>, list: &[Value]) -> Option<String> {
    let s = |k: &str| settings.get(k).and_then(Value::as_str).unwrap_or_default();
    if settings.contains_key("racct") || s("refine").is_empty() {
        return None;
    }
    let same: Vec<&Value> = list
        .iter()
        .filter(|a| ["refine", "rurl", "rmodel"].iter().all(|k| a[*k].as_str().unwrap_or_default() == s(*k)))
        .collect();
    match same.as_slice() {
        [one] => one["id"].as_str().map(str::to_string),
        _ => None,
    }
}

/// Applies `patch` to account `id`; None when nothing changed, else whether its provider or address moved
/// (its saved key must then be dropped: a key typed for one server is never sent to another, context.jsx changeAccount).
pub(super) fn edit_account(list: &mut [Value], id: &str, patch: &[(&str, String)]) -> Option<bool> {
    let a = list.iter_mut().find(|a| a["id"] == id)?.as_object_mut()?;
    let mut changed = false;
    let mut moved = false;
    for (k, v) in patch {
        if a.get(*k).and_then(Value::as_str).unwrap_or_default() != v.as_str() {
            changed = true;
            moved |= *k == "refine" || *k == "rurl";
            a.insert((*k).to_string(), json!(v));
        }
    }
    changed.then_some(moved)
}

/// An 8-hex id no account has yet (accounts.js newId).
pub(super) fn new_account_id(list: &[Value], seed: u128) -> String {
    let mut n = seed as u32;
    loop {
        let id = format!("{n:08x}");
        if find_account(list, &id).is_none() {
            return id;
        }
        n = n.wrapping_add(1);
    }
}

/// A provider's shown name (AccountSwitch.jsx providerName).
pub(super) fn provider_label(id: &str, cx: &App) -> SharedString {
    PROVIDERS.iter().find(|(p, _)| *p == id).map(|(_, label)| tx(cx, label)).unwrap_or_else(|| id.to_string().into())
}

/// An account's shown name: its own, else its provider's (AccountSwitch.jsx accountName).
pub(super) fn account_name(a: &Value, cx: &App) -> SharedString {
    match a["name"].as_str().unwrap_or_default() {
        "" => provider_label(a["refine"].as_str().unwrap_or_default(), cx),
        name => name.to_string().into(),
    }
}

/// The lang code and its argument for a `POST /api/prefs/test` answer (TranslationPage.jsx TESTED); the provider's words never.
pub(super) fn tested_code(r: &Value) -> (&'static str, String) {
    let code = match r["result"].as_str().unwrap_or_default() {
        "ok" => "ACC_RESULT_OK",
        "wrong_key" => "ACC_RESULT_WRONG_KEY",
        "no_quota" => "ACC_RESULT_NO_QUOTA",
        "unreachable" => "ACC_RESULT_UNREACHABLE",
        "address" => "AI_ADDRESS_MUST_HTTPS_COMPUTER",
        "missing" => "ACC_RESULT_MISSING",
        _ => {
            let status = r["status"].as_u64().unwrap_or(0);
            return ("ACC_RESULT_FAILED", if status > 0 { format!(" (HTTP {status})") } else { String::new() });
        }
    };
    (code, String::new())
}

/// The vt-settings object: every field the web context keeps, the key left out (it lives encrypted in `keys`).
pub(super) fn settings_body(raw: &Map<String, Value>, accents: bool, refine: &str, rmodel: &str, rurl: &str, exp: &str, name: &str, gloss: &str) -> Value {
    let mut obj = raw.clone();
    obj.insert("accents".into(), json!(accents));
    obj.insert("refine".into(), json!(refine));
    obj.insert("rmodel".into(), json!(rmodel));
    obj.insert("rurl".into(), json!(rurl));
    obj.insert("exp".into(), json!(exp));
    obj.insert("name".into(), json!(name));
    obj.insert("gloss".into(), json!(gloss));
    obj.remove("rkey");
    Value::Object(obj)
}

/// The `PUT /api/portal` body: like the web, a mistyped or zero number falls back to its default.
/// The portal message after a successful read: an old one goes, unless the read follows a refusal (`keep`).
pub(super) fn error_after_load(current: Option<String>, keep: bool) -> Option<String> {
    current.filter(|_| keep)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn portal_body_v(enabled: bool, port: &str, cert: &str, pw: &str, max_mb: &str, per_day: &str, keep_h: &str, model: &str, seen: &str) -> Value {
    fn n(v: &str, default: u32) -> u32 {
        match v.trim().parse::<u64>() {
            Ok(x) if x > 0 && x <= u32::MAX as u64 => x as u32,
            _ => default,
        }
    }
    json!({
        "settings": {
            "enabled": enabled,
            "port": n(port, 8443),
            "certPath": cert,
            "maxUploadMb": n(max_mb, 500),
            "jobsPerDay": n(per_day, 10),
            "keepHours": n(keep_h, 24),
            "model": model,
        },
        "certPassword": (!pw.is_empty()).then(|| pw.to_string()),
        "seen": seen,
    })
}
