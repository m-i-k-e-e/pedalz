//! Flanger pedal (BF-2 style): a short modulated delay mixed 50/50 with the dry signal, with
//! regeneration ("Res"). Mono, fractional delay via 4-point Hermite interpolation.
//!
//!   x ──┬──────────────────────────────┐
//!       │   ┌──────── fb·tanh(LPF) ◄───┤
//!       └─► (+) ─► delay line(d(t)) ─►─┴─► wet ──► (x + wet)·g ──► mix with dry (bypass crossfade)
//!
//! Knobs (all 0..1):  MANUAL  centre delay 0.5..10 ms (exponential)
//!                    DEPTH   sweep around the centre: d(t) = centre·(1 + 0.9·depth·tri(t))
//!                    RATE    LFO 0.05..10 Hz (exponential), triangle
//!                    RES     feedback 0..0.95 (soft-clipped and low-passed so it never runs away)
use crate::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

pub mod tuning {
    pub const MANUAL_MS: (f64, f64) = (0.5, 10.0);
    pub const RATE_HZ: (f64, f64) = (0.05, 10.0);
    pub const SWEEP: f64 = 0.9;           // depth = 1 sweeps the delay between 0.1x and 1.9x the centre
    pub const MAX_FEEDBACK: f64 = 0.95;
    pub const FB_LP_HZ: f64 = 6000.0;     // darkens each regeneration pass (BBD-like)
    pub const MIN_DELAY_SAMPLES: f64 = 3.0;
    pub const DELAY_SMOOTH_HZ: f64 = 40.0;
    pub const BUF: usize = 4096;          // power of two; > 1.9 * 10 ms even at 96 kHz
}
use tuning as T;

pub fn manual_to_ms(v: f64) -> f64 { T::MANUAL_MS.0 * (T::MANUAL_MS.1 / T::MANUAL_MS.0).powf(v) }
pub fn rate_to_hz(v: f64) -> f64 { T::RATE_HZ.0 * (T::RATE_HZ.1 / T::RATE_HZ.0).powf(v) }

#[inline]
fn hermite(y0: f64, y1: f64, y2: f64, y3: f64, t: f64) -> f64 {
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + y1
}

pub struct Flanger {
    params: Arc<Params>,
    fs: f64,
    buf: Vec<f64>,
    n: u64,                  // absolute sample counter (write position)
    phase: f64,              // LFO phase 0..1
    delay: f64,              // smoothed delay in samples
    fb_lp: f64,
    mix: f64,                // 0 = bypassed, 1 = effect (smoothed)
    cur: [f64; 4],           // smoothed manual, depth, rate, res
    c_delay: f64,
    c_fb: f64,
}

impl Flanger {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let mut f = Flanger {
            params, fs: sample_rate, buf: vec![0.0; T::BUF], n: 0, phase: 0.0, delay: 0.0, fb_lp: 0.0, mix: 0.0,
            cur: [0.0; 4],
            c_delay: 1.0 - (-2.0 * PI * T::DELAY_SMOOTH_HZ / sample_rate).exp(),
            c_fb: 1.0 - (-2.0 * PI * T::FB_LP_HZ.min(sample_rate * 0.45) / sample_rate).exp(),
        };
        f.snap_parameters();
        f
    }

    fn targets(&self) -> [f64; 4] {
        let p = &self.params;
        [p.get(P::FlManual), p.get(P::FlDepth), p.get(P::FlRate), p.get(P::FlRes)]
    }

    fn center_samples(&self, manual: f64) -> f64 { manual_to_ms(manual) * 1e-3 * self.fs }

    /// Jump smoothed values to their targets (tests / initial state).
    pub fn snap_parameters(&mut self) {
        self.cur = self.targets();
        self.delay = self.center_samples(self.cur[0]);
        self.mix = if self.params.get(P::FlBypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        let t = self.targets();
        for i in 0..4 { self.cur[i] += (t[i] - self.cur[i]) * 0.25; }
        let [manual, depth, rate, res] = self.cur;
        let center = self.center_samples(manual);
        let fb = res * T::MAX_FEEDBACK;
        let lfo_inc = rate_to_hz(rate) / self.fs;
        let makeup = std::f64::consts::FRAC_1_SQRT_2 / (1.0 + 0.8 * fb);
        let mix_target = if self.params.get(P::FlBypass) >= 0.5 { 0.0 } else { 1.0 };
        let mask = (T::BUF - 1) as i64;

        for s in buf.iter_mut() {
            let x = *s as f64;

            // triangle LFO in [-1, 1]
            self.phase += lfo_inc;
            if self.phase >= 1.0 { self.phase -= 1.0 }
            let tri = 4.0 * (self.phase - 0.5).abs() - 1.0;

            let target = (center * (1.0 + T::SWEEP * depth * tri)).max(T::MIN_DELAY_SAMPLES);
            self.delay += (target - self.delay) * self.c_delay;

            // read x[n - delay]
            let pos = self.n as f64 - self.delay;
            let i0 = pos.floor();
            let frac = pos - i0;
            let i0 = i0 as i64;
            let at = |k: i64| self.buf[((i0 + k) & mask) as usize];
            let wet = hermite(at(-1), at(0), at(1), at(2), frac);

            // regeneration: low-passed, soft-clipped
            self.fb_lp += self.c_fb * (wet - self.fb_lp);
            self.buf[(self.n as i64 & mask) as usize] = x + fb * self.fb_lp.tanh();
            self.n += 1;

            let flanged = (x + wet) * makeup;
            self.mix += (mix_target - self.mix) * 0.002;
            *s = (x + (flanged - x) * self.mix) as f32;
        }
        if self.fb_lp.abs() < 1e-30 { self.fb_lp = 0.0 }
    }
}
