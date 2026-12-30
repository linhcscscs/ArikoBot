//! JSON-line daemon (`capture.exe serve`): reads 1 JSON request per line on stdin,
//! writes strictly 1 JSON response per line on stdout (never prints stray logs to stdout).
use crate::audio::AudioOptions;
use crate::recorder::{idle_status, RecordOptions, RecorderSession};
use crate::sources::list_sources;
use crate::wgc::{
    base64_encode, capture_one_frame, encode_png_bytes, parse_image_format, save_image, Region,
    ShotOptions, Target,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, BufRead, BufWriter, Write};
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    #[serde(default)]
    id: Value,
    cmd: String,
    #[serde(default)]
    target: Option<Target>,
    #[serde(default)]
    region: Option<Region>,
    #[serde(default)]
    cursor: Option<bool>,
    #[serde(default)]
    border: Option<bool>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    max_width: Option<u32>,
    #[serde(default)]
    out: Option<PathBuf>,
    #[serde(default)]
    fps: Option<u32>,
    #[serde(default)]
    audio: Option<AudioOptions>,
    #[serde(default)]
    record_cursor_log: Option<bool>,
    #[serde(default)]
    ffmpeg: Option<String>,
}

pub struct CaptureDaemon {
    session: Option<RecorderSession>,
}

impl CaptureDaemon {
    pub fn new() -> Self {
        Self { session: None }
    }

    fn ok(id: Value, data: Value) -> String {
        json!({ "id": id, "ok": true, "data": data }).to_string()
    }

    fn err(id: Value, code: &str, msg: impl Into<String>) -> String {
        json!({ "id": id, "ok": false, "code": code, "error": msg.into() }).to_string()
    }

    pub fn handle_line(&mut self, line: &str) -> String {
        let req: Request = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(e) => return Self::err(Value::Null, "CAPTURE_BAD_REQUEST", format!("JSON không hợp lệ: {e}")),
        };
        let id = req.id;

        match req.cmd.as_str() {
            "ping" => Self::ok(id, json!({ "pong": true })),
            "list" => match list_sources() {
                Ok(list) => Self::ok(id, serde_json::to_value(list).unwrap_or(Value::Null)),
                Err(e) => Self::err(id, "CAPTURE_LIST_FAILED", e),
            },
            "thumbnail" => {
                let target = req.target.unwrap_or(Target::Monitor { index: 0 });
                let opts = ShotOptions {
                    target,
                    region: req.region,
                    cursor: req.cursor.unwrap_or(false),
                    border: false,
                    max_width: Some(req.max_width.unwrap_or(320)),
                };
                match capture_one_frame(&opts) {
                    Ok(img) => {
                        if let Some(out) = req.out {
                            match save_image(&img, &out, image::ImageFormat::Png) {
                                Ok(()) => Self::ok(
                                    id,
                                    json!({
                                        "out": out.to_string_lossy(),
                                        "width": img.width(),
                                        "height": img.height(),
                                        "mime": "image/png",
                                    }),
                                ),
                                Err(e) => Self::err(id, "CAPTURE_SAVE_FAILED", e),
                            }
                        } else {
                            match encode_png_bytes(&img) {
                                Ok(bytes) => Self::ok(
                                    id,
                                    json!({
                                        "mime": "image/png",
                                        "base64": base64_encode(&bytes),
                                        "width": img.width(),
                                        "height": img.height(),
                                    }),
                                ),
                                Err(e) => Self::err(id, "CAPTURE_ENCODE_FAILED", e),
                            }
                        }
                    }
                    Err(e) => Self::err(id, "CAPTURE_THUMBNAIL_FAILED", e),
                }
            }
            "shot" => {
                let Some(out) = req.out else {
                    return Self::err(id, "CAPTURE_BAD_REQUEST", "Thiếu đường dẫn xuất ảnh (out)");
                };
                let fmt_str = req.format.unwrap_or_else(|| "png".into());
                let fmt = match parse_image_format(&fmt_str) {
                    Ok(f) => f,
                    Err(e) => return Self::err(id, "CAPTURE_BAD_FORMAT", e),
                };
                let opts = ShotOptions {
                    target: req.target.unwrap_or(Target::Monitor { index: 0 }),
                    region: req.region,
                    cursor: req.cursor.unwrap_or(false),
                    border: req.border.unwrap_or(false),
                    max_width: req.max_width,
                };
                match capture_one_frame(&opts).and_then(|img| {
                    save_image(&img, &out, fmt)?;
                    Ok(img)
                }) {
                    Ok(img) => Self::ok(
                        id,
                        json!({
                            "out": out.to_string_lossy(),
                            "width": img.width(),
                            "height": img.height(),
                            "format": fmt_str.to_ascii_lowercase(),
                        }),
                    ),
                    Err(e) => Self::err(id, "CAPTURE_SHOT_FAILED", e),
                }
            }
            "start" => {
                if self.session.is_some() {
                    return Self::err(id, "CAPTURE_ALREADY_RECORDING", "Đang có phiên quay màn hình chạy");
                }
                let Some(out) = req.out else {
                    return Self::err(id, "CAPTURE_BAD_REQUEST", "Thiếu đường dẫn lưu video (out)");
                };
                let opts = RecordOptions {
                    target: req.target.unwrap_or(Target::Monitor { index: 0 }),
                    region: req.region,
                    fps: req.fps.unwrap_or(30),
                    audio: req.audio.unwrap_or_default(),
                    cursor: req.cursor.unwrap_or(true),
                    border: req.border.unwrap_or(false),
                    record_cursor_log: req.record_cursor_log.unwrap_or(false),
                    out,
                    ffmpeg: req.ffmpeg,
                };
                match RecorderSession::start(opts) {
                    Ok(sess) => {
                        let st = sess.status();
                        self.session = Some(sess);
                        Self::ok(id, serde_json::to_value(st).unwrap_or(Value::Null))
                    }
                    Err(e) => Self::err(id, "CAPTURE_START_FAILED", e),
                }
            }
            "pause" => match self.session.as_ref() {
                Some(sess) => {
                    sess.pause();
                    Self::ok(id, serde_json::to_value(sess.status()).unwrap_or(Value::Null))
                }
                None => Self::err(id, "CAPTURE_NOT_RECORDING", "Không có phiên quay nào đang chạy"),
            },
            "resume" => match self.session.as_ref() {
                Some(sess) => {
                    sess.resume();
                    Self::ok(id, serde_json::to_value(sess.status()).unwrap_or(Value::Null))
                }
                None => Self::err(id, "CAPTURE_NOT_RECORDING", "Không có phiên quay nào đang chạy"),
            },
            "stop" => match self.session.take() {
                Some(sess) => match sess.stop() {
                    Ok(st) => Self::ok(id, serde_json::to_value(st).unwrap_or(Value::Null)),
                    Err(e) => Self::err(id, "CAPTURE_STOP_FAILED", e),
                },
                None => Self::err(id, "CAPTURE_NOT_RECORDING", "Không có phiên quay nào đang chạy"),
            },
            "status" => {
                let st = self.session.as_ref().map_or_else(idle_status, RecorderSession::status);
                Self::ok(id, serde_json::to_value(st).unwrap_or(Value::Null))
            }
            other => Self::err(id, "CAPTURE_UNKNOWN_CMD", format!("Lệnh không hỗ trợ: {other}")),
        }
    }
}

pub fn run_serve() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let mut daemon = CaptureDaemon::new();

    for line_res in stdin.lock().lines() {
        let line = line_res.map_err(|e| e.to_string())?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let resp = daemon.handle_line(trimmed);
        writeln!(out, "{resp}").map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
    }

    // Cleanly finalize any active recording if parent closes stdin
    if let Some(sess) = daemon.session.take() {
        let _ = sess.stop();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daemon_handles_ping_status_and_errors_as_single_json_line() {
        let mut d = CaptureDaemon::new();

        let ping: Value = serde_json::from_str(&d.handle_line(r#"{"id":1,"cmd":"ping"}"#)).unwrap();
        assert_eq!(ping["ok"], true);
        assert_eq!(ping["id"], 1);
        assert_eq!(ping["data"]["pong"], true);

        let st: Value = serde_json::from_str(&d.handle_line(r#"{"id":2,"cmd":"status"}"#)).unwrap();
        assert_eq!(st["ok"], true);
        assert_eq!(st["data"]["state"], "idle");

        let pause: Value = serde_json::from_str(&d.handle_line(r#"{"id":3,"cmd":"pause"}"#)).unwrap();
        assert_eq!(pause["ok"], false);
        assert_eq!(pause["code"], "CAPTURE_NOT_RECORDING");

        let bad: Value = serde_json::from_str(&d.handle_line("not json")).unwrap();
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["code"], "CAPTURE_BAD_REQUEST");

        let unk: Value = serde_json::from_str(&d.handle_line(r#"{"id":4,"cmd":"bogus"}"#)).unwrap();
        assert_eq!(unk["ok"], false);
        assert_eq!(unk["code"], "CAPTURE_UNKNOWN_CMD");
    }

    #[test]
    fn daemon_list_returns_monitors_windows_and_mics() {
        let mut d = CaptureDaemon::new();
        let resp = d.handle_line(r#"{"id":10,"cmd":"list"}"#);
        assert!(!resp.contains('\n'), "JSON-line response must not contain newlines");
        let v: Value = serde_json::from_str(&resp).unwrap();
        assert_eq!(v["ok"], true);
        assert!(v["data"]["monitors"].is_array());
        assert!(v["data"]["windows"].is_array());
        assert!(v["data"]["mics"].is_array());
    }
}
