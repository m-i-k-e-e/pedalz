//! NS-2 style noise suppressor. Boss describes it as using "an advanced VCA and high-speed envelope-detecting circuits"
//! so the suppression sounds smooth instead of choppy; THRESHOLD sets the level where suppression begins, DECAY how long the
//! sound takes to fade to silence once the input drops below it, a MODE switch picks REDUCTION (the pedal switch turns the
//! suppression on and off) or MUTE (the pedal switch toggles between suppression and silence, for tuning or changing
//! guitars), and a SEND/RETURN loop lets the NS-2 listen to the guitar while it suppresses the noise of the pedals in
//! the loop. The circuit is not published, so this is my own implementation of that description:
//!
//!   detector: peak envelope (instant attack, 15 ms hold so a low note's waves don't make it flutter, then a fast 3 ms
//!             release) of the guitar (loop on) or of this pedal's own input
//!   VCA: a soft-knee downward expander (ratio 3:1, 6 dB knee, at most 60 dB of reduction), gain smoothed in dB:
//!        it opens in about 1 ms and closes along a straight line that takes DECAY seconds to go 60 dB down.
//!
//! With LOOP on the detector hears the clean guitar, which arrives a little before the processed sound (each oversampled
//! pedal in front delays it by 0.66 ms), so the gate opens ahead of the note. In the chain, put the NS-2 after the noisy
//! pedals. With LOOP off it listens to whatever reaches it.
use crate::params::{Params, P};
use std::sync::Arc;

pub mod tuning {
    pub const THRESH_DB: (f64, f64) = (-80.0, -25.0);
    pub const DECAY_S: (f64, f64) = (0.03, 1.5);
    pub const MAX_REDUCTION_DB: f64 = 60.0;
    pub const RATIO: f64 = 3.0;
    pub const KNEE_DB: f64 = 6.0;
    pub const ENV_HOLD_S: f64 = 0.015;
    pub const ENV_RELEASE_S: f64 = 0.003;
    pub const MUTE_RAMP_S: f64 = 0.01;
    pub const OPEN_TC_S: f64 = 0.0005;
}
use tuning as T;

pub fn thresh_db(v: f64) -> f64 { T::THRESH_DB.0 + (T::THRESH_DB.1 - T::THRESH_DB.0) * v }
pub fn decay_s(v: f64) -> f64 { T::DECAY_S.0 * (T::DECAY_S.1 / T::DECAY_S.0).powf(v) }
pub fn is_mute_mode(v: f64) -> bool { v >= 0.5 }
pub fn detects_guitar(v: f64) -> bool { v >= 0.5 }

/// Gain reduction in dB (>= 0) for an envelope `level_db` and threshold `thr_db`: soft-knee downward expander.
pub fn reduction_db(level_db: f64, thr_db: f64) -> f64 {
    let slope = T::RATIO - 1.0;
    let x = thr_db - level_db;               // > 0 when below the threshold
    let r = if x <= -T::KNEE_DB / 2.0 { 0.0 }
            else if x < T::KNEE_DB / 2.0 { slope * (x + T::KNEE_DB / 2.0).powi(2) / (2.0 * T::KNEE_DB) }
            else { slope * x };
    r.min(T::MAX_REDUCTION_DB)
}

pub struct Ns2 {
    params: Arc<Params>,
    fs: f64,
    env: f64,
    hold: usize, hold_samples: usize,
    mute_step: f64,
    gain_db: f64,            // <= 0
    cur: [f64; 2],           // smoothed threshold, decay
    c_open: f64, rel: f64,
    mix: f64,                // 0 = bypassed, 1 = suppressing
    mute: f64,               // 1 = audible
    pub last_reduction_db: f64,
}

impl Ns2 {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let mut n = Ns2 {
            params, fs: sample_rate, env: 0.0, hold: 0, hold_samples: (T::ENV_HOLD_S * sample_rate) as usize,
            mute_step: 1.0 / (T::MUTE_RAMP_S * sample_rate), gain_db: 0.0, cur: [0.0; 2],
            c_open: 1.0 - (-1.0 / (T::OPEN_TC_S * sample_rate)).exp(), rel: (-1.0 / (T::ENV_RELEASE_S * sample_rate)).exp(),
            mix: 0.0, mute: 1.0, last_reduction_db: 0.0,
        };
        n.snap_parameters();
        n
    }

    fn targets(&self) -> (f64, f64) {
        let engaged = self.params.get(P::NsBypass) < 0.5;
        let mute_mode = is_mute_mode(self.params.get(P::NsMode));
        // REDUCTION: the pedal switch turns the suppression on/off. MUTE: the suppression always runs, the switch mutes.
        let wet = if mute_mode || engaged { 1.0 } else { 0.0 };
        let audible = if mute_mode && engaged { 0.0 } else { 1.0 };
        (wet, audible)
    }

    pub fn snap_parameters(&mut self) {
        self.cur = [self.params.get(P::NsThresh), self.params.get(P::NsDecay)];
        let (wet, audible) = self.targets();
        self.mix = wet; self.mute = audible;
    }

    /// Real-time safe; processes `buf` in place. `guitar` is the clean guitar for this block (same length as `buf`);
    /// it is what the detector listens to when LOOP is on.
    pub fn process_in_place(&mut self, buf: &mut [f32], guitar: &[f32]) {
        let t = [self.params.get(P::NsThresh), self.params.get(P::NsDecay)];
        for i in 0..2 { self.cur[i] += (t[i] - self.cur[i]) * 0.25; }
        let thr = thresh_db(self.cur[0]);
        let close_step = T::MAX_REDUCTION_DB / (decay_s(self.cur[1]) * self.fs);      // dB per sample
        let from_guitar = detects_guitar(self.params.get(P::NsLoop)) && guitar.len() == buf.len();
        let (wet, audible) = self.targets();
        let mut worst = 0.0f64;
        for (i, s) in buf.iter_mut().enumerate() {
            let dry = *s as f64;
            let det = if from_guitar { guitar[i] as f64 } else { dry };
            let a = det.abs();
            if a >= self.env { self.env = a; self.hold = self.hold_samples; }
            else if self.hold > 0 { self.hold -= 1; }
            else { self.env *= self.rel; }
            let level_db = 20.0 * (self.env + 1e-9).log10();
            let target = -reduction_db(level_db, thr);
            if target > self.gain_db { self.gain_db += (target - self.gain_db) * self.c_open; }
            else { self.gain_db = (self.gain_db - close_step).max(target); }
            worst = worst.min(self.gain_db);
            let g = (self.gain_db * 0.115_129_254_649_702_28).exp();      // dB -> linear
            self.mix += (wet - self.mix) * 0.002;
            // straight-line ramp (10 ms): reaches exact silence, and is click-free
            self.mute = if audible > self.mute { (self.mute + self.mute_step).min(audible) } else { (self.mute - self.mute_step).max(audible) };
            *s = (dry * (1.0 + (g - 1.0) * self.mix) * self.mute) as f32;
        }
        if self.env < 1e-30 { self.env = 0.0 }
        self.last_reduction_db = -worst;
        if self.mix > 0.5 { Params::raise(&self.params.ns_reduction, -worst); }
    }
}
