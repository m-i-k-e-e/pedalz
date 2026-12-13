//! ML-2 style "Metal Core": an extreme-gain distortion with a sharp-edged attack and heavy lows, LOW and HIGH controls.
//! Boss describes it as its most potent, heaviest distortion, "ultra-heavy distortion with sharp-edged attack", with a LOW
//! control for 7-string / drop-tuned weight and a HIGH control for a screaming, metallic tone. The circuit is not public;
//! this is my own voicing of that description.
//!
//!   in -> 95 Hz HPF (tight attack) -> [2x oversampled]
//!        stage 1: gain 60 % of DIST (28..60 dB in total), 6 kHz limit, hard clip
//!        stage 2: 120 Hz inter-stage HPF, 40 % of DIST, 7 kHz limit, hard clip     (symmetric: odd harmonics, a hard edge)
//!   -> metal voicing (-3 dB scoop at 650 Hz) -> LOW (shelf 110 Hz +-12 dB) -> HIGH (shelf 3.2 kHz +-12 dB)
//!   -> DC block -> LEVEL -> soft limit -> crossfade with dry (bypass)
use crate::fxutil::{clip_hard, one_pole, Biquad, Os2};
use crate::params::{Params, P};
use std::sync::Arc;

pub mod tuning {
    pub const FIR_TAPS: usize = 64;
    pub const FIR_CUTOFF: f64 = 0.18;
    pub const DIST_DB: (f64, f64) = (28.0, 60.0);
    pub const EQ_DB: f64 = 12.0;
    pub const SCOOP_DB: f64 = -3.0;
    pub const LEVEL_BASE: f64 = 0.25;
}
use tuning as T;

pub fn dist_db(v: f64) -> f64 { T::DIST_DB.0 + (T::DIST_DB.1 - T::DIST_DB.0) * v }
/// LOW and HIGH knobs: centre = flat, +-12 dB.
pub fn eq_db(v: f64) -> f64 { (v - 0.5) * 2.0 * T::EQ_DB }

struct Core { g1: f64, g2: f64, c_bw1: f64, c_bw2: f64, c_hp: f64, lp1: f64, lp2: f64, hp: f64 }
impl Core {
    #[inline]
    fn nl(&mut self, s: f64) -> f64 {
        self.lp1 += self.c_bw1 * (s * self.g1 - self.lp1);
        let a = clip_hard(self.lp1);
        self.hp += self.c_hp * (a - self.hp);
        self.lp2 += self.c_bw2 * ((a - self.hp) * self.g2 - self.lp2);
        clip_hard(self.lp2)
    }
}

pub struct Ml2 {
    params: Arc<Params>,
    fs: f64,
    os: Os2,
    core: Core,
    in_hp: Biquad, scoop: Biquad, low: Biquad, high: Biquad,
    dc: f64,
    cur: [f64; 4],           // smoothed level, low, high, dist
    c_dc: f64, level_g: f64,
    mix: f64,
}

impl Ml2 {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let fs_o = sample_rate * 2.0;
        let mut m = Ml2 {
            params, fs: sample_rate, os: Os2::new(T::FIR_TAPS, T::FIR_CUTOFF),
            core: Core { g1: 1.0, g2: 1.0, c_bw1: one_pole(6000.0, fs_o), c_bw2: one_pole(7000.0, fs_o), c_hp: one_pole(120.0, fs_o), lp1: 0.0, lp2: 0.0, hp: 0.0 },
            in_hp: Biquad::identity(), scoop: Biquad::identity(), low: Biquad::identity(), high: Biquad::identity(),
            dc: 0.0, cur: [0.0; 4], c_dc: one_pole(18.0, sample_rate), level_g: 0.5, mix: 0.0,
        };
        m.in_hp.high_pass(sample_rate, 95.0, 0.7);
        m.scoop.peaking(sample_rate, 650.0, T::SCOOP_DB, 0.9);
        m.snap_parameters();
        m
    }

    pub fn latency_samples(&self) -> f64 { self.os.delay_samples() }

    fn targets(&self) -> [f64; 4] { [P::MlLevel, P::MlLow, P::MlHigh, P::MlDist].map(|p| self.params.get(p)) }

    fn update(&mut self, snap: bool) {
        let t = self.targets();
        for i in 0..4 { self.cur[i] = if snap { t[i] } else { self.cur[i] + (t[i] - self.cur[i]) * 0.25 }; }
        let [level, low, high, dist] = self.cur;
        let total = dist_db(dist);
        self.core.g1 = 10f64.powf(total * 0.6 / 20.0);
        self.core.g2 = 10f64.powf(total * 0.4 / 20.0);
        self.low.low_shelf(self.fs, 110.0, eq_db(low));
        self.high.high_shelf(self.fs, 3200.0, eq_db(high));
        let lv = 2.0 * level;
        self.level_g = T::LEVEL_BASE * lv * lv;
    }

    pub fn snap_parameters(&mut self) {
        self.update(true);
        self.mix = if self.params.get(P::MlBypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        self.update(false);
        let mix_target = if self.params.get(P::MlBypass) >= 0.5 { 0.0 } else { 1.0 };
        for s in buf.iter_mut() {
            let dry = *s as f64;
            let x = self.in_hp.process(dry);
            let core = &mut self.core;
            let y = self.os.process(x, |v| core.nl(v));
            let y = self.high.process(self.low.process(self.scoop.process(y)));
            self.dc += self.c_dc * (y - self.dc);
            let w = ((y - self.dc) * self.level_g).tanh();
            self.mix += (mix_target - self.mix) * 0.002;
            *s = (dry + (w - dry) * self.mix) as f32;
        }
        for v in [&mut self.dc, &mut self.core.lp1, &mut self.core.lp2, &mut self.core.hp] { if v.abs() < 1e-30 { *v = 0.0 } }
        self.in_hp.flush(); self.scoop.flush(); self.low.flush(); self.high.flush();
    }
}
