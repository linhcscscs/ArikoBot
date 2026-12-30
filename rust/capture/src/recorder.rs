//! Screen & window recorder:
//! - Monotonic QPC pacing for VFR -> CFR A/V sync (holds last frame when minimized, letterboxes on resize)
//! - Hardware encoder preference: h264_nvenc -> h264_qsv -> h264_amf -> h264_mf -> libx264
//! - Crash-safe `.mkv.part` recording, atomically remuxed to `.mp4` on stop
//! - Optional `cursor.json` metadata log for Phase 2 Auto-Zoom
use crate::audio::{start_audio_tracks, AudioOptions, AudioTrack};
use crate::sources::target_origin;
use crate::wgc::{even_dim, letterbox_rgba, Region, StreamCapture, Target};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordOptions {
    pub target: Target,
    #[serde(default)]
    pub region: Option<Region>,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default)]
    pub audio: AudioOptions,
    #[serde(default = "default_true")]
    pub cursor: bool,
    #[serde(default)]
    pub border: bool,
    #[serde(default)]
    pub record_cursor_log: bool,
    pub out: PathBuf,
    #[serde(default)]
    pub ffmpeg: Option<String>,
}

fn default_fps() -> u32 {
    30
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordStatus {
    pub state: &'static str,
    pub elapsed_ms: u64,
    pub frames: u64,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub encoder: String,
    pub out: Option<String>,
    pub cursor_log: Option<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorEvent {
    pub t_ms: u64,
    pub x: i32,
    pub y: i32,
    pub left: bool,
    pub right: bool,
}

/// Monotonic Windows QPC timestamp in milliseconds.
pub fn qpc_now_ms() -> u64 {
    static FREQ: OnceLock<i64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| {
        let mut f = 0i64;
        let _ = unsafe { QueryPerformanceFrequency(&mut f) };
        f.max(1)
    });
    let mut counter = 0i64;
    let _ = unsafe { QueryPerformanceCounter(&mut counter) };
    ((counter.max(0) as u128 * 1000) / (freq as u128)) as u64
}

/// Resolve FFmpeg executable path: explicit option -> `VT_FFMPEG` env -> `ffmpeg` on PATH.
pub fn resolve_ffmpeg(explicit: Option<&str>) -> String {
    if let Some(p) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return p.to_string();
    }
    if let Ok(env_p) = std::env::var("VT_FFMPEG")
        && !env_p.trim().is_empty()
    {
        return env_p;
    }
    "ffmpeg".to_string()
}

/// Return available H.264 encoders from `ffmpeg -encoders` output in hardware priority order.
pub fn available_encoders(encoders_stdout: &str) -> Vec<&'static str> {
    const ORDER: [&str; 5] = ["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf", "libx264"];
    ORDER
        .into_iter()
        .filter(|&name| {
            encoders_stdout
                .lines()
                .any(|line| line.split_whitespace().any(|tok| tok == name))
        })
        .collect()
}

fn encoder_works_runtime(ffmpeg: &str, encoder: &str) -> bool {
    Command::new(ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=128x128:r=30:d=0.05",
            "-frames:v",
            "1",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            encoder,
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn probe_encoder(ffmpeg: &str) -> &'static str {
    static CACHED: OnceLock<&'static str> = OnceLock::new();
    *CACHED.get_or_init(|| {
        let listed = Command::new(ffmpeg)
            .args(["-hide_banner", "-encoders"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();

        for name in available_encoders(&listed) {
            if name == "libx264" || encoder_works_runtime(ffmpeg, name) {
                return name;
            }
        }
        "libx264"
    })
}

/// Derive crash-safe `.mkv.part` path from target output path.
pub fn part_video_path(out: &Path) -> PathBuf {
    let mut name = out.file_name().unwrap_or_default().to_os_string();
    name.push(".mkv.part");
    out.with_file_name(name)
}

/// Derive sidecar `.cursor.json` path from target output path.
pub fn cursor_log_path(out: &Path) -> PathBuf {
    let mut name = out.file_name().unwrap_or_default().to_os_string();
    name.push(".cursor.json");
    out.with_file_name(name)
}

fn spawn_ffmpeg_video(
    ffmpeg: &str,
    encoder: &str,
    width: u32,
    height: u32,
    fps: u32,
    part_path: &Path,
) -> Result<Child, String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
        &format!("{width}x{height}"),
        "-r",
        &fps.to_string(),
        "-i",
        "pipe:0",
        "-c:v",
        encoder,
        "-pix_fmt",
        "yuv420p",
    ]);
    if encoder == "libx264" {
        cmd.args(["-preset", "veryfast", "-crf", "23"]);
    }
    cmd.args(["-f", "matroska"])
        .arg(part_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    cmd.spawn()
        .map_err(|e| format!("Không khởi chạy được FFmpeg ({ffmpeg}): {e}"))
}

fn remux_to_final(
    ffmpeg: &str,
    part_video: &Path,
    audio_files: &[PathBuf],
    final_out: &Path,
) -> Result<(), String> {
    let tmp_out = {
        let mut s = final_out.file_name().unwrap_or_default().to_os_string();
        s.push(".tmp.mp4");
        final_out.with_file_name(s)
    };

    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(part_video);
    for af in audio_files {
        cmd.arg("-i").arg(af);
    }

    if audio_files.is_empty() {
        cmd.args(["-c:v", "copy", "-movflags", "+faststart", "-f", "mp4"])
            .arg(&tmp_out);
    } else if audio_files.len() == 1 {
        cmd.args([
            "-map", "0:v:0", "-map", "1:a:0", "-c:v", "copy", "-c:a", "aac", "-b:a", "192k",
            "-shortest", "-movflags", "+faststart", "-f", "mp4",
        ])
        .arg(&tmp_out);
    } else {
        // Mix multiple audio tracks (e.g. system + mic) cleanly into 1 stereo AAC track
        let filter = format!(
            "{}amix=inputs={}:duration=longest:dropout_transition=0[aout]",
            (1..=audio_files.len()).map(|i| format!("[{i}:a]")).collect::<String>(),
            audio_files.len()
        );
        cmd.args([
            "-filter_complex", &filter, "-map", "0:v:0", "-map", "[aout]", "-c:v", "copy", "-c:a",
            "aac", "-b:a", "192k", "-shortest", "-movflags", "+faststart", "-f", "mp4",
        ])
        .arg(&tmp_out);
    }

    let out = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Remux FFmpeg thất bại: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp_out);
        let msg = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Remux .part sang .mp4 lỗi: {}", msg.trim()));
    }

    if final_out.exists() {
        let _ = std::fs::remove_file(final_out);
    }
    std::fs::rename(&tmp_out, final_out)
        .map_err(|e| format!("Không thể đổi tên file hoàn chỉnh: {e}"))?;
    Ok(())
}

fn sample_cursor(origin: (i32, i32), t_ms: u64) -> CursorEvent {
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    let left = unsafe { (GetAsyncKeyState(i32::from(VK_LBUTTON.0)) as u16 & 0x8000) != 0 };
    let right = unsafe { (GetAsyncKeyState(i32::from(VK_RBUTTON.0)) as u16 & 0x8000) != 0 };
    CursorEvent {
        t_ms,
        x: pt.x - origin.0,
        y: pt.y - origin.1,
        left,
        right,
    }
}

pub struct RecorderSession {
    opts: RecordOptions,
    ffmpeg: String,
    encoder: String,
    width: u32,
    height: u32,
    fps: u32,
    part_video: PathBuf,
    warning: Option<String>,
    stop_flag: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    elapsed_ms: Arc<AtomicU64>,
    cursor_events: Arc<Mutex<Vec<CursorEvent>>>,
    capture: StreamCapture,
    audio_tracks: Vec<AudioTrack>,
    pacer: Option<JoinHandle<Result<(), String>>>,
}

impl RecorderSession {
    pub fn start(opts: RecordOptions) -> Result<Self, String> {
        let fps = opts.fps.clamp(1, 120);
        if let Some(parent) = opts.out.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Không tạo được thư mục xuất video: {e}"))?;
        }

        let ffmpeg = resolve_ffmpeg(opts.ffmpeg.as_deref());
        let capture = StreamCapture::start(&opts.target, opts.region, opts.cursor, opts.border)?;

        // Wait up to 3s for first frame to lock output resolution
        let deadline = qpc_now_ms().saturating_add(3000);
        let first = loop {
            if let Ok(g) = capture.latest.lock()
                && let Some(lf) = g.as_ref()
            {
                break (lf.width, lf.height, lf.rgba.clone());
            }
            if qpc_now_ms() >= deadline {
                return Err("Quá thời gian chờ khung hình đầu tiên từ WGC".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        };

        let enc_w = even_dim(first.0);
        let enc_h = even_dim(first.1);
        let part_video = part_video_path(&opts.out);

        let preferred = probe_encoder(&ffmpeg);
        let (child, encoder) = match spawn_ffmpeg_video(&ffmpeg, preferred, enc_w, enc_h, fps, &part_video) {
            Ok(c) => (c, preferred.to_string()),
            Err(_) if preferred != "libx264" => {
                let c = spawn_ffmpeg_video(&ffmpeg, "libx264", enc_w, enc_h, fps, &part_video)?;
                (c, "libx264".to_string())
            }
            Err(e) => return Err(e),
        };

        let stop_flag = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(AtomicU64::new(0));
        let elapsed_ms = Arc::new(AtomicU64::new(0));
        let cursor_events = Arc::new(Mutex::new(Vec::new()));

        let (audio_tracks, warning) = start_audio_tracks(&opts.audio, &part_video, Arc::clone(&paused));

        let latest_arc = Arc::clone(&capture.latest);
        let stop_thr = Arc::clone(&stop_flag);
        let paused_thr = Arc::clone(&paused);
        let frames_thr = Arc::clone(&frames);
        let elapsed_thr = Arc::clone(&elapsed_ms);
        let cursor_thr = Arc::clone(&cursor_events);
        let record_cursor = opts.record_cursor_log;
        let origin = target_origin(&opts.target);
        let initial_frame = letterbox_rgba(&first.2, first.0, first.1, enc_w, enc_h);

        let pacer = std::thread::spawn(move || -> Result<(), String> {
            let mut child = child;
            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| "Không mở được stdin của FFmpeg".to_string())?;
            let mut last_rgba = initial_frame;
            let frame_interval_ms = 1000.0 / f64::from(fps);
            let mut recorded_frames = 0u64;
            let mut active_start_qpc = qpc_now_ms();
            let mut accumulated_ms = 0u64;
            let mut was_paused = false;

            while !stop_thr.load(Ordering::Relaxed) {
                let is_paused = paused_thr.load(Ordering::Relaxed);
                let now = qpc_now_ms();
                if is_paused {
                    if !was_paused {
                        accumulated_ms = accumulated_ms.saturating_add(now.saturating_sub(active_start_qpc));
                        elapsed_thr.store(accumulated_ms, Ordering::Relaxed);
                        was_paused = true;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                if was_paused {
                    active_start_qpc = now;
                    was_paused = false;
                }

                let total_ms = accumulated_ms.saturating_add(now.saturating_sub(active_start_qpc));
                elapsed_thr.store(total_ms, Ordering::Relaxed);

                let target_frames = ((total_ms as f64) / frame_interval_ms).floor() as u64 + 1;
                if recorded_frames < target_frames {
                    if let Ok(g) = latest_arc.lock()
                        && let Some(lf) = g.as_ref()
                        && lf.width > 0
                        && lf.height > 0
                    {
                        last_rgba = letterbox_rgba(&lf.rgba, lf.width, lf.height, enc_w, enc_h);
                    }
                    // Catch up at most 4 duplicate ticks per wakeup to keep VFR -> CFR synced cleanly
                    let emit = (target_frames - recorded_frames).min(4);
                    for _ in 0..emit {
                        if stdin.write_all(&last_rgba).is_err() {
                            drop(stdin);
                            let detail = child
                                .wait_with_output()
                                .ok()
                                .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "pipe closed".to_string());
                            return Err(format!("FFmpeg đóng pipe sớm khi đang ghi video: {detail}"));
                        }
                        recorded_frames += 1;
                        frames_thr.store(recorded_frames, Ordering::Relaxed);
                    }
                    if record_cursor
                        && let Ok(mut ev) = cursor_thr.lock()
                    {
                        ev.push(sample_cursor(origin, total_ms));
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }

            drop(stdin);
            let output = child.wait_with_output().map_err(|e| format!("Chờ FFmpeg lỗi: {e}"))?;
            if !output.status.success() {
                let err = String::from_utf8_lossy(&output.stderr);
                return Err(format!("FFmpeg kết thúc lỗi: {}", err.trim()));
            }
            Ok(())
        });

        Ok(Self {
            opts,
            ffmpeg,
            encoder,
            width: enc_w,
            height: enc_h,
            fps,
            part_video,
            warning,
            stop_flag,
            paused,
            frames,
            elapsed_ms,
            cursor_events,
            capture,
            audio_tracks,
            pacer: Some(pacer),
        })
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
    }

    pub fn status(&self) -> RecordStatus {
        let bytes = std::fs::metadata(&self.part_video).map(|m| m.len()).unwrap_or(0);
        RecordStatus {
            state: if self.paused.load(Ordering::Relaxed) { "paused" } else { "recording" },
            elapsed_ms: self.elapsed_ms.load(Ordering::Relaxed),
            frames: self.frames.load(Ordering::Relaxed),
            bytes,
            width: self.width,
            height: self.height,
            fps: self.fps,
            encoder: self.encoder.clone(),
            out: Some(self.opts.out.to_string_lossy().into_owned()),
            cursor_log: self
                .opts
                .record_cursor_log
                .then(|| cursor_log_path(&self.opts.out).to_string_lossy().into_owned()),
            warning: self.warning.clone(),
        }
    }

    pub fn stop(mut self) -> Result<RecordStatus, String> {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.capture.stop();

        let pacer_res = self
            .pacer
            .take()
            .map(|h| h.join().map_err(|_| "Thread ghi hình gặp panic".to_string())?)
            .transpose()?;
        let _ = pacer_res;

        let mut audio_files = Vec::new();
        for track in self.audio_tracks.drain(..) {
            if let Some(p) = track.stop() {
                audio_files.push(p);
            }
        }

        let remux_res = remux_to_final(&self.ffmpeg, &self.part_video, &audio_files, &self.opts.out);
        let _ = std::fs::remove_file(&self.part_video);
        for af in &audio_files {
            let _ = std::fs::remove_file(af);
        }
        remux_res?;

        let cursor_out = if self.opts.record_cursor_log {
            let p = cursor_log_path(&self.opts.out);
            if let Ok(ev) = self.cursor_events.lock() {
                let json = serde_json::to_string(&*ev).map_err(|e| e.to_string())?;
                std::fs::write(&p, json).map_err(|e| format!("Ghi cursor.json thất bại: {e}"))?;
            }
            Some(p.to_string_lossy().into_owned())
        } else {
            None
        };

        let bytes = std::fs::metadata(&self.opts.out).map(|m| m.len()).unwrap_or(0);
        Ok(RecordStatus {
            state: "idle",
            elapsed_ms: self.elapsed_ms.load(Ordering::Relaxed),
            frames: self.frames.load(Ordering::Relaxed),
            bytes,
            width: self.width,
            height: self.height,
            fps: self.fps,
            encoder: self.encoder,
            out: Some(self.opts.out.to_string_lossy().into_owned()),
            cursor_log: cursor_out,
            warning: self.warning,
        })
    }
}

pub fn idle_status() -> RecordStatus {
    RecordStatus {
        state: "idle",
        elapsed_ms: 0,
        frames: 0,
        bytes: 0,
        width: 0,
        height: 0,
        fps: 0,
        encoder: String::new(),
        out: None,
        cursor_log: None,
        warning: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qpc_now_ms_is_monotonic() {
        let a = qpc_now_ms();
        std::thread::sleep(Duration::from_millis(5));
        let b = qpc_now_ms();
        assert!(b >= a, "QPC went backwards: {a} -> {b}");
    }

    #[test]
    fn available_encoders_respects_hardware_priority() {
        let nv = " V..... h264_nvenc NVIDIA NVENC\n V..... libx264 x264\n";
        assert_eq!(available_encoders(nv), vec!["h264_nvenc", "libx264"]);
        let qsv = " V..... h264_qsv Intel QSV\n V..... h264_amf AMD AMF\n";
        assert_eq!(available_encoders(qsv), vec!["h264_qsv", "h264_amf"]);
        let amf = " V..... h264_amf AMD AMF\n V..... h264_mf MF\n";
        assert_eq!(available_encoders(amf), vec!["h264_amf", "h264_mf"]);
        let cpu = " V..... libx264 software\n";
        assert_eq!(available_encoders(cpu), vec!["libx264"]);
        assert!(available_encoders("").is_empty());
    }

    #[test]
    fn part_and_cursor_paths_preserve_directory() {
        let out = Path::new(r"C:\tmp\demo.mp4");
        assert_eq!(part_video_path(out), Path::new(r"C:\tmp\demo.mp4.mkv.part"));
        assert_eq!(cursor_log_path(out), Path::new(r"C:\tmp\demo.mp4.cursor.json"));
    }
}
