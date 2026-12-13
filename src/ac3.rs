//! AC-3 style acoustic simulator: makes an electric guitar sound more like an acoustic one. Boss's page says the AC-3 uses
//! COSM acoustic modelling derived from its AD-8, has four simulation modes (Standard, Jumbo, Enhanced, Piezo-equipped; only the
//! piezo one is described: the direct piezo sound that "cuts through the mix"), TOP and BODY knobs "for fine-tuning the
//! virtual-body resonance", a REVERB/LEVEL knob and a built-in digital reverb. It does not say what the other modes emulate,
//! what the knobs do in which direction, or how the one REVERB/LEVEL knob splits. So everything below is my own voicing, built the
//! usual way an electric-to-acoustic EQ is built, not a COSM model:
//!
//!   in -> high-pass -> compressor with automatic make-up (an acoustic's even dynamics) -> "box" dip -> mid scoop -> BODY resonance (peak) ->
//!   TOP resonance (peak) -> air shelf -> two-pole low-pass -> LEVEL -> reverb -> soft limiter
//!
//! Each MODE is a set of those filter frequencies and amounts (STANDARD: dreadnought-like, resonance at 105 Hz; JUMBO: a bigger
//! body, 85 Hz, scooped mids; ENHANCED: more air and a brighter top; PIEZO: thin lows, a quacky 1.7 kHz peak, harder compression).
//! BODY and TOP scale the resonance peaks from nothing (0) to twice the mode's own amount (10); at 5 you get the mode as designed.
//! There is no delay (all filters are minimum-phase).
//! The compressor's make-up gain is automatic: a guitar peaking at COMP_REF_DB (-6 dBFS) comes out at the level it went in, a full-scale
//! one about 4.5 dB down, soft playing is lifted (+3 dB at -12 dBFS, ~+10 dB at -24 dBFS). `makeup_db` per mode is only a small EQ
//! loudness trim, calibrated so the four modes are equally loud on a real recording of a hard-played clean guitar.
//!
//! Second engine: when the neural models of the real pedal (`nam.rs`, one per mode) are found and the Ac3Neural switch is on, they play instead of the EQ voicing
//! above (BODY and TOP then cut or boost around the capture, which was made with them at 12 o'clock). The voicing's numbers (`Tuning::fitted`) were fitted to those
//! captures by examples/ac3fit.rs; `Tuning::legacy` is the voicing as I first wrote it by guesswork. Changing the engine dips the output for ~5 ms and switches
//! while silent, as changing MODE does between a model and a voicing.
//!
//! REVERB and LEVEL are two separate knobs here. The reverb is the board's own FDN reverb, set to about 1.3 s, run privately.
use crate::fxutil::{one_pole, Biquad};
use crate::nam::{Bank, NamModel};
use crate::params::{Params, P};
use crate::reverb::Reverb;
use std::sync::Arc;

pub mod tuning {
    pub const LEVEL_BASE: f64 = 1.0;
    pub const COMP_THRESH_DB: f64 = -24.0;
    /// The compressor's make-up gain is automatic: a signal peaking at this level (a hard-played guitar, dBFS) comes out at the same
    /// level it went in, whatever the mode's ratio; softer playing is lifted towards it. (Before this the make-up was a fixed few dB,
    /// so a hot guitar came out 8-10 dB quieter than it went in.)
    pub const COMP_REF_DB: f64 = -6.0;
    /// Gain into and out of a neural model of the real pedal (see nam.rs), set by comparing with a real recording (TECHNICAL.md).
    pub const NAM_IN_DB: f64 = 0.0;
    pub const COMP_RELEASE_S: f64 = 0.12;
    pub const REVERB_DECAY_KNOB: f64 = 0.45;        // ~1.3 s (see reverb::decay_s)
    pub const REVERB_MAX_MIX: f64 = 0.7;
}
use tuning as T;

pub const MODES: [&str; 4] = ["STANDARD", "JUMBO", "ENHANCED", "PIEZO"];
pub const MODE_STANDARD: usize = 0;
pub const MODE_JUMBO: usize = 1;
pub const MODE_ENHANCED: usize = 2;
pub const MODE_PIEZO: usize = 3;
pub fn mode_of(v: f64) -> usize { ((v * 3.0).round().max(0.0) as usize).min(3) }
pub fn mode_value(mode: usize) -> f64 { mode.min(3) as f64 / 3.0 }

/// One simulation mode: peak/shelf frequencies and amounts. `*_db` of BODY and TOP are the amounts at knob 5; the knob
/// scales them by 0..2.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub hp_hz: f64,
    pub box_hz: f64, pub box_db: f64,
    pub scoop_hz: f64, pub scoop_db: f64, pub scoop_q: f64,
    pub body_hz: f64, pub body_q: f64, pub body_db: f64,
    pub top_hz: f64, pub top_q: f64, pub top_db: f64,
    pub air_hz: f64, pub air_db: f64,
    pub lp_hz: f64,
    pub comp: f64,          // 0..1: how hard it compresses (ratio 1 + 3 * comp above the threshold)
    pub nam_db: f64,        // output trim after the neural model (the equivalent of makeup_db for that path)
    pub att_ms: f64,        // compressor attack: a slower one lets the pick attack through (ENHANCE: "une attaque plus franche")
    pub makeup_db: f64,     // EQ loudness trim on top of the compressor's automatic make-up, so every mode is equally loud at LEVEL 5
    /// Harmonic exciter (the real pedal makes treble that is not in its input): tanh(exc_drive * x) / exc_drive, high-passed at exc_hz, added at exc_db. Off below -150 dB.
    pub exc_hz: f64, pub exc_drive: f64, pub exc_db: f64,
}
pub const VOICES: [Voice; 4] = [
    Voice { hp_hz: 70.0,  box_hz: 220.0, box_db: -2.0, scoop_hz: 500.0, scoop_db: -3.0, scoop_q: 0.9, body_hz: 105.0, body_q: 1.4, body_db: 6.0,
            top_hz: 2800.0, top_q: 1.0, top_db: 4.0, air_hz: 7000.0, air_db: 4.0, lp_hz: 12000.0, comp: 0.5, att_ms: 4.0, nam_db: 7.1, makeup_db: -0.8, exc_hz: 4000.0, exc_drive: 4.0, exc_db: -200.0 },
    Voice { hp_hz: 55.0,  box_hz: 200.0, box_db: -3.0, scoop_hz: 400.0, scoop_db: -4.0, scoop_q: 0.8, body_hz: 85.0, body_q: 1.2, body_db: 8.0,
            top_hz: 2600.0, top_q: 1.0, top_db: 4.0, air_hz: 7000.0, air_db: 4.0, lp_hz: 12000.0, comp: 0.5, att_ms: 4.0, nam_db: 9.9, makeup_db: -0.6, exc_hz: 4000.0, exc_drive: 4.0, exc_db: -200.0 },
    Voice { hp_hz: 70.0,  box_hz: 250.0, box_db: -2.0, scoop_hz: 600.0, scoop_db: -2.0, scoop_q: 0.9, body_hz: 110.0, body_q: 1.4, body_db: 4.0,
            top_hz: 3500.0, top_q: 0.9, top_db: 6.0, air_hz: 7500.0, air_db: 7.0, lp_hz: 15000.0, comp: 0.6, att_ms: 14.0, nam_db: 7.7, makeup_db: -1.7, exc_hz: 4000.0, exc_drive: 4.0, exc_db: -200.0 },
    Voice { hp_hz: 110.0, box_hz: 300.0, box_db: -2.0, scoop_hz: 900.0, scoop_db: -2.0, scoop_q: 1.0, body_hz: 140.0, body_q: 1.5, body_db: 2.0,
            top_hz: 1700.0, top_q: 1.6, top_db: 6.0, air_hz: 5500.0, air_db: 3.0, lp_hz: 9000.0, comp: 0.7, att_ms: 4.0, nam_db: 9.7, makeup_db: -0.3, exc_hz: 4000.0, exc_drive: 4.0, exc_db: -200.0 },
];

/// The voicings fitted to the four captures by examples/ac3fit.rs (band-level error 4.5 to 5.9 dB on the audio it was fitted on, 4.1 to 5.0 dB on other audio; TECHNICAL.md has the
/// measurements). They are what matched best, not a reading of the real pedal; the exciter stayed negligible (-40 dB in STANDARD, off in the others). `nam_db` is the same as in `VOICES` (it only trims the models).
pub const FITTED_VOICES: [Voice; 4] = [
    Voice { hp_hz: 36.49, box_hz: 136.1, box_db: -7.01, scoop_hz: 2330.0, scoop_db: -11.89, scoop_q: 0.562, body_hz: 190.9, body_q: 0.912, body_db: 10.58,
            top_hz: 955.8, top_q: 1.471, top_db: 6.45, air_hz: 5263.9, air_db: 18.00, lp_hz: 21633.4, comp: 0.0017, att_ms: 4.524, nam_db: 7.1, makeup_db: -0.180, exc_hz: 4658.9, exc_drive: 9.187, exc_db: -39.548909 },
    Voice { hp_hz: 30.13, box_hz: 321.2, box_db: -11.99, scoop_hz: 2385.9, scoop_db: -10.31, scoop_q: 0.539, body_hz: 225.2, body_q: 1.088, body_db: 12.36,
            top_hz: 1946.8, top_q: 2.124, top_db: 7.08, air_hz: 4814.8, air_db: 18.00, lp_hz: 21772.5, comp: 0.0017, att_ms: 1.172, nam_db: 9.9, makeup_db: 0.859, exc_hz: 5323.3, exc_drive: 0.503, exc_db: -200.0 },
    Voice { hp_hz: 81.40, box_hz: 115.9, box_db: -7.92, scoop_hz: 2498.1, scoop_db: -11.95, scoop_q: 1.151, body_hz: 169.9, body_q: 0.557, body_db: 6.65,
            top_hz: 7996.9, top_q: 0.591, top_db: 13.79, air_hz: 7045.8, air_db: 18.00, lp_hz: 21833.8, comp: 0.0011, att_ms: 1.140, nam_db: 7.7, makeup_db: 1.542, exc_hz: 8089.0, exc_drive: 5.187, exc_db: -200.0 },
    Voice { hp_hz: 35.82, box_hz: 160.0, box_db: -11.43, scoop_hz: 2481.9, scoop_db: -11.96, scoop_q: 0.402, body_hz: 89.4, body_q: 0.659, body_db: 8.19,
            top_hz: 1892.8, top_q: 1.568, top_db: 5.59, air_hz: 6082.9, air_db: 17.99, lp_hz: 21766.8, comp: 0.0000, att_ms: 0.504, nam_db: 9.7, makeup_db: 5.625, exc_hz: 10573.1, exc_drive: 1.062, exc_db: -200.0 },
];

/// The four voicings. `legacy()` = `VOICES` (the first version, by guesswork); `fitted()` (the default) has the numbers fitted to the captures of the real pedal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning { pub voices: [Voice; 4] }
impl Tuning {
    pub const fn legacy() -> Tuning { Tuning { voices: VOICES } }
    pub const fn fitted() -> Tuning { Tuning { voices: FITTED_VOICES } }
}
impl Default for Tuning { fn default() -> Self { Tuning::fitted() } }

pub fn body_gain_db(mode: usize, knob: f64) -> f64 { Tuning::fitted().voices[mode.min(3)].body_db * 2.0 * knob }
pub fn top_gain_db(mode: usize, knob: f64) -> f64 { Tuning::fitted().voices[mode.min(3)].top_db * 2.0 * knob }

#[inline]
fn soft_limit(x: f64) -> f64 {
    let a = x.abs();
    if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()) }
}

pub struct Ac3 {
    voices: [Voice; 4],
    eng_neural: bool,         // the engine being processed: a neural model (true) or the EQ voicing; changes only while faded out
    params: Arc<Params>,
    fs: f64,
    mode: usize,              // mode being processed (changes only while faded out)
    fade: f64,
    cur: [f64; 4],            // smoothed body, top, reverb, level
    hp: Biquad, exc: Biquad, boxf: Biquad, scoop: Biquad, body: Biquad, top: Biquad, air: Biquad,
    lp1: f64, lp2: f64, c_lp: f64,
    env: f64, c_att: f64, c_rel: f64, comp_gain: f64,
    reverb: Reverb,
    rv_params: Arc<Params>,   // the reverb's private knobs
    mix: f64,
    bank: Option<Arc<Bank>>,                // the neural models (pristine, prewarmed), if any were found
    nam: [Option<NamModel>; 4],             // working copies, one per mode
    dc_x: f64, dc_y: f64,                   // DC blocker after a model
    cand: usize, warm: usize, xfade: f64,   // a model mode change: the candidate warms up on the live signal, then crossfades in
}

const FADE_STEP: f64 = 1.0 / 240.0;   // ~5 ms
const MODEL_XFADE_STEP: f64 = 1.0 / 480.0;   // 10 ms crossfade between two models
const MODEL_WARM_EXTRA: usize = 256;   // a candidate model runs this much longer than its receptive field before it is faded in

impl Ac3 {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self { Self::with_bank(sample_rate, params, crate::nam::global_bank()) }

    /// `bank` = the neural models of the real pedal (None = the EQ voicing). Models are made for 48 kHz and ignored at other rates.
    pub fn with_bank(sample_rate: f64, params: Arc<Params>, bank: Option<Arc<Bank>>) -> Self { Self::with_tuning(sample_rate, params, bank, Tuning::fitted()) }

    /// Same with explicit voicings (the fitting tool and the tests of the original numbers use it).
    pub fn with_tuning(sample_rate: f64, params: Arc<Params>, bank: Option<Arc<Bank>>, tuning: Tuning) -> Self {
        let bank = bank.filter(|_| (sample_rate - 48000.0).abs() < 1.0);
        let nam: [Option<NamModel>; 4] = std::array::from_fn(|i| bank.as_ref().and_then(|b| b.get(i)).cloned());
        let rv_params = Arc::new(Params::new());
        rv_params.set(P::RvBypass, 0.0);
        rv_params.set(P::RvDecay, T::REVERB_DECAY_KNOB);
        rv_params.set(P::RvPre, 0.1);
        rv_params.set(P::RvTone, 0.55);
        rv_params.set(P::RvMix, 0.0);
        let mode = mode_of(params.get(P::Ac3Mode));
        let mut a = Ac3 {
            voices: tuning.voices, eng_neural: false,
            params, fs: sample_rate, mode, fade: 1.0, cur: [0.0; 4],
            hp: Biquad::identity(), exc: Biquad::identity(), boxf: Biquad::identity(), scoop: Biquad::identity(), body: Biquad::identity(), top: Biquad::identity(), air: Biquad::identity(),
            lp1: 0.0, lp2: 0.0, c_lp: 0.5,
            env: 0.0, c_att: 1.0, c_rel: 1.0 - (-1.0 / (T::COMP_RELEASE_S * sample_rate)).exp(), comp_gain: 1.0,
            reverb: Reverb::new(sample_rate, rv_params.clone()), rv_params, mix: 0.0,
            bank, nam, dc_x: 0.0, dc_y: 0.0, cand: mode, warm: 0, xfade: 0.0,
        };
        a.snap_parameters();
        a
    }

    fn targets(&self) -> [f64; 4] { [P::Ac3Body, P::Ac3Top, P::Ac3Reverb, P::Ac3Level].map(|p| self.params.get(p)) }

    fn update(&mut self, snap: bool) {
        let t = self.targets();
        for i in 0..4 { self.cur[i] = if snap { t[i] } else { self.cur[i] + (t[i] - self.cur[i]) * 0.25 }; }
        let (v, fs) = (&self.voices[self.mode], self.fs);
        let [body, top, ..] = self.cur;
        self.hp.high_pass(fs, v.hp_hz, 0.7);
        self.exc.high_pass(fs, v.exc_hz, 0.7071);
        self.boxf.peaking(fs, v.box_hz, v.box_db, 1.0);
        self.scoop.peaking(fs, v.scoop_hz, v.scoop_db, v.scoop_q);
        if self.eng_neural {
            // the capture was made with BODY and TOP at 12 o'clock: they are neutral there and cut or boost around it
            self.body.peaking(fs, v.body_hz, v.body_db * (2.0 * body - 1.0), v.body_q);
            self.top.peaking(fs, v.top_hz, v.top_db * (2.0 * top - 1.0), v.top_q);
        } else {
            self.body.peaking(fs, v.body_hz, v.body_db * 2.0 * body, v.body_q);
            self.top.peaking(fs, v.top_hz, v.top_db * 2.0 * top, v.top_q);
        }
        self.air.high_shelf(fs, v.air_hz, v.air_db);
        self.c_lp = one_pole(v.lp_hz, fs);
        self.c_att = 1.0 - (-1.0 / (v.att_ms * 1e-3 * fs)).exp();
        self.rv_params.set(P::RvMix, self.cur[2] * T::REVERB_MAX_MIX);
    }

    /// Put the model of the current mode back to its prewarmed, silent state (no allocation, a memcpy of a few hundred KB).
    fn restore_model(&mut self) {
        if let (Some(b), Some(m)) = (&self.bank, self.nam[self.mode].as_mut()) { if let Some(p) = b.get(self.mode) { m.restore_from(p); } }
        self.dc_x = 0.0; self.dc_y = 0.0;
        self.cand = self.mode; self.warm = 0; self.xfade = 0.0;
    }

    /// True when the current mode runs a neural model of the real pedal (False: EQ voicing).
    pub fn uses_model(&self) -> bool { self.eng_neural }

    /// The engine the switch and the files ask for in `mode`: a neural model (true) or the EQ voicing.
    fn neural_wanted(&self, mode: usize) -> bool { self.params.get(P::Ac3Neural) >= 0.5 && self.nam[mode].is_some() }

    pub fn snap_parameters(&mut self) {
        self.mode = mode_of(self.params.get(P::Ac3Mode));
        self.eng_neural = self.neural_wanted(self.mode);
        self.fade = 1.0;
        self.restore_model();
        self.update(true);
        self.reverb.snap_parameters();
        self.mix = if self.params.get(P::Ac3Bypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        self.update(false);
        let mix_target = if self.params.get(P::Ac3Bypass) >= 0.5 { 0.0 } else { 1.0 };
        let wanted = mode_of(self.params.get(P::Ac3Mode));
        let want_neural = self.neural_wanted(wanted);
        let (ratio_k, thr) = (3.0 * self.voices[self.mode].comp, 10f64.powf(T::COMP_THRESH_DB / 20.0));
        let lv = 2.0 * self.cur[3];
        // automatic make-up: gain 1 for a signal peaking at COMP_REF_DB, so loud playing keeps its level and soft playing is lifted
        let comp_makeup = 10f64.powf((T::COMP_REF_DB - T::COMP_THRESH_DB) * (ratio_k / (1.0 + ratio_k)) / 20.0);
        let level_g = T::LEVEL_BASE * lv * lv * comp_makeup * 10f64.powf(self.voices[self.mode].makeup_db / 20.0);
        let (exc_on, exc_g) = (self.voices[self.mode].exc_db > -150.0, 10f64.powf(self.voices[self.mode].exc_db / 20.0));
        let nam_in = 10f64.powf(T::NAM_IN_DB / 20.0) as f32;
        let mut nam_g = T::LEVEL_BASE * lv * lv * 10f64.powf(self.voices[self.mode].nam_db / 20.0);
        // a mode change between two models: the new one is run on the live signal until its memory is full (it needs ~130 ms), then
        // crossfaded in. A cold start on a signal already in progress would be a burst of garbage.
        let mut nam_switch = self.mode != wanted && self.eng_neural && want_neural;
        if nam_switch {
            if self.cand != wanted {
                self.cand = wanted; self.warm = 0; self.xfade = 0.0;
                if let (Some(b), Some(m)) = (&self.bank, self.nam[wanted].as_mut()) { if let Some(pr) = b.get(wanted) { m.restore_from(pr); } }
            }
        } else if self.cand != self.mode { self.cand = self.mode; self.warm = 0; self.xfade = 0.0; }
        let nam_g_new = T::LEVEL_BASE * lv * lv * 10f64.powf(self.voices[self.cand].nam_db / 20.0);
        // wet path in place into a scratch copy so the bypass crossfade can use the dry signal
        let mut wet_buf = [0.0f32; 512];
        for chunk in buf.chunks_mut(512) {
            let n = chunk.len();
            for (w, s) in wet_buf[..n].iter_mut().zip(chunk.iter()) {
                // changing MODE dips the output for ~5 ms, switches while silent, and comes back (no click)
                if (self.mode != wanted || self.eng_neural != want_neural) && !nam_switch {
                    self.fade -= FADE_STEP;
                    if self.fade <= 0.0 {
                        self.fade = 0.0; self.mode = wanted; self.eng_neural = want_neural;
                        self.restore_model(); self.update(false);
                    }
                } else if self.fade < 1.0 {
                    self.fade = (self.fade + FADE_STEP).min(1.0);
                }
                if self.eng_neural {
                    let m = self.nam[self.mode].as_mut().unwrap();
                    // the real pedal, as a neural model: it already has the body, the attack and the dynamics
                    let xin = *s * nam_in;
                    let mut y = m.tick(xin) as f64 * nam_g;
                    if nam_switch {
                        let c = self.cand;
                        let yn = self.nam[c].as_mut().map_or(0.0, |n| n.tick(xin) as f64) * nam_g_new;
                        if self.warm < self.nam[c].as_ref().map_or(0, |n| n.receptive_field) + MODEL_WARM_EXTRA { self.warm += 1; } else { self.xfade += MODEL_XFADE_STEP; }
                        y += (yn - y) * self.xfade.min(1.0);
                        if self.xfade >= 1.0 {
                            self.mode = c; self.xfade = 0.0; self.warm = 0; nam_switch = false;
                            nam_g = nam_g_new; self.update(false);
                        }
                    }
                    let dc = y - self.dc_x + 0.9996 * self.dc_y; self.dc_x = y; self.dc_y = dc; y = dc;
                    y = self.body.process(y);
                    y = self.top.process(y);
                    *w = (y * self.fade) as f32;
                    continue;
                }
                let x = self.hp.process(*s as f64);
                // gentle compressor (feed-forward, peak detector)
                let a = x.abs();
                self.env += (if a > self.env { self.c_att } else { self.c_rel }) * (a - self.env);
                let g = if self.env > thr { (self.env / thr).powf(-ratio_k / (1.0 + ratio_k)) } else { 1.0 };
                self.comp_gain += (g - self.comp_gain) * 0.05;
                let xc = x * self.comp_gain;
                let mut y = xc;
                y = self.boxf.process(y);
                y = self.scoop.process(y);
                y = self.body.process(y);
                y = self.top.process(y);
                y = self.air.process(y);
                if exc_on { let d = self.voices[self.mode].exc_drive; y += self.exc.process((d * xc).tanh() / d) * exc_g; }
                self.lp1 += self.c_lp * (y - self.lp1);
                self.lp2 += self.c_lp * (self.lp1 - self.lp2);
                *w = (self.lp2 * level_g * self.fade) as f32;
            }
            self.reverb.process_in_place(&mut wet_buf[..n]);
            for (s, w) in chunk.iter_mut().zip(&wet_buf[..n]) {
                let dry = *s as f64;
                self.mix += (mix_target - self.mix) * 0.002;
                *s = (dry + (soft_limit(*w as f64) - dry) * self.mix) as f32;
            }
        }
        for v in [&mut self.lp1, &mut self.lp2, &mut self.env] { if v.abs() < 1e-30 { *v = 0.0 } }
        self.hp.flush(); self.exc.flush(); self.boxf.flush(); self.scoop.flush(); self.body.flush(); self.top.flush(); self.air.flush();
    }
}
