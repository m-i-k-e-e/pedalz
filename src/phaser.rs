//! Phaser pedal (PH-3 style): a cascade of first-order all-pass filters whose corner frequency is swept
//! by an LFO, mixed 50/50 with the dry signal (each pair of stages makes one notch), with resonance.
//!
//!   x ──┬─────────────────────────────────────────┐
//!       │  ┌────────── fb·tanh(wet) ◄─────────────┤
//!       └─►(+)─► AP ─► AP ─► … ─► AP ─► tap(4|6|8|10|12 stages) ─► wet ─► (x + wet)·g ─► mix
//!
//! Knobs (all 0..1):  RATE   LFO 0.1..10 Hz (exponential, sine)
//!                    DEPTH  sweep width: corner = 800 Hz · 40^(depth·lfo/2), i.e. ±2.7 octaves at 100 %
//!                    RES    feedback 0..0.9 around the whole cascade (soft-clipped)
//!                    STAGE  4 / 6 / 8 / 10 / 12 all-pass stages (2 / 3 / 4 / 5 / 6 notches); the tap
//!                           change is cross-faded so switching never clicks
use crate::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

pub mod tuning {
    pub const RATE_HZ: (f64, f64) = (0.1, 10.0);
    pub const CENTER_HZ: f64 = 800.0;
    pub const RANGE: f64 = 40.0;
    pub const MAX_FEEDBACK: f64 = 0.9;
    pub const STAGES: [usize; 5] = [4, 6, 8, 10, 12];
    pub const TAP_XFADE: f64 = 0.002;      // per-sample coefficient (~10 ms)
}
use tuning as T;

pub fn rate_to_hz(v: f64) -> f64 { T::RATE_HZ.0 * (T::RATE_HZ.1 / T::RATE_HZ.0).powf(v) }
pub fn stage_index(v: f64) -> usize { ((v.clamp(0.0, 1.0) * 4.0).round() as usize).min(4) }
pub fn stage_count(v: f64) -> usize { T::STAGES[stage_index(v)] }
/// All-pass corner frequency for an LFO value in [-1, 1].
pub fn corner_hz(depth: f64, lfo: f64) -> f64 { T::CENTER_HZ * T::RANGE.powf(0.5 * depth * lfo) }
/// First-order all-pass coefficient for a corner frequency (H(z) = (a + z^-1) / (1 + a z^-1)).
pub fn allpass_coef(f: f64, fs: f64) -> f64 { let t = (PI * f.min(fs * 0.45) / fs).tan(); (t - 1.0) / (t + 1.0) }

pub struct Phaser {
    params: Arc<Params>,
    fs: f64,
    z: [f64; 12],
    phase: f64,
    wet_prev: f64,
    w: [f64; 5],             // cross-faded tap weights
    mix: f64,
    cur: [f64; 4],           // smoothed rate, depth, res (stage is read raw)
}

impl Phaser {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let mut p = Phaser { params, fs: sample_rate, z: [0.0; 12], phase: 0.0, wet_prev: 0.0, w: [0.0; 5], mix: 0.0, cur: [0.0; 4] };
        p.snap_parameters();
        p
    }

    pub fn snap_parameters(&mut self) {
        let g = &self.params;
        self.cur = [g.get(P::PhRate), g.get(P::PhDepth), g.get(P::PhRes), 0.0];
        self.w = [0.0; 5];
        self.w[stage_index(g.get(P::PhStage))] = 1.0;
        self.mix = if g.get(P::PhBypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        let g = &self.params;
        let t = [g.get(P::PhRate), g.get(P::PhDepth), g.get(P::PhRes)];
        for i in 0..3 { self.cur[i] += (t[i] - self.cur[i]) * 0.25; }
        let [rate, depth, res, _] = self.cur;
        let fb = res * T::MAX_FEEDBACK;
        let inc = rate_to_hz(rate) / self.fs;
        let makeup = std::f64::consts::FRAC_1_SQRT_2 / (1.0 + 0.6 * fb);
        let mix_target = if g.get(P::PhBypass) >= 0.5 { 0.0 } else { 1.0 };
        let mut target = [0.0f64; 5];
        target[stage_index(g.get(P::PhStage))] = 1.0;

        for s in buf.iter_mut() {
            let x = *s as f64;

            self.phase += inc;
            if self.phase >= 1.0 { self.phase -= 1.0 }
            let lfo = (2.0 * PI * self.phase).sin();
            let a = allpass_coef(corner_hz(depth, lfo), self.fs);

            // all-pass cascade with a tap after every second stage from the 4th on
            let mut v = x + fb * self.wet_prev.tanh();
            let mut taps = [0.0f64; 5];
            for k in 0..12 {
                let y = a * v + self.z[k];
                self.z[k] = v - a * y;
                v = y;
                if k >= 3 && k % 2 == 1 { taps[(k - 3) / 2] = v; }
            }

            let mut wet = 0.0;
            for i in 0..5 {
                self.w[i] += (target[i] - self.w[i]) * T::TAP_XFADE;
                wet += self.w[i] * taps[i];
            }
            self.wet_prev = wet;

            let phased = (x + wet) * makeup;
            self.mix += (mix_target - self.mix) * 0.002;
            *s = (x + (phased - x) * self.mix) as f32;
        }
        for z in self.z.iter_mut() { if z.abs() < 1e-30 { *z = 0.0 } }
        if self.wet_prev.abs() < 1e-30 { self.wet_prev = 0.0 }
    }
}
