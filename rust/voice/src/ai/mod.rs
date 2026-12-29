//! AI voice conversion with an imported RVC v2 model (ONNX).
//! Microphone block -> content features -> voice model, with pitch from our own tracker.

pub mod library;

use crate::dsp::{Params, pitch};
use ort::environment::Environment;
use ort::session::{Session, SessionInputValue};
use ort::value::Tensor;
use std::borrow::Cow;
use std::path::Path;
use std::sync::OnceLock;

pub const INPUT_SR: u32 = 16_000;
pub const BLOCK_MS: usize = 500;
const BLOCK: usize = INPUT_SR as usize * BLOCK_MS / 1000;
const CONTEXT: usize = INPUT_SR as usize / 2; // 0.5 s of history; more context costs more than real time on a laptop CPU
const FRAME: usize = 160; // the voice model works in 10 ms frames
const F_MIN: usize = 75;

/// Input names used by the two common RVC exporters.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Layout {
    /// RVC WebUI: phone, phone_lengths, pitch, pitchf, ds, rnd
    WebUi,
    /// w-okada VCClient: feats, p_len, pitch, pitchf, sid
    VcClient,
}

pub fn layout(inputs: &[&str]) -> Option<Layout> {
    let has =
        |names: &[&str]| names.len() == inputs.len() && names.iter().all(|n| inputs.contains(n));
    if has(&["phone", "phone_lengths", "pitch", "pitchf", "ds", "rnd"]) {
        Some(Layout::WebUi)
    } else if has(&["feats", "p_len", "pitch", "pitchf", "sid"]) {
        Some(Layout::VcClient)
    } else {
        None
    }
}

pub struct Audio {
    pub samples: Vec<f32>,
    pub sr: u32,
}

pub struct Converter {
    content: Session,
    voice: Session,
    layout: Layout,
    history: Vec<f32>,
    tail: Vec<f32>,
    base: f32,
    sr: u32,
    seed: u64,
}

fn err(e: impl std::fmt::Display) -> String {
    format!("AI: {e}")
}

/// Loads onnxruntime.dll (from next to the program, or `ORT_DYLIB_PATH`) once.
fn runtime() -> Result<&'static Environment, String> {
    static ENV: OnceLock<Environment> = OnceLock::new();
    static STARTING: std::sync::Mutex<()> = std::sync::Mutex::new(()); // the live voice and an import can both be first
    let _one = STARTING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(env) = ENV.get() {
        return Ok(env);
    }
    let dll = std::env::var_os("ORT_DYLIB_PATH")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            Some(
                std::env::current_exe()
                    .ok()?
                    .with_file_name("onnxruntime.dll"),
            )
        })
        .filter(|p| p.is_file())
        .ok_or("Thiếu thư viện onnxruntime (cài phần giọng AI ở Hệ thống → Máy & dữ liệu → Thành phần).")?;
    let env = ort::init_from(dll).map_err(err)?.build().map_err(err)?;
    Ok(ENV.get_or_init(|| env))
}

fn open(path: &Path) -> Result<Session, String> {
    Session::builder(runtime()?)
        .map_err(err)?
        .commit_from_file(path)
        .map_err(err)
}

/// Opens a voice file and checks it is a model this program can drive.
pub fn open_voice(path: &Path) -> Result<(Session, Layout), String> {
    let session = open(path)?;
    let names: Vec<&str> = session.inputs().iter().map(|i| i.name()).collect();
    let found = layout(&names).ok_or_else(|| {
        format!(
            "File này không phải giọng RVC có cao độ (đầu vào: {}).",
            names.join(", ")
        )
    })?;
    let first = if found == Layout::WebUi {
        "phone"
    } else {
        "feats"
    };
    let size = session
        .inputs()
        .iter()
        .find(|i| i.name() == first)
        .and_then(|i| i.dtype().tensor_shape().and_then(|s| s.last().copied()));
    if size == Some(256) {
        return Err("Đây là giọng RVC v1. Chỉ hỗ trợ RVC v2.".into());
    }
    Ok((session, found))
}

/// Samples in one block at `sr`; `None` when the rate is too low to fill even one.
pub fn block_len(sr: u32) -> Option<usize> {
    Some(sr as usize * BLOCK_MS / 1000).filter(|&n| n > 0)
}

/// Linear resampling, averaging first when going down to limit aliasing.
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || x.is_empty() {
        return x.to_vec();
    }
    let step = from as f64 / to as f64;
    let len = (x.len() as f64 / step).round() as usize;
    let span = step.round().max(1.0) as usize;
    (0..len)
        .map(|i| {
            let pos = i as f64 * step;
            let k = (pos as usize).min(x.len() - 1);
            if span > 1 {
                let end = (k + span).min(x.len());
                x[k..end].iter().sum::<f32>() / (end - k) as f32
            } else {
                let next = x[(k + 1).min(x.len() - 1)];
                x[k] + (next - x[k]) * (pos - k as f64) as f32
            }
        })
        .collect()
}

/// RVC's coarse pitch: 1..=255 on a mel scale between 50 and 1100 Hz, 1 when unvoiced.
pub fn coarse_pitch(hz: f32) -> i64 {
    let mel = |f: f32| 1127.0 * (1.0 + f / 700.0).ln();
    let scaled = (mel(hz) - mel(50.0)) * 254.0 / (mel(1100.0) - mel(50.0)) + 1.0;
    scaled.round().clamp(1.0, 255.0) as i64
}

/// Picks `len` new samples from the end of `audio`, aligned and cross-faded with `tail`.
pub fn splice(
    audio: &[f32],
    len: usize,
    fade: usize,
    search: usize,
    tail: &mut Vec<f32>,
) -> Vec<f32> {
    if audio.len() < len + fade + search {
        tail.clear();
        let mut out = audio.to_vec();
        out.resize(len, 0.0);
        return out;
    }
    let first = audio.len() - (len + fade + search);
    let shift = if tail.len() == fade {
        let score = |k: usize| {
            let part = &audio[first + k..first + k + fade];
            let dot: f32 = part.iter().zip(tail.iter()).map(|(a, b)| a * b).sum();
            dot / (part.iter().map(|a| a * a).sum::<f32>() + 1e-9).sqrt()
        };
        (0..=search)
            .max_by(|&a, &b| score(a).total_cmp(&score(b)))
            .unwrap_or(search)
    } else {
        search
    };
    let start = first + shift;
    let mut out = audio[start..start + len].to_vec();
    if tail.len() == fade {
        for (i, (o, t)) in out.iter_mut().zip(tail.iter()).enumerate() {
            let up = i as f32 / fade as f32;
            *o = *o * up + t * (1.0 - up);
        }
    }
    *tail = audio[start + len..start + len + fade].to_vec();
    out
}

impl Converter {
    pub fn load(voice: &Path) -> Result<Self, String> {
        let (voice, layout) = open_voice(voice)?;
        let content = library::content_model();
        if !content.is_file() {
            return Err("Chưa có model nền. Bấm \"Tải model nền\" trước.".into());
        }
        Ok(Converter {
            content: open(&content)?,
            voice,
            layout,
            history: vec![0.0; CONTEXT + BLOCK],
            tail: Vec::new(),
            base: 0.0,
            sr: 40_000,
            seed: 0x9E37_79B9_7F4A_7C15,
        })
    }

    /// Standard normal noise for the model's random input.
    fn noise(&mut self) -> f32 {
        let mut next = || {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            (self.seed >> 40) as f32 / (1u32 << 24) as f32
        };
        let (a, b) = (next().max(1e-7), next());
        (-2.0 * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos()
    }

    /// Converts one block of 16 kHz audio; the result covers the same duration.
    pub fn convert(&mut self, block: &[f32], p: &Params) -> Result<Audio, String> {
        // models invent sounds from silence, so keep silence silent
        let power = block.iter().map(|s| s * s).sum::<f32>() / block.len().max(1) as f32;
        self.run(block, p, power < 0.005 * 0.005)
    }

    /// One block of silence through the model, to get out the end it still holds.
    pub fn flush(&mut self, p: &Params) -> Result<Audio, String> {
        self.run(&[0.0; BLOCK], p, false)
    }

    fn run(&mut self, block: &[f32], p: &Params, silent: bool) -> Result<Audio, String> {
        self.history.extend_from_slice(block);
        self.history.drain(..self.history.len() - (CONTEXT + BLOCK));

        if silent {
            self.tail.clear();
            let samples = vec![0.0; self.sr as usize * BLOCK_MS / 1000];
            return Ok(Audio {
                samples,
                sr: self.sr,
            });
        }

        let wave =
            Tensor::from_array(([1, 1, self.history.len()], self.history.clone())).map_err(err)?;
        let out = self
            .content
            .run(ort::inputs!["source" => wave])
            .map_err(err)?;
        let (shape, data) = out[0].try_extract_tensor::<f32>().map_err(err)?;
        let dim = *shape.last().unwrap_or(&0) as usize;
        if dim != 768 {
            return Err("Model nền không đúng loại (cần 768 chiều).".into());
        }
        // 50 feature frames per second, the voice model wants 100
        let phone: Vec<f32> = data
            .chunks_exact(dim)
            .flat_map(|f| f.iter().chain(f))
            .copied()
            .collect();
        drop(out);
        let frames = phone.len() / dim;

        let window = 2 * (INPUT_SR as usize / F_MIN);
        let mut diff = vec![0.0; INPUT_SR as usize / F_MIN + 1];
        let mut pitchf = Vec::with_capacity(frames);
        for i in 0..frames {
            let at = (i * FRAME)
                .saturating_sub(window / 2)
                .min(self.history.len() - window);
            let f0 = pitch::detect(&self.history[at..at + window], INPUT_SR as f32, &mut diff);
            pitchf.push(if f0 > 0.0 {
                let l = f0.log2();
                self.base = if self.base == 0.0 {
                    l
                } else {
                    self.base + (l - self.base) * 0.01
                };
                p.target_pitch(f0, self.base)
            } else {
                0.0
            });
        }
        let coarse: Vec<i64> = pitchf.iter().map(|&f| coarse_pitch(f)).collect();

        let t = |v: Vec<i64>, shape: Vec<usize>| Tensor::from_array((shape, v)).map_err(err);
        let feats = Tensor::from_array(([1, frames, dim], phone)).map_err(err)?;
        let length = t(vec![frames as i64], vec![1])?;
        let pitch = t(coarse, vec![1, frames])?;
        let pitchf = Tensor::from_array(([1, frames], pitchf)).map_err(err)?;
        let speaker = t(vec![0], vec![1])?;
        let mut inputs: Vec<(Cow<str>, SessionInputValue)> = vec![
            ("pitch".into(), pitch.into()),
            ("pitchf".into(), pitchf.into()),
        ];
        match self.layout {
            Layout::WebUi => {
                let noise: Vec<f32> = (0..192 * frames).map(|_| self.noise()).collect();
                let noise = Tensor::from_array(([1, 192, frames], noise)).map_err(err)?;
                inputs.push(("phone".into(), feats.into()));
                inputs.push(("phone_lengths".into(), length.into()));
                inputs.push(("ds".into(), speaker.into()));
                inputs.push(("rnd".into(), noise.into()));
            }
            Layout::VcClient => {
                inputs.push(("feats".into(), feats.into()));
                inputs.push(("p_len".into(), length.into()));
                inputs.push(("sid".into(), speaker.into()));
            }
        }
        let out = self.voice.run(inputs).map_err(err)?;
        let (_, audio) = out[0].try_extract_tensor::<f32>().map_err(err)?;
        // 100 frames per second tells us the model's sample rate
        let sr = (audio.len() * 100 / frames.max(1)) as u32;
        if !(8_000..=96_000).contains(&sr) {
            return Err("Model giọng trả về âm thanh không hợp lệ.".into());
        }
        self.sr = sr;
        let ms = |n: usize| sr as usize * n / 1000;
        // one NaN would stay in the reverb for good
        let audio: Vec<f32> = audio.iter().map(|&x| if x.is_finite() { x } else { 0.0 }).collect();
        let samples = splice(&audio, ms(BLOCK_MS), ms(50), ms(10), &mut self.tail);
        Ok(Audio { samples, sr })
    }
}

#[cfg(test)]
mod tests;
