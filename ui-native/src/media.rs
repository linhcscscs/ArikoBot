//! Plays a video or sound file with the ffmpeg the app already ships: one process decodes frames, one decodes
//! sound, cpal plays it and its sample count is the clock. Seeking = opening again at another time.
//! shortcut: the picture is always fitted into 640x360 and the frame rate fixed at 25; read them with a probe if that shows.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 360;
const FPS: u64 = 25;

/// A decoder process that dies with its owner, also when opening the player fails half way.
struct Decoder(Child);

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Tracks background media operations (opening, probing, dropping decoders) so app quit can wait
/// until every ffmpeg child has been killed and reaped without blocking the UI thread during normal use.
#[derive(Clone, Default)]
pub struct Tracker(Arc<(Mutex<usize>, Condvar)>);

pub struct OpGuard(Tracker);

impl Tracker {
    pub fn start(&self) -> OpGuard {
        let (lock, _) = &*self.0;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        OpGuard(self.clone())
    }

    pub fn wait(&self, limit: Duration) {
        let (lock, cvar) = &*self.0;
        let deadline = Instant::now() + limit;
        let mut count = lock.lock().unwrap_or_else(|e| e.into_inner());
        while *count > 0 {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (next, res) = cvar.wait_timeout(count, rem).unwrap_or_else(|e| e.into_inner());
            count = next;
            if res.timed_out() {
                break;
            }
        }
    }
}

impl Drop for OpGuard {
    fn drop(&mut self) {
        let (lock, cvar) = &*(self.0).0;
        let mut count = lock.lock().unwrap_or_else(|e| e.into_inner());
        *count = count.saturating_sub(1);
        if *count == 0 {
            cvar.notify_all();
        }
    }
}

pub struct Player {
    stream: cpal::Stream,
    frames: Receiver<Vec<u8>>,
    _decoders: [Decoder; 2],
    frames_over: bool,
    sound_over: Arc<AtomicBool>,
    shown: u64,
    current: Option<Arc<RenderImage>>,
    played: Arc<AtomicU64>,
    rate: u64,
    from: f64,
}

fn no_console(command: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000); // no console window
    #[cfg(not(windows))]
    let _ = command;
}

fn ffmpeg_in(dir: &Path) -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| {
                        let lower = n.to_ascii_lowercase();
                        lower.starts_with("ffmpeg") && lower.ends_with(".exe")
                    })
                    .unwrap_or(false)
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}

fn resolve_ffmpeg(env_var: Option<&OsStr>, exe_dir: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = env_var.filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    if let Some(dir) = exe_dir {
        let binaries = dir.join("python-rt").join("Lib").join("site-packages").join("imageio_ffmpeg").join("binaries");
        if let Some(found) = ffmpeg_in(&binaries) {
            return Ok(found);
        }
    }
    Err("FFMPEG_NOT_FOUND_SET_VT_FFMPEG".into())
}

/// Path to ffmpeg: env `VT_FFMPEG`, else `python-rt/Lib/site-packages/imageio_ffmpeg/binaries/ffmpeg*.exe` beside the exe.
pub fn ffmpeg_path() -> Result<PathBuf, String> {
    let env_var = std::env::var_os("VT_FFMPEG");
    let exe = std::env::current_exe().ok();
    resolve_ffmpeg(env_var.as_deref(), exe.as_deref().and_then(Path::parent))
}

fn parse_duration(stderr: &str) -> Option<f64> {
    let rest = stderr.split("Duration:").nth(1)?;
    let token = rest.split(',').next()?.trim();
    let mut parts = token.split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let total = hours * 3600.0 + minutes * 60.0 + seconds;
    (total.is_finite() && total > 0.0).then_some(total)
}

/// Probes the length of a media file in seconds using ffmpeg's metadata output,
/// stopping early and killing ffmpeg if `cancel` is set or `timeout` elapses.
pub fn probe_duration_cancelable(exe: &Path, file: &Path, cancel: &AtomicBool, timeout: Duration) -> Option<f64> {
    if cancel.load(Relaxed) {
        return None;
    }
    let mut command = Command::new(exe);
    command.args(["-nostdin", "-i"]).arg(file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    no_console(&mut command);
    let mut decoder = Decoder(command.spawn().ok()?);
    let mut stderr = decoder.0.stderr.take()?;
    let reader = std::thread::spawn(move || {
        const MAX_STDERR: usize = 64 * 1024;
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match stderr.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = MAX_STDERR.saturating_sub(out.len());
                    if room > 0 {
                        out.extend_from_slice(&buf[..n.min(room)]);
                    }
                }
            }
        }
        out
    });
    let started = Instant::now();
    loop {
        if cancel.load(Relaxed) || started.elapsed() >= timeout {
            drop(decoder);
            let _ = reader.join();
            return None;
        }
        match decoder.0.try_wait() {
            Ok(Some(_)) => {
                let bytes = reader.join().unwrap_or_default();
                return parse_duration(&String::from_utf8_lossy(&bytes));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                drop(decoder);
                let _ = reader.join();
                return None;
            }
        }
    }
}

/// Probes the length of a media file in seconds using ffmpeg's metadata output.
pub fn probe_duration(exe: &Path, file: &Path) -> Option<f64> {
    probe_duration_cancelable(exe, file, &AtomicBool::new(false), Duration::from_secs(15))
}

fn ffmpeg(exe: &Path, file: &Path, from: f64, output: &[&str]) -> Result<Decoder, String> {
    let mut command = Command::new(exe);
    command.args(["-v", "quiet", "-nostdin", "-ss", &from.to_string(), "-i"]).arg(file).args(output).arg("-");
    no_console(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map(Decoder)
        .map_err(|e| format!("ffmpeg: {e}"))
}

/// Frames as they are decoded; a short queue, so the decoder waits for the screen.
fn frames_of(mut out: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, receive) = sync_channel(8);
    std::thread::spawn(move || loop {
        let mut frame = vec![0; (WIDTH * HEIGHT * 4) as usize];
        if out.read_exact(&mut frame).is_err() || send.send(frame).is_err() {
            break;
        }
    });
    receive
}

fn picture(filter_size: (u32, u32)) -> String {
    let (w, h) = filter_size;
    format!("fps={FPS},scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2")
}

impl Player {
    /// Opens a video/audio player, aborting and killing any spawned ffmpeg processes if `cancel` is set.
    pub fn open_cancelable(exe: &Path, file: &Path, from: f64, cancel: &AtomicBool) -> Result<Self, String> {
        if cancel.load(Relaxed) {
            return Err(String::new());
        }
        let from = if from.is_finite() && from > 0.0 { from } else { 0.0 };
        let device = cpal::default_host().default_output_device().ok_or("NO_SOUND_OUTPUT_DEVICE")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        if config.sample_format() != cpal::SampleFormat::F32 {
            return Err("SOUND_DEVICE_NEEDS_32_BIT_FLOAT".into());
        }
        let (rate, channels) = (config.sample_rate(), config.channels() as usize);
        if rate == 0 || channels == 0 {
            return Err("NO_SOUND_OUTPUT_DEVICE".into());
        }
        if cancel.load(Relaxed) {
            return Err(String::new());
        }

        let filter = picture((WIDTH, HEIGHT));
        let mut video = ffmpeg(exe, file, from, &["-an", "-vf", &filter, "-f", "rawvideo", "-pix_fmt", "bgra"])?;
        let frames = frames_of(video.0.stdout.take().expect("piped"));
        if cancel.load(Relaxed) {
            return Err(String::new());
        }
        let mut audio = ffmpeg(exe, file, from, &["-vn", "-f", "f32le", "-ar", &rate.to_string(), "-ac", &channels.to_string()])?;
        let mut sound = audio.0.stdout.take().expect("piped");

        let queue = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let ended = Arc::new(AtomicBool::new(false));
        let played = Arc::new(AtomicU64::new(0));
        let (fill, done) = (queue.clone(), ended.clone());
        let sound_over = ended.clone();
        std::thread::spawn(move || {
            let mut bytes = [0; 16384];
            loop {
                // two seconds ahead is plenty; a dropped player ends the pipe, which ends this thread
                while fill.lock().unwrap_or_else(|e| e.into_inner()).len() > rate as usize * channels * 2 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    if Arc::strong_count(&fill) == 1 {
                        return;
                    }
                }
                if sound.read_exact(&mut bytes).is_err() {
                    // shortcut: the last partial block (< 0.1 s) is dropped
                    break;
                }
                fill.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .extend(bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
            }
            done.store(true, Relaxed);
        });
        let clock = played.clone();
        let stream = device
            .build_output_stream(
                config.config(),
                move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    // the clock waits for the decoder, but runs on once the sound is over or there is none
                    if !q.is_empty() || ended.load(Relaxed) {
                        clock.fetch_add((out.len() / channels) as u64, Relaxed);
                    }
                    out.iter_mut().for_each(|s| *s = q.pop_front().unwrap_or(0.0));
                },
                |_| {},
                None,
            )
            .map_err(|e| e.to_string())?;
        if cancel.load(Relaxed) {
            return Err(String::new());
        }
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { stream, frames, _decoders: [video, audio], frames_over: false, sound_over, shown: 0, current: None, played, rate: rate.into(), from })
    }

    /// The file has been played to its end: the sound is over and so is the last picture.
    pub fn finished(&self) -> bool {
        self.frames_over && self.sound_over.load(Relaxed)
    }

    /// Where in the file it is, in seconds.
    pub fn time(&self) -> f64 {
        self.from + self.played.load(Relaxed) as f64 / self.rate as f64
    }

    pub fn pause(&self, paused: bool) {
        let _ = if paused { self.stream.pause() } else { self.stream.play() };
    }

    /// The picture for now, and the one it replaced (give that to `cx.drop_image`, or the GPU keeps every frame).
    pub fn frame(&mut self) -> (Option<Arc<RenderImage>>, Option<Arc<RenderImage>>) {
        let due = self.played.load(Relaxed) * FPS / self.rate + 1;
        let mut latest = None;
        while self.shown < due {
            match self.frames.try_recv() {
                Ok(bytes) => latest = Some(bytes),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.frames_over = true;
                    break;
                }
            }
            self.shown += 1;
        }
        let old = latest.and_then(|bytes| {
            // the bytes are already BGRA, which is what RenderImage draws
            let pixels = RgbaImage::from_raw(WIDTH, HEIGHT, bytes).expect("frame size");
            self.current.replace(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
        });
        (self.current.clone(), old)
    }

    /// Takes the last shown picture so the caller can hand it to `cx.drop_image` before dropping the player.
    pub fn take_image(&mut self) -> Option<Arc<RenderImage>> {
        self.current.take()
    }
}

/// Converts raw little-endian `f32` bytes into samples, carrying any 1..3 leftover bytes across reads.
fn decode_f32le(chunk: &[u8], carry: &mut [u8; 4], carry_len: &mut usize) -> Vec<f32> {
    let mut out = Vec::with_capacity((chunk.len() + *carry_len) / 4);
    let mut rest = chunk;
    if *carry_len > 0 {
        let need = 4 - *carry_len;
        if rest.len() < need {
            carry[*carry_len..*carry_len + rest.len()].copy_from_slice(rest);
            *carry_len += rest.len();
            return out;
        }
        carry[*carry_len..4].copy_from_slice(&rest[..need]);
        out.push(f32::from_le_bytes(*carry));
        *carry_len = 0;
        rest = &rest[need..];
    }
    let full = rest.len() / 4 * 4;
    out.extend(rest[..full].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
    let rem = rest.len() - full;
    if rem > 0 {
        carry[..rem].copy_from_slice(&rest[full..]);
        *carry_len = rem;
    }
    out
}

/// Plays a short sound clip (e.g. a voice preview MP3) from memory via one ffmpeg decoder and cpal.
pub struct Sound {
    _stream: cpal::Stream,
    _decoder: Decoder,
    drained: Arc<AtomicBool>,
}

impl Sound {
    /// Decodes and plays a short sound clip from memory, aborting and killing ffmpeg if `cancel` is set.
    pub fn play_bytes_cancelable(exe: &Path, bytes: Vec<u8>, cancel: &AtomicBool) -> Result<Self, String> {
        if cancel.load(Relaxed) {
            return Err(String::new());
        }
        if bytes.is_empty() {
            return Err("THIS_VOICE_HAS_NO_PREVIEW".into());
        }
        let device = cpal::default_host().default_output_device().ok_or("NO_SOUND_OUTPUT_DEVICE")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        if config.sample_format() != cpal::SampleFormat::F32 {
            return Err("SOUND_DEVICE_NEEDS_32_BIT_FLOAT".into());
        }
        let (rate, channels) = (config.sample_rate(), config.channels() as usize);
        if rate == 0 || channels == 0 {
            return Err("NO_SOUND_OUTPUT_DEVICE".into());
        }
        if cancel.load(Relaxed) {
            return Err(String::new());
        }

        let mut command = Command::new(exe);
        command
            .args([
                "-v",
                "quiet",
                "-i",
                "pipe:0",
                "-vn",
                "-f",
                "f32le",
                "-ar",
                &rate.to_string(),
                "-ac",
                &channels.to_string(),
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        no_console(&mut command);
        let mut decoder = Decoder(command.spawn().map_err(|e| format!("ffmpeg: {e}"))?);
        let mut stdin = decoder.0.stdin.take().expect("piped");
        let mut stdout = decoder.0.stdout.take().expect("piped");

        std::thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
        });

        let queue = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let decoded_done = Arc::new(AtomicBool::new(false));
        let drained = Arc::new(AtomicBool::new(false));
        let (fill, done) = (queue.clone(), decoded_done.clone());
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let mut carry = [0u8; 4];
            let mut carry_len = 0usize;
            loop {
                while fill.lock().unwrap_or_else(|e| e.into_inner()).len() > rate as usize * channels * 2 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    if Arc::strong_count(&fill) == 1 {
                        return;
                    }
                }
                match stdout.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let samples = decode_f32le(&buf[..n], &mut carry, &mut carry_len);
                        if !samples.is_empty() {
                            fill.lock().unwrap_or_else(|e| e.into_inner()).extend(samples);
                        }
                    }
                }
            }
            done.store(true, Relaxed);
        });

        let callback_done = decoded_done.clone();
        let callback_drained = drained.clone();
        let stream = device
            .build_output_stream(
                config.config(),
                move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    for s in out.iter_mut() {
                        *s = q.pop_front().unwrap_or(0.0);
                    }
                    if q.is_empty() && callback_done.load(Relaxed) {
                        callback_drained.store(true, Relaxed);
                    }
                },
                |_| {},
                None,
            )
            .map_err(|e| e.to_string())?;
        if cancel.load(Relaxed) {
            return Err(String::new());
        }
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { _stream: stream, _decoder: decoder, drained })
    }

    /// True once all decoded samples have finished playing out of the sound device.
    pub fn finished(&self) -> bool {
        self.drained.load(Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_frames_of_the_asked_size() {
        let exe = std::env::var("VT_FFMPEG").unwrap_or_else(|_| "ffmpeg".into());
        let filter = picture((WIDTH, HEIGHT));
        let mut command = Command::new(&exe);
        command.args(["-v", "quiet", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=10:duration=1", "-vf", &filter, "-f", "rawvideo", "-pix_fmt", "bgra", "-"]);
        let mut child = command.stdout(Stdio::piped()).spawn().expect("ffmpeg (set VT_FFMPEG)");
        let got: Vec<_> = frames_of(child.stdout.take().unwrap()).iter().collect();
        child.wait().unwrap();
        assert_eq!(got.len(), FPS as usize);
    }

    #[test]
    fn resolves_ffmpeg_from_env_or_beside_exe() {
        let env = OsStr::new(r"C:\custom\ffmpeg.exe");
        assert_eq!(resolve_ffmpeg(Some(env), None).unwrap(), PathBuf::from(r"C:\custom\ffmpeg.exe"));

        let base = std::env::temp_dir().join(format!("vt-media-test-{}", std::process::id()));
        let bins = base.join("python-rt").join("Lib").join("site-packages").join("imageio_ffmpeg").join("binaries");
        std::fs::create_dir_all(&bins).unwrap();
        std::fs::write(bins.join("readme.txt"), b"x").unwrap();
        assert!(resolve_ffmpeg(Some(OsStr::new("")), Some(&base)).is_err());

        let bundled = bins.join("ffmpeg-win64-v4.2.2.exe");
        std::fs::write(&bundled, b"x").unwrap();
        assert_eq!(resolve_ffmpeg(Some(OsStr::new("")), Some(&base)).unwrap(), bundled);
        assert_eq!(resolve_ffmpeg(None, Some(&base)).unwrap(), bundled);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_ffmpeg_duration_lines() {
        let sample = "Input #0, mov,mp4\n  Duration: 00:01:23.45, start: 0.000000, bitrate: 512 kb/s\n";
        assert!((parse_duration(sample).unwrap() - 83.45).abs() < 1e-6);
        assert!((parse_duration("  Duration: 01:02:03.50, start: 0").unwrap() - 3723.5).abs() < 1e-6);
        assert_eq!(parse_duration("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(parse_duration("  Duration: 00:00:00.00, start: 0"), None);
        assert_eq!(parse_duration("no metadata"), None);
    }

    #[test]
    fn decodes_f32le_across_unaligned_chunks() {
        let expected = [0.25f32, -0.5f32, 1.0f32, -0.125f32];
        let raw: Vec<u8> = expected.iter().flat_map(|f| f.to_le_bytes()).collect();
        let mut carry = [0u8; 4];
        let mut carry_len = 0;
        let mut got = Vec::new();
        for piece in [&raw[..1], &raw[1..3], &raw[3..7], &raw[7..10], &raw[10..]] {
            got.extend(decode_f32le(piece, &mut carry, &mut carry_len));
        }
        assert_eq!(carry_len, 0);
        assert_eq!(got, expected);
    }

    #[test]
    fn cancelable_helpers_short_circuit_when_cancelled() {
        let cancelled = AtomicBool::new(true);
        let dummy = Path::new("definitely-missing-ffmpeg");
        assert_eq!(probe_duration_cancelable(dummy, dummy, &cancelled, Duration::from_secs(5)), None);
        assert!(Player::open_cancelable(dummy, dummy, 0.0, &cancelled).is_err());
        assert!(Sound::play_bytes_cancelable(dummy, vec![1, 2, 3, 4], &cancelled).is_err());
    }

    #[test]
    fn tracker_waits_for_in_flight_operations() {
        let tracker = Tracker::default();
        let guard = tracker.start();
        let finished = Arc::new(AtomicBool::new(false));
        let flag = finished.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            flag.store(true, Relaxed);
            drop(guard);
        });
        tracker.wait(Duration::from_secs(2));
        assert!(finished.load(Relaxed));
    }
}
