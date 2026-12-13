//! Small DSP parts shared by the MD-2 and ML-2 style pedals: biquad filters (RBJ cookbook) and a 2x oversampler.
use crate::dsp::design_fir;
use std::f64::consts::PI;

/// Second-order filter, transposed direct form II. Coefficients can be changed while it runs (the state is kept).
#[derive(Clone, Copy, Default)]
pub struct Biquad { b0: f64, b1: f64, b2: f64, a1: f64, a2: f64, z1: f64, z2: f64 }

impl Biquad {
    pub fn identity() -> Self { Biquad { b0: 1.0, ..Default::default() } }
    fn set(&mut self, b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) {
        self.b0 = b0 / a0; self.b1 = b1 / a0; self.b2 = b2 / a0; self.a1 = a1 / a0; self.a2 = a2 / a0;
    }
    pub fn low_shelf(&mut self, fs: f64, f0: f64, db: f64) {
        let a = 10f64.powf(db / 40.0);
        let (w, s2a) = (2.0 * PI * f0 / fs, 2.0 * a.sqrt());
        let (c, al) = (w.cos(), w.sin() / 2.0 * 2f64.sqrt());
        self.set(a * ((a + 1.0) - (a - 1.0) * c + s2a * al), 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - s2a * al),
                 (a + 1.0) + (a - 1.0) * c + s2a * al, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - s2a * al);
    }
    pub fn high_shelf(&mut self, fs: f64, f0: f64, db: f64) {
        let a = 10f64.powf(db / 40.0);
        let (w, s2a) = (2.0 * PI * f0 / fs, 2.0 * a.sqrt());
        let (c, al) = (w.cos(), w.sin() / 2.0 * 2f64.sqrt());
        self.set(a * ((a + 1.0) + (a - 1.0) * c + s2a * al), -2.0 * a * ((a - 1.0) + (a + 1.0) * c), a * ((a + 1.0) + (a - 1.0) * c - s2a * al),
                 (a + 1.0) - (a - 1.0) * c + s2a * al, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - s2a * al);
    }
    pub fn peaking(&mut self, fs: f64, f0: f64, db: f64, q: f64) {
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * f0 / fs;
        let (c, al) = (w.cos(), w.sin() / (2.0 * q));
        self.set(1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a);
    }
    /// Band-pass with 0 dB gain at the centre (the detector of a dynamic EQ band).
    pub fn band_pass(&mut self, fs: f64, f0: f64, q: f64) {
        let w = 2.0 * PI * f0 / fs;
        let (c, al) = (w.cos(), w.sin() / (2.0 * q));
        self.set(al, 0.0, -al, 1.0 + al, -2.0 * c, 1.0 - al);
    }
    pub fn high_pass(&mut self, fs: f64, f0: f64, q: f64) {
        let w = 2.0 * PI * f0 / fs;
        let (c, al) = (w.cos(), w.sin() / (2.0 * q));
        self.set((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al);
    }
    #[inline]
    pub fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
    pub fn flush(&mut self) { if self.z1.abs() < 1e-30 { self.z1 = 0.0 } if self.z2.abs() < 1e-30 { self.z2 = 0.0 } }
    /// Gain of the filter at `f` Hz (for tests and sanity checks).
    pub fn gain_at(&self, fs: f64, f: f64) -> f64 {
        let w = 2.0 * PI * f / fs;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let (nr, ni) = (self.b0 + self.b1 * c1 + self.b2 * c2, -(self.b1 * s1 + self.b2 * s2));
        let (dr, di) = (1.0 + self.a1 * c1 + self.a2 * c2, -(self.a1 * s1 + self.a2 * s2));
        ((nr * nr + ni * ni) / (dr * dr + di * di)).sqrt()
    }
}

/// One-pole low-pass coefficient for corner `fc` at sample rate `fs`.
#[inline] pub fn one_pole(fc: f64, fs: f64) -> f64 { 1.0 - (-2.0 * PI * fc.min(fs * 0.45) / fs).exp() }

/// Hard-knee clipper with a rounded corner: slope 1 near 0, flat at +-1 (a sharper corner than tanh).
#[inline] pub fn clip_hard(x: f64) -> f64 { let x2 = x * x; x / (1.0 + x2 * x2).sqrt().sqrt() }

/// 2x oversampler with a linear-phase FIR (polyphase up, direct down). The nonlinearity runs at twice the sample rate.
pub struct Os2 { h: Vec<f64>, pp: usize, taps: usize, up: Vec<f64>, dn: Vec<f64>, up_pos: usize, dn_pos: usize }
impl Os2 {
    pub fn new(taps: usize, cutoff: f64) -> Self {
        let pp = taps / 2;
        Os2 { h: design_fir(taps, cutoff), pp, taps, up: vec![0.0; pp * 2], dn: vec![0.0; taps * 2], up_pos: 0, dn_pos: 0 }
    }
    /// Delay of the whole oversampler in samples at the base rate.
    pub fn delay_samples(&self) -> f64 { (self.taps - 1) as f64 / 2.0 }
    #[inline]
    pub fn process(&mut self, x: f64, mut f: impl FnMut(f64) -> f64) -> f64 {
        let (pp, l) = (self.pp, self.taps);
        self.up_pos = (self.up_pos + pp - 1) % pp;
        self.up[self.up_pos] = x;
        self.up[self.up_pos + pp] = x;
        for k in 0..2 {
            let mut acc = 0.0;
            let mut idx = k;
            for j in 0..pp { acc += self.h[idx] * self.up[self.up_pos + j]; idx += 2; }
            let y = f(acc * 2.0);
            self.dn_pos = (self.dn_pos + l - 1) % l;
            self.dn[self.dn_pos] = y;
            self.dn[self.dn_pos + l] = y;
        }
        let mut acc = 0.0;
        for j in 0..l { acc += self.h[j] * self.dn[self.dn_pos + j]; }
        acc
    }
}
