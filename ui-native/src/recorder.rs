//! Recording the default microphone with cpal, mirroring how `media.rs` plays sound out of it:
//! the callback pushes f32 samples into a shared buffer; stopping drops the stream, mixes the
//! channels to mono and writes a 16-bit PCM WAV the server can read (it runs ffmpeg anyway, so no webm/opus crate is needed).
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// The longest take: the voice page stops the recording when the clock reaches it.
pub const MAX_SECONDS: u64 = 15 * 60;

/// Keeps the live input stream, the samples taken so far, and how they must be read back.
pub struct Recorder {
    stream: Option<cpal::Stream>,
    samples: Arc<Mutex<Vec<f32>>>,
    channels: usize,
    rate: u32,
}

/// Opens the default input device (like the web `getUserMedia({audio:true})`: the browser's default mic, no device list).
impl Recorder {
    pub fn start() -> Result<Self, String> {
        let device = cpal::default_host().default_input_device().ok_or("NO_SOUND_INPUT_DEVICE")?;
        let config = device.default_input_config().map_err(|e| e.to_string())?;
        if config.sample_format() != cpal::SampleFormat::F32 {
            return Err("SOUND_DEVICE_NEEDS_32_BIT_FLOAT".into());
        }
        let (rate, channels) = (config.sample_rate(), config.channels() as usize);
        if rate == 0 || channels == 0 {
            return Err("NO_SOUND_INPUT_DEVICE".into());
        }
        let samples = Arc::new(Mutex::new(Vec::<f32>::new()));
        let sink = samples.clone();
        // ceiling: about fifteen minutes of f32, whatever the device; past it the take stops growing
        let cap: usize = MAX_SECONDS as usize * rate as usize * channels.max(1);
        let stream = device
            .build_input_stream(
                config.config(),
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    let mut buf = sink.lock().unwrap_or_else(|e| e.into_inner());
                    if buf.len() < cap {
                        buf.extend_from_slice(data);
                    }
                },
                |_| {},
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { stream: Some(stream), samples, channels, rate })
    }

    /// Stops the stream (its drop waits for the callback to end), then returns the recording as WAV bytes.
    pub fn stop(mut self) -> Vec<u8> {
        if let Some(stream) = self.stream.take() {
            let _ = stream.pause();
            drop(stream);
        }
        let frames = std::mem::take(&mut *self.samples.lock().unwrap_or_else(|e| e.into_inner()));
        let mono = mono_mix(&frames, self.channels);
        wav_pcm16(&mono, self.rate)
    }
}

/// Averages the interleaved channels down to one.
pub fn mono_mix(frames: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return frames.to_vec();
    }
    frames
        .chunks_exact(channels)
        .map(|group| group.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Writes the 44-byte header of a mono 16-bit PCM WAV followed by the samples.
pub fn wav_pcm16(samples: &[f32], rate: u32) -> Vec<u8> {
    let pcm: Vec<u8> = samples.iter().flat_map(|&s| f32_to_i16(s).to_le_bytes()).collect();
    let mut out = Vec::with_capacity(44 + pcm.len());
    let _ = out.write_all(&wav_header(pcm.len() as u32, rate));
    let _ = out.write_all(&pcm);
    out
}

fn f32_to_i16(sample: f32) -> i16 {
    let scaled = sample.clamp(-1.0, 1.0) * 32767.0;
    (scaled.round() as i32).clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

fn wav_header(data_len: u32, rate: u32) -> [u8; 44] {
    let byte_rate = rate * 2; // mono, 16 bit
    let mut h = [0u8; 44];
    h[..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data_len).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&1u16.to_le_bytes()); // one channel
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes()); // block align
    h[34..36].copy_from_slice(&16u16.to_le_bytes()); // bits
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_len.to_le_bytes());
    h
}

/// `std::env::temp_dir()/vt-ghi-am-<nanos>.wav`, where a finished recording is stored before it is posted.
pub fn temp_record_path() -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    std::env::temp_dir().join(format!("vt-ghi-am-{nanos:x}.wav"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn mixes_channels_to_mono() {
        assert!(close(&mono_mix(&[0.4, -0.2], 1), &[0.4, -0.2]));
        assert!(close(&mono_mix(&[0.2, 0.6, -0.4, 0.0], 2), &[0.4, -0.2]));
        assert!(close(&mono_mix(&[0.3, 0.3, 0.3, 0.9, 0.6, 0.0], 3), &[0.3, 0.5]));
        assert!(close(&mono_mix(&[0.1, 0.2, 0.3], 2), &[0.15])); // a leftover frame is dropped
    }

    #[test]
    fn converts_floats_to_clamped_pcm16() {
        assert_eq!(f32_to_i16(0.0), 0);
        assert_eq!(f32_to_i16(1.0), i16::MAX);
        assert_eq!(f32_to_i16(-1.0), -32767);
        assert_eq!(f32_to_i16(4.0), i16::MAX);
        assert_eq!(f32_to_i16(-4.0), -32767);
        assert_eq!(f32_to_i16(0.5), 16384);
    }

    #[test]
    fn writes_a_44_byte_pcm16_mono_header() {
        let bytes = wav_pcm16(&[0.0, 0.5], 48000);
        assert_eq!(bytes.len(), 44 + 4);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 40); // 36 + data
        assert_eq!(u32::from_le_bytes(bytes[16..20].try_into().unwrap()), 16);
        assert_eq!(u16::from_le_bytes(bytes[20..22].try_into().unwrap()), 1); // PCM
        assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 1); // mono
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 48000);
        assert_eq!(u32::from_le_bytes(bytes[28..32].try_into().unwrap()), 96000); // rate * 2
        assert_eq!(u16::from_le_bytes(bytes[32..34].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(bytes[34..36].try_into().unwrap()), 16);
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 4);
        assert_eq!(&bytes[44..46], &0i16.to_le_bytes());
        assert_eq!(&bytes[46..48], &16384i16.to_le_bytes());
    }

    #[test]
    fn empty_recording_is_a_plain_header() {
        assert_eq!(wav_pcm16(&[], 44100).len(), 44);
    }

    #[test]
    fn temp_path_points_at_a_wav_in_the_temp_dir() {
        let dir = std::env::temp_dir();
        let path = temp_record_path();
        assert_eq!(path.parent(), Some(dir.as_path()));
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("vt-ghi-am-") && name.ends_with(".wav"));
        assert_ne!(temp_record_path(), path);
    }
}
