//! HTTP helpers: calls to the server, preferences, polling, file uploads and downloads.
use gpui::{AppContext as _, Context, EntityId, Global, Task};
use serde_json::{Map, Value};
use std::collections::HashSet;

pub enum Method {
    Get,
    Post(Value),
    Put(Value),
    Form(Vec<(String, String)>),
    /// `multipart/form-data`: text fields, then files read from disk (form field name, path).
    Multipart(Vec<(String, String)>, Vec<(String, std::path::PathBuf)>),
    Delete,
}

fn quoted(name: &str) -> String {
    name.replace(['"', '\r', '\n'], "_")
}

fn write_multipart(w: &mut impl std::io::Write, boundary: &str, fields: &[(String, String)], files: &[(String, std::path::PathBuf)]) -> Result<(), String> {
    for (name, value) in fields {
        write!(w, "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{value}\r\n", quoted(name)).map_err(|e| e.to_string())?;
    }
    for (name, path) in files {
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        write!(
            w,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
            quoted(name),
            quoted(&file_name)
        )
        .map_err(|e| e.to_string())?;
        // copy in chunks: a multi-GB video must never sit in RAM twice
        let mut src = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        std::io::copy(&mut src, w).map_err(|e| format!("{}: {e}", path.display()))?;
        write!(w, "\r\n").map_err(|e| e.to_string())?;
    }
    write!(w, "--{boundary}--\r\n").map_err(|e| e.to_string())
}

/// Builds a multipart body in memory — kept for tests of the exact wire format.
#[cfg(test)]
fn multipart_body(boundary: &str, fields: &[(String, String)], files: &[(String, std::path::PathBuf)]) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    write_multipart(&mut buf, boundary, fields, files)?;
    Ok(buf)
}

fn form_body(fields: &[(String, String)]) -> String {
    fields.iter().map(|(k, v)| format!("{}={}", super::encode(k), super::encode(v))).collect::<Vec<_>>().join("&")
}

fn error_message(value: &Value, text: &str, status: impl std::fmt::Display) -> String {
    value["error"]
        .as_str()
        .or_else(|| value["title"].as_str())
        .or_else(|| value.as_str())
        .map(str::to_string)
        .or_else(|| (!text.trim().is_empty()).then(|| text.to_string()))
        .unwrap_or_else(|| status.to_string())
}

/// The `x-i18n-code` / `x-i18n-args` headers of a refusal (api.js `responseError`).
fn i18n_headers(response: &ureq::http::Response<ureq::Body>) -> (Option<String>, Option<String>) {
    let get = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    (get("x-i18n-code"), get("x-i18n-args"))
}

/// The refusal as `said` reads it: the header code (args base64 JSON), else the body's `{code, args}`, then
/// today's sentence as the fallback. A coded refusal is marked so it is translated by code, not by its Vietnamese.
pub(crate) fn coded_error(value: &Value, text: &str, status: impl std::fmt::Display, code: Option<&str>, args: Option<&str>) -> String {
    let fallback = error_message(value, text, status);
    let (code, args) = match code.filter(|c| !c.is_empty()) {
        Some(c) => (c, args.and_then(super::base64_decode).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(Value::is_array)),
        None => match value["code"].as_str() {
            Some(c) if !c.is_empty() => (c, value.get("args").filter(|a| a.is_array()).cloned()),
            _ => return fallback,
        },
    };
    format!("{}{}", super::CODED, serde_json::json!({ "code": code, "args": args, "text": fallback }))
}

/// How long a call may take. A read, a delete or a small write (`quick`) answers at once or the server is stuck:
/// 60 s for all of it. An upload, a question to an AI or a first model load may rightly take minutes: only the
/// connection (10 s) and the wait for the answer to begin (30 min) are bounded, so no call hangs for ever.
fn agent(quick: bool) -> ureq::Agent {
    use std::time::Duration;
    let config = ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(Some(Duration::from_secs(10)));
    let config = if quick { config.timeout_global(Some(Duration::from_secs(60))) } else { config.timeout_recv_response(Some(Duration::from_secs(30 * 60))) };
    config.build().into()
}

/// `DELETE /api/jobs/{id}?cancel=true` only cancels (JobsController.Remove): it never deletes a job that ended after
/// the page read it, and answers 409 then. The cancel button's work is done, so the page just reads the job again.
pub fn cancel_path(id: &str) -> String {
    format!("/api/jobs/{}?cancel=true", super::encode(id))
}

fn ended_before_cancel(status: u16, path: &str) -> bool {
    status == 409 && path.starts_with("/api/jobs/") && path.ends_with("?cancel=true")
}

/// One blocking call. A refused request gives the server's own sentence (`{"error": …}` or plain text).
fn call(method: Method, path: &str) -> Result<Value, String> {
    let agent = agent(matches!(method, Method::Get | Method::Delete | Method::Put(_)));
    let url = super::url(path);
    let response = match method {
        Method::Get => agent.get(&url).call(),
        Method::Delete => agent.delete(&url).call(),
        Method::Post(body) => agent.post(&url).header("Content-Type", "application/json").send(body.to_string()),
        Method::Put(body) => agent.put(&url).header("Content-Type", "application/json").send(body.to_string()),
        Method::Form(fields) => agent.post(&url).header("Content-Type", "application/x-www-form-urlencoded").send(form_body(&fields)),
        Method::Multipart(fields, files) => {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let boundary = format!("----vtnative{nanos:x}");
            // a kill during an earlier upload left its staged body behind: clear those older than a day
            for old in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
                let stale = old.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 86_400);
                if stale && old.file_name().to_string_lossy().starts_with("vt-upload-") {
                    let _ = std::fs::remove_file(old.path());
                }
            }
            // stage the body in a temp file and stream it: uploads stay memory-flat
            let tmp = std::env::temp_dir().join(format!("vt-upload-{nanos:x}.tmp"));
            {
                let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
                let wrote = write_multipart(&mut out, &boundary, &fields, &files);
                drop(out);
                if let Err(e) = wrote {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
            }
            let file = std::fs::File::open(&tmp).map_err(|e| e.to_string())?;
            let r = agent.post(&url).header("Content-Type", format!("multipart/form-data; boundary={boundary}").as_str()).send(&file);
            drop(file);
            let _ = std::fs::remove_file(&tmp);
            r
        }
    };
    let mut response = response.map_err(|e| e.to_string())?;
    let status = response.status();
    if ended_before_cancel(status.as_u16(), path) {
        return Ok(Value::Null);
    }
    let (code, args) = i18n_headers(&response);
    let text = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let value = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
    if status.is_success() {
        Ok(value)
    } else {
        Err(coded_error(&value, &text, status, code.as_deref(), args.as_deref()))
    }
}

/// One blocking call for raw bytes (e.g. a voice preview MP3 or `/api/logo`). On HTTP failure returns `(Some(status), message)`.
fn call_bytes(body: Option<Value>, path: &str) -> Result<Vec<u8>, (Option<u16>, String)> {
    let agent = agent(false); // a voice preview or a live sentence may wait for a model
    let url = super::url(path);
    let response = match body {
        None => agent.get(&url).call(),
        Some(json) => agent.post(&url).header("Content-Type", "application/json").send(json.to_string()),
    };
    let mut response = response.map_err(|e| (None, e.to_string()))?;
    let status = response.status();
    if status.is_success() {
        response.body_mut().read_to_vec().map_err(|e| (None, e.to_string()))
    } else {
        let (i18n, args) = i18n_headers(&response);
        let code = status.as_u16();
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let value = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
        Err((Some(code), coded_error(&value, &text, status, i18n.as_deref(), args.as_deref())))
    }
}

/// One blocking GET of a file to save: its bytes and the `Content-Disposition` header the server sent with it.
fn call_file(path: &str) -> Result<(Vec<u8>, String), String> {
    let mut response = agent(true).get(&super::url(path)).call().map_err(|e| e.to_string())?;
    let status = response.status();
    if status.is_success() {
        let disposition = response.headers().get("content-disposition").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        response.body_mut().read_to_vec().map(|b| (b, disposition)).map_err(|e| e.to_string())
    } else {
        let (code, args) = i18n_headers(&response);
        let text = response.body_mut().read_to_string().unwrap_or_default();
        Err(coded_error(&serde_json::from_str::<Value>(&text).unwrap_or(Value::Null), &text, status, code.as_deref(), args.as_deref()))
    }
}

/// Fetches a file off the UI thread (bytes, `Content-Disposition`), the server's refusal in the chosen language.
pub fn request_file<T: 'static>(
    cx: &mut Context<T>,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<(Vec<u8>, String), String>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    cx.spawn(async move |this, cx| {
        let answer = cx.background_spawn(async move { call_file(&path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|e| super::said(cx, &e).to_string());
            done(page, answer, cx);
            cx.notify();
        })
    })
    .detach();
}

/// Calls the server off the UI thread, then hands the answer to the page.
pub fn request<T: 'static>(
    cx: &mut Context<T>,
    method: Method,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<Value, String>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    let ordered = in_pref_lane(&method, &path);
    let before = if ordered { cx.default_global::<PrefLane>().0.take() } else { None };
    let task = cx.spawn(async move |this, cx| {
        if let Some(before) = before {
            before.await;
        }
        let answer = cx.background_spawn(async move { call(method, &path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|e| super::said(cx, &e).to_string());
            done(page, answer, cx);
            cx.notify();
        })
        .ok();
    });
    if ordered {
        cx.set_global(PrefLane(Some(task)));
    } else {
        task.detach();
    }
}

/// `request` for a page that acts on a refusal's code (a second question, then the same call with consent):
/// the error comes with the server's code, if it gave one, beside the sentence in the chosen language.
pub fn request_coded<T: 'static>(
    cx: &mut Context<T>,
    method: Method,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<Value, (Option<String>, String)>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    cx.spawn(async move |this, cx| {
        let answer = cx.background_spawn(async move { call(method, &path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|e| (super::error_code(&e), super::said(cx, &e).to_string()));
            done(page, answer, cx);
            cx.notify();
        })
        .ok();
    })
    .detach();
}

/// Preference writes go one at a time, in the order they were made (prefs.js `send()`); the account test reads
/// what they wrote, so it waits behind them too (the web's `await flush()` before the test).
fn in_pref_lane(method: &Method, path: &str) -> bool {
    matches!(method, Method::Put(_)) && path == "/api/prefs" || matches!(method, Method::Post(_)) && path == "/api/prefs/test"
}

/// The preference write on its way. The next one waits for it: each keystroke sends its own write, and without
/// the queue an older text could reach the server after a newer one and stay saved.
#[derive(Default)]
struct PrefLane(Option<Task<()>>);
impl Global for PrefLane {}

/// Reads the preferences, then writes the body `make` builds from that fresh copy (`None` writes nothing): the web
/// or another window may have saved since this page read them, and an old copy written back would erase that. The
/// read and the write go together in the preference lane, so a second change waits for the first to land.
pub fn put_prefs_fresh<T: 'static>(
    cx: &mut Context<T>,
    make: impl FnOnce(&mut T, &Value, &mut Context<T>) -> Option<Value> + 'static,
    done: impl FnOnce(&mut T, Result<Value, String>, &mut Context<T>) + 'static,
) {
    let before = cx.default_global::<PrefLane>().0.take();
    let task = cx.spawn(async move |this, cx| {
        if let Some(before) = before {
            before.await;
        }
        let read = cx.background_spawn(async move { call(Method::Get, "/api/prefs") }).await;
        let mut done = Some(done);
        let body = this.update(cx, |page, cx| match read {
            Ok(prefs) => make(page, &prefs, cx),
            Err(e) => {
                if let Some(done) = done.take() {
                    done(page, Err(super::said(cx, &e).to_string()), cx);
                }
                cx.notify();
                None
            }
        });
        let (Ok(Some(body)), Some(done)) = (body, done) else { return };
        let answer = cx.background_spawn(async move { call(Method::Put(body), "/api/prefs") }).await;
        this.update(cx, |page, cx| {
            done(page, answer.map_err(|e| super::said(cx, &e).to_string()), cx);
            cx.notify();
        })
        .ok();
    });
    cx.set_global(PrefLane(Some(task)));
}

/// A record to write: the `fresh` copy just read, with every field this window changed (`mine` differs from `seen`,
/// the copy it last read or wrote) laid over it. A field changed elsewhere and not here stays as saved.
/// A field `mine` lacks is never removed (no caller removes one: they set it to null); a field `seen` lacks counts as changed.
pub fn changed_over(fresh: &Value, seen: &Value, mine: &Value) -> Value {
    // a copy that is not an object cannot take fields (and `out[key]` would panic on a list)
    let mut out = [fresh, seen].into_iter().find(|v| v.is_object()).cloned().unwrap_or_else(|| Value::Object(Map::new()));
    for (key, value) in mine.as_object().into_iter().flatten() {
        if seen.get(key) != Some(value) {
            out[key] = value.clone();
        }
    }
    out
}

/// The reads of this page that have not answered yet.
#[derive(Default)]
struct InFlight(HashSet<(EntityId, String)>);
impl Global for InFlight {}

/// `request` for a timer loop: a GET that is skipped while the page's last one to the same address has not
/// answered. A stalled server then holds one waiting call per loop, not one more per tick, and two answers can
/// never be applied in the wrong order.
pub fn poll<T: 'static>(cx: &mut Context<T>, path: impl Into<String>, done: impl FnOnce(&mut T, Result<Value, String>, &mut Context<T>) + 'static) {
    let key = (cx.entity_id(), path.into());
    if !cx.default_global::<InFlight>().0.insert(key.clone()) {
        return;
    }
    request(cx, Method::Get, key.1.clone(), move |page, answer, cx| {
        cx.default_global::<InFlight>().0.remove(&key);
        done(page, answer, cx);
    });
}

/// Fetches raw bytes off the UI thread, translating any server error message into the chosen language.
pub fn request_bytes<T: 'static>(
    cx: &mut Context<T>,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<Vec<u8>, (Option<u16>, String)>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    cx.spawn(async move |this, cx| {
        let answer = cx.background_spawn(async move { call_bytes(None, &path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|(code, e)| (code, super::said(cx, &e).to_string()));
            done(page, answer, cx);
            cx.notify();
        })
    })
    .detach();
}

/// Sends a JSON POST and receives raw bytes off the UI thread (e.g. `POST /api/jobs/{id}/say`).
pub fn request_post_bytes<T: 'static>(
    cx: &mut Context<T>,
    body: Value,
    path: impl Into<String>,
    done: impl FnOnce(&mut T, Result<Vec<u8>, (Option<u16>, String)>, &mut Context<T>) + 'static,
) {
    let path = path.into();
    cx.spawn(async move |this, cx| {
        let answer = cx.background_spawn(async move { call_bytes(Some(body), &path) }).await;
        this.update(cx, |page, cx| {
            let answer = answer.map_err(|(code, e)| (code, super::said(cx, &e).to_string()));
            done(page, answer, cx);
            cx.notify();
        })
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_takes_only_the_fields_changed_here_over_the_fresh_copy() {
        use serde_json::json;
        let seen = json!({ "enabled": true, "users": [1, 2], "name": "Bot" });
        let mine = json!({ "enabled": true, "users": [1, 2], "name": "Shop" });
        // switched off and a user removed elsewhere while the name was being typed here
        let fresh = json!({ "enabled": false, "users": [1], "name": "Bot", "extra": 7 });
        assert_eq!(changed_over(&fresh, &seen, &mine), json!({ "enabled": false, "users": [1], "name": "Shop", "extra": 7 }));
        assert_eq!(changed_over(&json!([1]), &seen, &mine)["name"], "Shop", "a broken fresh copy falls back to the one seen");
        assert_eq!(changed_over(&json!(null), &json!(null), &mine), mine);
    }

    #[test]
    fn reads_time_out_and_long_calls_do_not() {
        let secs = |n| Some(std::time::Duration::from_secs(n));
        assert_eq!(agent(true).config().timeouts().global, secs(60));
        assert_eq!(agent(false).config().timeouts().global, None, "an upload or an AI answer may take minutes");
        assert_eq!(agent(false).config().timeouts().connect, secs(10));
        assert_eq!(agent(false).config().timeouts().recv_response, secs(30 * 60));
    }

    #[test]
    fn a_cancel_of_an_ended_job_is_no_error() {
        assert_eq!(cancel_path("ab12cd34ef56"), "/api/jobs/ab12cd34ef56?cancel=true");
        assert!(ended_before_cancel(409, &cancel_path("ab12cd34ef56")));
        assert!(!ended_before_cancel(409, "/api/jobs/ab12cd34ef56"), "a delete keeps its refusal");
        assert!(!ended_before_cancel(404, &cancel_path("x")));
    }

    #[test]
    fn the_account_test_waits_for_pref_writes() {
        let body = || serde_json::json!({});
        assert!(in_pref_lane(&Method::Put(body()), "/api/prefs"));
        assert!(in_pref_lane(&Method::Post(body()), "/api/prefs/test"));
        assert!(!in_pref_lane(&Method::Get, "/api/prefs"));
        assert!(!in_pref_lane(&Method::Put(body()), "/api/config"));
    }

    #[test]
    fn multipart_body_has_each_field_and_the_closing_boundary() {
        let body = multipart_body("B", &[("a".into(), "1".into()), ("b\"x".into(), "2".into())], &[]).unwrap();
        let body = String::from_utf8(body).unwrap();
        assert!(body.contains("name=\"a\"\r\n\r\n1\r\n"));
        assert!(body.contains("name=\"b_x\"\r\n\r\n2\r\n"));
        assert!(body.ends_with("--B--\r\n"));
        assert!(multipart_body("B", &[], &[("file".into(), "no-such-file.bin".into())]).is_err());
    }

    #[test]
    fn multipart_body_carries_a_file_under_its_field_name() {
        let path = std::env::temp_dir().join("vt-native-test-sheet.xlsx");
        std::fs::write(&path, b"PK\x03\x04").unwrap();
        let body = multipart_body("B", &[], &[("file".into(), path.clone())]).unwrap();
        let _ = std::fs::remove_file(&path);
        let head = b"--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"vt-native-test-sheet.xlsx\"\r\nContent-Type: application/octet-stream\r\n\r\nPK\x03\x04\r\n--B--\r\n";
        assert_eq!(body, head);
    }

    #[test]
    fn encodes_form_fields_and_reads_plain_or_json_errors() {
        let body = form_body(&[
            ("local_path".into(), r"C:\Videos\phim mới.mp4".into()),
            ("tgt".into(), "vi".into()),
            ("src".into(), "".into()),
        ]);
        assert_eq!(body, "local_path=C%3A%5CVideos%5Cphim%20m%E1%BB%9Bi.mp4&tgt=vi&src=");
        assert_eq!(error_message(&serde_json::json!({"error": "bad"}), "", "400"), "bad");
        assert_eq!(error_message(&serde_json::json!({"title": "Not Found", "status": 404}), "{\"title\":\"Not Found\"}", "404"), "Not Found");
        assert_eq!(error_message(&Value::Null, "Thiếu file video", "400"), "Thiếu file video");
        assert_eq!(error_message(&Value::Null, "   ", "503"), "503");
    }
}
