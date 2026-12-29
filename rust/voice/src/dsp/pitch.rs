//! Pitch tracking.

/// YIN fundamental frequency of the latest samples, 0 when unvoiced or silent.
pub fn detect(x: &[f32], sr: f32, diff: &mut [f32]) -> f32 {
    let max = diff.len() - 1;
    // a period under 2 samples is above Nyquist; at rates below 1.6 kHz the bound would reach 0
    let min = ((sr / super::F_MAX) as usize).max(2);
    let win = x.len() - max;
    let power = x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32;
    if power < 0.005 * 0.005 {
        return 0.0;
    }
    let mut sum = 0.0;
    for tau in 1..=max {
        let mut d = 0.0;
        for i in 0..win {
            let e = x[i] - x[i + tau];
            d += e * e;
        }
        sum += d;
        diff[tau] = d * tau as f32 / sum.max(1e-9);
    }
    let mut tau = min;
    while tau < max && diff[tau] >= 0.15 {
        tau += 1;
    }
    if tau >= max {
        return 0.0;
    }
    while tau + 1 < max && diff[tau + 1] < diff[tau] {
        tau += 1;
    }
    let (a, b, c) = (diff[tau - 1], diff[tau], diff[tau + 1]);
    let curve = a - 2.0 * b + c;
    let shift = if curve.abs() > 1e-9 {
        0.5 * (a - c) / curve
    } else {
        0.0
    };
    sr / (tau as f32 + shift.clamp(-1.0, 1.0))
}
