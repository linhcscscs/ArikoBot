//! SRT subtitle parsing: one source of truth for Python (subtitles.py), C# (Shorts.cs) and the rest.
//!
//! Returns a JSON array `[[start, end, text], ...]` where start/end are seconds as floats.
//! Broken or empty blocks are skipped; blocks with invalid timing that cannot be parsed are dropped
//! so one bad line never takes the whole file down. Empty text is kept — a silent cue may still matter.

use serde_json::{json, Value};

/// A single parsed subtitle cue.
#[derive(Debug, PartialEq)]
pub struct SrtCue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Parse a single SRT timestamp like "00:01:23,456" or "0:1:2.3" into seconds.
fn parse_ts(raw: &str) -> Option<f64> {
    let cleaned = raw.trim().replace(',', ".");
    let mut parts = cleaned.splitn(3, ':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let rest = parts.next()?;
    let mut sp = rest.splitn(2, '.');
    let s: f64 = sp.next()?.parse().ok()?;
    let ms = sp.next().unwrap_or("0");
    // At most three decimal digits; pad with zeros on the right
    let ms = if ms.len() > 3 { &ms[..3] } else { ms };
    let ms: f64 = format!("{:0<3}", ms).parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s + ms / 1000.0)
}

/// Parse an SRT string into cues. Blocks are separated by blank lines; each block has
/// an optional index line, a timing line with "-->", and one or more text lines.
pub fn parse(text: &str) -> Vec<SrtCue> {
    let mut cues = Vec::new();
    for block in text.split("\n\n").map(|b| b.trim()).filter(|b| !b.is_empty()) {
        let lines: Vec<&str> = block.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
        let Some(arrow) = lines.iter().position(|l| l.contains("-->")) else { continue; };
        if arrow + 1 > lines.len() {
            continue;
        }
        let times: Vec<&str> = lines[arrow].splitn(2, "-->").collect();
        if times.len() != 2 {
            continue;
        }
        // The end timestamp may have trailing coordinate info like " X1:... Y1:..."
        let end_raw = times[1].trim().split_whitespace().next().unwrap_or("");
        let Some(start) = parse_ts(times[0]) else { continue; };
        let Some(end) = parse_ts(end_raw) else { continue; };
        if !(start < end && start.is_finite() && end.is_finite()) {
            continue;
        }
        let text = lines[arrow + 1..].join("\n");
        cues.push(SrtCue { start, end, text });
    }
    cues.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    cues
}

/// Parse SRT text into a JSON array string `[[start, end, text], ...]`.
/// An empty or unparsable input returns `"[]"`.
pub fn parse_json(text: &str) -> String {
    let arr: Vec<Value> = parse(text)
        .into_iter()
        .map(|c| json!([c.start, c.end, c.text]))
        .collect();
    serde_json::to_string(&arr).unwrap_or_else(|_| "[]".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_srt() {
        let srt = "1\n00:00:01,500 --> 00:00:03,250\nhello\nworld\n\n2\n00:00:04,000 --> 00:00:05,000\nbye\n";
        let cues = parse(srt);
        assert_eq!(cues.len(), 2);
        assert!((cues[0].start - 1.5).abs() < 0.001);
        assert!((cues[0].end - 3.25).abs() < 0.001);
        assert_eq!(cues[0].text, "hello\nworld");
        assert!((cues[1].start - 4.0).abs() < 0.001);
        assert_eq!(cues[1].text, "bye");
    }

    #[test]
    fn parses_terse_format() {
        let srt = "1\n0:0:4,0 --> 0:0:5,0\nx\n";
        let cues = parse(srt);
        assert_eq!(cues.len(), 1);
        assert!((cues[0].start - 4.0).abs() < 0.001);
        assert!((cues[0].end - 5.0).abs() < 0.001);
        assert_eq!(cues[0].text, "x");
    }

    #[test]
    fn handles_bom_and_crlf() {
        let srt = "\u{FEFF}1\r\n00:00:01,000 --> 00:00:02,000\r\ntext\r\n";
        let cues = parse(srt);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "text");
    }

    #[test]
    fn sorts_by_start_time() {
        let srt = "2\n00:00:05,000 --> 00:00:06,000\nb\n\n1\n00:00:01,000 --> 00:00:02,000\na\n";
        let cues = parse(srt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].text, "a");
        assert_eq!(cues[1].text, "b");
    }

    #[test]
    fn skips_broken_blocks() {
        let srt = "1\nno arrow here\n\n2\n00:00:01,000 --> 00:00:02,000\nok\n\n3\nbad --> time\n";
        let cues = parse(srt);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "ok");
    }

    #[test]
    fn skips_invalid_timing() {
        let srt = "1\n00:00:02,000 --> 00:00:01,000\nbackwards\n\n2\n00:00:01,000 --> 00:00:03,000\nok\n";
        let cues = parse(srt);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "ok");
    }

    #[test]
    fn empty_input_returns_empty() {
        assert!(parse("").is_empty());
        assert!(parse("\n\n  \n").is_empty());
    }

    #[test]
    fn json_output_matches() {
        let srt = "1\n00:00:01,500 --> 00:00:03,000\nhello\n";
        let json = parse_json(srt);
        assert!(json.contains("1.5"));
        assert!(json.contains("3.0"));
        assert!(json.contains("hello"));
    }

    #[test]
    fn parity_with_python_srt_segs() {
        // The same cases test_sub_style.py exercises
        let srt = "1\n00:00:01,500 --> 00:00:03,250\nhello\nworld\n\n2\n0:0:4,0 --> 0:0:5,0\nx\n";
        let cues = parse(srt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].text, "hello\nworld");
        assert_eq!(cues[1].text, "x");
        // timestamps match Python's _srt_ts
        assert!((cues[0].start - 1.5).abs() < 0.001);
        assert!((cues[0].end - 3.25).abs() < 0.001);
        assert!((cues[1].start - 4.0).abs() < 0.001);
        assert!((cues[1].end - 5.0).abs() < 0.001);
    }
}