//! JB-2 style "Angry Driver": two overdrives in one box. Boss's page says it combines its own BD-2 Blues Driver with
//! JHS Pedals' Angry Charlie in "an all-new combined circuit", with a mode selector for each overdrive alone, two series
//! connections ("one overdrive works as a booster for the other") and a parallel connection. The circuit itself is not
//! published, so both sides here are my own voicings of those descriptions, not component-level models:
//!
//!   Blues Driver side ("BD", the lower-gain side, boost to overdrive): 50 Hz HPF, one gain stage 2..34 dB with an
//!     op-amp style bandwidth limit, soft asymmetric clip (so it stays dynamic and cleans up with the guitar's volume), TONE (one-pole
//!     low-pass 1.5..9 kHz), LEVEL.
//!   Angry Charlie side ("AC", medium-high overdrive up to distortion): 110 Hz HPF for a tight low end, two gain stages (14..46 dB
//!     in total; the first one treble-weighted, soft clip; the second one hard clip), TONE (two-pole low-pass 2..10 kHz), LEVEL.
//!
//! MODE (my five positions; Boss's page lists a six-position selector without naming the positions): BD alone, AC alone,
//! BD into AC, AC into BD, BD and AC in parallel. All of it runs 2x oversampled in one oversampler, so every mode costs the
//! same 0.66 ms delay. In the series modes the first side's LEVEL is what drives the second side (that is the "booster").
//!
//! Second engine: when the neural captures of a real JB-2 (`jb2neural.rs`) are found and the JbNeural switch is on, MODE picks the group of captures (the same
//! five kinds), the DRIVE and TONE knobs that differ between the captures of that group pick the nearest one, and the knob of the side heard last is a plain
//! output gain. Changing the capture, the mode or the engine crossfades. A mode without a capture is played by the built-in circuits.
use crate::fxutil::{clip_hard, one_pole, Biquad, Os2};
use crate::jb2neural::{self, JbBank};
use crate::nam::Switcher;
use crate::params::{Params, P};
use std::sync::Arc;

pub mod tuning {
    pub const FIR_TAPS: usize = 64;
    pub const FIR_CUTOFF: f64 = 0.18;            // of the oversampled rate
}
use tuning as T;

/// Every number of the two built-in circuits. `legacy()` is the original (chosen by guesswork); `fitted()` (the default) was fitted to the twelve neural captures of a
/// real JB-2 by examples/jb2fit.rs. The structural extras (input gain, one peaking filter per side, the BD clip softness) are off or as before in `legacy()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// Gain into both sides, dB.
    pub in_db: f64,
    // Blues Driver side
    pub bd_db: (f64, f64), pub bd_hp_hz: f64, pub bd_gbw_hz: f64, pub bd_bw_range_hz: (f64, f64), pub bd_tone_hz: (f64, f64), pub bd_level_base: f64,
    /// < 1: the negative half clips later than the positive half.
    pub bd_neg: f64,
    pub bd_pk: (f64, f64, f64),
    // Angry Charlie side
    pub ac_db: (f64, f64),
    /// Share of the total gain (dB) that the first stage takes.
    pub ac_split: f64,
    pub ac_in_hp_hz: f64, pub ac_stage1_hp_hz: f64, pub ac_coupling_hz: f64, pub ac_bw1_hz: f64, pub ac_bw2_hz: f64, pub ac_tone_hz: (f64, f64), pub ac_level_base: f64,
    pub ac_pk: (f64, f64, f64),
}
impl Tuning {
    pub const fn legacy() -> Tuning {
        Tuning { in_db: 0.0, bd_db: (2.0, 34.0), bd_hp_hz: 50.0, bd_gbw_hz: 1.5e6, bd_bw_range_hz: (3500.0, 12000.0), bd_tone_hz: (1500.0, 9000.0), bd_level_base: 0.55, bd_neg: 0.8,
                 bd_pk: (1000.0, 0.0, 1.0),
                 ac_db: (14.0, 46.0), ac_split: 0.55, ac_in_hp_hz: 110.0, ac_stage1_hp_hz: 250.0, ac_coupling_hz: 80.0, ac_bw1_hz: 8000.0, ac_bw2_hz: 7000.0, ac_tone_hz: (2000.0, 10000.0),
                 ac_level_base: 0.3, ac_pk: (1000.0, 0.0, 1.0) }
    }
    /// Numbers fitted to the twelve captures by examples/jb2fit.rs (band-level error 1.3 to 5.5 dB on the audio it was fitted on, up to 8.3 dB on other audio; TECHNICAL.md has the
    /// measurements). They are what matched best, not a reading of the real circuits. The TONE ranges are not fitted (their middles were; the BD side's ends were then widened by hand to 2 - 50 kHz because the fitted 4 - 24 kHz made TONE do almost nothing).
    pub const fn fitted() -> Tuning {
        Tuning { in_db: 14.310, bd_db: (8.000, 35.846), bd_hp_hz: 41.87, bd_gbw_hz: 9543899.0, bd_bw_range_hz: (3310.6, 9098.1),
                 bd_tone_hz: (2000.0, 49700.0), bd_level_base: 0.12716, bd_neg: 0.9507, bd_pk: (928.1, -0.768, 1.359),
                 ac_db: (21.401, 57.362), ac_split: 0.2000, ac_in_hp_hz: 142.82, ac_stage1_hp_hz: 569.88, ac_coupling_hz: 41.65,
                 ac_bw1_hz: 4744.6, ac_bw2_hz: 8571.3, ac_tone_hz: (1558.6, 7793.0), ac_level_base: 0.23948,
                 ac_pk: (1271.0, -1.494, 1.087) }
    }
}
impl Default for Tuning { fn default() -> Self { Tuning::fitted() } }

/// The five positions of the MODE selector.
pub const MODES: [&str; 5] = ["BLUES DRIVER", "ANGRY CHARLIE", "BD > AC", "AC > BD", "PARALLEL"];
pub const MODE_BD: usize = 0;
pub const MODE_AC: usize = 1;
pub const MODE_BD_AC: usize = 2;
pub const MODE_AC_BD: usize = 3;
pub const MODE_PARALLEL: usize = 4;

pub fn mode_of(v: f64) -> usize { ((v * 4.0).round().max(0.0) as usize).min(4) }
pub fn mode_value(mode: usize) -> f64 { mode.min(4) as f64 / 4.0 }
fn level_idx(mode: usize) -> P { jb2neural::level_param(mode) }

fn lerp_exp(range: (f64, f64), v: f64) -> f64 { range.0 * (range.1 / range.0).powf(v) }
pub fn bd_drive_db(v: f64) -> f64 { let t = Tuning::fitted(); t.bd_db.0 + (t.bd_db.1 - t.bd_db.0) * v }
pub fn ac_drive_db(v: f64) -> f64 { let t = Tuning::fitted(); t.ac_db.0 + (t.ac_db.1 - t.ac_db.0) * v }
pub fn bd_tone_hz(v: f64) -> f64 { lerp_exp(Tuning::fitted().bd_tone_hz, v) }
pub fn ac_tone_hz(v: f64) -> f64 { lerp_exp(Tuning::fitted().ac_tone_hz, v) }

#[inline] fn clip_soft_asym(x: f64, neg: f64) -> f64 { if x >= 0.0 { x.tanh() } else { (x * neg).tanh() / neg } }

#[derive(Default)]
struct Bd { g: f64, c_hp: f64, c_bw: f64, c_tone: f64, level_g: f64, hp: f64, lp: f64, tone: f64, neg: f64, pk: Biquad, pk_on: bool }
impl Bd {
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        self.hp += self.c_hp * (x - self.hp);
        let v = (x - self.hp) * self.g;
        self.lp += self.c_bw * (v - self.lp);
        let a = clip_soft_asym(self.lp, self.neg);
        self.tone += self.c_tone * (a - self.tone);
        let y = if self.pk_on { self.pk.process(self.tone) } else { self.tone };
        y * self.level_g
    }
    fn reset(&mut self) { self.hp = 0.0; self.lp = 0.0; self.tone = 0.0; }
}

#[derive(Default)]
struct Ac { g1: f64, g2: f64, c_hp0: f64, c_hp1: f64, c_cpl: f64, c_bw1: f64, c_bw2: f64, c_tone: f64, level_g: f64,
            hp0: f64, hp1: f64, lp1: f64, cpl: f64, lp2: f64, tone: f64, tone2: f64, pk: Biquad, pk_on: bool }
impl Ac {
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        self.hp0 += self.c_hp0 * (x - self.hp0);
        let u = x - self.hp0;
        // stage 1: gain above the corner only (treble-weighted), then soft clip
        self.hp1 += self.c_hp1 * (u - self.hp1);
        let v = u + (self.g1 - 1.0) * (u - self.hp1);
        self.lp1 += self.c_bw1 * (v - self.lp1);
        let a = self.lp1.tanh();
        // coupling, then stage 2: hard clip
        self.cpl += self.c_cpl * (a - self.cpl);
        self.lp2 += self.c_bw2 * ((a - self.cpl) * self.g2 - self.lp2);
        let c = clip_hard(self.lp2);
        self.tone += self.c_tone * (c - self.tone);
        self.tone2 += self.c_tone * (self.tone - self.tone2);      // two poles: a steeper TONE, the hard clip makes a lot of treble
        let y = if self.pk_on { self.pk.process(self.tone2) } else { self.tone2 };
        y * self.level_g
    }
    fn reset(&mut self) { for v in [&mut self.hp0, &mut self.hp1, &mut self.lp1, &mut self.cpl, &mut self.lp2, &mut self.tone, &mut self.tone2] { *v = 0.0 } }
}

pub struct Jb2 {
    t: Tuning, in_g: f64,
    params: Arc<Params>,
    fs: f64,
    os: Os2,
    bd: Bd,
    ac: Ac,
    mode: usize,             // mode being processed (changes only while the output is faded to silence)
    fade: f64,               // 1 = normal; dips to 0 around a mode change
    cur: [f64; 6],           // smoothed BD drive, tone, level, AC drive, tone, level
    dc: f64, c_dc: f64,
    mix: f64,
    // neural engine
    jb: Option<Arc<JbBank>>, sw: Switcher, nam_dc_x: f64, nam_dc_y: f64,
    want_neural: bool, nam_warm: usize, engine: f64,   // engine: 0 = built-in, 1 = neural (smoothed)
}

/// Neural engine: make-up gain for every capture, dB (measured, see TECHNICAL.md), and the samples of warm-up after the receptive field.
pub const NAM_MAKEUP_DB: f64 = -6.0;
const NAM_WARM_EXTRA: usize = 256;
#[inline] fn soft_limit(x: f64) -> f64 { let a = x.abs(); if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()) } }

const FADE_STEP: f64 = 1.0 / 240.0;   // ~5 ms

impl Jb2 {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self { Self::with_captures(sample_rate, params, jb2neural::global()) }

    /// `jb` = the JB-2 captures, or None for the built-in circuits only. Models are made for 48 kHz and ignored at other rates.
    pub fn with_captures(sample_rate: f64, params: Arc<Params>, jb: Option<Arc<JbBank>>) -> Self { Self::with_tuning(sample_rate, params, jb, Tuning::fitted()) }

    /// Same with explicit numbers for the built-in circuits (the fitting tool and the tests of the original numbers use it).
    pub fn with_tuning(sample_rate: f64, params: Arc<Params>, jb: Option<Arc<JbBank>>, t: Tuning) -> Self {
        let mode = mode_of(params.get(P::JbMode));
        let n = jb.as_ref().map_or(1, |b| b.caps.len().max(1));
        let sw = Switcher::new(jb.as_ref().map(|b| b.bank.clone()), n, sample_rate, 0);
        let (mut bd, mut ac) = (Bd::default(), Ac::default());
        let fs_o = sample_rate * 2.0;
        bd.neg = t.bd_neg; bd.pk = Biquad::identity(); ac.pk = Biquad::identity();
        if t.bd_pk.1.abs() > 1e-3 { bd.pk.peaking(fs_o, t.bd_pk.0, t.bd_pk.1, t.bd_pk.2); bd.pk_on = true; }
        if t.ac_pk.1.abs() > 1e-3 { ac.pk.peaking(fs_o, t.ac_pk.0, t.ac_pk.1, t.ac_pk.2); ac.pk_on = true; }
        let mut m = Jb2 {
            t, in_g: 10f64.powf(t.in_db / 20.0),
            params, fs: sample_rate, os: Os2::new(T::FIR_TAPS, T::FIR_CUTOFF), bd, ac,
            mode, fade: 1.0, cur: [0.0; 6], dc: 0.0, c_dc: one_pole(18.0, sample_rate), mix: 0.0,
            jb, sw, nam_dc_x: 0.0, nam_dc_y: 0.0, want_neural: false, nam_warm: 0, engine: 0.0,
        };
        m.snap_parameters();
        m
    }

    /// True when the neural engine is what you hear: the switch is on and the current mode has a capture.
    pub fn neural_active(&self) -> bool { self.engine > 0.5 }
    /// The capture (index into `JbBank::caps`) that MODE and the knobs select now, if the mode has one.
    pub fn wanted_capture(&self) -> Option<usize> {
        let b = self.jb.as_ref()?;
        let c = &self.cur;
        b.pick(mode_of(self.params.get(P::JbMode)), [c[0], c[1], c[3], c[4]])
    }
    fn neural_wanted(&self) -> bool {
        self.params.get(P::JbNeural) >= 0.5 && self.wanted_capture().map_or(false, |i| self.sw.has_model_for(i))
    }
    fn warm_needed(&self) -> usize { self.sw.receptive_field() + NAM_WARM_EXTRA }

    /// Delay added by the oversampling filters, in samples (the same in every mode).
    pub fn latency_samples(&self) -> f64 { self.os.delay_samples() }

    fn targets(&self) -> [f64; 6] {
        [P::JbBdDrive, P::JbBdTone, P::JbBdLevel, P::JbAcDrive, P::JbAcTone, P::JbAcLevel].map(|p| self.params.get(p))
    }

    fn update(&mut self, snap: bool) {
        let t = self.targets();
        for i in 0..6 { self.cur[i] = if snap { t[i] } else { self.cur[i] + (t[i] - self.cur[i]) * 0.25 }; }
        let [bd_drive, bd_tone, bd_level, ac_drive, ac_tone, ac_level] = self.cur;
        let fs_o = self.fs * 2.0;
        let db = |d: f64| 10f64.powf(d / 20.0);

        let t = &self.t;
        let g = db(t.bd_db.0 + (t.bd_db.1 - t.bd_db.0) * bd_drive);
        self.bd.g = g;
        self.bd.c_hp = one_pole(t.bd_hp_hz, fs_o);
        self.bd.c_bw = one_pole((t.bd_gbw_hz / g).min(t.bd_bw_range_hz.1).max(t.bd_bw_range_hz.0.min(t.bd_bw_range_hz.1)), fs_o);
        self.bd.c_tone = one_pole(lerp_exp(t.bd_tone_hz, bd_tone), fs_o);
        let lv = 2.0 * bd_level;
        self.bd.level_g = t.bd_level_base * lv * lv;

        let total = t.ac_db.0 + (t.ac_db.1 - t.ac_db.0) * ac_drive;
        self.ac.g1 = db(total * t.ac_split);
        self.ac.g2 = db(total * (1.0 - t.ac_split));
        self.ac.c_hp0 = one_pole(t.ac_in_hp_hz, fs_o);
        self.ac.c_hp1 = one_pole(t.ac_stage1_hp_hz, fs_o);
        self.ac.c_cpl = one_pole(t.ac_coupling_hz, fs_o);
        self.ac.c_bw1 = one_pole(t.ac_bw1_hz, fs_o);
        self.ac.c_bw2 = one_pole(t.ac_bw2_hz, fs_o);
        self.ac.c_tone = one_pole(lerp_exp(t.ac_tone_hz, ac_tone), fs_o);
        let lv = 2.0 * ac_level;
        self.ac.level_g = t.ac_level_base * lv * lv;
    }

    pub fn snap_parameters(&mut self) {
        self.mode = mode_of(self.params.get(P::JbMode));
        self.fade = 1.0;
        self.update(true);
        self.mix = if self.params.get(P::JbBypass) >= 0.5 { 0.0 } else { 1.0 };
        if let Some(i) = self.wanted_capture() { self.sw.restore(i); }
        self.nam_dc_x = 0.0; self.nam_dc_y = 0.0;
        self.want_neural = self.neural_wanted();
        self.nam_warm = if self.want_neural { self.warm_needed() } else { 0 };
        self.engine = if self.want_neural { 1.0 } else { 0.0 };
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        self.update(false);
        let mix_target = if self.params.get(P::JbBypass) >= 0.5 { 0.0 } else { 1.0 };
        let wanted = mode_of(self.params.get(P::JbMode));
        // Neural engine bookkeeping (per block): when it is switched on its model starts from rest and needs its memory filled before it is heard.
        let cap = self.wanted_capture();
        let neural = self.neural_wanted();
        if let Some(i) = cap {
            if neural && !self.want_neural { self.sw.restore(i); self.nam_dc_x = 0.0; self.nam_dc_y = 0.0; self.nam_warm = 0; }
            if neural { self.sw.request(i); }
        }
        self.want_neural = neural;
        let warm_need = self.warm_needed();
        let engine_target = if neural && self.nam_warm >= warm_need { 1.0 } else { 0.0 };
        let nam_gain = { let lv = 2.0 * self.cur[if level_idx(wanted) == P::JbBdLevel { 2 } else { 5 }]; lv * lv * 10f64.powf(NAM_MAKEUP_DB / 20.0) };
        for s in buf.iter_mut() {
            // changing MODE dips the output for ~5 ms, switches while silent, and comes back (no click)
            if self.mode != wanted {
                self.fade -= FADE_STEP;
                if self.fade <= 0.0 { self.fade = 0.0; self.mode = wanted; self.bd.reset(); self.ac.reset(); }
            } else if self.fade < 1.0 {
                self.fade = (self.fade + FADE_STEP).min(1.0);
            }
            let dry = *s as f64;
            let (bd, ac, mode) = (&mut self.bd, &mut self.ac, self.mode);
            let y = self.os.process(dry * self.in_g, |v| match mode {
                MODE_BD => bd.run(v),
                MODE_AC => ac.run(v),
                MODE_BD_AC => ac.run(bd.run(v)),
                MODE_AC_BD => bd.run(ac.run(v)),
                _ => 0.6 * (bd.run(v) + ac.run(v)),
            });
            self.dc += self.c_dc * (y - self.dc);
            let mut w = (y - self.dc).tanh() * self.fade;
            // the neural engine runs only while it is wanted, plus the ~10 ms it takes to fade out; until it is warm the built-in circuits are heard
            if self.want_neural || self.engine > 1e-3 {
                if self.want_neural && self.nam_warm < warm_need { self.nam_warm += 1; }
                if let Some(v) = self.sw.tick(dry as f32) {
                    let dc = v - self.nam_dc_x + 0.9996 * self.nam_dc_y; self.nam_dc_x = v; self.nam_dc_y = dc;
                    let n = soft_limit(dc * nam_gain);
                    self.engine += (engine_target - self.engine) * 0.002;
                    w += (n - w) * self.engine;
                } else { self.engine = 0.0; }
            } else { self.engine = 0.0; }
            self.mix += (mix_target - self.mix) * 0.002;
            *s = (dry + (w - dry) * self.mix) as f32;
        }
        for v in [&mut self.dc, &mut self.bd.hp, &mut self.bd.lp, &mut self.bd.tone, &mut self.ac.hp0, &mut self.ac.hp1,
                  &mut self.ac.lp1, &mut self.ac.cpl, &mut self.ac.lp2, &mut self.ac.tone, &mut self.ac.tone2] { if v.abs() < 1e-30 { *v = 0.0 } }
    }
}
