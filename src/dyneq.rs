//! Dynamic EQ: three peaking bands whose gain depends on how loud the signal is *in that band*. Each band has a detector (a band-pass at the
//! band's own frequency: two band-passes in series, so its skirts fall at 24 dB per octave and a loud low note does not trigger a high band)
//! feeding a fast peak follower, so THRESHOLD always means the peak level of the band; when that
//! level is above THRESHOLD the band's GAIN (a cut if negative, a boost if positive) is brought in, reaching the full GAIN 6 dB above the
//! threshold (a 6 dB soft knee). Below the threshold the band is flat. So a cut at 5 kHz leaves the highs of a normal note alone and only pulls
//! down a squeak, or a hard pick attack, while it lasts. ATTACK and RELEASE are the time constants with which the *amount of gain* (0..1)
//! follows that, so they set how quickly the EQ comes in and lets go without changing what THRESHOLD means. This is my own design (there is no Boss pedal behind it), a feed-forward one: every detector
//! listens to the input of the pedal, never to its own output, so it cannot oscillate.
//!
//!   in -> [band 1] -> [band 2] -> [band 3] -> crossfade with dry (bypass)         each band: peaking filter (Q 1.4), gain = GAIN x amount
//!   in -> band-pass -> band-pass -> |x| -> peak follower (instant attack, lets go over ~8 periods of the band) -> level in dB -> amount = clamp((level - threshold) / 6 dB, 0, 1)
//!   -> smoothed with ATTACK (amount rising) and RELEASE (amount falling)
//!
//! Filters are re-tuned every 16 samples (many small coefficient steps make much smaller ticks than a few big ones).
use crate::fxutil::Biquad;
use crate::params::{Params, P};
use std::sync::Arc;

pub const BANDS: usize = 3;
/// Range of each band's FREQ knob (Hz, logarithmic): the bands overlap, so any of them can cover the 2-8 kHz squeak region or the 100-300 Hz body.
pub const FREQ_RANGE: [(f64, f64); BANDS] = [(60.0, 600.0), (300.0, 3000.0), (1500.0, 12000.0)];
pub const FREQ: [P; BANDS] = [P::Dq1Freq, P::Dq2Freq, P::Dq3Freq];
pub const THRESH: [P; BANDS] = [P::Dq1Thresh, P::Dq2Thresh, P::Dq3Thresh];
pub const GAIN: [P; BANDS] = [P::Dq1Gain, P::Dq2Gain, P::Dq3Gain];
/// Width of the bands and their detectors (about one octave).
pub const Q: f64 = 1.4;
/// The gain is fully in 6 dB above the threshold.
pub const KNEE_DB: f64 = 6.0;
/// GAIN knob range: +- this many dB.
pub const RANGE_DB: f64 = 15.0;
const SLICE: usize = 16;
/// Smoothing of a knob per slice: 75 % of the way in 128 samples.
const SMOOTH: f64 = 0.0353;

pub fn freq_hz(band: usize, v: f64) -> f64 { let (lo, hi) = FREQ_RANGE[band]; lo * (hi / lo).powf(v.clamp(0.0, 1.0)) }
/// The knob value that gives `hz` (inverse of `freq_hz`).
pub fn freq_value(band: usize, hz: f64) -> f64 { let (lo, hi) = FREQ_RANGE[band]; ((hz / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0) }
/// THRESHOLD knob -> dB of band level (peak, dB relative to full scale), -60 .. 0.
pub fn thresh_db(v: f64) -> f64 { -60.0 + 60.0 * v.clamp(0.0, 1.0) }
pub fn thresh_value(db: f64) -> f64 { ((db + 60.0) / 60.0).clamp(0.0, 1.0) }
/// GAIN knob -> dB, centre = 0.
pub fn gain_db(v: f64) -> f64 { (v - 0.5) * 2.0 * RANGE_DB }
pub fn gain_value(db: f64) -> f64 { (0.5 + db / (2.0 * RANGE_DB)).clamp(0.0, 1.0) }
/// ATTACK knob -> ms, 0.5 .. 30 (logarithmic).
pub fn attack_ms(v: f64) -> f64 { 0.5 * 60f64.powf(v.clamp(0.0, 1.0)) }
pub fn attack_value(ms: f64) -> f64 { ((ms / 0.5).ln() / 60f64.ln()).clamp(0.0, 1.0) }
/// RELEASE knob -> ms, 20 .. 500 (logarithmic).
pub fn release_ms(v: f64) -> f64 { 20.0 * 25f64.powf(v.clamp(0.0, 1.0)) }
pub fn release_value(ms: f64) -> f64 { ((ms / 20.0).ln() / 25f64.ln()).clamp(0.0, 1.0) }
/// How much of the band's GAIN is applied (0..1) for a band level `level_db` and a threshold `thresh_db`.
pub fn amount(level_db: f64, thresh_db: f64) -> f64 { ((level_db - thresh_db) / KNEE_DB).clamp(0.0, 1.0) }

/// Combined response in dB of three peaking bands (centres `freqs` Hz, gains `gains` dB) at each of `at` (Hz). For the screen.
pub fn curve_db(freqs: [f64; BANDS], gains: [f64; BANDS], fs: f64, at: &[f64]) -> Vec<f64> {
    let mut b = [Biquad::identity(); BANDS];
    for i in 0..BANDS { b[i].peaking(fs, freqs[i], gains[i], Q); }
    at.iter().map(|f| 20.0 * b.iter().map(|x| x.gain_at(fs, *f)).product::<f64>().max(1e-9).log10()).collect()
}

#[derive(Clone, Copy)]
struct Band {
    det: Biquad, det2: Biquad, peak: Biquad,
    env: f64,            // peak envelope of the detector output (linear)
    c_rel: f64,          // the follower's release coefficient (about 8 periods of the band's centre frequency)
    env_pk: f64,         // the highest follower value since the last slice: what the threshold is compared with (no ripple)
    amt: f64,            // the amount of gain (0..1) after the ATTACK / RELEASE smoothing
    cur: [f64; 3],       // smoothed knobs: freq, threshold, gain
    designed: f64,       // the frequency (knob value) the detector was last designed for
    applied: f64,        // gain in dB in use right now
}

pub struct DynEq {
    params: Arc<Params>,
    fs: f64,
    bands: [Band; BANDS],
    cur_time: [f64; 2],  // smoothed attack, release knobs
    s_att: f64, s_rel: f64,   // per-slice smoothing coefficients of the amount (from ATTACK and RELEASE)
    mix: f64,
}

impl DynEq {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let band = Band { det: Biquad::identity(), det2: Biquad::identity(), peak: Biquad::identity(), env: 0.0, c_rel: 0.01, env_pk: 0.0, amt: 0.0, cur: [0.5; 3], designed: -1.0, applied: 0.0 };
        let mut d = DynEq { params, fs: sample_rate, bands: [band; BANDS], cur_time: [0.5; 2], s_att: 0.0, s_rel: 0.0, mix: 0.0 };
        d.snap_parameters();
        d
    }

    fn update(&mut self, snap: bool) {
        let p = &self.params;
        let t = [p.get(P::DqAttack), p.get(P::DqRelease)];
        for i in 0..2 { self.cur_time[i] = if snap { t[i] } else { self.cur_time[i] + (t[i] - self.cur_time[i]) * SMOOTH }; }
        self.s_att = 1.0 - (-(SLICE as f64) / (attack_ms(self.cur_time[0]) * 1e-3 * self.fs)).exp();
        self.s_rel = 1.0 - (-(SLICE as f64) / (release_ms(self.cur_time[1]) * 1e-3 * self.fs)).exp();
        for (i, b) in self.bands.iter_mut().enumerate() {
            let tg = [p.get(FREQ[i]), p.get(THRESH[i]), p.get(GAIN[i])];
            for k in 0..3 {
                let c = if snap { tg[k] } else { b.cur[k] + (tg[k] - b.cur[k]) * SMOOTH };
                b.cur[k] = if (c - tg[k]).abs() < 1e-4 { tg[k] } else { c };   // settle exactly on the target
            }
            let hz = freq_hz(i, b.cur[0]);
            if (b.cur[0] - b.designed).abs() > 1e-6 {
                b.det.band_pass(self.fs, hz, Q); b.det2.band_pass(self.fs, hz, Q); b.designed = b.cur[0];
                b.c_rel = 1.0 - (-hz / (8.0 * self.fs)).exp();       // the follower lets go over about 8 periods of the band
            }
            let level_db = 20.0 * (b.env_pk + 1e-9).log10();
            b.env_pk = b.env;
            let want = amount(level_db, thresh_db(b.cur[1]));
            b.amt += (if want > b.amt { self.s_att } else { self.s_rel }) * (want - b.amt);
            if (b.amt - want).abs() < 1e-5 { b.amt = want; }
            b.applied = gain_db(b.cur[2]) * b.amt;
            b.peak.peaking(self.fs, hz, b.applied, Q);
        }
    }

    pub fn snap_parameters(&mut self) {
        self.update(true);
        self.mix = if self.params.get(P::DqBypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    /// Gain in dB each band has right now (negative = cutting).
    pub fn applied_db(&self) -> [f64; BANDS] { std::array::from_fn(|i| self.bands[i].applied) }
    /// Level in dB (peak, re full scale) each detector sees right now.
    pub fn level_db(&self) -> [f64; BANDS] { std::array::from_fn(|i| 20.0 * (self.bands[i].env_pk.max(self.bands[i].env) + 1e-9).log10()) }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        let mix_target = if self.params.get(P::DqBypass) >= 0.5 { 0.0 } else { 1.0 };
        let (mut worst_gain, mut worst_level) = ([0.0f64; BANDS], [-200.0f64; BANDS]);
        for slice in buf.chunks_mut(SLICE) {
            self.update(false);
            for i in 0..BANDS {
                worst_gain[i] = worst_gain[i].max(self.bands[i].applied.abs());
                worst_level[i] = worst_level[i].max(20.0 * (self.bands[i].env_pk + 1e-9).log10());
            }
            for s in slice.iter_mut() {
                let dry = *s as f64;
                let mut y = dry;
                for b in self.bands.iter_mut() {
                    let a = b.det2.process(b.det.process(dry)).abs();
                    b.env = if a > b.env { a } else { b.env + b.c_rel * (a - b.env) };
                    if b.env > b.env_pk { b.env_pk = b.env; }
                    y = b.peak.process(y);
                }
                self.mix += (mix_target - self.mix) * 0.002;
                if (self.mix - mix_target).abs() < 1e-6 { self.mix = mix_target; }
                *s = (dry + (y - dry) * self.mix) as f32;
            }
        }
        for b in self.bands.iter_mut() {
            b.det.flush(); b.det2.flush(); b.peak.flush();
            if b.env < 1e-30 { b.env = 0.0; }
            if b.env_pk < 1e-30 { b.env_pk = 0.0; }
        }
        // for the screen: the biggest gain change and the loudest level of this block (the UI takes them and lets them fall)
        for i in 0..BANDS {
            Params::raise(&self.params.dq_gain[i], worst_gain[i]);
            Params::raise(&self.params.dq_level[i], (worst_level[i] + LEVEL_OFFSET).max(0.0));
        }
    }
}

/// The level published to the screen is `dB + LEVEL_OFFSET` so that it is never negative (`Params::raise` / `take` keep the largest).
pub const LEVEL_OFFSET: f64 = 100.0;
