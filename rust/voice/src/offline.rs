//! Voice change of a whole file, and the settings as they arrive in JSON.

use crate::ai::{self, Converter, library};
use crate::dsp::{Engine, Params, Reverb, Scale};
use crate::player::{self, Clip};
use serde_json::{Value, json};
use std::path::Path;

/// Missing values keep their neutral setting; out-of-range ones are pulled back.
pub fn params(v: &Value) -> Params {
    let d = Params::default();
    let f = |name: &str, or: f32, min: f32, max: f32| {
        v[name]
            .as_f64()
            .map_or(or, |x| x as f32)
            .clamp(min, max)
    };
    Params {
        semitones: f("semitones", d.semitones, -24.0, 24.0),
        formant: f("formant", d.formant, 0.6, 1.6),
        intonation: f("intonation", d.intonation, 0.0, 2.0),
        autotune: f("autotune", d.autotune, 0.0, 1.0),
        key: v["key"].as_u64().unwrap_or(0) as u8 % 12,
        scale: match v["scale"].as_str() {
            Some("minor") => Scale::Minor,
            Some("chromatic") => Scale::Chromatic,
            _ => Scale::Major,
        },
        reverb: f("reverb", d.reverb, 0.0, 1.0),
        gain: f("gain", d.gain, 0.0, 4.0),
    }
}

pub fn to_json(p: &Params) -> Value {
    let scale = match p.scale {
        Scale::Major => "major",
        Scale::Minor => "minor",
        Scale::Chromatic => "chromatic",
    };
    json!({ "semitones": p.semitones, "formant": p.formant, "intonation": p.intonation, "autotune": p.autotune,
            "key": p.key, "scale": scale, "reverb": p.reverb, "gain": p.gain })
}

/// The file of an imported AI voice; only names from the library are accepted.
pub fn voice_file(name: &str) -> Result<std::path::PathBuf, String> {
    library::voices()
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, path)| path)
        .ok_or_else(|| format!("Không có giọng AI tên \"{name}\"."))
}

pub fn change(clip: &Clip, p: &Params) -> Vec<f32> {
    let mut engine = Engine::new(clip.sr);
    let delay = engine.delay();
    // the engine answers late: silence pushes the end out, and the silent start is cut off
    let tail = std::iter::repeat_n(0.0, delay);
    clip.samples
        .iter()
        .copied()
        .chain(tail)
        .map(|x| engine.process(x, p))
        .skip(delay)
        .collect()
}

fn change_ai(clip: &Clip, p: &Params, voice: &str) -> Result<Vec<f32>, String> {
    let block = ai::block_len(clip.sr).ok_or("Không đọc được file âm thanh này.")?;
    let mut converter = Converter::load(&voice_file(voice)?)?;
    let mut reverb = Reverb::new(clip.sr as f32);
    let mut out = Vec::new();
    let mut samples = clip.samples.clone();
    samples.resize(samples.len().div_ceil(block) * block, 0.0);
    // the converter answers 60 ms late: flush the end out, then cut that much off the start
    for part in samples.chunks(block).map(Some).chain([None]) {
        let audio = match part {
            Some(part) => converter.convert(&ai::resample(part, clip.sr, ai::INPUT_SR), p)?,
            None => converter.flush(p)?,
        };
        let audio = ai::resample(&audio.samples, audio.sr, clip.sr);
        out.extend(
            audio
                .iter()
                .map(|&x| (reverb.process(x, p.reverb) * p.gain).clamp(-1.0, 1.0)),
        );
    }
    out.drain(..(clip.sr as usize * 60 / 1000).min(out.len()));
    out.resize(clip.samples.len(), 0.0);
    Ok(out)
}

/// Mono 16-bit WAV.
pub fn write_wav(path: &Path, samples: &[f32], sr: u32) -> Result<(), String> {
    let data = samples.len() as u32 * 2;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + data).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    for v in [16u32, 0x0001_0001, sr, sr * 2, 0x0010_0002] {
        bytes.extend(v.to_le_bytes());
    }
    bytes.extend(b"data");
    bytes.extend(data.to_le_bytes());
    for &x in samples {
        bytes.extend(((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, bytes).map_err(|e| format!("Không ghi được file: {e}"))
}

pub fn convert(input: &Path, output: &Path, how: &Value) -> Result<(), String> {
    let clip = player::decode(input)?;
    let p = params(&how["params"]);
    let samples = match how["ai"].as_str().filter(|s| !s.is_empty()) {
        Some(voice) => change_ai(&clip, &p, voice)?,
        None => change(&clip, &p),
    };
    write_wav(output, &samples, clip.sr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_its_length_and_the_voice_changes() {
        let dir = std::env::temp_dir();
        let (input, output) = (
            dir.join(format!("voice-in-{}.wav", std::process::id())),
            dir.join(format!("voice-out-{}.wav", std::process::id())),
        );
        let tone: Vec<f32> = (0..16_000)
            .map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 150.0 / 16_000.0).sin() * 0.5)
            .collect();
        write_wav(&input, &tone, 16_000).unwrap();
        convert(&input, &output, &json!({ "params": { "semitones": 7 } })).unwrap();
        let out = player::decode(&output).unwrap();
        assert_eq!((out.sr, out.samples.len()), (16_000, 16_000));
        let crossings = |x: &[f32]| x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        let (before, after) = (crossings(&tone[4000..12000]), crossings(&out.samples[4000..12000]));
        assert!(after as f32 > before as f32 * 1.35, "{before} -> {after}");
        assert!(convert(&input, &output, &json!({ "ai": "../nothing" })).is_err());
        let _ = (std::fs::remove_file(input), std::fs::remove_file(output));
    }

    #[test]
    fn a_file_with_a_very_low_sample_rate_is_changed_without_a_panic() {
        let dir = std::env::temp_dir();
        let (input, output) = (
            dir.join(format!("voice-low-in-{}.wav", std::process::id())),
            dir.join(format!("voice-low-out-{}.wav", std::process::id())),
        );
        // 400 Hz is below the highest pitch the tracker looks for (800 Hz): a loud 100 Hz tone
        let tone: Vec<f32> = (0..2_000)
            .map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 100.0 / 400.0 + 0.3).sin() * 0.5)
            .collect();
        write_wav(&input, &tone, 400).unwrap();
        convert(&input, &output, &json!({ "params": { "semitones": 3 } })).unwrap();
        assert_eq!(player::decode(&output).unwrap().samples.len(), 2_000);
        let _ = (std::fs::remove_file(input), std::fs::remove_file(output));
    }

    #[test]
    fn a_rate_too_low_for_one_ai_block_is_refused_before_the_model() {
        // a 1 Hz header decodes; half a second of it is 0 samples, and chunks(0) would panic
        let path = std::env::temp_dir().join(format!("voice-1hz-{}.wav", std::process::id()));
        write_wav(&path, &[0.1; 8], 1).unwrap();
        let result = convert(&path, &path.with_extension("out.wav"), &json!({ "ai": "nothing" }));
        let _ = std::fs::remove_file(&path);
        assert_eq!(result, Err("Không đọc được file âm thanh này.".to_string()));
        assert_eq!((ai::block_len(1), ai::block_len(2), ai::block_len(16_000)), (None, Some(1), Some(8_000)));
    }

    #[test]
    fn a_768_khz_file_keeps_its_timing() {
        // 4 periods of 75 Hz at 768 kHz is longer than a 32768-sample delay ring
        let sr = 768_000;
        let start = sr as usize / 5;
        let samples: Vec<f32> = (0..sr as usize / 2)
            .map(|i| {
                let on = if i < start { 0.0 } else { 0.5 };
                (i as f32 * 2.0 * std::f32::consts::PI * 150.0 / sr as f32).sin() * on
            })
            .collect();
        let out = change(&Clip { samples, sr }, &Params::default());
        let onset = out.iter().position(|x| x.abs() > 0.05).unwrap();
        // PSOLA may move it by up to a period (5120 samples)
        assert!(onset.abs_diff(start) < 6_000, "voice starts at {onset}, expected {start}");
    }

    #[test]
    fn settings_survive_json_and_are_kept_in_range() {
        let p = params(&json!({ "semitones": 99, "formant": 0.1, "scale": "minor", "key": 14 }));
        assert_eq!((p.semitones, p.formant, p.key), (24.0, 0.6, 2));
        assert_eq!(params(&to_json(&p)), p);
    }
}
