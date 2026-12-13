//! Chorus pedal (CH-1 style): two short modulated delays (different centres, LFOs a quarter-cycle apart) mixed with the dry
//! signal. The effect signal is high-passed (bass stays solid) and low-passed by TONE. No feedback, so there is no
//! resonance: pure thickening/shimmer. Mono, fractional delay via 4-point Hermite interpolation.
//!
//! Knobs (0..1): RATE 0.1..8 Hz (exp), DEPTH sweep 0..3.5 ms, TONE wet low-pass 1.5..12 kHz (exp), LEVEL wet amount.
use crate::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

pub mod tuning {
    pub const RATE_HZ: (f64, f64) = (0.1, 8.0);
    pub const CENTER_MS: (f64, f64) = (9.0, 12.5);   // the two voices
    pub const MAX_SWEEP_MS: f64 = 3.5;
    pub const WET_HP_HZ: f64 = 180.0;
    pub const TONE_HZ: (f64, f64) = (1500.0, 12000.0);
    pub const BUF: usize = 8192;                     // power of two; > 16 ms even at 192 kHz
}
use tuning as T;

pub fn rate_to_hz(v: f64) -> f64 { T::RATE_HZ.0 * (T::RATE_HZ.1 / T::RATE_HZ.0).powf(v) }
pub fn tone_hz(v: f64) -> f64 { T::TONE_HZ.0 * (T::TONE_HZ.1 / T::TONE_HZ.0).powf(v) }

#[inline]
fn hermite(y0: f64, y1: f64, y2: f64, y3: f64, t: f64) -> f64 {
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + y1
}

pub struct Chorus {
    params: Arc<Params>,
    fs: f64,
    buf: Vec<f64>,
    n: u64,
    phase: f64,
    hp: f64,
    lp: f64,
    cur: [f64; 4],          // smoothed rate, depth, tone, level
    mix: f64,
    c_hp: f64,
}

impl Chorus {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let mut c = Chorus {
            params, fs: sample_rate, buf: vec![0.0; T::BUF], n: 0, phase: 0.0, hp: 0.0, lp: 0.0, cur: [0.0; 4], mix: 0.0,
            c_hp: 1.0 - (-2.0 * PI * T::WET_HP_HZ / sample_rate).exp(),
        };
        c.snap_parameters();
        c
    }

    fn targets(&self) -> [f64; 4] {
        let p = &self.params;
        [p.get(P::ChRate), p.get(P::ChDepth), p.get(P::ChTone), p.get(P::ChLevel)]
    }

    pub fn snap_parameters(&mut self) {
        self.cur = self.targets();
        self.mix = if self.params.get(P::ChBypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        let t = self.targets();
        for i in 0..4 { self.cur[i] += (t[i] - self.cur[i]) * 0.25; }
        let [rate, depth, tone, level] = self.cur;
        let inc = rate_to_hz(rate) / self.fs;
        let sweep = depth * T::MAX_SWEEP_MS * 1e-3 * self.fs;
        let (ca, cb) = (T::CENTER_MS.0 * 1e-3 * self.fs, T::CENTER_MS.1 * 1e-3 * self.fs);
        let c_lp = 1.0 - (-2.0 * PI * tone_hz(tone).min(self.fs * 0.45) / self.fs).exp();
        let norm = 1.0 / (1.0 + 0.4 * level);
        let mix_target = if self.params.get(P::ChBypass) >= 0.5 { 0.0 } else { 1.0 };
        let mask = (T::BUF - 1) as i64;

        for s in buf.iter_mut() {
            let x = *s as f64;
            self.buf[(self.n as i64 & mask) as usize] = x;

            self.phase += inc;
            if self.phase >= 1.0 { self.phase -= 1.0 }
            let a = (2.0 * PI * self.phase).sin();
            let b = (2.0 * PI * self.phase).cos();       // a quarter cycle later

            let mut wet = 0.0;
            for d in [ca + sweep * a, cb + sweep * b] {
                let pos = self.n as f64 - d.max(2.0);
                let i0 = pos.floor();
                let frac = pos - i0;
                let i0 = i0 as i64;
                let at = |k: i64| self.buf[((i0 + k) & mask) as usize];
                wet += 0.5 * hermite(at(-1), at(0), at(1), at(2), frac);
            }
            self.n += 1;

            self.hp += self.c_hp * (wet - self.hp);       // keep the bass out of the effect signal
            self.lp += c_lp * ((wet - self.hp) - self.lp);
            let eff = (x + level * self.lp) * norm;
            self.mix += (mix_target - self.mix) * 0.002;
            *s = (x + (eff - x) * self.mix) as f32;
        }
        if self.hp.abs() < 1e-30 { self.hp = 0.0 }
        if self.lp.abs() < 1e-30 { self.lp = 0.0 }
    }
}
