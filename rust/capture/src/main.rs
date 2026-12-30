//! CLI entrypoint for Ariko Bot's local Windows Graphics Capture utility (`capture.exe`).
//! Subcommands: `list`, `shot`, `thumbnail`, `record`, `serve`.
mod audio;
mod recorder;
mod serve;
mod sources;
mod wgc;

use audio::AudioOptions;
use recorder::{RecordOptions, RecorderSession};
use serde_json::json;
use std::path::PathBuf;
use std::time::Duration;
use wgc::{capture_one_frame, parse_image_format, save_image, Region, ShotOptions, Target};

fn parse_region(spec: &str) -> Result<Region, String> {
    let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        return Err(format!("Định dạng --region phải là x,y,w,h (nhận: {spec})"));
    }
    let parse = |s: &str| s.parse::<u32>().map_err(|_| format!("Giá trị vùng không hợp lệ: {s}"));
    Ok(Region {
        x: parse(parts[0])?,
        y: parse(parts[1])?,
        width: parse(parts[2])?,
        height: parse(parts[3])?,
    })
}

fn cmd_list() -> Result<(), String> {
    let list = sources::list_sources()?;
    let text = serde_json::to_string(&list).map_err(|e| e.to_string())?;
    println!("{text}");
    Ok(())
}

fn cmd_shot(args: &[String], default_max_width: Option<u32>) -> Result<(), String> {
    let mut target: Option<Target> = None;
    let mut region: Option<Region> = None;
    let mut cursor = false;
    let mut border = false;
    let mut format = String::from("png");
    let mut max_width = default_max_width;
    let mut out: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--monitor" => {
                i += 1;
                let idx: usize = args
                    .get(i)
                    .ok_or("Thiếu chỉ số sau --monitor")?
                    .parse()
                    .map_err(|_| "Chỉ số --monitor không hợp lệ")?;
                target = Some(Target::Monitor { index: idx });
            }
            "--hwnd" => {
                i += 1;
                let hwnd: u64 = args
                    .get(i)
                    .ok_or("Thiếu giá trị sau --hwnd")?
                    .parse()
                    .map_err(|_| "Giá trị --hwnd không hợp lệ")?;
                target = Some(Target::Window { hwnd });
            }
            "--region" => {
                i += 1;
                let spec = args.get(i).ok_or("Thiếu giá trị sau --region")?;
                region = Some(parse_region(spec)?);
            }
            "--cursor" => cursor = true,
            "--border" => border = true,
            "--format" => {
                i += 1;
                format = args.get(i).ok_or("Thiếu giá trị sau --format")?.clone();
            }
            "--max-width" => {
                i += 1;
                let w: u32 = args
                    .get(i)
                    .ok_or("Thiếu giá trị sau --max-width")?
                    .parse()
                    .map_err(|_| "Giá trị --max-width không hợp lệ")?;
                max_width = Some(w);
            }
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(args.get(i).ok_or("Thiếu đường dẫn sau --out")?));
            }
            other => return Err(format!("Tham số không hợp lệ: {other}")),
        }
        i += 1;
    }

    let target = target.unwrap_or(Target::Monitor { index: 0 });
    let out = out.ok_or("Thiếu tham số bắt buộc --out <đường dẫn>")?;
    let fmt = parse_image_format(&format)?;
    let opts = ShotOptions { target, region, cursor, border, max_width };
    let img = capture_one_frame(&opts)?;
    save_image(&img, &out, fmt)?;
    println!(
        "{}",
        json!({
            "ok": true,
            "out": out.to_string_lossy(),
            "width": img.width(),
            "height": img.height(),
            "format": format.to_ascii_lowercase(),
        })
    );
    Ok(())
}

fn cmd_record(args: &[String]) -> Result<(), String> {
    let mut target = Target::Monitor { index: 0 };
    let mut region: Option<Region> = None;
    let mut fps: u32 = 30;
    let mut cursor = true;
    let mut border = false;
    let mut system_audio = false;
    let mut app_pid: Option<u32> = None;
    let mut mic: Option<String> = None;
    let mut record_cursor_log = false;
    let mut duration_secs: u64 = 5;
    let mut out: Option<PathBuf> = None;
    let mut ffmpeg: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--monitor" => {
                i += 1;
                let idx: usize = args
                    .get(i)
                    .ok_or("Thiếu chỉ số sau --monitor")?
                    .parse()
                    .map_err(|_| "Chỉ số --monitor không hợp lệ")?;
                target = Target::Monitor { index: idx };
            }
            "--hwnd" => {
                i += 1;
                let hwnd: u64 = args
                    .get(i)
                    .ok_or("Thiếu giá trị sau --hwnd")?
                    .parse()
                    .map_err(|_| "Giá trị --hwnd không hợp lệ")?;
                target = Target::Window { hwnd };
            }
            "--region" => {
                i += 1;
                region = Some(parse_region(args.get(i).ok_or("Thiếu --region")?)?);
            }
            "--fps" => {
                i += 1;
                fps = args.get(i).ok_or("Thiếu --fps")?.parse().map_err(|_| "--fps không hợp lệ")?;
            }
            "--duration" => {
                i += 1;
                duration_secs = args
                    .get(i)
                    .ok_or("Thiếu --duration")?
                    .parse()
                    .map_err(|_| "--duration không hợp lệ")?;
            }
            "--no-cursor" => cursor = false,
            "--border" => border = true,
            "--system-audio" => system_audio = true,
            "--app-pid" => {
                i += 1;
                app_pid = Some(
                    args.get(i)
                        .ok_or("Thiếu --app-pid")?
                        .parse()
                        .map_err(|_| "--app-pid không hợp lệ")?,
                );
            }
            "--mic" => {
                i += 1;
                mic = Some(args.get(i).ok_or("Thiếu --mic")?.clone());
            }
            "--cursor-log" => record_cursor_log = true,
            "--ffmpeg" => {
                i += 1;
                ffmpeg = Some(args.get(i).ok_or("Thiếu --ffmpeg")?.clone());
            }
            "--out" => {
                i += 1;
                out = Some(PathBuf::from(args.get(i).ok_or("Thiếu --out")?));
            }
            other => return Err(format!("Tham số không hợp lệ: {other}")),
        }
        i += 1;
    }

    let out = out.ok_or("Thiếu tham số bắt buộc --out <đường dẫn.mp4>")?;
    let opts = RecordOptions {
        target,
        region,
        fps,
        audio: AudioOptions { system: system_audio, app_pid, mic },
        cursor,
        border,
        record_cursor_log,
        out,
        ffmpeg,
    };
    let sess = RecorderSession::start(opts)?;
    std::thread::sleep(Duration::from_secs(duration_secs.max(1)));
    let st = sess.stop()?;
    println!("{}", json!({ "ok": true, "data": st }));
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    sources::enable_per_monitor_dpi_v2();
    let Some(cmd) = args.first().map(String::as_str) else {
        return Err("Cách dùng: capture <list|shot|thumbnail|record|serve> [tuỳ chọn]".into());
    };
    match cmd {
        "list" => cmd_list(),
        "shot" => cmd_shot(&args[1..], None),
        "thumbnail" => cmd_shot(&args[1..], Some(320)),
        "record" => cmd_record(&args[1..]),
        "serve" => serve::run_serve(),
        other => Err(format!("Lệnh không hỗ trợ: {other}")),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = run(&args) {
        eprintln!("{}", json!({ "ok": false, "code": "CAPTURE_ERROR", "error": err }));
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_region_valid_and_invalid() {
        assert_eq!(
            parse_region("10, 20, 300, 400").unwrap(),
            Region { x: 10, y: 20, width: 300, height: 400 }
        );
        assert!(parse_region("10,20,300").is_err());
        assert!(parse_region("a,20,300,400").is_err());
    }
}
