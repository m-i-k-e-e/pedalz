//! MD-2 style "Mega Distortion": a dual-stage distortion with a gain boost, built for a heavy, bottom-heavy sound.
//! Boss describes it as a dual-stage circuit with a gain boost plus Bottom and Tone controls; the exact circuit is not
//! public, so this is my own voicing of that description (not a component-level model).
//!
//!   in -> 35 Hz HPF -> boost (0..+18 dB) -> [2x oversampled]
//!        stage 1: gain 6..46 dB (full band, so the low end stays), op-amp bandwidth limit, soft asymmetric clip
//!        stage 2: 60 Hz inter-stage HPF, +12 dB, 8 kHz limit, hard clip
//!   -> BOTTOM (low shelf 100 Hz) -> TONE (tilt: high shelf 1.2 kHz up, low shelf 400 Hz down) -> DC block -> LEVEL
//!   -> soft limit -> crossfade with dry (bypass)
use crate::fxutil::{clip_hard, one_pole, Biquad, Os2};
use crate::params::{Params, P};
use std::sync::Arc;

pub mod tuning {
    pub const FIR_TAPS: usize = 64;
    pub const FIR_CUTOFF: f64 = 0.18;            // of the oversampled rate
    pub const DIST_DB: (f64, f64) = (6.0, 46.0);
    pub const BOOST_DB: (f64, f64) = (0.0, 18.0);
    pub const STAGE2_DB: f64 = 12.0;
    pub const GBW_HZ: f64 = 1.5e6;
    pub const BW_RANGE_HZ: (f64, f64) = (2500.0, 9000.0);
    pub const BOTTOM_DB: (f64, f64) = (-6.0, 12.0);
    pub const TONE_DB: f64 = 9.0;                // +-, on the high shelf (the low shelf moves half as far the other way)
    pub const LEVEL_BASE: f64 = 0.25;
}
use tuning as T;

pub fn dist_db(v: f64) -> f64 { T::DIST_DB.0 + (T::DIST_DB.1 - T::DIST_DB.0) * v }
pub fn boost_db(v: f64) -> f64 { T::BOOST_DB.0 + (T::BOOST_DB.1 - T::BOOST_DB.0) * v }
pub fn bottom_db(v: f64) -> f64 { T::BOTTOM_DB.0 + (T::BOTTOM_DB.1 - T::BOTTOM_DB.0) * v }
pub fn tone_db(v: f64) -> f64 { (v - 0.5) * 2.0 * T::TONE_DB }

#[inline] fn clip_soft_asym(x: f64) -> f64 { if x >= 0.0 { x.tanh() } else { (x * 0.85).tanh() / 0.85 } }

struct Core { g1: f64, g2: f64, c_bw1: f64, c_bw2: f64, c_hp: f64, lp1: f64, lp2: f64, hp: f64 }
impl Core {
    #[inline]
    fn nl(&mut self, s: f64) -> f64 {
        self.lp1 += self.c_bw1 * (s * self.g1 - self.lp1);
        let a = clip_soft_asym(self.lp1);
        self.hp += self.c_hp * (a - self.hp);
        self.lp2 += self.c_bw2 * ((a - self.hp) * self.g2 - self.lp2);
        clip_hard(self.lp2)
    }
}

pub struct Md2 {
    params: Arc<Params>,
    fs: f64,
    os: Os2,
    core: Core,
    bottom: Biquad, tone_hi: Biquad, tone_lo: Biquad,
    in_lp: f64, dc: f64,
    cur: [f64; 5],           // smoothed level, tone, bottom, dist, boost
    c_in: f64, c_dc: f64, level_g: f64,
    mix: f64,
}

impl Md2 {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let fs_o = sample_rate * 2.0;
        let mut m = Md2 {
            params, fs: sample_rate, os: Os2::new(T::FIR_TAPS, T::FIR_CUTOFF),
            core: Core { g1: 1.0, g2: 1.0, c_bw1: 0.5, c_bw2: one_pole(8000.0, fs_o), c_hp: one_pole(60.0, fs_o), lp1: 0.0, lp2: 0.0, hp: 0.0 },
            bottom: Biquad::identity(), tone_hi: Biquad::identity(), tone_lo: Biquad::identity(),
            in_lp: 0.0, dc: 0.0, cur: [0.0; 5], c_in: one_pole(35.0, sample_rate), c_dc: one_pole(18.0, sample_rate), level_g: 0.5, mix: 0.0,
        };
        m.snap_parameters();
        m
    }

    /// Delay added by the oversampling filters, in samples.
    pub fn latency_samples(&self) -> f64 { self.os.delay_samples() }

    fn targets(&self) -> [f64; 5] {
        [P::MdLevel, P::MdTone, P::MdBottom, P::MdDist, P::MdBoost].map(|p| self.params.get(p))
    }

    fn update(&mut self, snap: bool) {
        let t = self.targets();
        for i in 0..5 { self.cur[i] = if snap { t[i] } else { self.cur[i] + (t[i] - self.cur[i]) * 0.25 }; }
        let [level, tone, bottom, dist, boost] = self.cur;
        let fs_o = self.fs * 2.0;
        self.core.g1 = 10f64.powf((dist_db(dist) + boost_db(boost)) / 20.0);
        self.core.g2 = 10f64.powf(T::STAGE2_DB / 20.0);
        let bw = (T::GBW_HZ / self.core.g1).clamp(T::BW_RANGE_HZ.0, T::BW_RANGE_HZ.1);
        self.core.c_bw1 = one_pole(bw, fs_o);
        self.bottom.low_shelf(self.fs, 100.0, bottom_db(bottom));
        self.tone_hi.high_shelf(self.fs, 1200.0, tone_db(tone));
        self.tone_lo.low_shelf(self.fs, 400.0, -tone_db(tone) * 0.5);
        let lv = 2.0 * level;
        self.level_g = T::LEVEL_BASE * lv * lv;
    }

    pub fn snap_parameters(&mut self) {
        self.update(true);
        self.mix = if self.params.get(P::MdBypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        self.update(false);
        let mix_target = if self.params.get(P::MdBypass) >= 0.5 { 0.0 } else { 1.0 };
        for s in buf.iter_mut() {
            let dry = *s as f64;
            self.in_lp += self.c_in * (dry - self.in_lp);
            let x = dry - self.in_lp;
            let core = &mut self.core;
            let y = self.os.process(x, |v| core.nl(v));
            let y = self.tone_lo.process(self.tone_hi.process(self.bottom.process(y)));
            self.dc += self.c_dc * (y - self.dc);
            let w = ((y - self.dc) * self.level_g).tanh();
            self.mix += (mix_target - self.mix) * 0.002;
            *s = (dry + (w - dry) * self.mix) as f32;
        }
        for v in [&mut self.in_lp, &mut self.dc, &mut self.core.lp1, &mut self.core.lp2, &mut self.core.hp] { if v.abs() < 1e-30 { *v = 0.0 } }
        self.bottom.flush(); self.tone_hi.flush(); self.tone_lo.flush();
    }
}
