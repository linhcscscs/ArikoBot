//! Real-time voice changer: YIN pitch tracking + TD-PSOLA resynthesis.
//! Pitch, formants, intonation and auto-tune are controlled independently.

mod params;
pub mod pitch;
mod reverb;
#[cfg(test)]
mod tests;

pub use params::{Params, Scale};
pub use reverb::Reverb;
use std::f32::consts::PI;

const BUF: usize = 1 << 15; // covers the delay line up to 192 kHz; above that the ring grows
const HOP: usize = 256;
const F_MIN: f32 = 75.0;
const F_MAX: f32 = 800.0;

pub struct Engine {
    sr: f32,
    hist: Vec<f32>,
    ola: Vec<f32>,
    weight: Vec<f32>,
    n: usize,   // samples received
    syn: f64,   // next synthesis mark (input timeline), fractional so high notes stay in tune
    ana: usize, // current analysis pitch mark
    f0: f32,    // 0 = unvoiced
    base: f32,  // log2 of the speaker's typical pitch, 0 = not known yet
    delay: usize,
    mask: usize, // ring length - 1
    diff: Vec<f32>,
    window: Vec<f32>,
    step: usize, // the pitch detector hears every step-th sample
    reverb: Reverb,
}

impl Engine {
    pub fn new(sr: u32) -> Self {
        let sr = sr as f32;
        // its work grows with the square of the rate (5 billion multiply-adds a second at 192 kHz): never above 48 kHz
        let step = (sr / 48_000.0).ceil().max(1.0) as usize;
        let longest = (sr / step as f32 / F_MIN) as usize;
        let delay = 4 * (sr / F_MIN) as usize;
        let buf = (3 * delay).next_power_of_two().max(BUF);
        Engine {
            sr,
            hist: vec![0.0; buf],
            ola: vec![0.0; buf],
            weight: vec![0.0; buf],
            n: buf,
            syn: buf as f64,
            ana: buf,
            f0: 0.0,
            base: 0.0,
            delay,
            mask: buf - 1,
            diff: vec![0.0; longest + 1],
            window: vec![0.0; 2 * longest],
            step,
            reverb: Reverb::new(sr),
        }
    }

    /// Algorithmic latency in samples.
    pub fn delay(&self) -> usize {
        self.delay
    }

    pub fn process(&mut self, x: f32, p: &Params) -> f32 {
        self.hist[self.n & self.mask] = if x.is_finite() { x } else { 0.0 };
        self.n += 1;
        if self.n.is_multiple_of(HOP) {
            let start = self.n - self.window.len() * self.step;
            for (i, s) in self.window.iter_mut().enumerate() {
                *s = self.hist[(start + i * self.step) & self.mask];
            }
            self.f0 = pitch::detect(&self.window, self.sr / self.step as f32, &mut self.diff);
            if self.f0 > 0.0 {
                let l = self.f0.log2();
                // ~1 s average, slow enough that syllable tones survive as deviations from it
                self.base = if self.base == 0.0 {
                    l
                } else {
                    self.base + (l - self.base) * 0.005
                };
            }
        }
        loop {
            let period = if self.f0 > 0.0 {
                self.sr / self.f0
            } else {
                self.sr / 200.0
            };
            if self.syn as usize + (2.5 * period) as usize >= self.n {
                break;
            }
            self.grain(period as usize, p);
        }

        let t = (self.n - self.delay) & self.mask;
        let y = self.ola[t] / self.weight[t].max(1.0);
        self.ola[t] = 0.0;
        self.weight[t] = 0.0;
        let y = self.reverb.process(y, p.reverb) * p.gain;
        y.clamp(-1.0, 1.0)
    }

    fn grain(&mut self, period: usize, p: &Params) {
        let formant = p.formant.clamp(0.6, 1.6);
        let voiced = self.f0 > 0.0;
        let out_period = if voiced {
            self.sr / p.target_pitch(self.f0, self.base)
        } else {
            period as f32
        };
        let syn = self.syn as usize;

        if !voiced || self.ana + 4 * period < syn {
            self.ana = syn;
        } else {
            while self.ana + period / 2 < syn {
                self.ana = self.next_mark(period);
            }
        }

        // half length: two input periods after resampling, widened if that would leave gaps
        let half = ((period as f32 / formant) as usize)
            .max((out_period * 0.525) as usize)
            .min(self.delay * 3 / 8) as isize;
        for i in -half..half {
            // integer/fraction split keeps precision after hours of running
            let offset = i as f32 * formant;
            let k = (self.ana as isize + offset.floor() as isize) as usize;
            let frac = offset - offset.floor();
            let s = self.hist[k & self.mask] * (1.0 - frac) + self.hist[(k + 1) & self.mask] * frac;
            let w = 0.5 + 0.5 * (PI * i as f32 / half as f32).cos();
            let at = (syn as isize + i) as usize & self.mask;
            self.ola[at] += s * w;
            self.weight[at] += w;
        }
        self.syn += out_period.max(1.0) as f64;
    }

    /// One period after the current mark, aligned by cross-correlation.
    fn next_mark(&self, period: usize) -> usize {
        let cand = self.ana + period;
        let reach = period / 5;
        let span = period / 2;
        let score = |c: usize| {
            let (mut dot, mut energy) = (0.0f32, 1e-9f32);
            for i in 0..2 * span {
                let a = self.hist[(self.ana + i - span) & self.mask];
                let b = self.hist[(c + i - span) & self.mask];
                dot += a * b;
                energy += b * b;
            }
            dot / energy.sqrt()
        };
        (cand - reach..=cand + reach)
            .map(|c| (c, score(c)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(cand, |m| m.0)
    }
}
