//! Overdrive pedal (OD-3 style): a smooth, dynamic, "natural" overdrive.
//!
//!   in -> 60 Hz HPF -> [2x oversampled]  gain stage (gain above ~500 Hz, op-amp bandwidth limit)
//!                                        asymmetric soft clip (even harmonics, tube-ish)
//!                                        tone: 2-pole low-pass, 0.7..9 kHz
//!      -> DC blocker -> level -> soft limit -> crossfade with dry (bypass)
//!
//! Knobs (0..1): DRIVE 3..40 dB of gain, TONE low-pass corner (exponential), LEVEL output.
//!
//! Second engine: when the ten neural captures of a real OD-3 (nam.rs, `OD3_FILES`) are found and the OdNeural switch is on, DRIVE picks the capture
//! (0..10 -> G1..G10, nearest) instead of setting my gain stage, TONE becomes a +-6 dB tilt around 1 kHz (the captures were made with the real TONE
//! knob at one fixed position, which I assume is noon: nothing in the files says), LEVEL is a plain output gain. Changing the engine, or the capture,
//! crossfades. Without the files, or with the switch off, the built-in engine above is the only one.
use crate::dsp::design_fir;
use crate::fxutil::Biquad;
use crate::nam::{Bank, Switcher};
use crate::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

pub mod tuning {
    pub const OS: usize = 2;
    pub const FIR_TAPS: usize = 96;
    pub const FIR_CUTOFF: f64 = 0.2;          // of the oversampled rate (= 0.4 of the base rate)
    pub const DC_HZ: f64 = 15.0;
    /// Neural engine: gain applied to every capture (the real pedal gets louder with DRIVE and the captures keep that), TONE tilt range and corner.
    pub const NAM_MAKEUP_DB: f64 = 1.5;     // the ten captures average 1.5 dB under the bypassed guitar on a hard-played take (in.mp3)
    pub const NAM_TILT_DB: f64 = 6.0;
    pub const NAM_TILT_HZ: f64 = 1000.0;
}
use tuning as T;

/// Every number of the built-in overdrive. `legacy()` is the original (chosen by guesswork), `fitted()` (the default) was fitted to the ten neural captures of a real
/// OD-3 by examples/od3fit.rs. The structural extras (input gain, drive curve, two peaking filters) are off in `legacy()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// Gain into the stage, dB (0 = the guitar as it is).
    pub in_db: f64,
    /// DRIVE 0..1 -> gain in dB: lo + (hi - lo) * knob^curve.
    pub drive_db: (f64, f64), pub drive_curve: f64,
    /// Below this the stage is unity; above it the drive gain applies. Op-amp gain-bandwidth product and the highest bandwidth it keeps at low gain.
    pub gain_corner_hz: f64, pub gbw_hz: f64, pub max_bw_hz: f64,
    pub in_hp_hz: f64,
    /// TONE 0..1 -> corner of the two-pole low-pass, exponential between these.
    pub tone_hz: (f64, f64),
    /// < 1: the negative half clips later than the positive half.
    pub neg_softness: f64,
    pub level_base: f64,
    /// Two peaking filters (Hz, dB, Q) after the stage: 0 dB = not there.
    pub pk: [(f64, f64, f64); 2],
}
impl Tuning {
    pub const fn legacy() -> Tuning {
        Tuning { in_db: 0.0, drive_db: (3.0, 40.0), drive_curve: 1.0, gain_corner_hz: 500.0, gbw_hz: 300e3, max_bw_hz: 14000.0, in_hp_hz: 60.0, tone_hz: (700.0, 9000.0),
                 neg_softness: 0.8, level_base: 0.5, pk: [(1000.0, 0.0, 1.0), (3000.0, 0.0, 1.0)] }
    }
    /// Numbers fitted to the ten captures by examples/od3fit.rs (band-level error 2.0 to 2.5 dB on the audio it was fitted on, 2.9 to 3.7 dB on other audio; TECHNICAL.md has the
    /// measurements). They are what matched best, not a reading of the real circuit. The TONE range is not fitted (the captures have one TONE position): only its middle was.
    pub const fn fitted() -> Tuning {
        Tuning { in_db: 16.09, drive_db: (8.741, 37.772), drive_curve: 1.0221, gain_corner_hz: 301.07, gbw_hz: 737720.0, max_bw_hz: 14591.0, in_hp_hz: 52.51, tone_hz: (1009.0, 12972.5),
                 neg_softness: 0.4778, level_base: 0.17554, pk: [(783.3, -3.580, 0.5197), (2665.8, -2.6445, 1.3389)] }
    }
}
impl Default for Tuning { fn default() -> Self { Tuning::fitted() } }

pub fn tone_hz(v: f64) -> f64 { let t = Tuning::fitted(); t.tone_hz.0 * (t.tone_hz.1 / t.tone_hz.0).powf(v) }
/// DRIVE knob 0..1 -> which capture (0 = G1 ... 9 = G10): the nearest of the ten positions 1..10.
pub fn capture_of(drive: f64) -> usize { ((drive * 10.0).round().clamp(1.0, 10.0) as usize) - 1 }
pub fn tilt_db(tone: f64) -> f64 { (tone - 0.5) * 2.0 * T::NAM_TILT_DB }
pub fn drive_db(v: f64) -> f64 { drive_db_of(&Tuning::fitted(), v) }
fn drive_db_of(t: &Tuning, v: f64) -> f64 { t.drive_db.0 + (t.drive_db.1 - t.drive_db.0) * v.clamp(0.0, 1.0).powf(t.drive_curve) }

#[inline] fn one_pole(fc: f64, fs: f64) -> f64 { 1.0 - (-2.0 * PI * fc.min(fs * 0.45) / fs).exp() }
/// Asymmetric soft clip: slope 1 at the origin on both sides, positive peak 1, negative peak 1/`neg`.
#[inline] fn clip_asym(x: f64, neg: f64) -> f64 { if x >= 0.0 { x.tanh() } else { (x * neg).tanh() / neg } }

pub struct Overdrive {
    t: Tuning, in_g: f64, pk: [Biquad; 2], pk_on: [bool; 2],
    params: Arc<Params>,
    fs: f64,
    fs_o: f64,
    pp: usize,
    h: Vec<f64>,
    up_hist: Vec<f64>,
    dn_hist: Vec<f64>,
    up_pos: usize,
    dn_pos: usize,
    in_lp: f64, hp_s: f64, lp_s: f64, t1: f64, t2: f64, dc: f64,
    cur: [f64; 3],           // smoothed drive, tone, level
    g: f64, c_hp: f64, c_lp: f64, c_t: f64, c_in: f64, c_dc: f64, level_g: f64,
    mix: f64,
    // neural engine
    sw: Switcher, lo: Biquad, hi: Biquad, nam_dc_x: f64, nam_dc_y: f64,
    want_neural: bool, nam_warm: usize, engine: f64,   // engine: 0 = built-in, 1 = neural (smoothed)
}

#[inline] fn soft_limit(x: f64) -> f64 { let a = x.abs(); if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()) } }
const ENGINE_WARM: usize = 6346 + 256;      // the captures' memory (receptive field) and a little more, in samples

impl Overdrive {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self { Self::with_bank(sample_rate, params, crate::nam::global_od_bank()) }

    /// `bank` = the ten captures, or None for the built-in engine only.
    pub fn with_bank(sample_rate: f64, params: Arc<Params>, bank: Option<Arc<Bank>>) -> Self { Self::with_tuning(sample_rate, params, bank, Tuning::fitted()) }

    /// Same with explicit numbers for the built-in engine (the fitting tool and the tests of the original numbers use it).
    pub fn with_tuning(sample_rate: f64, params: Arc<Params>, bank: Option<Arc<Bank>>, t: Tuning) -> Self {
        let start = capture_of(params.get(P::OdDrive));
        let pp = T::FIR_TAPS / T::OS;
        let fs_o = sample_rate * T::OS as f64;
        let mut pk = [Biquad::identity(); 2];
        let mut pk_on = [false; 2];
        for i in 0..2 { let (f, g, q) = t.pk[i]; if g.abs() > 1e-3 { pk[i].peaking(sample_rate, f, g, q); pk_on[i] = true; } }
        let mut o = Overdrive {
            t, in_g: 10f64.powf(t.in_db / 20.0), pk, pk_on,
            params, fs_o, pp, h: design_fir(T::FIR_TAPS, T::FIR_CUTOFF),
            up_hist: vec![0.0; pp * 2], dn_hist: vec![0.0; T::FIR_TAPS * 2], up_pos: 0, dn_pos: 0,
            in_lp: 0.0, hp_s: 0.0, lp_s: 0.0, t1: 0.0, t2: 0.0, dc: 0.0,
            cur: [0.0; 3], g: 1.0, c_hp: one_pole(t.gain_corner_hz, fs_o), c_lp: 0.0, c_t: 0.0,
            c_in: one_pole(t.in_hp_hz, sample_rate), c_dc: one_pole(T::DC_HZ, sample_rate), level_g: 0.5, mix: 0.0,
            sw: Switcher::new(bank, 10, sample_rate, start), lo: Biquad::identity(), hi: Biquad::identity(), nam_dc_x: 0.0, nam_dc_y: 0.0,
            want_neural: false, nam_warm: 0, engine: 0.0, fs: sample_rate,
        };
        o.snap_parameters();
        o
    }

    fn targets(&self) -> [f64; 3] { [self.params.get(P::OdDrive), self.params.get(P::OdTone), self.params.get(P::OdLevel)] }

    fn update(&mut self, snap: bool) {
        let t = self.targets();
        for i in 0..3 { self.cur[i] = if snap { t[i] } else { self.cur[i] + (t[i] - self.cur[i]) * 0.25 }; }
        let [drive, tone, level] = self.cur;
        self.g = 10f64.powf(drive_db_of(&self.t, drive) / 20.0);
        self.c_lp = one_pole(self.t.max_bw_hz.min(self.t.gbw_hz / self.g), self.fs_o);
        self.c_t = one_pole(self.t.tone_hz.0 * (self.t.tone_hz.1 / self.t.tone_hz.0).powf(tone), self.fs_o);
        let lv = 2.0 * level;
        self.level_g = self.t.level_base * lv * lv;
        let tilt = tilt_db(tone);
        self.lo.low_shelf(self.fs, T::NAM_TILT_HZ, -tilt);
        self.hi.high_shelf(self.fs, T::NAM_TILT_HZ, tilt);
    }

    /// True when the neural engine is what you hear: the switch is on and the files are there.
    pub fn neural_active(&self) -> bool { self.engine > 0.5 }

    fn neural_wanted(&self) -> bool { self.params.get(P::OdNeural) >= 0.5 && self.sw.has_model() }

    pub fn snap_parameters(&mut self) {
        self.update(true);
        self.sw.restore(capture_of(self.params.get(P::OdDrive)));
        self.nam_dc_x = 0.0; self.nam_dc_y = 0.0;
        self.want_neural = self.neural_wanted();
        self.nam_warm = if self.want_neural { ENGINE_WARM } else { 0 };
        self.engine = if self.want_neural { 1.0 } else { 0.0 };
        self.mix = if self.params.get(P::OdBypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    #[inline]
    fn hi(&mut self, x: f64) -> f64 {
        self.hp_s += self.c_hp * (x - self.hp_s);
        let y = x + (self.g - 1.0) * (x - self.hp_s);
        self.lp_s += self.c_lp * (y - self.lp_s);
        let z = clip_asym(self.lp_s, self.t.neg_softness);
        self.t1 += self.c_t * (z - self.t1);
        self.t2 += self.c_t * (self.t1 - self.t2);
        self.t2
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        self.update(false);
        let mix_target = if self.params.get(P::OdBypass) >= 0.5 { 0.0 } else { 1.0 };
        let (os, pp, l) = (T::OS, self.pp, T::FIR_TAPS);
        // Neural engine bookkeeping (per block): when it is switched on its model starts from rest and needs its memory filled before it is heard.
        let wanted = self.neural_wanted();
        if wanted && !self.want_neural { self.sw.restore(capture_of(self.cur[0])); self.nam_dc_x = 0.0; self.nam_dc_y = 0.0; self.nam_warm = 0; }
        self.want_neural = wanted;
        if wanted { self.sw.request(capture_of(self.cur[0])); }
        let engine_target = if wanted && self.nam_warm >= ENGINE_WARM { 1.0 } else { 0.0 };
        let nam_gain = { let lv = 2.0 * self.cur[2]; lv * lv * 10f64.powf(T::NAM_MAKEUP_DB / 20.0) };
        for s in buf.iter_mut() {
            let dry = *s as f64;
            self.in_lp += self.c_in * (dry - self.in_lp);
            let x = (dry - self.in_lp) * self.in_g;

            self.up_pos = (self.up_pos + pp - 1) % pp;
            self.up_hist[self.up_pos] = x;
            self.up_hist[self.up_pos + pp] = x;
            for k in 0..os {
                let mut acc = 0.0;
                let mut idx = k;
                for j in 0..pp { acc += self.h[idx] * self.up_hist[self.up_pos + j]; idx += os; }
                let y = self.hi(acc * os as f64);
                self.dn_pos = (self.dn_pos + l - 1) % l;
                self.dn_hist[self.dn_pos] = y;
                self.dn_hist[self.dn_pos + l] = y;
            }
            let mut acc = 0.0;
            for j in 0..l { acc += self.h[j] * self.dn_hist[self.dn_pos + j]; }

            let mut acc = acc;
            for i in 0..2 { if self.pk_on[i] { acc = self.pk[i].process(acc); } }
            self.dc += self.c_dc * (acc - self.dc);       // the asymmetric clip leaves a DC offset
            let mut w = ((acc - self.dc) * self.level_g).tanh();
            // the neural engine runs only while it is wanted, plus the ~10 ms it takes to fade out (it costs about a tenth of a core);
            // until it is warm the built-in one is heard
            if self.want_neural || self.engine > 1e-3 {
                if self.want_neural && self.nam_warm < ENGINE_WARM { self.nam_warm += 1; }
                if let Some(y) = self.sw.tick(dry as f32) {
                    let dc = y - self.nam_dc_x + 0.9996 * self.nam_dc_y; self.nam_dc_x = y; self.nam_dc_y = dc;
                    let n = soft_limit(self.hi.process(self.lo.process(dc)) * nam_gain);
                    self.engine += (engine_target - self.engine) * 0.002;
                    w += (n - w) * self.engine;
                } else { self.engine = 0.0; }
            } else { self.engine = 0.0; }
            self.mix += (mix_target - self.mix) * 0.002;
            *s = (dry + (w - dry) * self.mix) as f32;
        }
        self.lo.flush(); self.hi.flush();
        for p in self.pk.iter_mut() { p.flush(); }
        for v in [&mut self.in_lp, &mut self.hp_s, &mut self.lp_s, &mut self.t1, &mut self.t2, &mut self.dc] {
            if v.abs() < 1e-30 { *v = 0.0 }
        }
    }
}
