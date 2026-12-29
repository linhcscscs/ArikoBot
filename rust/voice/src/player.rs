//! Plays an audio file into an output device, optionally through the voice changer.
//! It is a stream of its own, so Windows mixes it with the live voice on the same device.

use crate::ai::resample;
use crate::audio::{Shared, on_stream_error};
use crate::dsp::{Engine, Params};
use cpal::traits::{DeviceTrait, StreamTrait};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// The whole file is held in memory, so its length is limited.
const MAX_SECONDS: usize = 15 * 60;
/// The highest rate real audio uses; the voice changer's buffers grow with the rate.
pub const MAX_RATE: u32 = 768_000;

/// A decoded file, mixed down to mono.
pub struct Clip {
    pub samples: Vec<f32>,
    pub sr: u32,
}

pub fn decode(path: &Path) -> Result<Clip, String> {
    let bad = |_| "Không đọc được file âm thanh này.".to_string();
    let file = std::fs::File::open(path).map_err(|e| format!("Không mở được file: {e}"))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(bad)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("File không có âm thanh.")?;
    let id = track.id;
    let codec = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or("File không có âm thanh.")?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(codec, &AudioDecoderOptions::default())
        .map_err(bad)?;

    let (mut samples, mut sr, mut frame) = (Vec::new(), 0, Vec::<f32>::new());
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id {
            continue;
        }
        let audio = match decoder.decode(&packet) {
            Ok(audio) => audio,
            Err(Error::DecodeError(_)) => continue, // skip a damaged packet
            Err(_) => break,
        };
        sr = audio.spec().rate();
        if sr == 0 || sr > MAX_RATE {
            return Err("Không đọc được file âm thanh này.".into());
        }
        let channels = audio.spec().channels().count().max(1);
        frame.resize(audio.samples_interleaved(), 0.0);
        audio.copy_to_slice_interleaved(&mut frame);
        samples.extend(
            frame
                .chunks(channels)
                .map(|c| c.iter().sum::<f32>() / channels as f32),
        );
        if samples.len() > MAX_SECONDS * sr as usize {
            return Err("File dài quá 15 phút.".into());
        }
    }
    if samples.is_empty() || sr == 0 {
        return Err("File không có âm thanh.".into());
    }
    Ok(Clip { samples, sr })
}

/// Controls that can change while a file is playing.
#[derive(Clone)]
pub struct Controls {
    pub params: Shared<Params>,
    pub change_voice: Arc<AtomicBool>,
    volume: Arc<AtomicU32>,
}

impl Controls {
    pub fn new(params: Shared<Params>) -> Self {
        Controls {
            params,
            change_voice: Arc::default(),
            volume: Arc::new(AtomicU32::new(1.0f32.to_bits())),
        }
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    pub fn set_volume(&self, v: f32) {
        self.volume.store(v.to_bits(), Ordering::Relaxed);
    }
}

pub struct Playback {
    _stream: cpal::Stream,
    position: Arc<AtomicUsize>,
    length: usize,
}

impl Playback {
    pub fn finished(&self) -> bool {
        self.position.load(Ordering::Relaxed) >= self.length
    }
}

pub fn play(
    clip: &Clip,
    out: &cpal::Device,
    controls: Controls,
    failure: Shared<Option<String>>,
) -> Result<Playback, String> {
    let text = |e: cpal::Error| e.to_string();
    let config = out.default_output_config().map_err(text)?;
    if config.sample_format() != cpal::SampleFormat::F32 {
        return Err("Thiết bị không dùng định dạng float 32-bit.".into());
    }
    let (sr, channels) = (config.sample_rate(), config.channels() as usize);
    crate::audio::check_format(sr, channels)?;
    let samples = resample(&clip.samples, clip.sr, sr);
    let mut engine = Engine::new(sr);
    // the voice changer answers late, so keep feeding it silence until the end comes out
    let length = samples.len() + engine.delay();
    let position = Arc::new(AtomicUsize::new(0));
    let at = position.clone();
    let mut current = *controls.params.lock().unwrap();
    let stream = out
        .build_output_stream(
            config.config(),
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                if let Ok(p) = controls.params.try_lock() {
                    current = *p;
                }
                let change = controls.change_voice.load(Ordering::Relaxed);
                let volume = controls.volume();
                for frame in data.chunks_mut(channels) {
                    let i = at.fetch_add(1, Ordering::Relaxed);
                    let x = samples.get(i).copied().unwrap_or(0.0);
                    let y = if change {
                        engine.process(x, &current)
                    } else {
                        x
                    };
                    frame.fill((y * volume).clamp(-1.0, 1.0));
                }
            },
            on_stream_error(failure),
            None,
        )
        .map_err(text)?;
    stream.play().map_err(text)?;
    Ok(Playback {
        _stream: stream,
        position,
        length,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 16-bit stereo WAV, half a second, left and right opposite in the second half.
    fn wav(path: &Path) {
        let frames = 4000u32;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + frames * 4).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        for v in [16u32, 0x0002_0001, 8000, 32_000, 0x0010_0004] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend(b"data");
        bytes.extend((frames * 4).to_le_bytes());
        for i in 0..frames {
            let right: i16 = if i < 2000 { 16_384 } else { -16_384 };
            bytes.extend(16_384i16.to_le_bytes());
            bytes.extend(right.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn decodes_to_mono_and_refuses_junk() {
        let path = std::env::temp_dir().join(format!("voicemod-test-{}.wav", std::process::id()));
        wav(&path);
        let clip = decode(&path).unwrap();
        assert_eq!((clip.sr, clip.samples.len()), (8000, 4000));
        assert!((clip.samples[10] - 0.5).abs() < 1e-3 && clip.samples[3000].abs() < 1e-3);
        std::fs::write(&path, b"this is not audio").unwrap();
        assert!(decode(&path).is_err());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn refuses_a_sample_rate_no_audio_has() {
        // a header may say 2 GHz: the voice changer would then ask for gigabytes of ring buffer
        let path = std::env::temp_dir().join(format!("voicemod-rate-{}.wav", std::process::id()));
        crate::offline::write_wav(&path, &[0.1; 1000], 2_000_000_000).unwrap();
        let result = decode(&path).map(|c| c.sr);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(result, Err("Không đọc được file âm thanh này.".to_string()));
    }

    #[test]
    fn a_header_that_says_0_hz_is_unreadable_not_too_long() {
        // 15 minutes of 0 Hz is 0 samples, so the first sample was "too long"
        let path = std::env::temp_dir().join(format!("voicemod-0hz-{}.wav", std::process::id()));
        crate::offline::write_wav(&path, &[0.1; 1000], 0).unwrap();
        let result = decode(&path).map(|c| c.sr);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(result, Err("Không đọc được file âm thanh này.".to_string()));
    }

    #[test]
    #[ignore]
    fn plays_a_clip_to_the_end_on_a_real_device() {
        let d = crate::audio::devices();
        let clip = Clip {
            samples: vec![0.1; 8000],
            sr: 16_000,
        };
        let controls = Controls::new(Shared::default());
        controls.set_volume(0.0);
        controls.change_voice.store(true, Ordering::Relaxed);
        let failure: Shared<Option<String>> = Arc::default();
        let playback = play(
            &clip,
            &d.outputs[d.default_output].1,
            controls,
            failure.clone(),
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(playback.finished());
        assert_eq!(*failure.lock().unwrap(), None);
    }
}
