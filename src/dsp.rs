//! MT-2 style distortion — DSP core. A port of ../../mt2-worklet.js (and the Swift version) without that version's
//! noise gate (the NS-2 pedal does that job here); `tests/parity.rs` checks it sample-by-sample against output rendered
//! by the JS with its gate off.
//!
//!   trim
//!        -> [4x oversampled]  stage A (op-amp gain, treble-weighted, soft rail clip)
//!                             coupling HPF
//!                             stage B (higher corner) -> diode-style hard clip
//!                             post LPF
//!        -> fixed mid scoop -> Low shelf -> Mid peak -> High shelf -> level -> limiter
//!
//! Second engine: when the neural captures of a real MT-2 are found (`mt2neural.rs`) and the MtNeural switch is on, the guitar (after TRIM) goes through
//! the capture that the VOICING choice and the DIST knob select, instead of through the circuit model above. A capture is one fixed setting of the pedal's
//! LOW, MID, MID FREQ and HIGH knobs, so those four do nothing then; LEVEL is a plain output gain. Switching engines, voicing or capture crossfades.
use crate::mt2neural::MtBank;
use crate::nam::Switcher;
use crate::params::{Params, COUNT, P};
use std::f64::consts::PI;
use std::sync::Arc;

pub mod tuning {
    pub const OS: usize = 4;
    pub const FIR_TAPS: usize = 128;
    pub const FIR_CUTOFF: f64 = 0.10;
    pub const A_DB: (f64, f64) = (6.0, 36.0);
    pub const A_HP_HZ: f64 = 240.0;
    pub const A_GBW_HZ: f64 = 400e3;
    pub const A_MAX_BW_HZ: f64 = 12000.0;
    pub const COUPLING_HZ: f64 = 100.0;
    pub const B_DB: (f64, f64) = (6.0, 30.0);
    pub const B_HP_HZ: f64 = 720.0;
    pub const B_GBW_HZ: f64 = 400e3;
    pub const B_MAX_BW_HZ: f64 = 10000.0;
    pub const POST_LP_HZ: f64 = 6500.0;
    pub const SCOOP_HZ: f64 = 650.0;
    pub const SCOOP_DB: f64 = -7.0;
    pub const SCOOP_Q: f64 = 0.7;
    pub const LOW_HZ: f64 = 100.0;
    pub const LOW_RANGE_DB: f64 = 15.0;
    pub const MID_MIN_HZ: f64 = 200.0;
    pub const MID_MAX_HZ: f64 = 5000.0;
    pub const MID_RANGE_DB: f64 = 15.0;
    pub const MID_Q: f64 = 1.0;
    pub const HIGH_HZ: f64 = 10000.0;
    pub const HIGH_RANGE_DB: f64 = 15.0;
    pub const LEVEL_BASE: f64 = 0.5;
    /// Neural engine: make-up gain for every capture, in dB (measured, see TECHNICAL.md), and the samples of warm-up after the receptive field.
    pub const NAM_MAKEUP_DB: f64 = -2.5;
    pub const NAM_WARM_EXTRA: usize = 256;
}
use tuning as T;

/// Every number of the built-in circuit model that can be tuned. `Tuning::legacy()` is the original port of the JavaScript version (what `tests/parity.rs`
/// compares with); `Tuning::fitted()`, the default, is what the pedal uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    pub a_db: (f64, f64), pub a_hp_hz: f64, pub a_gbw_hz: f64, pub a_max_bw_hz: f64, pub coupling_hz: f64,
    pub b_db: (f64, f64), pub b_hp_hz: f64, pub b_gbw_hz: f64, pub b_max_bw_hz: f64, pub post_lp_hz: f64,
    pub scoop_hz: f64, pub scoop_db: f64, pub scoop_q: f64,
    pub low_hz: f64, pub low_range_db: f64,
    pub mid_min_hz: f64, pub mid_max_hz: f64, pub mid_range_db: f64, pub mid_q: f64,
    pub high_hz: f64, pub high_range_db: f64,
    pub level_base: f64,
    /// Gain in dB in front of stage A on top of the TRIM knob (0 in the original).
    pub in_db: f64,
    /// Sharpness of the two soft clips (2 and 4 in the original: x / (1 + |x|^n)^(1/n)) and their asymmetry (1 = symmetric; below 1 the negative half clips later).
    pub clip_a_n: f64, pub clip_b_n: f64, pub asym_a: f64, pub asym_b: f64,
    /// DIST knob taper: the gain follows DIST^dist_curve (1 = linear in dB, as in the original).
    pub dist_curve: f64,
    /// Three fixed peaking filters after the tone section, (Hz, dB, Q); 0 dB = not there. Whatever the circuit does to the sound that the rest of the model does not.
    pub res: [(f64, f64, f64); 3],
}

impl Tuning {
    pub const fn legacy() -> Tuning {
        Tuning {
            a_db: T::A_DB, a_hp_hz: T::A_HP_HZ, a_gbw_hz: T::A_GBW_HZ, a_max_bw_hz: T::A_MAX_BW_HZ, coupling_hz: T::COUPLING_HZ,
            b_db: T::B_DB, b_hp_hz: T::B_HP_HZ, b_gbw_hz: T::B_GBW_HZ, b_max_bw_hz: T::B_MAX_BW_HZ, post_lp_hz: T::POST_LP_HZ,
            scoop_hz: T::SCOOP_HZ, scoop_db: T::SCOOP_DB, scoop_q: T::SCOOP_Q,
            low_hz: T::LOW_HZ, low_range_db: T::LOW_RANGE_DB,
            mid_min_hz: T::MID_MIN_HZ, mid_max_hz: T::MID_MAX_HZ, mid_range_db: T::MID_RANGE_DB, mid_q: T::MID_Q,
            high_hz: T::HIGH_HZ, high_range_db: T::HIGH_RANGE_DB,
            level_base: T::LEVEL_BASE, in_db: 0.0,
            clip_a_n: 2.0, clip_b_n: 4.0, asym_a: 1.0, asym_b: 1.0, dist_curve: 1.0, res: [(1000.0, 0.0, 1.0); 3],
        }
    }
}
impl Tuning {
    /// The numbers the pedal uses: the original structure with its numbers fitted (examples/mt2fit.rs, a separable CMA-ES) so that the built-in model's 1/3-octave band levels
    /// and overall level match, on a guitar recording, those of 17 neural captures of a real MT-2 (TECHNICAL.md, "Fitting the built-in MT-2 to the captures").
    /// Not a physical model of the circuit: several numbers (the stage bandwidths, the tone ranges) are whatever matched the captures best.
    pub const fn fitted() -> Tuning {
        Tuning {
            a_db: (23.74, 17.69), a_hp_hz: 728.7, a_gbw_hz: T::A_GBW_HZ, a_max_bw_hz: 862.7, coupling_hz: 6.22,
            b_db: (6.585, 57.03), b_hp_hz: 582.1, b_gbw_hz: T::B_GBW_HZ, b_max_bw_hz: 778.8, post_lp_hz: 3498.0,
            scoop_hz: 1047.0, scoop_db: -6.466, scoop_q: 0.3148,
            low_hz: 148.1, low_range_db: 9.813,
            mid_min_hz: 167.9, mid_max_hz: 3916.0, mid_range_db: 7.114, mid_q: 3.685,
            high_hz: 2262.0, high_range_db: 9.891,
            level_base: 0.4230, in_db: 7.384,
            clip_a_n: 2.0, clip_b_n: 4.0, asym_a: 1.0, asym_b: 1.0, dist_curve: 1.0, res: [(1000.0, 0.0, 1.0); 3],
        }
    }
}
impl Default for Tuning { fn default() -> Tuning { Tuning::fitted() } }

#[inline] fn soft_limit(x: f64) -> f64 { let a = x.abs(); if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()) } }

#[inline] fn db_to_lin(db: f64) -> f64 { 10f64.powf(db / 20.0) }
#[inline] fn one_pole_coef(fc: f64, fs: f64) -> f64 { 1.0 - (-2.0 * PI * fc.min(fs * 0.45) / fs).exp() }
#[inline] fn clip2(x: f64) -> f64 { x / (1.0 + x * x).sqrt() }
#[inline] fn clip4(x: f64) -> f64 { let x2 = x * x; x / (1.0 + x2 * x2).sqrt().sqrt() }
/// x / (1 + |x|^n)^(1/n); `k` < 1 makes the negative half clip later (it peaks at 1/k). n = 2 and 4 with k = 1 are exactly the original clips.
#[inline] fn clip_gen(x: f64, n: f64, k: f64) -> f64 {
    #[inline] fn f(x: f64, n: f64) -> f64 { if n == 2.0 { clip2(x) } else if n == 4.0 { clip4(x) } else { x / (1.0 + x.abs().powf(n)).powf(1.0 / n) } }
    if x >= 0.0 || k == 1.0 { f(x, n) } else { f(x * k, n) / k }
}

#[derive(Clone, Copy)]
struct Biquad { b0: f64, b1: f64, b2: f64, a1: f64, a2: f64, z1: f64, z2: f64 }

impl Biquad {
    fn new() -> Self { Biquad { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 } }
    fn set(&mut self, b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) {
        self.b0 = b0 / a0; self.b1 = b1 / a0; self.b2 = b2 / a0; self.a1 = a1 / a0; self.a2 = a2 / a0;
    }
    #[inline] fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
    fn peaking(&mut self, f: f64, gain_db: f64, q: f64, fs: f64) {
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * f / fs;
        let (c, al) = (w.cos(), w.sin() / (2.0 * q));
        self.set(1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a);
    }
    fn low_shelf(&mut self, f: f64, gain_db: f64, fs: f64) {
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * f / fs;
        let (c, s) = (w.cos(), w.sin());
        let al = s / 2.0 * 2f64.sqrt();
        let t = 2.0 * a.sqrt() * al;
        self.set(a * ((a + 1.0) - (a - 1.0) * c + t), 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - t),
                 (a + 1.0) + (a - 1.0) * c + t, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - t);
    }
    fn high_shelf(&mut self, f: f64, gain_db: f64, fs: f64) {
        let a = 10f64.powf(gain_db / 40.0);
        let w = 2.0 * PI * f / fs;
        let (c, s) = (w.cos(), w.sin());
        let al = s / 2.0 * 2f64.sqrt();
        let t = 2.0 * a.sqrt() * al;
        self.set(a * ((a + 1.0) + (a - 1.0) * c + t), -2.0 * a * ((a - 1.0) + (a + 1.0) * c), a * ((a + 1.0) + (a - 1.0) * c - t),
                 (a + 1.0) - (a - 1.0) * c + t, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - t);
    }
    /// Kill denormals in the recursive state (they stall the FPU after long silences).
    fn flush(&mut self) {
        if self.z1.abs() < 1e-30 { self.z1 = 0.0 }
        if self.z2.abs() < 1e-30 { self.z2 = 0.0 }
    }
}

/// Windowed-sinc (Blackman) low-pass, DC gain 1.
pub fn design_fir(taps: usize, fc: f64) -> Vec<f64> {
    let m = (taps - 1) as f64 / 2.0;
    let mut h: Vec<f64> = (0..taps).map(|i| {
        let x = i as f64 - m;
        let sinc = if x == 0.0 { 2.0 * fc } else { (2.0 * PI * fc * x).sin() / (PI * x) };
        let t = i as f64 / (taps - 1) as f64;
        sinc * (0.42 - 0.5 * (2.0 * PI * t).cos() + 0.08 * (4.0 * PI * t).cos())
    }).collect();
    let sum: f64 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= sum);
    h
}

pub struct MetalZone {
    pub params: Arc<Params>,
    t: Tuning,
    fs: f64,
    fs_o: f64,
    pp: usize,
    cur: [f64; COUNT],
    h: Vec<f64>,
    up_hist: Vec<f64>,
    dn_hist: Vec<f64>,
    up_pos: usize,
    dn_pos: usize,
    hp_a: f64, lp_a: f64, cpl: f64, hp_b: f64, lp_b: f64, post: f64,
    scoop: Biquad, low_b: Biquad, mid_b: Biquad, high_b: Biquad, res: [Biquad; 3], res_on: [bool; 3],
    mix: f64,
    trim_g: f64, g_a: f64, g_b: f64, level_g: f64,
    c_hp_a: f64, c_hp_b: f64, c_cpl: f64, c_lp_a: f64, c_lp_b: f64, c_post: f64,
    // neural engine
    mt: Option<Arc<MtBank>>, sw: Switcher, nam_dc_x: f64, nam_dc_y: f64,
    want_neural: bool, nam_warm: usize, engine: f64,   // engine: 0 = built-in, 1 = neural (smoothed)
}

impl MetalZone {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self { Self::with_captures(sample_rate, params, crate::mt2neural::global()) }

    /// `mt` = the MT-2 captures, or None for the built-in engine only. Models are made for 48 kHz and ignored at other rates.
    pub fn with_captures(sample_rate: f64, params: Arc<Params>, mt: Option<Arc<MtBank>>) -> Self { Self::with_tuning(sample_rate, params, mt, Tuning::default()) }

    /// Like `with_captures`, with the circuit model's numbers given (the fitting tool and `tests/parity.rs` use this).
    pub fn with_tuning(sample_rate: f64, params: Arc<Params>, mt: Option<Arc<MtBank>>, t: Tuning) -> Self {
        let n = mt.as_ref().map_or(1, |m| m.caps.len());
        let start = mt.as_ref().map_or(0, |m| m.pick(params.get(P::MtVoicing), params.get(P::Dist)));
        let sw = Switcher::new(mt.as_ref().map(|m| m.bank.clone()), n, sample_rate, start);
        let mut z = Self::build(sample_rate, params, t);
        z.mt = mt; z.sw = sw;
        z.snap_parameters();
        z
    }

    fn build(sample_rate: f64, params: Arc<Params>, t: Tuning) -> Self {
        let pp = T::FIR_TAPS / T::OS;
        let mut cur = [0.0; COUNT];
        for (i, c) in cur.iter_mut().enumerate() { *c = params.get(crate::params::ALL[i]); }
        let mut z = MetalZone {
            params, t, fs: sample_rate, fs_o: sample_rate * T::OS as f64, pp, cur,
            h: design_fir(T::FIR_TAPS, T::FIR_CUTOFF),
            up_hist: vec![0.0; pp * 2], dn_hist: vec![0.0; T::FIR_TAPS * 2], up_pos: 0, dn_pos: 0,
            hp_a: 0.0, lp_a: 0.0, cpl: 0.0, hp_b: 0.0, lp_b: 0.0, post: 0.0,
            scoop: Biquad::new(), low_b: Biquad::new(), mid_b: Biquad::new(), high_b: Biquad::new(), res: [Biquad::new(); 3], res_on: [false; 3],
            mix: 0.0,
            trim_g: 1.0, g_a: 1.0, g_b: 1.0, level_g: 0.5,
            c_hp_a: 0.0, c_hp_b: 0.0, c_cpl: 0.0, c_lp_a: 0.0, c_lp_b: 0.0, c_post: 0.0,
            mt: None, sw: Switcher::new(None, 1, sample_rate, 0), nam_dc_x: 0.0, nam_dc_y: 0.0, want_neural: false, nam_warm: 0, engine: 0.0,
        };
        z.scoop.peaking(t.scoop_hz, t.scoop_db, t.scoop_q, sample_rate);
        for (i, &(hz, gain, q)) in t.res.iter().enumerate() { z.res_on[i] = gain != 0.0; z.res[i].peaking(hz.min(sample_rate * 0.45), gain, q, sample_rate); }
        z.update_coefs(true);
        z
    }

    /// Jump the smoothed values to the targets (tests / initial state).
    pub fn snap_parameters(&mut self) {
        self.update_coefs(true);
        self.sw.restore(self.wanted_capture());
        self.nam_dc_x = 0.0; self.nam_dc_y = 0.0;
        self.want_neural = self.neural_wanted();
        self.nam_warm = if self.want_neural { self.warm_needed() } else { 0 };
        self.engine = if self.want_neural { 1.0 } else { 0.0 };
    }

    /// True when the neural engine is what you hear: the switch is on and the files are there.
    pub fn neural_active(&self) -> bool { self.engine > 0.5 }
    /// The capture (index into `MtBank::caps`) that VOICING and DIST select now.
    pub fn wanted_capture(&self) -> usize { self.mt.as_ref().map_or(0, |m| m.pick(self.params.get(P::MtVoicing), self.cur[P::Dist as usize])) }
    fn neural_wanted(&self) -> bool { self.params.get(P::MtNeural) >= 0.5 && self.sw.has_model() }
    fn warm_needed(&self) -> usize { self.sw.receptive_field() + T::NAM_WARM_EXTRA }

    fn update_coefs(&mut self, snap: bool) {
        for i in 0..COUNT {
            let t = self.params.get(crate::params::ALL[i]);
            self.cur[i] = if snap { t } else { self.cur[i] + (t - self.cur[i]) * 0.25 };
        }
        let c = |p: P| self.cur[p as usize];
        let (fs, fs_o) = (self.fs, self.fs_o);

        let t = self.t;
        let trim_g = db_to_lin(-12.0 + 30.0 * c(P::Trim) + t.in_db);
        let dist = if t.dist_curve == 1.0 { c(P::Dist) } else { c(P::Dist).clamp(0.0, 1.0).powf(t.dist_curve) };
        let g_a = db_to_lin(t.a_db.0 + (t.a_db.1 - t.a_db.0) * dist);
        let g_b = db_to_lin(t.b_db.0 + (t.b_db.1 - t.b_db.0) * dist);
        let lv = 2.0 * c(P::Level);
        let (low, mid, mid_f, high) = (c(P::Low), c(P::Mid), c(P::MidFreq), c(P::High));

        self.trim_g = trim_g; self.g_a = g_a; self.g_b = g_b;
        self.c_hp_a = one_pole_coef(t.a_hp_hz, fs_o);
        self.c_hp_b = one_pole_coef(t.b_hp_hz, fs_o);
        self.c_cpl = one_pole_coef(t.coupling_hz, fs_o);
        self.c_lp_a = one_pole_coef(t.a_max_bw_hz.min(t.a_gbw_hz / g_a), fs_o);
        self.c_lp_b = one_pole_coef(t.b_max_bw_hz.min(t.b_gbw_hz / g_b), fs_o);
        self.c_post = one_pole_coef(t.post_lp_hz, fs_o);

        self.low_b.low_shelf(t.low_hz, (low - 0.5) * 2.0 * t.low_range_db, fs);
        self.high_b.high_shelf(t.high_hz.min(fs * 0.42), (high - 0.5) * 2.0 * t.high_range_db, fs);
        self.mid_b.peaking(t.mid_min_hz * (t.mid_max_hz / t.mid_min_hz).powf(mid_f), (mid - 0.5) * 2.0 * t.mid_range_db, t.mid_q, fs);
        self.level_g = t.level_base * lv * lv;
    }

    #[inline]
    fn hi(&mut self, x: f64) -> f64 {
        // stage A
        self.hp_a += self.c_hp_a * (x - self.hp_a);
        let mut y = x + (self.g_a - 1.0) * (x - self.hp_a);
        self.lp_a += self.c_lp_a * (y - self.lp_a);
        y = clip_gen(self.lp_a, self.t.clip_a_n, self.t.asym_a);
        // coupling
        self.cpl += self.c_cpl * (y - self.cpl);
        y -= self.cpl;
        // stage B
        self.hp_b += self.c_hp_b * (y - self.hp_b);
        y += (self.g_b - 1.0) * (y - self.hp_b);
        self.lp_b += self.c_lp_b * (y - self.lp_b);
        y = clip_gen(self.lp_b, self.t.clip_b_n, self.t.asym_b);
        // post filter
        self.post += self.c_post * (y - self.post);
        self.post
    }

    fn flush_denormals(&mut self) {
        for v in [&mut self.hp_a, &mut self.lp_a, &mut self.cpl, &mut self.hp_b, &mut self.lp_b, &mut self.post] {
            if v.abs() < 1e-30 { *v = 0.0 }
        }
        self.scoop.flush(); self.low_b.flush(); self.mid_b.flush(); self.high_b.flush();
        for r in &mut self.res { r.flush(); }
    }

    /// Real-time safe: no allocation, no locks. `input.len() == output.len()`.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        debug_assert_eq!(input.len(), output.len());
        self.update_coefs(false);
        let mix_target = if self.params.get(P::Bypass) >= 0.5 { 0.0 } else { 1.0 };
        let (os, pp, l) = (T::OS, self.pp, T::FIR_TAPS);
        // Neural engine bookkeeping (per block): when it is switched on its model starts from rest and needs its memory filled before it is heard.
        let wanted = self.neural_wanted();
        let cap = self.wanted_capture();
        if wanted && !self.want_neural { self.sw.restore(cap); self.nam_dc_x = 0.0; self.nam_dc_y = 0.0; self.nam_warm = 0; }
        self.want_neural = wanted;
        if wanted { self.sw.request(cap); }
        let engine_target = if wanted && self.nam_warm >= self.warm_needed() { 1.0 } else { 0.0 };
        let warm_need = self.warm_needed();
        let nam_gain = { let lv = 2.0 * self.cur[P::Level as usize]; lv * lv * 10f64.powf(T::NAM_MAKEUP_DB / 20.0) };

        for (&xin, yout) in input.iter().zip(output.iter_mut()) {
            let dry = xin as f64;
            let x = dry * self.trim_g;

            // polyphase upsample, filter + decimate
            self.up_pos = (self.up_pos + pp - 1) % pp;
            self.up_hist[self.up_pos] = x;
            self.up_hist[self.up_pos + pp] = x;
            for k in 0..os {
                let mut s = 0.0;
                let mut idx = k;
                for j in 0..pp { s += self.h[idx] * self.up_hist[self.up_pos + j]; idx += os; }
                let y = self.hi(s * os as f64);
                self.dn_pos = (self.dn_pos + l - 1) % l;
                self.dn_hist[self.dn_pos] = y;
                self.dn_hist[self.dn_pos + l] = y;
            }
            let mut acc = 0.0;
            for j in 0..l { acc += self.h[j] * self.dn_hist[self.dn_pos + j]; }

            // base-rate tone section
            let mut w = self.scoop.process(acc);
            w = self.low_b.process(w);
            w = self.mid_b.process(w);
            w = self.high_b.process(w);
            for i in 0..3 { if self.res_on[i] { w = self.res[i].process(w); } }
            w = (w * self.level_g).tanh();
            // the neural engine runs only while it is wanted, plus the ~10 ms it takes to fade out; until it is warm the built-in one is heard
            if self.want_neural || self.engine > 1e-3 {
                if self.want_neural && self.nam_warm < warm_need { self.nam_warm += 1; }
                if let Some(y) = self.sw.tick(x as f32) {
                    let dc = y - self.nam_dc_x + 0.9996 * self.nam_dc_y; self.nam_dc_x = y; self.nam_dc_y = dc;
                    let n = soft_limit(dc * nam_gain);
                    self.engine += (engine_target - self.engine) * 0.002;
                    w += (n - w) * self.engine;
                } else { self.engine = 0.0; }
            } else { self.engine = 0.0; }

            self.mix += (mix_target - self.mix) * 0.002;
            let o = dry + (w - dry) * self.mix;
            *yout = o as f32;
        }
        self.flush_denormals();
    }
}
