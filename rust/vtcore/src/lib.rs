//! Code the application's parts share, called through a C interface: one JSON text in, one JSON text out.
pub mod ai;
pub mod cluster;
pub mod input;
pub mod srt;

use std::ffi::{CStr, CString, c_char};

/// # Safety
/// `request` is a NUL-terminated UTF-8 text. The result belongs to the caller and goes back through `vt_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_chat(request: *const c_char) -> *mut c_char {
    let text = unsafe { CStr::from_ptr(request) }.to_string_lossy();
    // a panic must not cross into the caller's runtime
    let reply = std::panic::catch_unwind(|| ai::handle(&text)).unwrap_or_else(|_| r#"{"error":"vtcore failed","code":"VTCORE_FAILED"}"#.into());
    CString::new(reply).unwrap_or_default().into_raw()
}

/// `[[name, address, default model], ...]`, freed with `vt_free`.
#[unsafe(no_mangle)]
pub extern "C" fn vt_providers() -> *mut c_char {
    CString::new(ai::PROVIDERS_JSON).unwrap_or_default().into_raw()
}

/// # Safety
/// `reply` came from `vt_chat`, `vt_providers`, `vt_safe_name` or `vt_safe_filename` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_free(reply: *mut c_char) {
    if !reply.is_null() {
        drop(unsafe { CString::from_raw(reply) });
    }
}

/// # Safety
/// `url` is a NUL-terminated UTF-8 text (or null). Returns 1 when allowed, 0 otherwise.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_is_ai_url(url: *const c_char) -> i32 {
    if url.is_null() {
        return 0;
    }
    let Ok(text) = unsafe { CStr::from_ptr(url) }.to_str() else { return 0 };
    std::panic::catch_unwind(|| i32::from(input::is_ai_url(text))).unwrap_or(0)
}

/// # Safety
/// `given` is a NUL-terminated UTF-8 text (or null). Result is freed with `vt_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_safe_name(given: *const c_char, keep_dirs: i32) -> *mut c_char {
    let text = if given.is_null() { "" } else { &unsafe { CStr::from_ptr(given) }.to_string_lossy() };
    let name = std::panic::catch_unwind(|| input::safe_name(text, keep_dirs != 0)).unwrap_or_else(|_| "file".into());
    CString::new(name).unwrap_or_else(|_| CString::new("file").unwrap()).into_raw()
}

/// # Safety
/// `given` is a NUL-terminated UTF-8 text (or null). Result is freed with `vt_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_safe_filename(given: *const c_char, keep_dirs: i32) -> *mut c_char {
    let text = if given.is_null() { "" } else { &unsafe { CStr::from_ptr(given) }.to_string_lossy() };
    let name = std::panic::catch_unwind(|| input::safe_filename(text, keep_dirs != 0)).unwrap_or_else(|_| "file".into());
    CString::new(name).unwrap_or_else(|_| CString::new("file").unwrap()).into_raw()
}

fn static_cstr(name: Option<&'static str>) -> *const c_char {
    match name {
        Some("mov") => c"mov".as_ptr(),
        Some("matroska") => c"matroska".as_ptr(),
        Some("avi") => c"avi".as_ptr(),
        Some("wav") => c"wav".as_ptr(),
        Some("mp3") => c"mp3".as_ptr(),
        Some("ogg") => c"ogg".as_ptr(),
        Some("flac") => c"flac".as_ptr(),
        Some("aac") => c"aac".as_ptr(),
        Some("mpegts") => c"mpegts".as_ptr(),
        Some("png") => c"png".as_ptr(),
        Some("jpg") => c"jpg".as_ptr(),
        Some("webp") => c"webp".as_ptr(),
        Some("bmp") => c"bmp".as_ptr(),
        _ => std::ptr::null(),
    }
}

/// # Safety
/// `head` has `len` readable bytes and `ext` is a NUL-terminated UTF-8 text. Returns a static C string or null (do not free).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_media_format(head: *const u8, len: usize, ext: *const c_char) -> *const c_char {
    if head.is_null() || len == 0 || ext.is_null() {
        return std::ptr::null();
    }
    let Ok(ext) = unsafe { CStr::from_ptr(ext) }.to_str() else { return std::ptr::null() };
    let head = unsafe { std::slice::from_raw_parts(head, len.min(1024 * 1024)) };
    std::panic::catch_unwind(|| static_cstr(input::media_format(head, ext))).unwrap_or(std::ptr::null())
}

/// # Safety
/// `head` has `len` readable bytes. Returns a static C string (`png`/`jpg`/`webp`/`bmp`) or null (do not free).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_image_format(head: *const u8, len: usize, max_pixels: u64) -> *const c_char {
    if head.is_null() || len == 0 {
        return std::ptr::null();
    }
    // Camera/Photoshop JPEGs can hold >1 MiB of EXIF/XMP/ICC metadata before the frame header.
    let head = unsafe { std::slice::from_raw_parts(head, len.min(256 * 1024 * 1024)) };
    std::panic::catch_unwind(|| static_cstr(input::image_format(head, max_pixels))).unwrap_or(std::ptr::null())
}

/// # Safety
/// `head` has `len` readable bytes and `ext` is a NUL-terminated UTF-8 text. Returns 1 when valid, 0 otherwise.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_is_image(head: *const u8, len: usize, ext: *const c_char, max_pixels: u64) -> i32 {
    if head.is_null() || len == 0 || ext.is_null() {
        return 0;
    }
    let Ok(ext) = unsafe { CStr::from_ptr(ext) }.to_str() else { return 0 };
    let head = unsafe { std::slice::from_raw_parts(head, len.min(256 * 1024 * 1024)) };
    std::panic::catch_unwind(|| i32::from(input::is_image(head, ext, max_pixels))).unwrap_or(0)
}

/// # Safety
/// `data` holds `n * dim` numbers and `out` has room for `n`. Returns 0, or 1 when nothing was written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_cluster(data: *const f64, n: usize, dim: usize, k: usize, out: *mut i32) -> i32 {
    if n == 0 {
        return 0;
    }
    if data.is_null() || out.is_null() || dim == 0 || n > 20_000 || dim > 4096 {
        return 1;
    }
    let data = unsafe { std::slice::from_raw_parts(data, n * dim) };
    let Ok(groups) = std::panic::catch_unwind(|| cluster::average_linkage(data, dim, k)) else { return 1 };
    unsafe { std::slice::from_raw_parts_mut(out, n) }.copy_from_slice(&groups);
    0
}

/// # Safety
/// `text` is a NUL-terminated UTF-8 SRT text. Result is freed with `vt_srt_free`.
/// Returns a JSON string `[[start, end, text], ...]` — one source of truth for SRT parsing across Python and C#.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_srt_parse(text: *const c_char) -> *mut c_char {
    if text.is_null() {
        return CString::new("[]").unwrap_or_default().into_raw();
    }
    let input = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    let json = std::panic::catch_unwind(|| srt::parse_json(&input)).unwrap_or_else(|_| "[]".into());
    CString::new(json).unwrap_or_else(|_| CString::new("[]").unwrap()).into_raw()
}

/// # Safety
/// `reply` came from `vt_srt_parse` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vt_srt_free(reply: *mut c_char) {
    if !reply.is_null() {
        drop(unsafe { CString::from_raw(reply) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_input_checks_handle_valid_and_null_arguments() {
        unsafe {
            assert_eq!(vt_is_ai_url(std::ptr::null()), 0);
            assert_eq!(vt_is_ai_url(c"https://api.openai.com/v1".as_ptr()), 1);
            assert_eq!(vt_is_ai_url(c"http://example.com".as_ptr()), 0);

            let p = vt_safe_name(c"../../ch1/001.png".as_ptr(), 1);
            assert_eq!(CStr::from_ptr(p).to_str().unwrap(), "ch1_001.png");
            vt_free(p);
            let p = vt_safe_name(std::ptr::null(), 0);
            assert_eq!(CStr::from_ptr(p).to_str().unwrap(), "file");
            vt_free(p);

            let p = vt_safe_filename(c"../../ch1/page (1).jpg".as_ptr(), 1);
            assert_eq!(CStr::from_ptr(p).to_str().unwrap(), "ch1_page (1).jpg");
            vt_free(p);
            let p = vt_safe_filename(c"page (1).jpg".as_ptr(), 0);
            assert_eq!(CStr::from_ptr(p).to_str().unwrap(), "page (1).jpg");
            vt_free(p);
            let p = vt_safe_filename(std::ptr::null(), 0);
            assert_eq!(CStr::from_ptr(p).to_str().unwrap(), "file");
            vt_free(p);

            let mp4 = b"\0\0\0\x10ftypmp42\0\0\0\0";
            let fmt = vt_media_format(mp4.as_ptr(), mp4.len(), c".mp4".as_ptr());
            assert_eq!(CStr::from_ptr(fmt).to_str().unwrap(), "mov");
            assert!(vt_media_format(std::ptr::null(), 0, c".mp4".as_ptr()).is_null());
            // every name input::media_format gives crosses the boundary: a kind missing here is a real file refused
            let adts = [0xFF, 0xF1, 0x50, 0x80, 0x02, 0x1F, 0xFC, 0, 0, 0, 0, 0];
            let fmt = vt_media_format(adts.as_ptr(), adts.len(), c".aac".as_ptr());
            assert!(!fmt.is_null(), "ADTS AAC named .aac");
            assert_eq!(CStr::from_ptr(fmt).to_str().unwrap(), "aac");
            let mut ts = vec![0u8; 400];
            (ts[0], ts[188], ts[376]) = (0x47, 0x47, 0x47);
            let fmt = vt_media_format(ts.as_ptr(), ts.len(), c".ts".as_ptr());
            assert!(!fmt.is_null(), "MPEG-TS named .ts");
            assert_eq!(CStr::from_ptr(fmt).to_str().unwrap(), "mpegts");

            let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1];
            let img = vt_image_format(png.as_ptr(), png.len(), 0);
            assert_eq!(CStr::from_ptr(img).to_str().unwrap(), "png");
            assert_eq!(vt_is_image(png.as_ptr(), png.len(), c".png".as_ptr(), 0), 1);
            assert_eq!(vt_is_image(png.as_ptr(), png.len(), c".jpg".as_ptr(), 0), 0);
            assert_eq!(vt_is_image(std::ptr::null(), 0, c".png".as_ptr(), 0), 0);

            // JPEG with >1 MiB of EXIF metadata before SOF must not be truncated by the FFI boundary
            let mut big_jpg = vec![0xFF, 0xD8];
            for _ in 0..18 {
                big_jpg.extend_from_slice(&[0xFF, 0xE1, 0xFE, 0x00]);
                big_jpg.resize(big_jpg.len() + 0xFE00 - 2, 0);
            }
            big_jpg.extend_from_slice(&[0xFF, 0xC0, 0, 11, 8, 0, 32, 0, 64, 1, 1, 0x11, 0]);
            assert!(big_jpg.len() > 1024 * 1024);
            let fmt = vt_image_format(big_jpg.as_ptr(), big_jpg.len(), 0);
            assert_eq!(CStr::from_ptr(fmt).to_str().unwrap(), "jpg");
            assert_eq!(vt_is_image(big_jpg.as_ptr(), big_jpg.len(), c".jpg".as_ptr(), 0), 1);

            // SRT parsing through the FFI boundary
            let srt = c"1\n00:00:01,500 --> 00:00:03,250\nhello\nworld\n\n2\n0:0:4,0 --> 0:0:5,0\nx\n";
            let p = vt_srt_parse(srt.as_ptr() as *const c_char);
            let json = CStr::from_ptr(p).to_str().unwrap();
            assert!(json.contains("1.5"));
            assert!(json.contains("hello"));
            vt_srt_free(p);

            // null input returns empty array
            let p = vt_srt_parse(std::ptr::null());
            assert_eq!(CStr::from_ptr(p).to_str().unwrap(), "[]");
            vt_srt_free(p);
        }
    }
}
