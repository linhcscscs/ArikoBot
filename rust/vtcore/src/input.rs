//! Shared checks for untrusted input: AI URLs, uploaded / archived file names, and media / image headers.

/// Largest picture accepted (width * height): a tiny compressed file can otherwise claim gigabytes of pixels.
pub const MAX_PIXELS: u64 = 40_000_000;

/// The names of this machine.
pub fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
}

/// A key is only ever sent over https, or to a model on this machine.
pub fn is_ai_url(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() {
        return false;
    }
    let Ok(uri) = url.parse::<ureq::http::Uri>() else { return false };
    // "user@host" would put something other than the visible name in charge
    if uri.authority().is_none_or(|a| a.as_str().contains('@')) {
        return false;
    }
    let Some(host) = uri.host().filter(|h| !h.is_empty()) else { return false };
    let Some(scheme) = uri.scheme_str() else { return false };
    if scheme.eq_ignore_ascii_case("https") {
        true
    } else if scheme.eq_ignore_ascii_case("http") {
        is_loopback(host)
    } else {
        false
    }
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F
            | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0x3099..=0x309A
            | 0xFE20..=0xFE2F
    )
}

fn is_windows_reserved(stem: &str) -> bool {
    let base = stem.split('.').next().unwrap_or("").trim_end_matches(' ');
    let upper = base.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM0" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "COM¹" | "COM²" | "COM³"
            | "LPT0" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9" | "LPT¹" | "LPT²" | "LPT³"
    )
}

fn is_windows_bad_char(c: char) -> bool {
    c.is_control() || is_invisible_format(c) || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// Unicode format (Cf) characters: invisible, and the bidi ones make "a\u{202E}gpj.exe" read as "aexe.jpg".
/// ZWNJ / ZWJ (U+200C, U+200D) stay: Persian, Indic scripts and emoji need them.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c as u32,
        0x00AD | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2 | 0x180E
            | 0x200B | 0x200E..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F
            | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F
    )
}

/// An uploaded or archived file name without anything that means something to a file system or a command line.
/// When `keep_dirs` is true, folder segments (other than `.` / `..`) are joined with `_` instead of dropped.
pub fn safe_name(given: &str, keep_dirs: bool) -> String {
    let last = given.rsplit(['/', '\\', ':']).next();
    if matches!(last, None | Some("" | "." | "..")) {
        return "file".to_string();
    }

    let flat = if keep_dirs {
        given.split(['/', '\\', ':']).filter(|p| !matches!(*p, "" | "." | "..")).collect::<Vec<_>>().join("_")
    } else {
        last.unwrap().to_string()
    };

    let (raw_stem, raw_ext) = match flat.rfind('.') {
        Some(i) if i + 1 < flat.len() => (&flat[..i], &flat[i..]),
        _ => (flat.as_str(), ""),
    };

    let mut ext = String::new();
    if let Some(rest) = raw_ext.strip_prefix('.') {
        let cleaned: String = rest.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect();
        if !cleaned.is_empty() && cleaned.len() + 1 <= 6 {
            ext.push('.');
            ext.push_str(&cleaned);
        }
    }

    let mut stem = String::with_capacity(raw_stem.len());
    for c in raw_stem.chars() {
        if c.is_alphanumeric() || is_combining_mark(c) || matches!(c, ' ' | '_' | '-' | '.') {
            stem.push(c);
        } else {
            stem.push('_');
        }
    }
    while stem.contains("..") {
        stem = stem.replace("..", "_");
    }
    let trimmed = stem.trim_matches(|c| matches!(c, ' ' | '-' | '.'));
    let max_len = if keep_dirs { 100 } else { 60 };
    let count = trimmed.chars().count();
    let bounded: String = if count <= max_len {
        trimmed.to_string()
    } else if keep_dirs {
        trimmed.chars().skip(count - max_len).collect::<String>().trim_start_matches(|c| matches!(c, ' ' | '-' | '.' | '_')).to_string()
    } else {
        trimmed.chars().take(max_len).collect::<String>().trim_end_matches(|c| matches!(c, ' ' | '-' | '.')).to_string()
    };

    let mut out = if bounded.is_empty() { "file".to_string() } else { bounded };
    if is_windows_reserved(&out) {
        out.insert(0, '_');
    }
    out.push_str(&ext);
    out
}

/// A file name that keeps what is safe on disk (brackets, dots, unicode, case) and blocks only path parts,
/// control characters and characters Windows refuses.
/// When `keep_dirs` is true, folder segments (other than `.` / `..`) are joined with `_` instead of dropped.
pub fn safe_filename(given: &str, keep_dirs: bool) -> String {
    // Strip a leading Windows drive prefix (e.g. "C:") so "C:page.jpg" and "C:\dir\page.jpg" drop the drive part.
    let rest = match given.as_bytes() {
        [d, b':', ..] if d.is_ascii_alphabetic() => &given[2..],
        _ => given,
    };

    let last = rest.rsplit(['/', '\\']).next();
    if matches!(last, None | Some("" | "." | "..")) {
        return "file".to_string();
    }

    let flat = if keep_dirs {
        rest.split(['/', '\\'])
            .filter(|p| !matches!(*p, "" | "." | ".."))
            .collect::<Vec<_>>()
            .join("_")
    } else {
        last.unwrap().to_string()
    };

    let mut clean: String = flat
        .chars()
        .map(|c| if is_windows_bad_char(c) { '_' } else { c })
        .collect();

    // Windows strips/refuses trailing spaces and dots.
    clean = clean.trim_end_matches(|c| matches!(c, ' ' | '.')).to_string();

    // Keep within a safe component length for Windows paths while preserving the extension.
    const MAX_UTF16: usize = 180;
    if clean.encode_utf16().count() > MAX_UTF16 {
        let (stem, ext) = match clean.rfind('.') {
            Some(i) if i > 0 && i + 1 < clean.len() => {
                let candidate = &clean[i..];
                if candidate.encode_utf16().count() <= 16 && !candidate.contains(' ') {
                    (&clean[..i], candidate)
                } else {
                    (clean.as_str(), "")
                }
            }
            _ => (clean.as_str(), ""),
        };
        let budget = MAX_UTF16.saturating_sub(ext.encode_utf16().count());
        let cut: String = if keep_dirs {
            let mut acc = 0usize;
            let mut rev = Vec::new();
            for c in stem.chars().rev() {
                let u = c.len_utf16();
                if acc + u > budget {
                    break;
                }
                acc += u;
                rev.push(c);
            }
            rev.into_iter().rev().collect()
        } else {
            let mut acc = 0usize;
            stem.chars()
                .take_while(|c| {
                    let u = c.len_utf16();
                    if acc + u <= budget {
                        acc += u;
                        true
                    } else {
                        false
                    }
                })
                .collect()
        };
        clean = if ext.is_empty() {
            cut.trim_end_matches(|c| matches!(c, ' ' | '.')).to_string()
        } else {
            format!("{cut}{ext}")
        };
    }

    if clean.is_empty() || matches!(clean.as_str(), "." | "..") {
        return "file".to_string();
    }
    if is_windows_reserved(&clean) {
        clean.insert(0, '_');
    }
    clean
}

/// How much of a file the callers give to judge it by; fewer bytes than this are the whole file.
const MEDIA_HEAD: usize = 64 * 1024;

/// The ffmpeg demuxer for a media file whose extension and first bytes agree; `None` when disguised or unsupported.
pub fn media_format(head: &[u8], ext: &str) -> Option<&'static str> {
    if head.len() < 12 {
        return None;
    }
    match ext.trim().to_ascii_lowercase().as_str() {
        ".mp4" | ".mov" | ".m4v" | ".m4a" if iso_media(head) => Some("mov"),
        ".mkv" | ".webm" if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) => Some("matroska"),
        ".avi" if head.starts_with(b"RIFF") && &head[8..12] == b"AVI " => Some("avi"),
        ".wav" if head.starts_with(b"RIFF") && &head[8..12] == b"WAVE" => Some("wav"),
        ".mp3" if mp3_stream(head) => Some("mp3"),
        ".aac" if head[0] == 0xFF && (head[1] & 0xF6) == 0xF0 && (head[2] >> 2) & 0x0F < 13 => Some("aac"),
        ".ts" if head.len() > 188 && head[0] == 0x47 && head[188] == 0x47 => Some("mpegts"),
        ".ogg" if head.starts_with(b"OggS") => Some("ogg"),
        ".flac" if head.starts_with(b"fLaC") => Some("flac"),
        _ => None,
    }
}

/// An MP4 or QuickTime file by its top-level atoms, from the first byte on: each a size of at least its own header (0 is "to the
/// end of the file", 1 has the real size in the eight bytes after the name) and a name of four letters, digits or spaces, and
/// among them one that real media has. Older QuickTime files have no ftyp and start with another atom, but "free", "wide" or
/// "skip" hold nothing: a file is not a video for starting with one. An atom may go on after the bytes given when there may be
/// more of the file than these (`MEDIA_HEAD`); a whole file ends where its last atom ends.
fn iso_media(head: &[u8]) -> bool {
    let whole = head.len() < MEDIA_HEAD;
    let (mut at, mut media) = (0usize, false);
    loop {
        let Some(header) = head.get(at..at + 8) else { return media && (at == head.len() || !whole) };
        let (size, name) = header.split_at(4);
        if !name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b' ') {
            return false;
        }
        media |= [b"ftyp", b"moov", b"mdat", b"moof", b"styp"].iter().any(|a| name == *a);
        let (size, least) = match u32::from_be_bytes([size[0], size[1], size[2], size[3]]) {
            0 => return media,
            1 => match head.get(at + 8..at + 16) {
                Some(long) => (u64::from_be_bytes([long[0], long[1], long[2], long[3], long[4], long[5], long[6], long[7]]), 16),
                None => return media && !whole,
            },
            short => (short as u64, 8),
        };
        if size < least {
            return false;
        }
        match usize::try_from(size).ok().and_then(|size| at.checked_add(size)).filter(|end| *end <= head.len()) {
            Some(end) => at = end,
            None => return media && !whole,
        }
    }
}

/// Bytes that may come before the first MP3 frame (a cut stream, padding); more than that is another kind of file.
const MP3_JUNK: usize = 4096;

/// An MP3 by what follows its ID3v2 tags: within a little junk, two frames in a row of the same stream. One frame header
/// alone is three bytes that a text may hold too (a DASH manifest in Latin-1, which ffmpeg then opens as a list of files),
/// so what comes before the frames must not read as text either. A tag that ends after `head` leaves nothing to judge by:
/// the caller gives the bytes after the tag instead.
fn mp3_stream(head: &[u8]) -> bool {
    let mut at = 0;
    while let Some(tag) = head.get(at..at + 10).filter(|t| t.starts_with(b"ID3") && t[3] < 0xFF && t[4] < 0xFF && t[6..].iter().all(|b| b & 0x80 == 0)) {
        let size = tag[6..].iter().fold(0usize, |n, b| n << 7 | *b as usize);
        at += 10 + size + if tag[5] & 0x10 != 0 { 10 } else { 0 }; // a footer repeats the header
    }
    let Some(sound) = head.get(at..) else { return false };
    (0..sound.len().min(MP3_JUNK)).find(|&i| mpeg_audio_frame(&sound[i..]).is_some_and(|len| sound.get(i + len..).and_then(mpeg_audio_frame).is_some() && sound[i + 1] & 0x1E == sound[i + len + 1] & 0x1E && sound[i + 2] & 0x0C == sound[i + len + 2] & 0x0C))
        .is_some_and(|i| !reads_as_text(&sound[..i]))
}

/// A page, a manifest or a playlist: what one starts with, or a line's worth of bytes that are all letters, signs and spaces
/// (padding is one byte many times over, 0x00 or 0xFF, and is not).
fn reads_as_text(junk: &[u8]) -> bool {
    let start = junk.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(junk).trim_ascii_start();
    [&b"<"[..], b"#EXTM3U", b"ffconcat"].iter().any(|mark| start.starts_with(mark))
        || junk.len() >= 16 && junk.iter().all(|b| matches!(b, b'\t' | b'\n' | b'\r' | 0x20..=0x7E | 0x80..)) && junk.iter().filter(|b| b.is_ascii()).count() * 2 >= junk.len()
}

/// The length in bytes of the MPEG audio layer I-III frame that starts here: a known version, a real bitrate and sample rate
/// (ADTS, layer 0, is not one). `None` when these bytes are no frame header.
fn mpeg_audio_frame(b: &[u8]) -> Option<usize> {
    if b.len() < 4 || b[0] != 0xFF || b[1] & 0xE0 != 0xE0 {
        return None;
    }
    let (version, layer, rate_bits, pad) = ((b[1] >> 3) & 3, (b[1] >> 1) & 3, (b[2] >> 2) & 3, ((b[2] >> 1) & 1) as usize);
    if version == 1 || layer == 0 || rate_bits == 3 || matches!(b[2] >> 4, 0 | 15) {
        return None;
    }
    // kbit/s by bitrate index: MPEG-1 layers I, II, III, then MPEG-2 / 2.5 layer I and layers II-III
    const KBPS: [[usize; 15]; 5] = [
        [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
        [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
        [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    ];
    let table = match (version == 3, layer) {
        (true, 3) => 0,
        (true, 2) => 1,
        (true, _) => 2,
        (false, 3) => 3,
        (false, _) => 4,
    };
    let bitrate = KBPS[table][(b[2] >> 4) as usize] * 1000;
    let rate = [44100, 48000, 32000][rate_bits as usize] >> match version { 3 => 0, 2 => 1, _ => 2 };
    Some(match layer {
        3 => (12 * bitrate / rate + pad) * 4,
        1 if version != 3 => 72 * bitrate / rate + pad,
        _ => 144 * bitrate / rate + pad,
    })
}

fn fits(w: u64, h: u64, max_pixels: u64) -> bool {
    let limit = if max_pixels == 0 { MAX_PIXELS } else { max_pixels };
    w > 0 && h > 0 && w.checked_mul(h).is_some_and(|p| p <= limit)
}

fn le24(b: &[u8]) -> u64 {
    (b[0] as u64) | ((b[1] as u64) << 8) | ((b[2] as u64) << 16)
}

/// Picture format (`"png"`, `"jpg"`, `"webp"`, `"bmp"`) when the header is valid and within `max_pixels` (0 = default).
pub fn image_format(head: &[u8], max_pixels: u64) -> Option<&'static str> {
    if head.len() >= 24
        && head.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
        && &head[8..16] == b"\0\0\0\x0dIHDR"
    {
        let w = u32::from_be_bytes([head[16], head[17], head[18], head[19]]) as u64;
        let h = u32::from_be_bytes([head[20], head[21], head[22], head[23]]) as u64;
        return fits(w, h, max_pixels).then_some("png");
    }
    if head.len() >= 25 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" {
        let (w, h) = match &head[12..16] {
            b"VP8X" if head.len() >= 30 => (le24(&head[24..27]) + 1, le24(&head[27..30]) + 1),
            b"VP8L" if head[20] == 0x2F => {
                let bits = u32::from_le_bytes([head[21], head[22], head[23], head[24]]);
                ((bits & 0x3FFF) as u64 + 1, ((bits >> 14) & 0x3FFF) as u64 + 1)
            }
            b"VP8 " if head.len() >= 30 && (head[20] & 1) == 0 && &head[23..26] == &[0x9D, 0x01, 0x2A] => (
                (u16::from_le_bytes([head[26], head[27]]) & 0x3FFF) as u64,
                (u16::from_le_bytes([head[28], head[29]]) & 0x3FFF) as u64,
            ),
            _ => return None,
        };
        return fits(w, h, max_pixels).then_some("webp");
    }
    if head.len() >= 4 && head[0] == 0xFF && head[1] == 0xD8 {
        // JPEG: walk the segments to the frame header
        let mut at = 2usize;
        while at + 9 <= head.len() && head[at] == 0xFF {
            let marker = head[at + 1];
            // markers without a length, fill bytes, and SOS (entropy data follows): never disagree with the decoder
            if marker < 0xC0 || marker == 0xFF || (0xD0..=0xDA).contains(&marker) {
                return None;
            }
            let len = u16::from_be_bytes([head[at + 2], head[at + 3]]) as usize;
            if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                if len < 8 {
                    return None;
                }
                let h = u16::from_be_bytes([head[at + 5], head[at + 6]]) as u64;
                let w = u16::from_be_bytes([head[at + 7], head[at + 8]]) as u64;
                return fits(w, h, max_pixels).then_some("jpg");
            }
            if len < 2 {
                return None;
            }
            at = at.checked_add(2 + len)?;
        }
        return None;
    }
    if head.len() >= 26 && head.starts_with(b"BM") {
        let dib = u32::from_le_bytes([head[14], head[15], head[16], head[17]]);
        let (w, h) = if dib == 12 {
            (
                u16::from_le_bytes([head[18], head[19]]) as u64,
                u16::from_le_bytes([head[20], head[21]]) as u64,
            )
        } else if dib >= 40 {
            let rw = i32::from_le_bytes([head[18], head[19], head[20], head[21]]);
            let rh = i32::from_le_bytes([head[22], head[23], head[24], head[25]]);
            if rw <= 0 || rh == 0 {
                return None;
            }
            (rw as u64, rh.unsigned_abs() as u64)
        } else {
            return None;
        };
        return fits(w, h, max_pixels).then_some("bmp");
    }
    None
}

/// True when `head` is a valid picture matching `ext` and fitting within `max_pixels` (0 = default).
pub fn is_image(head: &[u8], ext: &str, max_pixels: u64) -> bool {
    let expected = match ext.trim().to_ascii_lowercase().as_str() {
        ".png" => "png",
        ".jpg" | ".jpeg" => "jpg",
        ".webp" => "webp",
        ".bmp" => "bmp",
        _ => return false,
    };
    image_format(head, max_pixels) == Some(expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&[8, 2, 0, 0, 0]);
        b
    }

    fn jpg(w: u16, h: u16) -> Vec<u8> {
        let mut b = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 6, 0, 0, 0, 0, 0xFF, 0xC0, 0, 11, 8];
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&[1, 1, 0x11, 0]);
        b
    }

    /// MPEG-1 layer III frames of 128 kbit/s at 44.1 kHz: 417 bytes each.
    fn mp3(frames: usize) -> Vec<u8> {
        [&[0xFF, 0xFB, 0x90, 0x64][..], &[0; 413]].concat().repeat(frames)
    }

    #[test]
    fn ai_url_allows_https_and_loopback_only() {
        for good in [
            "https://api.openai.com/v1",
            "  https://x.example/v1  ",
            "HTTPS://api.anthropic.com",
            "http://localhost:11434/v1",
            "http://LOCALHOST:11434",
            "http://127.0.0.1:8080",
            "http://[::1]:11434/v1",
        ] {
            assert!(is_ai_url(good), "{good}");
        }
        for bad in [
            "",
            "   ",
            "http://example.com",
            "http://localhost.example.com",
            "http://localhost@example.com",
            "https://user@example.com/v1",
            "file:///c:/x",
            "ftp://localhost",
            "https://",
        ] {
            assert!(!is_ai_url(bad), "{bad}");
        }
    }

    #[test]
    fn safe_name_cleans_paths_symbols_and_reserved_names() {
        assert_eq!(safe_name("../../trang một.png", false), "trang một.png");
        assert_eq!(safe_name("lời chào.wav", false), "lời chào.wav");
        assert_eq!(safe_name("o\u{0302}\u{0323}.png", false), "o\u{0302}\u{0323}.png");
        assert_eq!(safe_name("vi_VN-vais1000-medium.onnx.json", false), "vi_VN-vais1000-medium.onnx.json");
        assert_eq!(safe_name("C:\\Users\\me\\clip.MP4", false), "clip.mp4");
        assert_eq!(safe_name("ch1/001.jpg", true), "ch1_001.jpg");
        assert_eq!(safe_name("ch2/001.jpg", true), "ch2_001.jpg");
        assert_eq!(safe_name("../../evil/001.jpg", true), "evil_001.jpg");
        assert_eq!(safe_name("a/b/..", false), "file");
        assert_eq!(safe_name("a/b/..", true), "file");
        assert_eq!(safe_name("a/b/", false), "file");
        assert_eq!(safe_name("a/b/", true), "file");
        assert_eq!(safe_name("สวัสดี.png", false), "สวัสดี.png");
        assert_eq!(safe_name("", false), "file");
        assert_eq!(safe_name("-rf.mp4", false), "rf.mp4");
        assert_eq!(safe_name("CON.png", false), "_CON.png");
        assert_eq!(safe_name("foo..bar.png", false), "foo_bar.png");
        assert_eq!(safe_name(".hidden", false), "file");
        assert_eq!(safe_name(".png", false), "file.png");
        assert_eq!(safe_name("a*b?c.toolongext", false), "a_b_c");
        assert_eq!(safe_name("page (1).jpg", false), "page _1_.jpg");
    }

    #[test]
    fn safe_filename_preserves_safe_chars_and_blocks_paths_control_and_windows_bad() {
        assert_eq!(safe_filename("page (1).jpg", false), "page (1).jpg");
        assert_eq!(safe_filename("[ch.1] trang một (v2)..JPG", false), "[ch.1] trang một (v2)..JPG");
        assert_eq!(safe_filename("第01話 [日本語] (1).webp", false), "第01話 [日本語] (1).webp");
        assert_eq!(safe_filename("o\u{0302}\u{0323} [1].png", false), "o\u{0302}\u{0323} [1].png");
        assert_eq!(safe_filename("-01.jpg", false), "-01.jpg");
        assert_eq!(safe_filename("../../ch1/page (1).jpg", false), "page (1).jpg");
        assert_eq!(safe_filename("../../ch1/page (1).jpg", true), "ch1_page (1).jpg");
        assert_eq!(safe_filename("C:\\Users\\me\\page (1).jpg", false), "page (1).jpg");
        assert_eq!(safe_filename("C:page (1).jpg", false), "page (1).jpg");
        assert_eq!(safe_filename("a/b/..", false), "file");
        assert_eq!(safe_filename("a/b/..", true), "file");
        assert_eq!(safe_filename("a/b/", false), "file");
        assert_eq!(safe_filename("", false), "file");
        assert_eq!(safe_filename("...", false), "file");
        assert_eq!(safe_filename("page (1).jpg. ", false), "page (1).jpg");
        assert_eq!(safe_filename("a<b>c:d\"e|f?g*h.jpg", false), "a_b_c_d_e_f_g_h.jpg");
        assert_eq!(safe_filename("p\x00\x07\n\r\t\x7f\u{0085}.jpg", false), "p_______.jpg");
        assert_eq!(safe_filename("CON.jpg", false), "_CON.jpg");
        assert_eq!(safe_filename("LPT9 .PNG", false), "_LPT9 .PNG");
        assert_eq!(safe_filename("COM¹.jpg", false), "_COM¹.jpg");
        assert_eq!(safe_filename("lpt³.txt", false), "_lpt³.txt");
        assert_eq!(safe_filename("COM0.jpg", false), "_COM0.jpg");
        assert_eq!(safe_name("COM².png", false), "_COM².png");
        assert_eq!(safe_filename("a\u{202E}gpj.exe", false), "a_gpj.exe");
        assert_eq!(safe_filename("x\u{200B}\u{FEFF}\u{2066}.jpg", false), "x___.jpg");
        assert_eq!(safe_filename("\u{645}\u{6CC}\u{200C}\u{62E}.jpg", false), "\u{645}\u{6CC}\u{200C}\u{62E}.jpg");
        let long = format!("{}.jpg", "a".repeat(250));
        let kept = safe_filename(&long, false);
        assert!(kept.len() <= 180 && kept.ends_with(".jpg"));
        let long_dir = format!("{}/page (1).jpg", "d".repeat(250));
        let kept_dir = safe_filename(&long_dir, true);
        assert!(kept_dir.len() <= 180 && kept_dir.ends_with("_page (1).jpg"));
    }

    #[test]
    fn media_format_matches_extension_and_magic() {
        assert_eq!(media_format(b"\0\0\0\x10ftypmp42\0\0\0\0", ".mp4"), Some("mov"));
        assert_eq!(media_format(b"\0\0\0\x0Cftypmp42", ".mp4"), Some("mov"));
        assert_eq!(media_format(b"RIFF\0\0\0\0WAVE", ".wav"), Some("wav"));
        assert_eq!(media_format(b"RIFF\0\0\0\0WAV", ".wav"), None);
        assert_eq!(media_format(&[0x1A, 0x45, 0xDF, 0xA3, 0, 0, 0, 0, 0, 0, 0, 0, 0], ".MKV"), Some("matroska"));
        assert_eq!(media_format(b"RIFF\0\0\0\0WAVEfmt ", ".wav"), Some("wav"));
        assert_eq!(media_format(b"RIFF\0\0\0\0AVI LIST", ".avi"), Some("avi"));
        assert_eq!(media_format(&[b"ID3\x03\0\0\0\0\0\0", &mp3(2)[..]].concat(), ".mp3"), Some("mp3"));
        assert_eq!(media_format(&mp3(2), ".mp3"), Some("mp3"));
        assert_eq!(media_format(b"OggS\0\x02\0\0\0\0\0\0\0", ".ogg"), Some("ogg"));
        assert_eq!(media_format(b"fLaC\0\0\0\x22\0\0\0\0\0", ".flac"), Some("flac"));
        // disguised playlist, mismatched header, or too short
        assert_eq!(media_format(b"#EXTM3U\n#EXTINF:1,\n", ".mp4"), None);
        assert_eq!(media_format(b"RIFF\0\0\0\0WAVEfmt ", ".mp4"), None);
        assert_eq!(media_format(b"\0\0\0\x18ftyp", ".mp4"), None);
        assert_eq!(media_format(b"RIFF\0\0\0\0WAVEfmt ", ".exe"), None);
    }

    #[test]
    fn media_format_takes_streams_without_a_leading_signature() {
        // QuickTime without ftyp, MPEG-TS by its sync byte, MP3 after junk, ADTS AAC
        for atom in [b"wide", b"mdat", b"moov", b"free"] {
            let mov = [atom_of(atom, 0), atom_of(b"mdat", 8), atom_of(b"moov", 8)].concat();
            assert_eq!(media_format(&mov, ".mov"), Some("mov"), "{}", String::from_utf8_lossy(atom));
        }
        let mut ts = vec![0u8; 376];
        ts[0] = 0x47;
        ts[188] = 0x47;
        assert_eq!(media_format(&ts, ".ts"), Some("mpegts"));
        ts[188] = 0;
        assert_eq!(media_format(&ts, ".ts"), None);
        assert_eq!(media_format(&[&[0u8; 700][..], &mp3(2)].concat(), ".mp3"), Some("mp3"));
        assert_eq!(media_format(&[0xFF, 0xF1, 0x50, 0x80, 0x02, 0x1F, 0xFC, 0, 0, 0, 0, 0], ".aac"), Some("aac"));
        assert_eq!(media_format(&[0xFF, 0xF1, 0x50, 0x80, 0x02, 0x1F, 0xFC, 0, 0, 0, 0, 0], ".mp3"), None); // ADTS is not MP3
        // pages and playlists are still refused under every name
        let page = format!("#EXTM3U\n{}<html><body>{}</body></html>", "#EXTINF:1,\nlive0.ts\n".repeat(20), "x".repeat(300));
        for ext in [".ts", ".mp3", ".aac", ".mov", ".mp4"] {
            assert_eq!(media_format(page.as_bytes(), ext), None, "{ext}");
        }
    }

    /// A top-level atom of an ISO media file: its size, its four letters, `body` bytes of zero.
    fn atom_of(kind: &[u8; 4], body: usize) -> Vec<u8> {
        [&(8 + body as u32).to_be_bytes()[..], kind, &vec![0; body]].concat()
    }

    #[test]
    fn iso_media_is_a_row_of_atoms_with_one_that_holds_media() {
        let ftyp = [&b"\0\0\0\x10ftypisom\0\0\x02\0"[..]].concat();
        let words = b"hello, this is not a video. hello, this is not a video. hello, this is not a video.";
        for ext in [".mp4", ".mov", ".m4v", ".m4a"] {
            // (a) an empty "free" atom and then words
            assert_eq!(media_format(&[&atom_of(b"free", 0)[..], words].concat(), ext), None, "{ext}: a free atom, then words");
            assert_eq!(media_format(&[&atom_of(b"free", 0)[..], &words.repeat(1000)].concat(), ext), None, "{ext}: a free atom, then many words");
            assert_eq!(media_format(&[&atom_of(b"free", 0)[..], &atom_of(b"wide", 0), &atom_of(b"skip", 40)].concat(), ext), None, "{ext}: atoms that hold nothing");
            // (b) an atom that says it is longer than the file
            assert_eq!(media_format(b"\0\0\0\x18ftypmp42\0\0\0\0", ext), None, "{ext}: ftyp of 24 bytes in a file of 16");
            assert_eq!(media_format(&[&ftyp[..], b"\0\x10\0\0moov", &[0; 64]].concat(), ext), None, "{ext}: moov of 1 MB in a file of 88 bytes");
            // (c) what follows the first atom is no atom
            assert_eq!(media_format(&[&ftyp[..], b"\0\0\0\x10\x01\x02\x03\x04", &[0; 8]].concat(), ext), None, "{ext}: bytes for a name");
            assert_eq!(media_format(&[&ftyp[..], words].concat(), ext), None, "{ext}: words after ftyp");
            assert_eq!(media_format(&[&ftyp[..], &words.repeat(1000)].concat(), ext), None, "{ext}: many words after ftyp");
            assert_eq!(media_format(&[&ftyp[..], b"\0\0\0\x0C<!--", &[0; 4]].concat(), ext), None, "{ext}: signs for a name");
            assert_eq!(media_format(&[&ftyp[..], &atom_of(b"moov", 8), &[0; 5]].concat(), ext), None, "{ext}: bytes left over at the end");
            // (d) size 0 is "to the end of the file", size 1 has the real size in the eight bytes after the name; 2 to 7 are no size
            assert_eq!(media_format(&[&ftyp[..], b"\0\0\0\0mdat", &[7; 50]].concat(), ext), Some("mov"), "{ext}: mdat to the end");
            assert_eq!(media_format(&[&b"\0\0\0\0free"[..], words].concat(), ext), None, "{ext}: free to the end");
            assert_eq!(media_format(&[&ftyp[..], b"\0\0\0\x01mdat\0\0\0\0\0\0\0\x18", &[7; 8], &atom_of(b"moov", 8)].concat(), ext), Some("mov"), "{ext}: a 64-bit size");
            assert_eq!(media_format(&[&ftyp[..], b"\0\0\0\x01mdat\0\0\0\0\0\0\0\x18", &[7; 8], words].concat(), ext), None, "{ext}: words after a 64-bit size");
            assert_eq!(media_format(&[&ftyp[..], b"\0\0\0\x01mdat\0\0\0\0\0\0\0\x08", &[7; 8]].concat(), ext), None, "{ext}: a 64-bit size shorter than its header");
            assert_eq!(media_format(&[&ftyp[..], b"\0\0\0\x01mdat\0\0\0\x01\0\0\0\0", &[7; 8]].concat(), ext), None, "{ext}: a 64-bit size past the end");
            assert_eq!(media_format(&[&ftyp[..], b"\0\0\0\x01mdat\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF", &[7; 8]].concat(), ext), None, "{ext}: the largest size");
            assert_eq!(media_format(&[&ftyp[..], b"\0\0\0\x01mda"].concat(), ext), None, "{ext}: cut inside a header");
            for size in 2..8u8 {
                assert_eq!(media_format(&[&ftyp[..], &[0, 0, 0, size], b"mdat", &[7; 16]].concat(), ext), None, "{ext}: size {size}");
            }
            // (e) the orders real writers use: moov first, mdat first, pieces, and what they put before
            for atoms in [
                vec![ftyp.clone(), atom_of(b"moov", 600), atom_of(b"free", 0), atom_of(b"mdat", 3000)],
                vec![ftyp.clone(), atom_of(b"free", 0), atom_of(b"mdat", 3000), atom_of(b"moov", 600)],
                vec![ftyp.clone(), atom_of(b"wide", 0), atom_of(b"mdat", 3000), atom_of(b"moov", 600)],
                vec![ftyp.clone(), atom_of(b"moov", 600), atom_of(b"moof", 100), atom_of(b"mdat", 3000), atom_of(b"moof", 100), atom_of(b"mdat", 3000), atom_of(b"mfra", 40)],
                vec![atom_of(b"styp", 16), atom_of(b"sidx", 44), atom_of(b"moof", 100), atom_of(b"mdat", 3000)],
                vec![ftyp.clone(), atom_of(b"uuid", 48), atom_of(b"moov", 600), atom_of(b"mdat", 3000)],
                vec![atom_of(b"skip", 12), atom_of(b"wide", 0), atom_of(b"mdat", 3000), atom_of(b"moov", 600)],
                vec![atom_of(b"free", 0), atom_of(b"free", 20), atom_of(b"moov", 600), atom_of(b"mdat", 3000)],
                vec![atom_of(b"moov", 600), atom_of(b"mdat", 3000)],
                vec![atom_of(b"mdat", 3000), atom_of(b"moov", 600)],
                vec![ftyp.clone(), atom_of(b"pnot", 12), atom_of(b"PICT", 500), atom_of(b"moov", 600), atom_of(b"mdat", 3000), atom_of(b"meta", 30)],
            ] {
                let names = atoms.iter().map(|a| String::from_utf8_lossy(&a[4..8]).into_owned()).collect::<Vec<_>>().join(" ");
                assert_eq!(media_format(&atoms.concat(), ext), Some("mov"), "{ext}: {names}");
            }
            // a file longer than the bytes given: the atom the bytes end in is judged by its header, and so is the file
            let cut = |atoms: &[Vec<u8>]| atoms.concat()[..MEDIA_HEAD].to_vec();
            assert_eq!(media_format(&cut(&[ftyp.clone(), atom_of(b"free", 0), atom_of(b"mdat", 5_000_000), atom_of(b"moov", 600)]), ext), Some("mov"), "{ext}: mdat goes on after the bytes given");
            assert_eq!(media_format(&cut(&[ftyp.clone(), atom_of(b"moov", 200_000), atom_of(b"mdat", 3000)]), ext), Some("mov"), "{ext}: moov goes on after the bytes given");
            assert_eq!(media_format(&cut(&[ftyp.clone(), atom_of(b"mdat", MEDIA_HEAD - 16 - 8 - 4), atom_of(b"moov", 600)]), ext), Some("mov"), "{ext}: cut inside a header");
            assert_eq!(media_format(&cut(&[ftyp.clone(), atom_of(b"mdat", MEDIA_HEAD - 16 - 8), atom_of(b"moov", 600)]), ext), Some("mov"), "{ext}: cut between two atoms");
            assert_eq!(media_format(&cut(&[atom_of(b"free", 0), atom_of(b"skip", 5_000_000)]), ext), None, "{ext}: nothing that holds media in the bytes given");
        }
    }

    #[test]
    fn mp3_is_two_frames_in_a_row_after_its_tags_and_never_a_text() {
        // a DASH manifest in Latin-1 (ffmpeg opens the files it names) holding the bytes of a frame header, then of two frames
        let manifest = |note: &[u8]| [&b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\"><!-- "[..], note, b" --><Period/></MPD>"].concat();
        assert_eq!(media_format(&manifest(&[0xFF, 0xFB, 0x90]), ".mp3"), None, "one frame header in a comment");
        assert_eq!(media_format(&manifest(&[&[0xFF, 0xFB, 0x90, 0x64][..], &[b' '; 413]].concat().repeat(3)), ".mp3"), None, "two frames in a comment");
        assert_eq!(media_format(&[&b"  \r\n<MPD><!-- "[..], &mp3(3), b" --></MPD>"].concat(), ".mp3"), None, "after white space");
        for list in [&b"#EXTM3U\n#EXTINF:3,\n"[..], b"\xEF\xBB\xBFffconcat version 1.0\nfile ", b"[playlist]\nFile1=", b"a line of words, no more than that: "] {
            assert_eq!(media_format(&[list, &mp3(3)].concat(), ".mp3"), None, "{}", String::from_utf8_lossy(list));
        }
        // a tag says nothing about what follows it
        assert_eq!(media_format(&[&b"ID3\x04\0\0\0\0\0\0"[..], &manifest(&[0xFF, 0xFB, 0x90])].concat(), ".mp3"), None, "a manifest after a tag");
        assert_eq!(media_format(b"ID3\x03\0\0\0\0\0\0\0\0\0", ".mp3"), None, "a tag and nothing else");
        assert_eq!(media_format(&[&b"ID3\x03\0\0\0\0\x02\0"[..], &[0; 256], &mp3(2)].concat(), ".mp3"), Some("mp3"), "skipped by its size");
        assert_eq!(media_format(&[&b"ID3\x04\0\x10\0\0\0\x08"[..], &[0; 18], b"ID3\x03\0\0\0\0\0\x04", &[0; 4], &mp3(2)].concat(), ".mp3"), Some("mp3"), "a footer, a second tag");
        assert_eq!(media_format(&[&b"ID3\x03\0\0\0\x10\0\0"[..], &[0; 4096], &mp3(2)].concat(), ".mp3"), None, "a tag longer than the bytes given: the caller reads on");
        // one frame is not a stream, nor are two that disagree or are too far in
        assert_eq!(media_format(&[&mp3(1)[..], &[0; 600]].concat(), ".mp3"), None);
        assert_eq!(media_format(&[0xFF, 0xFB, 0x90, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], ".mp3"), None);
        let mut other_rate = mp3(2);
        other_rate[417 + 2] = 0x94; // 48 kHz
        assert_eq!(media_format(&other_rate, ".mp3"), None);
        assert_eq!(media_format(&[&[0u8; MP3_JUNK - 1][..], &mp3(2)].concat(), ".mp3"), Some("mp3"));
        assert_eq!(media_format(&[&[0xFFu8; 500][..], &mp3(2)].concat(), ".mp3"), Some("mp3"), "padding of 0xFF");
        assert_eq!(media_format(&[&b"R\xE9sum\xE9 des \xE9pisodes pr\xE9c\xE9dents: "[..], &mp3(2)].concat(), ".mp3"), None, "a line in Latin-1");
        assert_eq!(media_format(&[&[0u8; MP3_JUNK][..], &mp3(2)].concat(), ".mp3"), None);
        // other frame sizes: a padded frame, MPEG-2 layer III (64 kbit/s, 22.05 kHz: 208 bytes), MPEG-1 layer II (192 kbit/s, 48 kHz: 576), layer I (32 kHz: 4 * 72)
        for (header, len) in [([0xFF, 0xFB, 0x92, 0x64], 418), ([0xFF, 0xF3, 0x80, 0xC4], 208), ([0xFF, 0xFD, 0xA4, 0], 576), ([0xFF, 0xFF, 0x68, 0], 288)] {
            let frame = [&header[..], &vec![0; len - 4]].concat();
            assert_eq!(media_format(&frame.repeat(2), ".mp3"), Some("mp3"), "{header:02X?}");
            assert_eq!(media_format(&[&frame[..], &[0], &frame].concat(), ".mp3"), None, "{header:02X?} one byte late");
        }
    }

    #[test]
    fn image_checks_headers_and_pixel_limits() {
        assert_eq!(image_format(&png(900, 300), 0), Some("png"));
        assert!(is_image(&png(900, 300), ".PNG", 0));
        assert!(!is_image(&png(900, 300), ".jpg", 0));
        assert_eq!(image_format(&png(100_000, 100_000), 0), None);
        // PNG with bogus IHDR length != 13
        let mut bad_png = png(16, 16);
        bad_png[11] = 12;
        assert_eq!(image_format(&bad_png, 0), None);

        assert_eq!(image_format(&jpg(640, 480), 0), Some("jpg"));
        assert!(is_image(&jpg(640, 480), ".jpeg", 0));
        assert_eq!(image_format(&jpg(10_000, 10_000), 0), None);
        // lengthless marker before a fake frame header
        let two_faced = [0xFF, 0xD8, 0xFF, 0x01, 0x00, 0x04, 0, 0, 0xFF, 0xC0, 0, 11, 8, 0, 16, 0, 16, 1, 1, 0x11, 0];
        assert_eq!(image_format(&two_faced, 0), None);
        // SOS before SOF (fake SOF hidden inside entropy data)
        let sos_first = [0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xC0, 0, 11, 8, 0, 16, 0, 16, 1, 1, 0x11, 0];
        assert_eq!(image_format(&sos_first, 0), None);
        // truncated SOF declaring len < 8
        let short_sof = [0xFF, 0xD8, 0xFF, 0xC0, 0, 2, 8, 0, 16, 0, 16, 1, 1, 0x11, 0];
        assert_eq!(image_format(&short_sof, 0), None);

        // WebP VP8X (100x200 => stored as 99, 199)
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0".to_vec();
        webp.extend_from_slice(&[99, 0, 0, 199, 0, 0]);
        assert!(is_image(&webp, ".webp", 0));
        let mut webp_bomb = b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0".to_vec();
        webp_bomb.extend_from_slice(&[0xFF, 0xFF, 0x01, 0xFF, 0xFF, 0x01]);
        assert!(!is_image(&webp_bomb, ".webp", 0));

        // WebP VP8L: 26-byte 1x1 lossless WebP must be accepted, and missing 0x2F signature refused
        let mut vp8l = b"RIFF\x12\0\0\0WEBPVP8L\x06\0\0\0".to_vec();
        vp8l.push(0x2F);
        vp8l.extend_from_slice(&0u32.to_le_bytes()); // 1x1
        vp8l.push(0); // 26 bytes total (< 30)
        assert!(is_image(&vp8l, ".webp", 0));
        let mut bad_vp8l = vp8l.clone();
        bad_vp8l[20] = 0x00;
        assert!(!is_image(&bad_vp8l, ".webp", 0));

        // WebP VP8 : requires keyframe bit 0 and 0x9D 0x01 0x2A start code
        let mut vp8 = b"RIFF\x16\0\0\0WEBPVP8 \x0a\0\0\0".to_vec();
        vp8.extend_from_slice(&[0x10, 0x00, 0x00, 0x9D, 0x01, 0x2A]);
        vp8.extend_from_slice(&320u16.to_le_bytes());
        vp8.extend_from_slice(&240u16.to_le_bytes());
        assert!(is_image(&vp8, ".webp", 0));
        let mut bad_vp8 = vp8.clone();
        bad_vp8[23] = 0x00;
        assert!(!is_image(&bad_vp8, ".webp", 0));
        let mut inter_vp8 = vp8.clone();
        inter_vp8[20] = 0x11; // interframe bit set
        assert!(!is_image(&inter_vp8, ".webp", 0));

        // BMP (BITMAPINFOHEADER, top-down negative height)
        let mut bmp = vec![0u8; 26];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&320i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-240i32).to_le_bytes());
        assert!(is_image(&bmp, ".bmp", 0));
        assert!(!is_image(b"not an image at all", ".png", 0));
    }
}
