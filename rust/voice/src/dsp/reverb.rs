/// Small Schroeder reverb: four damped combs.
pub struct Reverb {
    combs: [(Vec<f32>, usize, f32); 4],
}

impl Reverb {
    pub fn new(sr: f32) -> Self {
        let make = |ms: f32| (vec![0.0; (sr * ms / 1000.0) as usize + 1], 0, 0.0);
        Reverb {
            combs: [make(29.7), make(37.1), make(41.1), make(43.7)],
        }
    }

    pub fn process(&mut self, x: f32, mix: f32) -> f32 {
        let mut wet = 0.0;
        for (line, pos, low) in &mut self.combs {
            let y = line[*pos];
            *low = y * 0.6 + *low * 0.4;
            line[*pos] = x + *low * 0.8;
            *pos = (*pos + 1) % line.len();
            wet += y;
        }
        x * (1.0 - mix * 0.5) + wet * 0.25 * mix
    }
}
