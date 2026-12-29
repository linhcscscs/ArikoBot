use super::*;

#[test]
fn recognises_both_export_layouts_and_rejects_others() {
    assert_eq!(
        layout(&["phone", "phone_lengths", "pitch", "pitchf", "ds", "rnd"]),
        Some(Layout::WebUi)
    );
    assert_eq!(
        layout(&["feats", "p_len", "pitch", "pitchf", "sid"]),
        Some(Layout::VcClient)
    );
    assert_eq!(layout(&["feats", "p_len", "sid"]), None);
    assert_eq!(layout(&["source"]), None);
}

#[test]
fn coarse_pitch_covers_the_rvc_range() {
    assert_eq!(coarse_pitch(0.0), 1);
    assert_eq!(coarse_pitch(50.0), 1);
    assert_eq!(coarse_pitch(1100.0), 255);
    assert_eq!(coarse_pitch(5000.0), 255);
    assert!(coarse_pitch(200.0) < coarse_pitch(300.0));
}

#[test]
fn resample_keeps_duration_and_level() {
    let x = vec![0.5; 24_000];
    for (from, to) in [(48_000, 16_000), (40_000, 48_000), (44_100, 16_000)] {
        let y = resample(&x, from, to);
        assert_eq!(
            y.len(),
            (x.len() as f64 * to as f64 / from as f64).round() as usize
        );
        assert!(y.iter().all(|v| (v - 0.5).abs() < 1e-6));
    }
}

#[test]
fn splice_joins_blocks_without_a_jump() {
    let wave = |from: usize, n: usize| -> Vec<f32> {
        (from..from + n).map(|i| (i as f32 * 0.05).sin()).collect()
    };
    let mut tail = Vec::new();
    let mut out = splice(&wave(0, 3000), 1000, 100, 200, &mut tail);
    out.extend(splice(&wave(977, 3000), 1000, 100, 200, &mut tail));
    assert_eq!(out.len(), 2000);
    assert!(
        out.windows(2).all(|w| (w[1] - w[0]).abs() < 0.08),
        "click at a block edge"
    );
}

/// Needs ORT_DYLIB_PATH and the downloaded content model; uses the stand-in voice.
#[test]
#[ignore]
fn converts_a_block_end_to_end() {
    let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stub_voice.onnx");
    let mut c = Converter::load(&stub).expect("load");
    let block: Vec<f32> = (0..BLOCK)
        .map(|i| (i as f32 * std::f32::consts::TAU * 180.0 / 16_000.0).sin() * 0.3)
        .collect();
    c.convert(&block, &Params::default()).expect("first block");
    let start = std::time::Instant::now();
    let out = c
        .convert(
            &block,
            &Params {
                semitones: 12.0,
                ..Params::default()
            },
        )
        .expect("second block");
    println!("one {BLOCK_MS} ms block took {:?}", start.elapsed());
    assert_eq!((out.sr, out.samples.len()), (40_000, 20_000));
    // the stand-in plays back pitchf / 1000, so this checks the pitch we fed it
    let mean = out.samples.iter().sum::<f32>() / out.samples.len() as f32;
    assert!((mean - 0.36).abs() < 0.02, "pitch fed to the model: {mean}");
    let quiet = c
        .convert(&vec![0.0; BLOCK], &Params::default())
        .expect("silence");
    assert!(quiet.samples.iter().all(|&s| s == 0.0));
}
