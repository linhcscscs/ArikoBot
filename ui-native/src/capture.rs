//! Native capture for the two live pages (docs/specs/gpui-18.md §1), kept out of `media.rs` and
//! `recorder.rs` so those files stay untouched: base64 (no crate for it), the sentence segmenter
//! ported from `frontend/src/lib/utterance.js`, a cpal sound source that works for both the
//! microphone and the speakers (loopback = `build_input_stream` on an OUTPUT device with its output
//! config — cpal turns on `AUDCLNT_STREAMFLAGS_LOOPBACK` itself), the SAPI5 reader that speaks the
//! translations, and a BitBlt grab of the whole desktop for the screen page.
//! Nothing on the non-Windows side beyond the sound source: everything else answers with a plain error.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

pub use crate::recorder::mono_mix;

/// The rate the server's voice worker reads at (`utterance.js` RATE, `arikobot/voice.py`).
pub const RATE: usize = 16000;
/// Samples per frame fed to the segmenter — the size the web's ScriptProcessor used, so the
/// `level` thresholds mean the same thing on both interfaces.
pub const FRAME: usize = 4096;
/// A queue longer than this drops its oldest sentence (LiveVoicePage.jsx:105).
pub const QUEUE_MAX: usize = 3;

/// Standard base64 with `=` padding, no line breaks — the server reads it with `Convert.FromBase64String`
/// and Python's `b64decode`, both of which want exactly this.
const T64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T64[(n >> 18) as usize & 63] as char);
        out.push(T64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T64[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Averages windows of `from/to` samples down to `to` Hz. The output is `input.len() * to / from`
/// samples long; Whisper tolerates the slight pitch drift of box averaging (spec §1.1).
pub fn resample_mono(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == 0 || to == 0 || input.is_empty() {
        return Vec::new();
    }
    if from == to {
        return input.to_vec();
    }
    let out_len = input.len() * to as usize / from as usize;
    let step = from as f64 / to as f64;
    (0..out_len)
        .map(|i| {
            let lo = (i as f64 * step).floor() as usize;
            let hi = (((i + 1) as f64 * step).floor() as usize).clamp(lo + 1, input.len());
            let win = &input[lo.min(hi - 1)..hi];
            win.iter().sum::<f32>() / win.len() as f32
        })
        .collect()
}

/// Float samples in -1..1 to little-endian 16-bit PCM bytes, clamped like `pcm()` in utterance.js
/// (rounding like `recorder.rs`, a whisker apart from the web's truncation — out of hearing range).
pub fn pcm16(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .map(|&s| (s.clamp(-1.0, 1.0) * 32767.0).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16)
        .flat_map(i16::to_le_bytes)
        .collect()
}

/// Port of `segmenter()` in utterance.js: feed frames of any length at RATE, get back the samples
/// of one finished sentence when a pause of `pause` seconds ends it, at the `max`-second ceiling,
/// or nothing. Sentences whose voiced part is shorter than `min` are dropped whole. One frame of
/// silence before the first word is kept as the start of the sentence.
pub struct Segmenter {
    threshold: f32,
    pause: f64,
    min: f64,
    max: f64,
    parts: Vec<Vec<f32>>,
    voiced: f64,
    quiet: f64,
    length: f64,
    before: Option<Vec<f32>>,
}

impl Segmenter {
    pub fn new(threshold: f32) -> Self {
        Self { threshold, pause: 0.6, min: 0.4, max: 10.0, parts: Vec::new(), voiced: 0., quiet: 0., length: 0., before: None }
    }

    pub fn feed(&mut self, frame: &[f32]) -> Option<Vec<f32>> {
        if frame.is_empty() {
            return None;
        }
        let rms = (frame.iter().map(|v| v * v).sum::<f32>() / frame.len() as f32).sqrt();
        let loud = rms > self.threshold;
        let seconds = frame.len() as f64 / RATE as f64;
        if self.parts.is_empty() {
            if !loud {
                self.before = Some(frame.to_vec());
                return None;
            }
            if let Some(lead) = self.before.take() {
                self.length += lead.len() as f64 / RATE as f64;
                self.parts.push(lead);
            }
        }
        self.length += seconds;
        self.parts.push(frame.to_vec());
        if loud {
            self.voiced += seconds;
            self.quiet = 0.;
        } else {
            self.quiet += seconds;
        }
        if self.quiet < self.pause && self.length < self.max {
            return None;
        }
        // emptied in both cases, like `parts = []` in utterance.js: a dropped noise must not lead the next sentence
        let parts = std::mem::take(&mut self.parts);
        let done = (self.voiced >= self.min).then_some(parts);
        self.voiced = 0.;
        self.quiet = 0.;
        self.length = 0.;
        self.before = None;
        done.map(|chunks| chunks.concat())
    }
}

/// Which sound a live session listens to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SourceKind {
    /// The default microphone, like the web's `getUserMedia({audio:true})`.
    Mic,
    /// What the speakers are playing: the same input stream built on the output device (spec §1.1).
    Loopback,
}

/// A running capture. The callback appends interleaved f32 for the page to `take` on its tick;
/// while `skip` is set the callback drops the sound (our own reading must not be heard again,
/// LiveVoicePage.jsx:100). Ten seconds at most are kept, so a stalled page drops old sound, not new.
pub struct LiveSource {
    stream: cpal::Stream,
    buf: Arc<Mutex<Vec<f32>>>,
    pub channels: usize,
    pub rate: u32,
    pub skip: Arc<AtomicBool>,
}

impl LiveSource {
    pub fn start(kind: SourceKind) -> Result<Self, String> {
        let host = cpal::default_host();
        let (device, config, missing_code) = match kind {
            SourceKind::Mic => {
                let device = host.default_input_device().ok_or("NO_SOUND_INPUT_DEVICE")?;
                let config = device.default_input_config().map_err(|e| e.to_string())?;
                (device, config, "NO_SOUND_INPUT_DEVICE")
            }
            SourceKind::Loopback => {
                // a render device answers nothing to `default_input_config` (cpal device.rs:732),
                // so the mix format comes from the output config and the stream is still an input one
                let device = host.default_output_device().ok_or("NO_SOUND_OUTPUT_DEVICE")?;
                let config = device.default_output_config().map_err(|e| e.to_string())?;
                (device, config, "NO_SOUND_OUTPUT_DEVICE")
            }
        };
        if config.sample_format() != cpal::SampleFormat::F32 {
            return Err("SOUND_DEVICE_NEEDS_32_BIT_FLOAT".into());
        }
        let (rate, channels) = (config.sample_rate(), config.channels() as usize);
        if rate == 0 || channels == 0 {
            return Err(missing_code.into());
        }
        let buf = Arc::new(Mutex::new(Vec::<f32>::new()));
        let sink = buf.clone();
        let skip = Arc::new(AtomicBool::new(false));
        let skipping = skip.clone();
        let cap = 10 * rate as usize * channels.max(1);
        let stream = device
            .build_input_stream(
                config.config(),
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    if skipping.load(Relaxed) {
                        return;
                    }
                    let mut q = sink.lock().unwrap_or_else(|e| e.into_inner());
                    let over = q.len() + data.len();
                    if over > cap {
                        q.drain(..over - cap);
                    }
                    q.extend_from_slice(data);
                },
                |_| {},
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { stream, buf, channels, rate, skip })
    }

    /// The interleaved samples collected since the last call.
    pub fn take(&self) -> Vec<f32> {
        std::mem::take(&mut *self.buf.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Dropping the stream waits for the callback to end — run it off the UI thread.
    pub fn pause(&self) {
        let _ = self.stream.pause();
    }
}

/// A live SAPI5 voice on its own COM thread: `say` queues without waiting, `stop` cuts in,
/// `speaking` answers for the capture skip. One thread, because `CoInitializeEx` wants the voice
/// used from the apartment that created it (spec §2).
enum SayCmd {
    Say(String),
    Stop,
    Quit,
}

pub struct Speaker {
    cmd: Option<Sender<SayCmd>>,
    pub speaking: Arc<AtomicBool>,
    pub last_error: Arc<Mutex<Option<String>>>,
}

impl Speaker {
    pub fn new() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let speaking = Arc::new(AtomicBool::new(false));
        let last_error = Arc::new(Mutex::new(None));
        {
            let (s, e) = (speaking.clone(), last_error.clone());
            std::thread::spawn(move || speaker_thread(rx, s, e));
        }
        Self { cmd: Some(tx), speaking, last_error }
    }

    pub fn say(&self, text: &str) {
        if let Some(tx) = &self.cmd {
            let _ = tx.send(SayCmd::Say(text.to_string()));
        }
    }

    pub fn stop(&self) {
        if let Some(tx) = &self.cmd {
            let _ = tx.send(SayCmd::Stop);
        }
    }

    fn quit(&mut self) {
        if let Some(tx) = self.cmd.take() {
            let _ = tx.send(SayCmd::Quit);
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.quit();
    }
}

#[cfg(windows)]
fn speaker_thread(rx: Receiver<SayCmd>, speaking: Arc<AtomicBool>, last_error: Arc<Mutex<Option<String>>>) {
    use windows::Win32::Media::Speech::{
        ISpVoice, SPVOICESTATUS, SVSFlagsAsync, SVSFIsNotXML, SVSFPurgeBeforeSpeak, SpVoice,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
    use windows::core::PCWSTR;

    let store_err = |m: &str| {
        *last_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(m.to_string());
    };
    // COINIT_APARTMENTTHREADED can answer RPC_E_CHANGED_MODE when the thread already chose another
    // model — this thread is fresh, so any other failure means speech is simply not here.
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
        store_err("COMPUTER_HAS_NO_OFFLINE_VOICE_LANGUAGE");
        return;
    }
    let voice: ISpVoice = match unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_INPROC_SERVER) } {
        Ok(v) => v,
        Err(_) => {
            store_err("COMPUTER_HAS_NO_OFFLINE_VOICE_LANGUAGE");
            unsafe { CoUninitialize() };
            return;
        }
    };
    loop {
        match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(SayCmd::Say(text)) => {
                let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
                let flags = SVSFlagsAsync.0 as u32 | SVSFIsNotXML.0 as u32;
                if unsafe { voice.Speak(PCWSTR(wide.as_ptr()), flags, None) }.is_ok() {
                    speaking.store(true, Relaxed);
                } else {
                    store_err("COMPUTER_HAS_NO_OFFLINE_VOICE_LANGUAGE");
                }
            }
            Ok(SayCmd::Stop) => {
                let _ = unsafe { voice.Speak(PCWSTR::null(), SVSFPurgeBeforeSpeak.0 as u32, None) };
                speaking.store(false, Relaxed);
            }
            Ok(SayCmd::Quit) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            // `recv_timeout` timed out: watch the voice until it falls quiet
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if speaking.load(Relaxed) {
                    let mut status = SPVOICESTATUS::default();
                    if unsafe { voice.GetStatus(&mut status, std::ptr::null_mut()) }.is_ok() {
                        // RSS_SPEAKING == 1; the crate leaves the field a plain u32
                        speaking.store(status.dwRunningState == 1, Relaxed);
                    }
                }
            }
        }
    }
    speaking.store(false, Relaxed);
    unsafe { CoUninitialize() };
}

#[cfg(not(windows))]
fn speaker_thread(rx: Receiver<SayCmd>, _speaking: Arc<AtomicBool>, last_error: Arc<Mutex<Option<String>>>) {
    // no SAPI here: every answer fails the same honest way
    *last_error.lock().unwrap_or_else(|e| e.into_inner()) = Some("COMPUTER_HAS_NO_OFFLINE_VOICE_LANGUAGE".to_string());
    while let Ok(SayCmd::Say(_)) = rx.recv() {}
}

/// The primary monitor as BGRA bytes (top-down rows), at physical pixels whatever the DPI (`HORZRES`/`VERTRES`
/// are its size and the copy starts at its corner; a second monitor is not captured):
/// `CreateDCW("DISPLAY")` + `BitBlt` + `GetDIBits` (spec §1.3 — one grab serves every region in a tick).
/// The bytes stay BGRA: that is what gpui draws, and the JPEG path swaps R and B while copying.
pub fn grab_desktop() -> Result<(u32, u32, Vec<u8>), String> {
    #[cfg(windows)]
    {
        use windows::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDCW, DIB_RGB_COLORS,
            DeleteDC, DeleteObject, GetDeviceCaps, GetDIBits, HORZRES, SRCCOPY, SelectObject, VERTRES,
        };
        use windows::core::PCWSTR;
        let name: Vec<u16> = "DISPLAY".encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let screen = CreateDCW(PCWSTR(name.as_ptr()), PCWSTR::null(), PCWSTR::null(), None);
            if screen.is_invalid() {
                return Err("COULD_NOT_SHARE_THE_SCREEN".into());
            }
            let (w, h) = (GetDeviceCaps(Some(screen), HORZRES), GetDeviceCaps(Some(screen), VERTRES));
            let mem = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bmp.into());
            let ok = !mem.is_invalid()
                && !bmp.is_invalid()
                && w > 0
                && h > 0
                && BitBlt(mem, 0, 0, w, h, Some(screen), 0, 0, SRCCOPY).is_ok();
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // negative asks GetDIBits for top-down rows
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (w.max(0) as usize) * (h.max(0) as usize) * 4];
            let got = ok
                && GetDIBits(
                    mem,
                    bmp,
                    0,
                    h as u32,
                    Some(pixels.as_mut_ptr() as *mut core::ffi::c_void),
                    &mut info,
                    DIB_RGB_COLORS,
                ) == h;
            SelectObject(mem, old); // the bitmap must be out of the DC before it can be deleted
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            let _ = DeleteDC(screen);
            if !got {
                return Err("COULD_NOT_SHARE_THE_SCREEN".into());
            }
            // GDI leaves the fourth byte undefined (often 0), which gpui would draw as see-through
            pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
            Ok((w as u32, h as u32, pixels))
        }
    }
    #[cfg(not(windows))]
    {
        Err("COULD_NOT_SHARE_THE_SCREEN".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_known_vectors() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg==");
        assert_eq!(b64(b"fo"), "Zm8=");
        assert_eq!(b64(b"foo"), "Zm9v");
        assert_eq!(b64(b"foob"), "Zm9vYg==");
        assert_eq!(b64(b"fooba"), "Zm9vYmE=");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
        assert_eq!(b64(&[0x00, 0xff, 0x10, 0x20]), "AP8QIA==");
        // the size promise the audio frames lean on: 4 bytes per 3 samples, padded
        for n in 0..64 {
            let data = vec![n as u8; n];
            assert_eq!(b64(&data).len(), (n + 2) / 3 * 4);
        }
    }

    fn frame(value: f32, seconds_at_rate: f64) -> Vec<f32> {
        vec![value; (RATE as f64 * seconds_at_rate) as usize]
    }

    #[test]
    fn resampling_by_window_means_keeps_length_and_level() {
        let up = frame(0.25, 1.0); // one second at 16k
        let at48 = resample_mono(&up, 48000, 16000);
        assert_eq!(at48.len(), up.len() / 3);
        assert!(at48.iter().all(|v| (v - 0.25).abs() < 1e-6), "a constant keeps its value");
        let same = resample_mono(&up, 16000, 16000);
        assert_eq!(same.len(), up.len());
        assert!(resample_mono(&[], 48000, 16000).is_empty());
        assert!(resample_mono(&up, 0, 16000).is_empty());
        // an odd length still lands within one sample of the exact ratio
        let odd = vec![0.1f32; 1001];
        assert_eq!(resample_mono(&odd, 44100, 16000).len(), 1001 * 16000 / 44100);
    }

    #[test]
    fn quiet_sound_never_finishes_a_sentence() {
        let mut cut = Segmenter::new(0.015);
        for _ in 0..8 {
            assert_eq!(cut.feed(&frame(0.001, 0.256)), None);
        }
    }

    #[test]
    fn a_pause_closes_a_sentence_and_a_short_one_is_dropped() {
        let loud = frame(0.5, 0.256);
        let quiet = frame(0.001, 0.256);
        let mut cut = Segmenter::new(0.015);
        assert!(cut.feed(&loud).is_none());
        assert!(cut.feed(&loud).is_none());
        assert!(cut.feed(&quiet).is_none()); // 0.256 quiet
        assert!(cut.feed(&quiet).is_none()); // 0.512 quiet, still under 0.6
        let done = cut.feed(&quiet).expect("0.768 quiet closes it");
        assert_eq!(done.len(), 5 * FRAME);
        // voiced 0.256 < min 0.4: the whole sentence is thrown away
        assert!(cut.feed(&loud).is_none());
        assert!(cut.feed(&quiet).is_none());
        assert!(cut.feed(&quiet).is_none());
        assert!(cut.feed(&quiet).is_none(), "too short to count as a sentence");
        // and after the drop a new sentence starts clean: the dropped noise is not in front of it
        assert!(cut.feed(&loud).is_none());
        assert!(cut.feed(&loud).is_none());
        assert!(cut.feed(&quiet).is_none());
        assert!(cut.feed(&quiet).is_none());
        assert_eq!(cut.feed(&quiet).expect("the pause closes the real sentence").len(), 5 * FRAME);
    }

    #[test]
    fn ten_seconds_of_unbroken_speech_forces_a_cut() {
        let mut cut = Segmenter::new(0.015);
        let loud = frame(0.5, 0.256);
        for i in 0..39 {
            assert!(cut.feed(&loud).is_none(), "still inside the ceiling at frame {i}");
        }
        let done = cut.feed(&loud).expect("past ten seconds the sentence must end");
        assert_eq!(done.len(), 40 * FRAME);
    }

    #[test]
    fn the_silence_before_the_first_word_is_kept() {
        let mut cut = Segmenter::new(0.015);
        let loud = frame(0.5, 0.256);
        let quiet = frame(0.001, 0.256);
        assert!(cut.feed(&quiet).is_none(), "one quiet frame waits as the lead-in");
        assert!(cut.feed(&loud).is_none());
        assert!(cut.feed(&loud).is_none());
        assert!(cut.feed(&quiet).is_none());
        assert!(cut.feed(&quiet).is_none());
        let done = cut.feed(&quiet).expect("the pause closes the sentence");
        // lead-in + two loud + the three quiet frames that make up the 0.6 s pause
        assert_eq!(done.len(), 6 * FRAME, "the lead-in frame counts into the sentence");
    }

    #[test]
    fn pcm_bytes_are_le_and_two_per_sample() {
        assert!(pcm16(&[]).is_empty());
        assert_eq!(pcm16(&[0.0, 0.5, -0.5]), vec![0, 0, 0x00, 0x40, 0x00, 0xC0]);
        assert_eq!(pcm16(&[4.0]).len(), 2);
        assert_eq!(i16::from_le_bytes(pcm16(&[4.0])[..2].try_into().unwrap()), i16::MAX);
        assert_eq!(i16::from_le_bytes(pcm16(&[-4.0])[..2].try_into().unwrap()), -32767);
        let n = 100;
        assert_eq!(pcm16(&vec![0.1f32; n]).len(), 2 * n);
    }
}
