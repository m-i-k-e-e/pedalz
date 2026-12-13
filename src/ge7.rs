//! GE-7 style graphic equalizer. The real Boss GE-7 is a 7-band graphic EQ: one slider per octave at 100, 200, 400, 800 Hz and
//! 1.6, 3.2, 6.4 kHz, each +-15 dB, plus a LEVEL slider (+-15 dB) for the whole pedal. Boss does not publish the filter shapes;
//! this is my own version of that description: seven peaking filters in series, each about one octave wide (Q 1.4).
//! With every slider at 0 dB the filters are flat (gain 1.000 at every frequency), and with the pedal off the signal is bit-exact.
//!
//!   in -> 100 Hz -> 200 Hz -> 400 Hz -> 800 Hz -> 1.6 kHz -> 3.2 kHz -> 6.4 kHz -> LEVEL -> crossfade with dry (bypass)
use crate::fxutil::Biquad;
use crate::params::{Params, P};
use std::sync::Arc;

/// Centre frequencies of the seven sliders (Hz), in the order of `BANDS`.
pub const FREQS: [f64; 7] = [100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0, 6400.0];
/// The seven slider parameters, lowest band first.
pub const BANDS: [P; 7] = [P::Ge100, P::Ge200, P::Ge400, P::Ge800, P::Ge1600, P::Ge3200, P::Ge6400];
/// Range of every slider (and of LEVEL): +- this many dB.
pub const RANGE_DB: f64 = 15.0;
/// Width of each band: about one octave.
pub const Q: f64 = 1.4;
/// The filters are re-tuned every this many samples while a slider moves: many small coefficient steps make much smaller ticks than a few big ones.
const SLICE: usize = 32;
/// Smoothing of a slider per slice: reaches 75 % of the way in 128 samples (the same speed as one step of 0.25 per 128-sample block).
const SMOOTH: f64 = 0.0694;

/// A slider value 0..1 -> dB (0.5 = flat). Also used for LEVEL.
pub fn gain_db(v: f64) -> f64 { (v - 0.5) * 2.0 * RANGE_DB }
/// Label of a band for the screen ("100", "1.6k").
pub fn band_label(i: usize) -> String {
    let f = FREQS[i];
    if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f:.0}") }
}

/// The combined response of the seven bands, in dB, at each frequency of `freqs` (Hz), for slider values `v` (0..1, 0.5 = flat).
/// LEVEL is not included. Used to draw the curve on the screen.
pub fn curve_db(v: &[f64; 7], fs: f64, freqs: &[f64]) -> Vec<f64> {
    let mut bands = [Biquad::identity(); 7];
    for i in 0..7 { bands[i].peaking(fs, FREQS[i], gain_db(v[i]), Q); }
    freqs.iter().map(|f| 20.0 * bands.iter().map(|b| b.gain_at(fs, *f)).product::<f64>().max(1e-9).log10()).collect()
}

pub struct Ge7 {
    params: Arc<Params>,
    fs: f64,
    bands: [Biquad; 7],
    cur: [f64; 8],        // smoothed sliders (7 bands, then LEVEL)
    level_g: f64,
    level_from: f64,      // LEVEL gain at the start of the block: it ramps to `level_g` over the block (no step at block edges)
    mix: f64,
}

impl Ge7 {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let mut g = Ge7 { params, fs: sample_rate, bands: [Biquad::identity(); 7], cur: [0.5; 8], level_g: 1.0, level_from: 1.0, mix: 0.0 };
        g.snap_parameters();
        g
    }

    fn targets(&self) -> [f64; 8] {
        let p = &self.params;
        [p.get(BANDS[0]), p.get(BANDS[1]), p.get(BANDS[2]), p.get(BANDS[3]), p.get(BANDS[4]), p.get(BANDS[5]), p.get(BANDS[6]), p.get(P::GeLevel)]
    }

    fn update(&mut self, snap: bool) {
        let t = self.targets();
        for i in 0..8 {
            let c = if snap { t[i] } else { self.cur[i] + (t[i] - self.cur[i]) * SMOOTH };
            // settle exactly on the target (the 0.25 step never quite arrives), so a flat EQ is exactly flat
            self.cur[i] = if (c - t[i]).abs() < 1e-4 { t[i] } else { c };
        }
        for i in 0..7 { self.bands[i].peaking(self.fs, FREQS[i], gain_db(self.cur[i]), Q); }
        self.level_from = if snap { 10f64.powf(gain_db(self.cur[7]) / 20.0) } else { self.level_g };
        self.level_g = 10f64.powf(gain_db(self.cur[7]) / 20.0);
    }

    pub fn snap_parameters(&mut self) {
        self.update(true);
        self.mix = if self.params.get(P::GeBypass) >= 0.5 { 0.0 } else { 1.0 };
    }

    /// Gain of the seven filters in series at `f` Hz, at the current (smoothed) settings. For tests and the screen.
    pub fn response_at(&self, f: f64) -> f64 { self.bands.iter().map(|b| b.gain_at(self.fs, f)).product::<f64>() * self.level_g }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        let mix_target = if self.params.get(P::GeBypass) >= 0.5 { 0.0 } else { 1.0 };
        for slice in buf.chunks_mut(SLICE) {
            self.update(false);
            let (g0, dg) = (self.level_from, (self.level_g - self.level_from) / slice.len() as f64);
            for (k, s) in slice.iter_mut().enumerate() {
                let dry = *s as f64;
                let mut y = dry;
                for b in self.bands.iter_mut() { y = b.process(y); }
                y *= g0 + dg * (k + 1) as f64;
                self.mix += (mix_target - self.mix) * 0.002;
                if (self.mix - mix_target).abs() < 1e-6 { self.mix = mix_target; }
                *s = (dry + (y - dry) * self.mix) as f32;
            }
        }
        for b in self.bands.iter_mut() { b.flush(); }
    }
}
