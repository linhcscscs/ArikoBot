//! The voice changer engine of the app: no window of its own, the server drives it.
//!
//!   voice serve                          one JSON request per line on stdin, one JSON reply per line on stdout
//!   voice convert <in> <out.wav> <json>  changes the voice in a file; json: {"params": {...}, "ai": "voice name"}
//!
//! The signal processing, AI voices, devices and file playback are VoiceMod's own code.

mod ai;
mod audio;
mod cable;
mod dsp;
mod hotkeys;
mod offline;
mod player;
mod presets;
mod serve;

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("serve") => {
            serve::run();
            Ok(())
        }
        Some("convert") if args.len() == 4 => serde_json::from_str(&args[3])
            .map_err(|e| format!("Tham số giọng không hợp lệ: {e}"))
            .and_then(|how| offline::convert(Path::new(&args[1]), Path::new(&args[2]), &how)),
        _ => Err("voice serve | voice convert <in> <out.wav> <json>".into()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
