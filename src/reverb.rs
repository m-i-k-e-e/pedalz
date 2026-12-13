//! Reverb pedal (RV-6 style, plate/hall character): pre-delay -> 4 Schroeder all-pass diffusers -> 8-line feedback
//! delay network (FDN) with an orthogonal Hadamard mixing matrix. Each line has a feedback gain set from the wanted
//! RT60 plus a one-pole damping filter (DAMP/TONE), so highs die away faster than lows like in a real room.
//! The matrix is energy-preserving and every gain/damper is < 1, so the network cannot run away.
//!
//! Bypass is "trails": it only stops new sound entering the reverb; the tail that is already ringing decays naturally.
//!
//! Knobs (0..1): DECAY RT60 0.3..8 s (exp), PRE-DELAY 0..120 ms, TONE damping corner 1.2..12 kHz (exp), MIX wet amount.
use crate::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

pub mod tuning {
    pub const RT60_S: (f64, f64) = (0.3, 8.0);
    pub const PRE_MS: f64 = 120.0;
    pub const TONE_HZ: (f64, f64) = (1200.0, 12000.0);
    /// FDN line lengths in samples at 48 kHz (mutually prime, 28..70 ms), scaled to the real rate.
    pub const LINES: [usize; 8] = [1327, 1511, 1777, 2063, 2377, 2693, 3011, 3359];
    /// Diffuser lengths at 48 kHz.
    pub const DIFFUSERS: [usize; 4] = [241, 337, 463, 587];
    pub const DIFFUSER_G: f64 = 0.6;
    pub const OUT_SIGNS: [f64; 8] = [1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0];
    /// Wet gain so that a steady input of 1 s decay gives a wet level about equal to the dry level at MIX = 1.
    pub const WET_BASE: f64 = 0.55;
    /// Measured RT60 (Schroeder decay curve) came out at 0.79x the knob's value at every setting; this restores it.
    pub const RT_CAL: f64 = 1.27;
}
use tuning as T;

pub fn decay_s(v: f64) -> f64 { T::RT60_S.0 * (T::RT60_S.1 / T::RT60_S.0).powf(v) }
pub fn pre_ms(v: f64) -> f64 { T::PRE_MS * v }
pub fn tone_hz(v: f64) -> f64 { T::TONE_HZ.0 * (T::TONE_HZ.1 / T::TONE_HZ.0).powf(v) }

struct Line { buf: Vec<f64>, mask: usize, w: usize, len: usize, lp: f64 }
impl Line {
    fn new(len: usize) -> Self {
        let cap = (len + 4).next_power_of_two();
        Line { buf: vec![0.0; cap], mask: cap - 1, w: 0, len, lp: 0.0 }
    }
    #[inline] fn read(&self) -> f64 { self.buf[(self.w + self.buf.len() - self.len) & self.mask] }
    #[inline] fn write(&mut self, v: f64) {
        self.buf[self.w] = if v.abs() < 1e-25 { 0.0 } else { v };    // never let a tail sink into denormals
        self.w = (self.w + 1) & self.mask;
    }
}

struct Allpass { buf: Vec<f64>, i: usize }
impl Allpass {
    fn new(len: usize) -> Self { Allpass { buf: vec![0.0; len.max(2)], i: 0 } }
    #[inline] fn process(&mut self, x: f64) -> f64 {
        let d = self.buf[self.i];
        let v = x - T::DIFFUSER_G * d;
        self.buf[self.i] = if v.abs() < 1e-25 { 0.0 } else { v };
        self.i = (self.i + 1) % self.buf.len();
        d + T::DIFFUSER_G * v
    }
}

pub struct Reverb {
    params: Arc<Params>,
    fs: f64,
    lines: Vec<Line>,
    diff: Vec<Allpass>,
    pre: Vec<f64>,
    pre_w: usize,
    pre_len: f64,           // smoothed pre-delay in samples
    cur: [f64; 4],          // smoothed decay, pre, tone, mix
    feed: f64,              // 1 = engaged, 0 = bypassed (smoothed); gates what enters the reverb
    gains: [f64; 8],
    c_damp: f64,
    wet_g: f64,
}

impl Reverb {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let scale = sample_rate / 48000.0;
        let pre_cap = ((T::PRE_MS * 1e-3 * sample_rate) as usize + 8).next_power_of_two();
        let mut r = Reverb {
            params, fs: sample_rate,
            lines: T::LINES.iter().map(|l| Line::new(((*l as f64 * scale).round() as usize).max(8))).collect(),
            diff: T::DIFFUSERS.iter().map(|l| Allpass::new((*l as f64 * scale).round() as usize)).collect(),
            pre: vec![0.0; pre_cap], pre_w: 0, pre_len: 0.0, cur: [0.0; 4], feed: 0.0,
            gains: [0.0; 8], c_damp: 1.0, wet_g: 0.0,
        };
        r.snap_parameters();
        r
    }

    fn targets(&self) -> [f64; 4] {
        let p = &self.params;
        [p.get(P::RvDecay), p.get(P::RvPre), p.get(P::RvTone), p.get(P::RvMix)]
    }

    fn update(&mut self, snap: bool) {
        let t = self.targets();
        for i in 0..4 { self.cur[i] = if snap { t[i] } else { self.cur[i] + (t[i] - self.cur[i]) * 0.1 }; }
        let rt60 = decay_s(self.cur[0]);
        for (g, l) in self.gains.iter_mut().zip(&self.lines) {
            *g = 10f64.powf(-3.0 * l.len as f64 / (self.fs * rt60 * T::RT_CAL)).min(0.99995);
        }
        self.c_damp = 1.0 - (-2.0 * PI * tone_hz(self.cur[2]).min(self.fs * 0.45) / self.fs).exp();
        // keep the wet level similar across decay times (the tail energy grows with RT60)
        self.wet_g = T::WET_BASE * (1.5 / rt60).sqrt();
        if snap { self.pre_len = pre_ms(self.cur[1]) * 1e-3 * self.fs; }
    }

    pub fn snap_parameters(&mut self) {
        self.update(true);
        self.feed = if self.params.get(P::RvBypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        self.update(false);
        let feed_target = if self.params.get(P::RvBypass) >= 0.5 { 0.0 } else { 1.0 };
        let mix = self.cur[3];
        let pre_target = pre_ms(self.cur[1]) * 1e-3 * self.fs;
        let pmask = self.pre.len() - 1;
        let norm = 1.0 / 8f64.sqrt();

        for s in buf.iter_mut() {
            let dry = *s as f64;
            self.feed += (feed_target - self.feed) * 0.002;
            if self.feed < 1e-6 { self.feed = 0.0 }          // so a bypassed reverb is bit-exact transparent

            // pre-delay (linear interpolation, smoothed so turning the knob glides)
            self.pre[self.pre_w & pmask] = dry * self.feed;
            self.pre_len += (pre_target - self.pre_len) * 0.001;
            let pos = self.pre_w as f64 - self.pre_len;
            let i0 = pos.floor();
            let fr = pos - i0;
            let i0 = i0 as i64;
            let a = self.pre[(i0 & pmask as i64) as usize];
            let b = self.pre[((i0 + 1) & pmask as i64) as usize];
            self.pre_w = self.pre_w.wrapping_add(1);
            let mut x = a + (b - a) * fr;

            for d in self.diff.iter_mut() { x = d.process(x); }

            // FDN
            let mut o = [0.0; 8];
            let mut wet = 0.0;
            for k in 0..8 {
                let raw = self.lines[k].read();
                self.lines[k].lp += self.c_damp * (raw - self.lines[k].lp);
                o[k] = self.lines[k].lp * self.gains[k];
                wet += T::OUT_SIGNS[k] * raw;
            }
            // fast Walsh-Hadamard transform (orthogonal after the 1/sqrt(8) scale)
            let mut h = 1;
            while h < 8 {
                let mut i = 0;
                while i < 8 {
                    for j in i..i + h { let (u, v) = (o[j], o[j + h]); o[j] = u + v; o[j + h] = u - v; }
                    i += h * 2;
                }
                h *= 2;
            }
            for k in 0..8 { self.lines[k].write(x * 0.5 + o[k] * norm); }

            let wet = wet * (1.0 / 8f64.sqrt()) * self.wet_g;
            *s = (dry * (1.0 - 0.3 * mix * self.feed) + wet * mix) as f32;
        }
        for l in self.lines.iter_mut() { if l.lp.abs() < 1e-30 { l.lp = 0.0 } }
    }
}
