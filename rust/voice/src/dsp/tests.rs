use super::params::snap_note;
use super::*;

const SR: u32 = 48_000;

/// Voice-like tone (harmonics) whose pitch follows `hz(t)`.
fn tone(secs: f32, hz: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut phase = 0.0f32;
    (0..(secs * SR as f32) as usize)
        .map(|i| {
            phase = (phase + hz(i as f32 / SR as f32) / SR as f32).fract();
            (1..=8)
                .map(|h| (2.0 * PI * phase * h as f32).sin() / h as f32)
                .sum::<f32>()
                * 0.2
        })
        .collect()
}

fn run(input: &[f32], p: Params) -> Vec<f32> {
    let mut e = Engine::new(SR);
    input.iter().map(|&x| e.process(x, &p)).collect()
}

/// Pitch of the samples ending at `end`, measured with the engine's own detector.
fn pitch(sig: &[f32], end: usize) -> f32 {
    let max = (SR as f32 / F_MIN) as usize;
    super::pitch::detect(&sig[end - 2 * max..end], SR as f32, &mut vec![0.0; max + 1])
}

fn close(a: f32, b: f32, tol: f32) {
    assert!((a / b - 1.0).abs() < tol, "got {a}, expected {b}");
}

#[test]
fn detects_pitch_and_silence() {
    close(pitch(&tone(0.2, |_| 180.0), 9000), 180.0, 0.01);
    assert_eq!(pitch(&vec![0.0; 9600], 9000), 0.0);
}

#[test]
fn neutral_settings_reconstruct_the_input() {
    let input = tone(1.0, |_| 150.0);
    let out = run(&input, Params::default());
    let d = Engine::new(SR).delay();
    // PSOLA may shift the phase by up to a period, so compare at the best lag
    let ratio = (0..320)
        .map(|lag| {
            let at = |i: usize| input[i + 1 - d - lag];
            let err: f32 = (24_000..30_000).map(|i| (out[i] - at(i)).powi(2)).sum();
            err / (24_000..30_000).map(|i| at(i).powi(2)).sum::<f32>()
        })
        .fold(f32::MAX, f32::min);
    assert!(ratio < 0.05, "error ratio {ratio}");
}

#[test]
fn high_notes_stay_in_tune() {
    let out = run(
        &tone(1.0, |_| 700.0),
        Params {
            semitones: 1.0,
            ..Params::default()
        },
    );
    close(pitch(&out, 40_000), 741.6, 0.008);
}

#[test]
fn shifts_pitch_up_and_down() {
    let input = tone(1.0, |_| 160.0);
    for (st, hz) in [(12.0, 320.0), (-5.0, 119.9), (7.0, 239.7)] {
        let out = run(
            &input,
            Params {
                semitones: st,
                ..Params::default()
            },
        );
        close(pitch(&out, 40_000), hz, 0.03);
    }
}

#[test]
fn formant_change_keeps_pitch() {
    for formant in [0.75, 1.35] {
        let out = run(
            &tone(1.0, |_| 160.0),
            Params {
                formant,
                ..Params::default()
            },
        );
        close(pitch(&out, 40_000), 160.0, 0.03);
    }
}

#[test]
fn rising_tone_keeps_its_contour() {
    // a Vietnamese "sắc"-like glide must still rise by the same ratio after shifting
    let input = tone(1.0, |t| 140.0 + 80.0 * t);
    let p = Params {
        semitones: 5.0,
        ..Params::default()
    };
    let out = run(&input, p);
    let d = Engine::new(SR).delay();
    let (a, b) = (20_000, 44_000);
    close(
        pitch(&out, b) / pitch(&out, a),
        pitch(&input, b - d) / pitch(&input, a - d),
        0.04,
    );
}

#[test]
fn autotune_snaps_to_scale() {
    assert_eq!(snap_note(61.2, 0, Scale::Major), 62.0); // C#+ -> D
    assert_eq!(snap_note(63.4, 0, Scale::Minor), 63.0); // D#
    let p = Params {
        autotune: 1.0,
        ..Params::default()
    };
    let out = run(&tone(1.0, |_| 226.0), p); // between A3 (220) and B3 (247)
    close(pitch(&out, 40_000), 220.0, 0.015);
}

#[test]
fn output_stays_bounded_on_noise_at_every_extreme() {
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..48_000)
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if i == 100 {
                f32::NAN
            } else {
                (seed >> 16) as f32 / 32768.0 - 1.0
            }
        })
        .collect();
    for (semitones, formant) in [(-12.0, 0.6), (-12.0, 1.6), (12.0, 0.6), (12.0, 1.6)] {
        let out = run(
            &noise,
            Params {
                semitones,
                formant,
                reverb: 1.0,
                gain: 2.0,
                ..Params::default()
            },
        );
        assert!(out.iter().all(|y| y.is_finite() && y.abs() <= 1.0));
    }
}

#[test]
fn tracks_pitch_on_a_192_khz_device() {
    // the detector's work grows with the square of the rate, so it listens at 48 kHz at most
    let sr = 192_000;
    let mut e = Engine::new(sr);
    for i in 0..sr {
        let t = i as f32 / sr as f32;
        let x = (1..=8).map(|h| (2.0 * PI * 180.0 * h as f32 * t).sin() / h as f32).sum::<f32>() * 0.2;
        e.process(x, &Params::default());
    }
    assert_eq!(e.window.len(), Engine::new(SR).window.len());
    close(e.f0, 180.0, 0.01);
}
