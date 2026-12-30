//! Windows Graphics Capture (WGC) single-frame screenshot, thumbnail, and continuous streaming via `windows-capture` (MIT).
use image::{imageops::FilterType, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Monitor { index: usize },
    Window { hwnd: u64 },
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct ShotOptions {
    pub target: Target,
    pub region: Option<Region>,
    pub cursor: bool,
    pub border: bool,
    pub max_width: Option<u32>,
}

/// Round dimension down to an even number `>= 2` (required by H.264 `yuv420p`).
pub fn even_dim(v: u32) -> u32 {
    (v & !1).max(2)
}

/// Clamp a requested crop region to frame dimensions; returns `None` if empty.
pub fn clamp_region(region: Region, frame_w: u32, frame_h: u32) -> Option<Region> {
    if frame_w == 0 || frame_h == 0 || region.width == 0 || region.height == 0 {
        return None;
    }
    let x = region.x.min(frame_w.saturating_sub(1));
    let y = region.y.min(frame_h.saturating_sub(1));
    let w = region.width.min(frame_w - x);
    let h = region.height.min(frame_h - y);
    if w == 0 || h == 0 {
        None
    } else {
        Some(Region { x, y, width: w, height: h })
    }
}

/// Compute proportional dimensions when downscaling to `max_width` (never upscales).
pub fn fit_max_width(width: u32, height: u32, max_width: u32) -> (u32, u32) {
    if max_width == 0 || width <= max_width || width == 0 || height == 0 {
        return (width, height);
    }
    let new_h = ((u64::from(height) * u64::from(max_width)) / u64::from(width)).max(1) as u32;
    (max_width, new_h)
}

/// Fit-scale an RGBA frame into exact `(dst_w, dst_h)` with black letterboxing (opaque alpha 255).
/// Keeps recording rock-solid when a captured window is resized mid-session.
pub fn letterbox_rgba(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let expected = (src_w as usize) * (src_h as usize) * 4;
    if src_w == dst_w && src_h == dst_h && src.len() == expected {
        return src.to_vec();
    }
    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 || src.len() < expected {
        return out;
    }
    let scale = (f64::from(dst_w) / f64::from(src_w)).min(f64::from(dst_h) / f64::from(src_h));
    let fit_w = ((f64::from(src_w) * scale).round() as u32).clamp(1, dst_w);
    let fit_h = ((f64::from(src_h) * scale).round() as u32).clamp(1, dst_h);
    let off_x = (dst_w - fit_w) / 2;
    let off_y = (dst_h - fit_h) / 2;

    for y in 0..fit_h {
        let sy = ((u64::from(y) * u64::from(src_h)) / u64::from(fit_h)).min(u64::from(src_h - 1)) as usize;
        let dst_row = ((off_y + y) as usize) * (dst_w as usize);
        let src_row = sy * (src_w as usize);
        for x in 0..fit_w {
            let sx = ((u64::from(x) * u64::from(src_w)) / u64::from(fit_w)).min(u64::from(src_w - 1)) as usize;
            let si = (src_row + sx) * 4;
            let di = (dst_row + (off_x + x) as usize) * 4;
            out[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    out
}

pub fn parse_image_format(fmt: &str) -> Result<ImageFormat, String> {
    match fmt.to_ascii_lowercase().as_str() {
        "png" => Ok(ImageFormat::Png),
        "jpg" | "jpeg" => Ok(ImageFormat::Jpeg),
        "webp" => Ok(ImageFormat::WebP),
        other => Err(format!("Định dạng ảnh không hỗ trợ: {other} (chỉ hỗ trợ png, jpg, webp)")),
    }
}

pub fn encode_png_bytes(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| format!("Encode PNG thất bại: {e}"))?;
    Ok(buf.into_inner())
}

pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

struct OneShotFlags {
    region: Option<Region>,
    out: Arc<Mutex<Option<Result<RgbaImage, String>>>>,
}

struct OneShotHandler {
    region: Option<Region>,
    out: Arc<Mutex<Option<Result<RgbaImage, String>>>>,
    scratch: Vec<u8>,
}

impl GraphicsCaptureApiHandler for OneShotHandler {
    type Flags = OneShotFlags;
    type Error = String;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            region: ctx.flags.region,
            out: ctx.flags.out,
            scratch: Vec::new(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let res = (|| -> Result<RgbaImage, String> {
            let fw = frame.width();
            let fh = frame.height();
            let buf = if let Some(req) = self.region {
                let c = clamp_region(req, fw, fh)
                    .ok_or_else(|| "Vùng chụp nằm ngoài khung hình hoặc rỗng".to_string())?;
                frame
                    .buffer_crop(c.x, c.y, c.x + c.width, c.y + c.height)
                    .map_err(|e| format!("buffer_crop failed: {e}"))?
            } else {
                frame.buffer().map_err(|e| format!("buffer failed: {e}"))?
            };
            let w = buf.width();
            let h = buf.height();
            let raw = buf.as_nopadding_buffer(&mut self.scratch);
            RgbaImage::from_raw(w, h, raw.to_vec())
                .ok_or_else(|| format!("Kích thước buffer RGBA không khớp ({w}x{h})"))
        })();
        if let Ok(mut slot) = self.out.lock() {
            *slot = Some(res);
        }
        capture_control.stop();
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        if let Ok(mut slot) = self.out.lock()
            && slot.is_none()
        {
            *slot = Some(Err("Nguồn chụp đã đóng trước khi lấy được khung hình".into()));
        }
        Ok(())
    }
}

pub fn capture_one_frame(opts: &ShotOptions) -> Result<RgbaImage, String> {
    let cursor = if opts.cursor {
        CursorCaptureSettings::WithCursor
    } else {
        CursorCaptureSettings::WithoutCursor
    };
    let border = if opts.border {
        DrawBorderSettings::WithBorder
    } else {
        DrawBorderSettings::WithoutBorder
    };
    let slot: Arc<Mutex<Option<Result<RgbaImage, String>>>> = Arc::new(Mutex::new(None));
    let flags = OneShotFlags {
        region: opts.region,
        out: Arc::clone(&slot),
    };

    match opts.target {
        Target::Monitor { index } => {
            let monitors = Monitor::enumerate().map_err(|e| format!("Monitor::enumerate: {e}"))?;
            let monitor = monitors
                .into_iter()
                .nth(index)
                .ok_or_else(|| format!("Không tìm thấy màn hình chỉ số {index}"))?;
            let settings = Settings::new(
                monitor,
                cursor,
                border,
                SecondaryWindowSettings::Default,
                MinimumUpdateIntervalSettings::Default,
                DirtyRegionSettings::Default,
                ColorFormat::Rgba8,
                flags,
            );
            OneShotHandler::start(settings).map_err(|e| format!("WGC monitor capture failed: {e:?}"))?;
        }
        Target::Window { hwnd } => {
            let window = Window::from_raw_hwnd(hwnd as usize as *mut c_void);
            if !window.is_valid() {
                return Err(format!("Cửa sổ không hợp lệ hoặc đã đóng (hwnd={hwnd})"));
            }
            let settings = Settings::new(
                window,
                cursor,
                border,
                SecondaryWindowSettings::Default,
                MinimumUpdateIntervalSettings::Default,
                DirtyRegionSettings::Default,
                ColorFormat::Rgba8,
                flags,
            );
            OneShotHandler::start(settings).map_err(|e| format!("WGC window capture failed: {e:?}"))?;
        }
    }

    let mut img = slot
        .lock()
        .map_err(|_| "Lock poisoned".to_string())?
        .take()
        .ok_or_else(|| "Không nhận được khung hình nào từ WGC".to_string())??;

    if let Some(max_w) = opts.max_width {
        let (nw, nh) = fit_max_width(img.width(), img.height(), max_w);
        if nw != img.width() || nh != img.height() {
            img = image::imageops::resize(&img, nw, nh, FilterType::Triangle);
        }
    }
    Ok(img)
}

pub fn save_image(img: &RgbaImage, out: &Path, fmt: ImageFormat) -> Result<(), String> {
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("Không tạo được thư mục lưu ảnh: {e}"))?;
    }
    if fmt == ImageFormat::Jpeg {
        let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
        rgb.save_with_format(out, fmt)
            .map_err(|e| format!("Lưu ảnh JPEG thất bại: {e}"))
    } else {
        img.save_with_format(out, fmt)
            .map_err(|e| format!("Lưu ảnh thất bại: {e}"))
    }
}

/// Shared latest RGBA frame updated event-driven by WGC for continuous recording.
pub struct LatestFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub closed: bool,
}

pub struct StreamFlags {
    region: Option<Region>,
    latest: Arc<Mutex<Option<LatestFrame>>>,
}

pub struct StreamHandler {
    region: Option<Region>,
    latest: Arc<Mutex<Option<LatestFrame>>>,
    scratch: Vec<u8>,
}

impl GraphicsCaptureApiHandler for StreamHandler {
    type Flags = StreamFlags;
    type Error = String;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            region: ctx.flags.region,
            latest: ctx.flags.latest,
            scratch: Vec::new(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let fw = frame.width();
        let fh = frame.height();
        if fw == 0 || fh == 0 {
            return Ok(());
        }
        let buf = if let Some(req) = self.region {
            let Some(c) = clamp_region(req, fw, fh) else {
                return Ok(());
            };
            match frame.buffer_crop(c.x, c.y, c.x + c.width, c.y + c.height) {
                Ok(b) => b,
                Err(_) => return Ok(()),
            }
        } else {
            match frame.buffer() {
                Ok(b) => b,
                Err(_) => return Ok(()),
            }
        };
        let w = buf.width();
        let h = buf.height();
        let raw = buf.as_nopadding_buffer(&mut self.scratch);
        if raw.len() == (w as usize) * (h as usize) * 4
            && let Ok(mut g) = self.latest.lock()
        {
            *g = Some(LatestFrame {
                width: w,
                height: h,
                rgba: raw.to_vec(),
                closed: false,
            });
        }
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        if let Ok(mut g) = self.latest.lock()
            && let Some(lf) = g.as_mut()
        {
            lf.closed = true;
        }
        Ok(())
    }
}

pub struct StreamCapture {
    pub latest: Arc<Mutex<Option<LatestFrame>>>,
    control: Option<CaptureControl<StreamHandler, String>>,
}

impl StreamCapture {
    pub fn start(
        target: &Target,
        region: Option<Region>,
        cursor: bool,
        border: bool,
    ) -> Result<Self, String> {
        let latest = Arc::new(Mutex::new(None));
        let flags = StreamFlags { region, latest: Arc::clone(&latest) };
        let cursor_s = if cursor {
            CursorCaptureSettings::WithCursor
        } else {
            CursorCaptureSettings::WithoutCursor
        };
        let border_s = if border {
            DrawBorderSettings::WithBorder
        } else {
            DrawBorderSettings::WithoutBorder
        };

        let control = match *target {
            Target::Monitor { index } => {
                let monitors = Monitor::enumerate().map_err(|e| format!("Monitor::enumerate: {e}"))?;
                let monitor = monitors
                    .into_iter()
                    .nth(index)
                    .ok_or_else(|| format!("Không tìm thấy màn hình chỉ số {index}"))?;
                let settings = Settings::new(
                    monitor,
                    cursor_s,
                    border_s,
                    SecondaryWindowSettings::Default,
                    MinimumUpdateIntervalSettings::Default,
                    DirtyRegionSettings::Default,
                    ColorFormat::Rgba8,
                    flags,
                );
                StreamHandler::start_free_threaded(settings)
                    .map_err(|e| format!("WGC stream monitor failed: {e:?}"))?
            }
            Target::Window { hwnd } => {
                let window = Window::from_raw_hwnd(hwnd as usize as *mut c_void);
                if !window.is_valid() {
                    return Err(format!("Cửa sổ không hợp lệ hoặc đã đóng (hwnd={hwnd})"));
                }
                let settings = Settings::new(
                    window,
                    cursor_s,
                    border_s,
                    SecondaryWindowSettings::Default,
                    MinimumUpdateIntervalSettings::Default,
                    DirtyRegionSettings::Default,
                    ColorFormat::Rgba8,
                    flags,
                );
                StreamHandler::start_free_threaded(settings)
                    .map_err(|e| format!("WGC stream window failed: {e:?}"))?
            }
        };

        Ok(Self { latest, control: Some(control) })
    }

    pub fn stop(&mut self) {
        if let Some(ctrl) = self.control.take() {
            let _ = ctrl.stop();
        }
    }
}

impl Drop for StreamCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_region_bounds_inside_frame() {
        let r = Region { x: 1800, y: 1000, width: 300, height: 200 };
        assert_eq!(clamp_region(r, 1920, 1080), Some(Region { x: 1800, y: 1000, width: 120, height: 80 }));
        assert_eq!(clamp_region(Region { x: 0, y: 0, width: 0, height: 10 }, 100, 100), None);
        assert_eq!(clamp_region(Region { x: 0, y: 0, width: 10, height: 10 }, 0, 100), None);
    }

    #[test]
    fn fit_max_width_scales_proportionally_without_upscaling() {
        assert_eq!(fit_max_width(1920, 1080, 320), (320, 180));
        assert_eq!(fit_max_width(200, 100, 320), (200, 100));
        assert_eq!(fit_max_width(1920, 1080, 0), (1920, 1080));
    }

    #[test]
    fn parse_image_format_accepts_png_jpg_webp() {
        assert_eq!(parse_image_format("png").unwrap(), ImageFormat::Png);
        assert_eq!(parse_image_format("JPEG").unwrap(), ImageFormat::Jpeg);
        assert_eq!(parse_image_format("webp").unwrap(), ImageFormat::WebP);
        assert!(parse_image_format("bmp").is_err());
    }

    #[test]
    fn letterbox_rgba_handles_resize_without_panic() {
        let src = vec![200u8; 4 * 2 * 4]; // 4x2
        let dst = letterbox_rgba(&src, 4, 2, 8, 8);
        assert_eq!(dst.len(), 8 * 8 * 4);
        // Top row is black bar with opaque alpha
        assert_eq!(&dst[0..4], &[0, 0, 0, 255]);
        // Middle row has scaled pixel
        let mid = (4 * 8 + 4) * 4;
        assert_eq!(dst[mid], 200);
        assert_eq!(even_dim(1919), 1918);
        assert_eq!(even_dim(1), 2);
    }

    #[test]
    fn base64_encode_matches_standard() {
        assert_eq!(base64_encode(b"Ariko"), "QXJpa28=");
        assert_eq!(base64_encode(b""), "");
    }
}
