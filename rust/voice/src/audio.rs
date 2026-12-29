//! Microphone -> engine -> output device.

use crate::ai::{self, Converter};
use crate::dsp::{Engine, Params, Reverb};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

pub type Shared<T> = Arc<Mutex<T>>;
pub type Named = (String, cpal::Device);

/// The lowest rate sound cards use (telephone quality).
const MIN_RATE: u32 = 8_000;

pub struct Running {
    _input: cpal::Stream,
    _output: cpal::Stream,
    pub latency_ms: u32,
}

pub struct Devices {
    pub inputs: Vec<Named>,
    pub outputs: Vec<Named>,
    pub default_input: usize,
    pub default_output: usize,
}

fn name(d: &cpal::Device) -> Option<String> {
    Some(d.description().ok()?.name().to_string())
}

fn named(devices: impl Iterator<Item = cpal::Device>) -> Vec<Named> {
    devices.filter_map(|d| Some((name(&d)?, d))).collect()
}

pub fn devices() -> Devices {
    let host = cpal::default_host();
    let inputs = host.input_devices().map(named).unwrap_or_default();
    let outputs = host.output_devices().map(named).unwrap_or_default();
    let pick = |list: &[Named], wanted: Option<cpal::Device>| {
        wanted
            .and_then(|d| name(&d))
            .and_then(|n| list.iter().position(|(x, _)| *x == n))
            .unwrap_or(0)
    };
    // installing VB-Cable makes it the Windows default, so look for a real microphone
    let mut default_input = pick(&inputs, host.default_input_device());
    if inputs
        .get(default_input)
        .is_some_and(|d| crate::cable::is_virtual_mic(&d.0))
    {
        default_input = inputs
            .iter()
            .position(|d| !crate::cable::is_virtual_mic(&d.0))
            .unwrap_or(default_input);
    }
    // prefer the virtual cable so other apps can hear the changed voice
    let default_output = outputs
        .iter()
        .position(|(n, _)| crate::cable::is_cable(n))
        .unwrap_or_else(|| pick(&outputs, host.default_output_device()));
    Devices {
        inputs,
        outputs,
        default_input,
        default_output,
    }
}

/// How the voice is changed: signal processing, or an imported AI voice.
pub enum Mode {
    Dsp,
    Ai {
        voice: std::path::PathBuf,
        status: Shared<String>,
    },
}

/// Only real failures stop a stream; a glitch or a refused priority boost does not.
pub fn on_stream_error(failure: Shared<Option<String>>) -> impl FnMut(cpal::Error) + Send + Clone {
    move |e: cpal::Error| {
        use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
        if !matches!(e.kind(), Xrun | RealtimeDenied | DeviceChanged) {
            *failure.lock().unwrap() = Some(e.to_string());
        }
    }
}

/// What a device reports, checked before anything divides by its rate or steps through its frames.
pub fn check_format(sr: u32, channels: usize) -> Result<(), String> {
    if channels == 0 || !(MIN_RATE..=crate::player::MAX_RATE).contains(&sr) {
        return Err(format!("Thiết bị báo định dạng âm thanh không dùng được ({sr} Hz, {channels} kênh)."));
    }
    Ok(())
}

/// Runs the AI voice away from the audio callback; ends when the microphone stream is dropped.
fn convert_loop(
    voice: std::path::PathBuf,
    rx: mpsc::Receiver<Vec<f32>>,
    sr: u32,
    params: Shared<Params>,
    queue: Shared<VecDeque<f32>>,
    status: Shared<String>,
) -> Result<(), String> {
    *status.lock().unwrap() = "Đang nạp giọng AI...".into();
    check_format(sr, 1)?; // from 8 kHz up a block is never 0 samples, which would never leave `pending`
    let mut converter = Converter::load(&voice)?;
    let block = sr as usize * ai::BLOCK_MS / 1000;
    let mut reverb = Reverb::new(sr as f32);
    let mut pending = Vec::new();
    // audio captured while loading is stale
    while rx.try_recv().is_ok() {}
    *status.lock().unwrap() = "Giọng AI đang chạy.".into();
    while let Ok(chunk) = rx.recv() {
        pending.extend(chunk);
        while let Ok(more) = rx.try_recv() {
            pending.extend(more);
        }
        if pending.len() > 3 * block {
            pending.drain(..pending.len() - block);
            *status.lock().unwrap() = "Máy xử lý không kịp, đang bỏ bớt âm thanh.".into();
        }
        while pending.len() >= block {
            let p = *params.lock().unwrap();
            let samples: Vec<f32> = pending.drain(..block).collect();
            let out = converter.convert(&ai::resample(&samples, sr, ai::INPUT_SR), &p)?;
            let out = ai::resample(&out.samples, out.sr, sr);
            let processed: Vec<f32> = out
                .iter()
                .map(|&x| (reverb.process(x, p.reverb) * p.gain).clamp(-1.0, 1.0))
                .collect();
            queue.lock().unwrap().extend(processed);
        }
    }
    Ok(())
}

pub fn start(
    mode: Mode,
    mic: &cpal::Device,
    out: &cpal::Device,
    params: Shared<Params>,
    level: Arc<AtomicU32>,
    failure: Shared<Option<String>>,
) -> Result<Running, String> {
    let text = |e: cpal::Error| e.to_string();
    let ic = mic.default_input_config().map_err(text)?;
    let oc = out.default_output_config().map_err(text)?;
    if ic.sample_format() != cpal::SampleFormat::F32
        || oc.sample_format() != cpal::SampleFormat::F32
    {
        return Err("Thiết bị không dùng định dạng float 32-bit.".into());
    }
    let (in_sr, out_sr) = (ic.sample_rate(), oc.sample_rate());
    let (in_ch, out_ch) = (ic.channels() as usize, oc.channels() as usize);
    check_format(in_sr, in_ch)?;
    check_format(out_sr, out_ch)?;

    let mut engine = Engine::new(in_sr);
    let latency_ms = (engine.delay() as u32 * 1000) / in_sr;
    // shortcut: a locked queue between callbacks, use a lock-free ring if it ever crackles
    let queue: Shared<VecDeque<f32>> = Arc::default();
    let ai_failure = failure.clone();
    let on_error = on_stream_error(failure);

    // AI output arrives a whole block at a time, so it needs a deeper queue
    let (ai_tx, max_queued) = match mode {
        Mode::Dsp => (None, in_sr as usize / 8),
        Mode::Ai { voice, status } => {
            let (tx, rx) = mpsc::channel();
            let (params, queue, failure) = (params.clone(), queue.clone(), ai_failure.clone());
            std::thread::spawn(move || {
                if let Err(e) = convert_loop(voice, rx, in_sr, params, queue, status) {
                    *failure.lock().unwrap() = Some(e);
                }
            });
            (Some(tx), in_sr as usize * 3 / 2)
        }
    };
    let tx = queue.clone();
    let mut current = *params.lock().unwrap();
    let input = mic
        .build_input_stream(
            ic.config(),
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                if let Ok(p) = params.try_lock() {
                    current = *p;
                }
                let mut peak = 0.0f32;
                let mono = data
                    .chunks(in_ch)
                    .map(|f| f.iter().sum::<f32>() / in_ch as f32);
                let mono = mono.inspect(|x| peak = peak.max(x.abs()));
                match &ai_tx {
                    Some(ai) => {
                        let _ = ai.send(mono.collect());
                    }
                    None => {
                        let mut q = tx.lock().unwrap();
                        for x in mono {
                            q.push_back(engine.process(x, &current));
                        }
                    }
                }
                level.store(peak.to_bits(), Ordering::Relaxed);
            },
            on_error.clone(),
            None,
        )
        .map_err(text)?;

    let step = in_sr as f64 / out_sr as f64;
    let mut pos = 0.0f64;
    let output = out
        .build_output_stream(
            oc.config(),
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let mut q = queue.lock().unwrap();
                // the two devices drift apart; drop old audio instead of growing the delay
                if q.len() > max_queued {
                    let excess = q.len() - max_queued / 2;
                    q.drain(..excess);
                }
                for frame in data.chunks_mut(out_ch) {
                    let y = if q.len() > 1 {
                        let y = q[0] + (q[1] - q[0]) * pos as f32;
                        pos += step;
                        while pos >= 1.0 {
                            if q.pop_front().is_none() {
                                pos = 0.0; // ran dry: a leftover above 1 would extrapolate
                                break;
                            }
                            pos -= 1.0;
                        }
                        y
                    } else {
                        0.0
                    };
                    frame.fill(y);
                }
            },
            on_error,
            None,
        )
        .map_err(text)?;

    input.play().map_err(text)?;
    output.play().map_err(text)?;
    Ok(Running {
        _input: input,
        _output: output,
        latency_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_format_that_would_divide_by_zero_is_refused() {
        // 0 Hz divides the latency by 0, 0 channels makes chunks(0) panic, 1 Hz makes an AI block of 0 samples
        for (sr, ch) in [(0, 2), (48_000, 0), (1, 1), (4_000_000_000, 2)] {
            assert!(check_format(sr, ch).is_err(), "{sr} Hz, {ch} channels was accepted");
        }
        assert_eq!(
            check_format(0, 2),
            Err("Thiết bị báo định dạng âm thanh không dùng được (0 Hz, 2 kênh).".to_string())
        );
        for (sr, ch) in [(8_000, 1), (48_000, 2), (768_000, 8)] {
            assert_eq!(check_format(sr, ch), Ok(()));
        }
    }

    /// Needs real hardware: `cargo test -- --ignored`. Volume 0, so nothing is heard or stored.
    #[test]
    #[ignore]
    fn real_devices_stream_without_errors() {
        let d = devices();
        let params = Arc::new(Mutex::new(Params {
            gain: 0.0,
            ..Params::default()
        }));
        let level = Arc::new(AtomicU32::new(u32::MAX));
        let failure: Shared<Option<String>> = Arc::default();
        let (mic, out) = (&d.inputs[d.default_input], &d.outputs[d.default_output]);
        println!("{} -> {}", mic.0, out.0);
        let running = start(
            Mode::Dsp,
            &mic.1,
            &out.1,
            params,
            level.clone(),
            failure.clone(),
        )
        .expect("start");
        std::thread::sleep(std::time::Duration::from_secs(2));
        drop(running);
        assert_eq!(*failure.lock().unwrap(), None);
        assert_ne!(
            level.load(Ordering::Relaxed),
            u32::MAX,
            "no audio arrived from the microphone"
        );
    }

    /// Same, through the AI worker thread. Also needs ORT_DYLIB_PATH and the content model.
    #[test]
    #[ignore]
    fn ai_worker_runs_on_real_devices() {
        let d = devices();
        let params = Arc::new(Mutex::new(Params {
            gain: 0.0,
            ..Params::default()
        }));
        let status: Shared<String> = Arc::default();
        let failure: Shared<Option<String>> = Arc::default();
        let voice =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stub_voice.onnx");
        let mode = Mode::Ai {
            voice,
            status: status.clone(),
        };
        let (mic, out) = (&d.inputs[d.default_input].1, &d.outputs[d.default_output].1);
        let running =
            start(mode, mic, out, params, Arc::default(), failure.clone()).expect("start");
        std::thread::sleep(std::time::Duration::from_secs(12));
        drop(running);
        assert_eq!(*failure.lock().unwrap(), None);
        assert_eq!(*status.lock().unwrap(), "Giọng AI đang chạy.");
    }
}
