//! Ready-made voices.

use crate::dsp::{Params, Scale};

pub fn presets() -> [(&'static str, Params); 8] {
    let d = Params::default();
    [
        ("Giọng thật", d),
        (
            "Nam trầm",
            Params {
                semitones: -5.0,
                formant: 0.86,
                ..d
            },
        ),
        (
            "Nữ",
            Params {
                semitones: 5.0,
                formant: 1.16,
                ..d
            },
        ),
        (
            "Trẻ em",
            Params {
                semitones: 8.0,
                formant: 1.32,
                ..d
            },
        ),
        (
            "Khổng lồ",
            Params {
                semitones: -9.0,
                formant: 0.72,
                reverb: 0.2,
                ..d
            },
        ),
        (
            "Robot",
            Params {
                intonation: 0.0,
                autotune: 1.0,
                scale: Scale::Chromatic,
                ..d
            },
        ),
        (
            "Ca sĩ",
            Params {
                autotune: 0.8,
                reverb: 0.35,
                ..d
            },
        ),
        (
            "Auto-tune mạnh",
            Params {
                autotune: 1.0,
                reverb: 0.2,
                ..d
            },
        ),
    ]
}
