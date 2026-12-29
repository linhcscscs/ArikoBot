//! Voice settings and musical scales.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scale {
    Chromatic,
    Major,
    Minor,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Params {
    pub semitones: f32,
    /// Vocal tract size: >1 smaller (female, child), <1 larger.
    pub formant: f32,
    /// 1 keeps the speaker's melody, 0 is monotone, >1 exaggerates.
    pub intonation: f32,
    /// 0 off, 1 snaps fully to the scale.
    pub autotune: f32,
    pub key: u8, // 0 = C
    pub scale: Scale,
    pub reverb: f32,
    pub gain: f32,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            semitones: 0.0,
            formant: 1.0,
            intonation: 1.0,
            autotune: 0.0,
            key: 0,
            scale: Scale::Major,
            reverb: 0.0,
            gain: 1.0,
        }
    }
}

impl Params {
    /// Output pitch in Hz for an input pitch, given the speaker's typical pitch (log2 Hz).
    pub fn target_pitch(&self, f0: f32, base: f32) -> f32 {
        let l = f0.log2();
        let mut f = (base + (l - base) * self.intonation + self.semitones / 12.0).exp2();
        if self.autotune > 0.0 {
            let midi = 69.0 + 12.0 * (f / 440.0).log2();
            let tuned = midi + (snap_note(midi, self.key, self.scale) - midi) * self.autotune;
            f = 440.0 * ((tuned - 69.0) / 12.0).exp2();
        }
        f.clamp(super::F_MIN * 0.7, super::F_MAX * 1.5)
    }
}

/// Nearest note of the scale, as a (fractional-input) MIDI number.
pub fn snap_note(midi: f32, key: u8, scale: Scale) -> f32 {
    let steps: &[i32] = match scale {
        Scale::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        Scale::Major => &[0, 2, 4, 5, 7, 9, 11],
        Scale::Minor => &[0, 2, 3, 5, 7, 8, 10],
    };
    let base = midi.round() as i32;
    (base - 6..=base + 6)
        .filter(|n| steps.contains(&(n - key as i32).rem_euclid(12)))
        .map(|n| n as f32)
        .min_by(|a, b| (a - midi).abs().total_cmp(&(b - midi).abs()))
        .unwrap_or(midi)
}
