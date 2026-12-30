//! Local audio capture for screen recording:
//! 1. System audio via WASAPI loopback (`cpal` on default output device)
//! 2. Per-app Process Loopback by PID (Win 10 2004+ / Win 11 `ActivateAudioInterfaceAsync`, with safe fallback)
//! 3. Microphone input (`cpal` by device name or default)
//! All streams write 48 kHz stereo 16-bit PCM WAV `.part` files and respect `paused` without drift.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::{implement, IUnknown, Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
    IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
    IAudioCaptureClient, IAudioClient, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
    AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
    AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX, WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, BLOB, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::System::Variant::VT_BLOB;

pub const TARGET_RATE: u32 = 48_000;
pub const TARGET_CHANNELS: u16 = 2;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioOptions {
    #[serde(default)]
    pub system: bool,
    #[serde(default)]
    pub app_pid: Option<u32>,
    #[serde(default)]
    pub mic: Option<String>,
}

/// Enumerate available microphone input device names.
pub fn list_mics() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };
    devices
        .filter_map(|d| d.description().ok().map(|desc| desc.name().to_string()))
        .filter(|name| !name.trim().is_empty())
        .collect()
}

/// Resample interleaved f32 samples (any channel count) into 48 kHz stereo signed 16-bit PCM bytes.
pub fn resample_to_stereo_s16(
    input: &[f32],
    in_channels: usize,
    in_rate: u32,
    out_rate: u32,
) -> Vec<u8> {
    if input.is_empty() || in_channels == 0 || in_rate == 0 || out_rate == 0 {
        return Vec::new();
    }
    let in_frames = input.len() / in_channels;
    if in_frames == 0 {
        return Vec::new();
    }
    let out_frames = ((in_frames as u64 * u64::from(out_rate)) / u64::from(in_rate)).max(1) as usize;
    let step = in_frames as f64 / out_frames as f64;
    let mut out = Vec::with_capacity(out_frames * 4);
    for i in 0..out_frames {
        let src_f = ((i as f64 * step) as usize).min(in_frames - 1);
        let base = src_f * in_channels;
        let l = input[base];
        let r = if in_channels >= 2 { input[base + 1] } else { l };
        let li = (l.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let ri = (r.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&li.to_le_bytes());
        out.extend_from_slice(&ri.to_le_bytes());
    }
    out
}

/// Build a 44-byte RIFF/WAVE header for PCM 16-bit stereo at `rate` Hz.
pub fn wav_header(data_bytes: u32, rate: u32, channels: u16) -> [u8; 44] {
    let byte_rate = rate * u32::from(channels) * 2;
    let block_align = channels * 2;
    let riff_size = 36u32.saturating_add(data_bytes);
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&riff_size.to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    h[32..34].copy_from_slice(&block_align.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    h
}

struct WavSink {
    writer: BufWriter<File>,
    data_bytes: u32,
}

impl WavSink {
    fn create(path: &Path) -> Result<Self, String> {
        let mut f = File::create(path).map_err(|e| format!("Không tạo được file audio: {e}"))?;
        f.write_all(&wav_header(0, TARGET_RATE, TARGET_CHANNELS))
            .map_err(|e| format!("Ghi header WAV thất bại: {e}"))?;
        Ok(Self { writer: BufWriter::new(f), data_bytes: 0 })
    }

    fn write_pcm(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() && self.writer.write_all(bytes).is_ok() {
            self.data_bytes = self.data_bytes.saturating_add(bytes.len() as u32);
        }
    }

    fn finalize(mut self) -> Result<u32, String> {
        self.writer.flush().map_err(|e| e.to_string())?;
        let mut f = self.writer.into_inner().map_err(|e| e.to_string())?;
        f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        f.write_all(&wav_header(self.data_bytes, TARGET_RATE, TARGET_CHANNELS))
            .map_err(|e| e.to_string())?;
        f.flush().map_err(|e| e.to_string())?;
        Ok(self.data_bytes)
    }
}

enum TrackInner {
    Cpal { _stream: cpal::Stream },
    ProcessLoopback {
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    },
}

pub struct AudioTrack {
    path: PathBuf,
    sink: Arc<Mutex<Option<WavSink>>>,
    inner: TrackInner,
}

impl AudioTrack {
    pub fn stop(mut self) -> Option<PathBuf> {
        match &mut self.inner {
            TrackInner::Cpal { .. } => {}
            TrackInner::ProcessLoopback { stop, handle } => {
                stop.store(true, Ordering::Relaxed);
                if let Some(h) = handle.take() {
                    let _ = h.join();
                }
            }
        }
        drop(self.inner);
        let bytes = self
            .sink
            .lock()
            .ok()
            .and_then(|mut g| g.take())
            .and_then(|s| s.finalize().ok())
            .unwrap_or(0);
        if bytes > 0 {
            Some(self.path)
        } else {
            let _ = std::fs::remove_file(&self.path);
            None
        }
    }
}

fn spawn_cpal_track(
    device: &cpal::Device,
    config: cpal::SupportedStreamConfig,
    path: PathBuf,
    paused: Arc<AtomicBool>,
) -> Result<AudioTrack, String> {
    let sink = Arc::new(Mutex::new(Some(WavSink::create(&path)?)));
    let sink_cb = Arc::clone(&sink);
    let in_ch = config.channels() as usize;
    let in_rate = config.sample_rate();
    let sample_fmt = config.sample_format();
    let stream_cfg: cpal::StreamConfig = config.into();
    let err_fn = |err: cpal::Error| {
        eprintln!("cpal audio stream error: {err}");
    };

    let stream = match sample_fmt {
        cpal::SampleFormat::F32 => device.build_input_stream(
            stream_cfg,
            move |data: &[f32], _| {
                if paused.load(Ordering::Relaxed) {
                    return;
                }
                let bytes = resample_to_stereo_s16(data, in_ch, in_rate, TARGET_RATE);
                if let Ok(mut g) = sink_cb.lock()
                    && let Some(s) = g.as_mut()
                {
                    s.write_pcm(&bytes);
                }
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            stream_cfg,
            move |data: &[i16], _| {
                if paused.load(Ordering::Relaxed) {
                    return;
                }
                let floats: Vec<f32> = data.iter().map(|&x| f32::from(x) / 32768.0).collect();
                let bytes = resample_to_stereo_s16(&floats, in_ch, in_rate, TARGET_RATE);
                if let Ok(mut g) = sink_cb.lock()
                    && let Some(s) = g.as_mut()
                {
                    s.write_pcm(&bytes);
                }
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            stream_cfg,
            move |data: &[u16], _| {
                if paused.load(Ordering::Relaxed) {
                    return;
                }
                let floats: Vec<f32> = data.iter().map(|&x| (f32::from(x) / 32768.0) - 1.0).collect();
                let bytes = resample_to_stereo_s16(&floats, in_ch, in_rate, TARGET_RATE);
                if let Ok(mut g) = sink_cb.lock()
                    && let Some(s) = g.as_mut()
                {
                    s.write_pcm(&bytes);
                }
            },
            err_fn,
            None,
        ),
        other => return Err(format!("Định dạng mẫu âm thanh không hỗ trợ: {other:?}")),
    }
    .map_err(|e| format!("Không mở được luồng âm thanh: {e}"))?;

    stream.play().map_err(|e| format!("Không bắt đầu thu âm được: {e}"))?;
    Ok(AudioTrack { path, sink, inner: TrackInner::Cpal { _stream: stream } })
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct ActivationHandler {
    event: HANDLE,
}

unsafe impl Send for ActivationHandler {}
unsafe impl Sync for ActivationHandler {}

impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationHandler_Impl {
    fn ActivateCompleted(
        &self,
        _op: windows::core::Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        unsafe {
            let _ = SetEvent(self.event);
        }
        Ok(())
    }
}

fn try_start_process_loopback(
    pid: u32,
    path: PathBuf,
    paused: Arc<AtomicBool>,
) -> Result<AudioTrack, String> {
    let sink = Arc::new(Mutex::new(Some(WavSink::create(&path)?)));
    let sink_thr = Arc::clone(&sink);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thr = Arc::clone(&stop);

    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let handle = std::thread::spawn(move || {
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let com_ok = init.is_ok();
        let res = (|| -> Result<IAudioClient, String> {
            let event = unsafe { CreateEventW(None, false, false, None) }
                .map_err(|e| format!("CreateEventW: {e}"))?;
            let handler: IActivateAudioInterfaceCompletionHandler = ActivationHandler { event }.into();

            let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
                ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                    ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                        TargetProcessId: pid,
                        ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                    },
                },
            };
            let prop = PROPVARIANT {
                Anonymous: PROPVARIANT_0 {
                    Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                        vt: VT_BLOB,
                        wReserved1: 0,
                        wReserved2: 0,
                        wReserved3: 0,
                        Anonymous: PROPVARIANT_0_0_0 {
                            blob: BLOB {
                                cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                                pBlobData: (&raw mut params).cast::<u8>(),
                            },
                        },
                    }),
                },
            };

            let op = unsafe {
                ActivateAudioInterfaceAsync(
                    PCWSTR(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK.as_ptr()),
                    &IAudioClient::IID,
                    Some(&prop),
                    &handler,
                )
            }
            .map_err(|e| format!("ActivateAudioInterfaceAsync: {e}"))?;

            let wait = unsafe { WaitForSingleObject(event, 3000) };
            let _ = unsafe { CloseHandle(event) };
            if wait != WAIT_OBJECT_0 {
                return Err("Quá thời gian chờ kích hoạt Process Loopback".into());
            }

            let mut hr = windows::core::HRESULT(0);
            let mut iface: Option<IUnknown> = None;
            unsafe { op.GetActivateResult(&mut hr, &mut iface) }
                .map_err(|e| format!("GetActivateResult: {e}"))?;
            hr.ok().map_err(|e| format!("Process Loopback HRESULT: {e}"))?;
            let client: IAudioClient = iface
                .ok_or("Interface rỗng")?
                .cast()
                .map_err(|e| format!("Cast IAudioClient: {e}"))?;

            let wf = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: TARGET_CHANNELS,
                nSamplesPerSec: TARGET_RATE,
                nAvgBytesPerSec: TARGET_RATE * u32::from(TARGET_CHANNELS) * 2,
                nBlockAlign: TARGET_CHANNELS * 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            unsafe {
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &wf, None)
            }
            .map_err(|e| format!("IAudioClient::Initialize: {e}"))?;
            unsafe { client.Start() }.map_err(|e| format!("IAudioClient::Start: {e}"))?;
            Ok(client)
        })();

        match res {
            Ok(client) => {
                let _ = tx.send(Ok(()));
                if let Ok(cap) = unsafe { client.GetService::<IAudioCaptureClient>() } {
                    let frame_bytes = usize::from(TARGET_CHANNELS) * 2;
                    while !stop_thr.load(Ordering::Relaxed) {
                        let mut ptr: *mut u8 = std::ptr::null_mut();
                        let mut frames: u32 = 0;
                        let mut flags: u32 = 0;
                        let got = unsafe {
                            cap.GetBuffer(&mut ptr, &mut frames, &mut flags, None, None)
                        };
                        if got.is_ok() && frames > 0 {
                            if !paused.load(Ordering::Relaxed) && !ptr.is_null() {
                                let len = (frames as usize) * frame_bytes;
                                let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
                                if let Ok(mut g) = sink_thr.lock()
                                    && let Some(s) = g.as_mut()
                                {
                                    s.write_pcm(slice);
                                }
                            }
                            let _ = unsafe { cap.ReleaseBuffer(frames) };
                        } else {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                    }
                }
                let _ = unsafe { client.Stop() };
            }
            Err(e) => {
                let _ = tx.send(Err(e));
            }
        }
        if com_ok {
            unsafe { CoUninitialize() };
        }
    });

    match rx.recv_timeout(Duration::from_secs(4)) {
        Ok(Ok(())) => Ok(AudioTrack {
            path,
            sink,
            inner: TrackInner::ProcessLoopback { stop, handle: Some(handle) },
        }),
        Ok(Err(e)) => {
            let _ = handle.join();
            let _ = std::fs::remove_file(&path);
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            let _ = handle.join();
            let _ = std::fs::remove_file(&path);
            Err("Không nhận phản hồi khi khởi động Process Loopback".into())
        }
    }
}

/// Start all requested audio tracks (process loopback / system loopback / mic) writing to `.wav.part`.
pub fn start_audio_tracks(
    opts: &AudioOptions,
    base_part: &Path,
    paused: Arc<AtomicBool>,
) -> (Vec<AudioTrack>, Option<String>) {
    let mut tracks = Vec::new();
    let mut warnings = Vec::new();
    let host = cpal::default_host();

    let mut need_system = opts.system;
    if let Some(pid) = opts.app_pid
        && pid > 0
    {
        let p = base_part.with_extension("app.wav.part");
        match try_start_process_loopback(pid, p, Arc::clone(&paused)) {
            Ok(t) => tracks.push(t),
            Err(e) => {
                warnings.push(format!("Process loopback PID {pid} không khả dụng ({e}), chuyển sang system loopback"));
                need_system = true;
            }
        }
    }

    if need_system {
        let p = base_part.with_extension("sys.wav.part");
        if let Some(out_dev) = host.default_output_device()
            && let Ok(cfg) = out_dev.default_output_config()
        {
            match spawn_cpal_track(&out_dev, cfg, p, Arc::clone(&paused)) {
                Ok(t) => tracks.push(t),
                Err(e) => warnings.push(format!("System loopback lỗi: {e}")),
            }
        } else {
            warnings.push("Không tìm thấy thiết bị âm thanh đầu ra để thu system loopback".into());
        }
    }

    if let Some(mic_name) = opts.mic.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let p = base_part.with_extension("mic.wav.part");
        let chosen = if mic_name.eq_ignore_ascii_case("default") {
            host.default_input_device()
        } else {
            host.input_devices()
                .ok()
                .and_then(|mut it| {
                    it.find(|d| d.description().ok().is_some_and(|desc| desc.name() == mic_name))
                })
                .or_else(|| host.default_input_device())
        };
        if let Some(mic_dev) = chosen
            && let Ok(cfg) = mic_dev.default_input_config()
        {
            match spawn_cpal_track(&mic_dev, cfg, p, Arc::clone(&paused)) {
                Ok(t) => tracks.push(t),
                Err(e) => warnings.push(format!("Microphone lỗi: {e}")),
            }
        } else {
            warnings.push(format!("Không tìm thấy microphone: {mic_name}"));
        }
    }

    let warning = if warnings.is_empty() { None } else { Some(warnings.join("; ")) };
    (tracks, warning)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_mono_to_stereo_s16_preserves_length_and_values() {
        let mono = vec![0.5_f32; 480]; // 10ms at 48kHz
        let pcm = resample_to_stereo_s16(&mono, 1, 48_000, 48_000);
        assert_eq!(pcm.len(), 480 * 4);
        let l = i16::from_le_bytes([pcm[0], pcm[1]]);
        let r = i16::from_le_bytes([pcm[2], pcm[3]]);
        assert_eq!(l, r);
        assert!((l - 16384).abs() <= 1);
    }

    #[test]
    fn resample_44100_to_48000_scales_frame_count() {
        let stereo = vec![0.0_f32; 441 * 2]; // 10ms at 44.1kHz stereo
        let pcm = resample_to_stereo_s16(&stereo, 2, 44_100, 48_000);
        assert_eq!(pcm.len(), 480 * 4);
    }

    #[test]
    fn wav_header_writes_valid_riff_and_sizes() {
        let h = wav_header(1000, 48_000, 2);
        assert_eq!(&h[0..4], b"RIFF");
        assert_eq!(&h[8..12], b"WAVE");
        assert_eq!(&h[36..40], b"data");
        assert_eq!(u32::from_le_bytes(h[4..8].try_into().unwrap()), 1036);
        assert_eq!(u32::from_le_bytes(h[40..44].try_into().unwrap()), 1000);
    }

    #[test]
    fn list_mics_does_not_panic() {
        let _ = list_mics();
    }
}
