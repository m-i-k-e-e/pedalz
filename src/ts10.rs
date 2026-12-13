//! TS10 style tube screamer, two engines.
//!
//! * **REAL TS10** (neural): the sound of a real Ibanez TS10 Tube Screamer Classic, played by neural models (nam.rs) captured by zocguitar on
//!   TONE3000 at three knob settings. A capture is a snapshot of one knob setting, so the pedal's own DRIVE, TONE and LEVEL knobs cannot be rebuilt
//!   from them. What is offered instead:
//!     SETTING  which capture: 0 "NOON" (drive, tone, level all at 12 o'clock), 1 "D10" (drive at 10, tone 12, level 12),
//!              2 "D9 L3" (drive at 9, tone 12, level at 3 o'clock: a low-gain boost)
//!     INPUT    gain into the model, -12..+12 dB (5 = 0 dB). A tube screamer clips harder when it is hit harder, so this acts like a drive
//!              knob on top of the capture; it is the one control that changes how much the model distorts.
//!     TONE     a tilt after the model (low shelf down / high shelf up around 650 Hz, +-6 dB; 5 = flat). Not the pedal's own tone knob.
//!     LEVEL    output volume (5 = as the capture comes; 10 = +12 dB).
//!   Unlike the AC-3's captures these models are strongly level dependent (it is an overdrive), so the input level matters: the files say
//!   0 dBFS = +17.27 dBu in and out, and the model is fed the guitar as it is.
//!   Changing SETTING starts the new model on the live signal in the background until its memory is full (~130 ms), then crossfades to it
//!   over 10 ms, exactly as the AC-3 does. The models run all the time, switched on or not, so that stomping the pedal on is instant.
//! * **BUILT-IN** (the circuit, `Circuit`): the Tube Screamer's well known schematic, with real DRIVE, TONE and LEVEL knobs. A non-inverting op-amp
//!   stage whose feedback is the 51 k + DRIVE pot network in parallel with a 51 pF capacitor and two silicon diodes (the clipping), with the 4.7 k + 47 nF
//!   ground leg that gives the stage its mid hump (gain 1 below ~720 Hz, up to 1 + (51 k + DRIVE)/4.7 k above), solved sample by sample (trapezoidal
//!   capacitor, Newton on the diode equation) at twice the sample rate. After it come a few filters that carry what the schematic stage does not
//!   (the tone stage at noon, the op-amp's bandwidth), then TONE (a treble shelf, see `Tuning`) and LEVEL. The numbers that are not component values were fitted
//!   to the three captures by `examples/ts10fit.rs` (see TECHNICAL.md). SETTING does nothing in this engine.
//!   The engine switch (`P::TsNeural`, default on) plays the captures whenever their files are found for the current SETTING; without files, or with the
//!   switch off, the built-in circuit is heard. Switching engines crossfades over ~10 ms. DRIVE, TONE and LEVEL use the same parameters as INPUT, TONE and
//!   LEVEL (a preset's middle position is the middle of both).
use crate::fxutil::Biquad;
use crate::nam::{Bank, Switcher};
use crate::params::{Params, P};
use std::sync::Arc;

pub const SETTINGS: [&str; 3] = ["NOON", "D10", "D9 L3"];
pub const SETTING_NOTES: [&str; 3] = [
    "Captured with DRIVE, TONE and LEVEL all at 12 o'clock.",
    "Captured with DRIVE at 10 o'clock, TONE and LEVEL at 12: less drive than noon.",
    "Captured with DRIVE at 9 o'clock, TONE at 12, LEVEL at 3 o'clock: low gain and a lot of level, the classic boost.",
];
pub fn setting_of(v: f64) -> usize { ((v * 2.0).round().max(0.0) as usize).min(2) }
pub fn setting_value(i: usize) -> f64 { i.min(2) as f64 / 2.0 }

/// -12..+12 dB, 5 = 0 dB.
pub fn input_db(knob: f64) -> f64 { (knob - 0.5) * 24.0 }
/// +-6 dB of tilt, 5 = flat.
pub fn tone_db(knob: f64) -> f64 { (knob - 0.5) * 12.0 }
const TONE_HZ: f64 = 650.0;
/// The captures come out about 9.6 dB under the guitar that goes in (measured on a loud guitar take, -15 dBFS rms). One make-up gain for all three,
/// so that NOON at LEVEL 5 is as loud as the bypassed guitar; the D9 L3 capture then sits ~6 dB above it, as the real pedal's LEVEL knob makes it.
const MAKEUP_DB: f64 = 9.6;

#[inline]
fn soft_limit(x: f64) -> f64 {
    let a = x.abs();
    if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()) }
}

/// Every number of the built-in circuit. `initial()` is the schematic with textbook diode values; `fitted()` (the default) has the numbers that are not
/// component values fitted to the captures (examples/ts10fit.rs).
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// Guitar level into the circuit, dB relative to "0 dBFS = +17.27 dBu" (8.03 V peak), the calibration of the captures.
    pub in_db: f64,
    /// Saturation current (nA) and ideality factor of the two clipping diodes (1N914: 2.52 nA, 1.75).
    pub is_na: f64, pub ideality: f64,
    /// DRIVE pot: 500 k * knob^taper (1 = linear).
    pub taper: f64,
    /// Ground-leg corner (4.7 k with 47 nF = 720 Hz) and the feedback capacitor (51 pF).
    pub hp_hz: f64, pub fb_pf: f64,
    /// Op-amp output swing (soft), volts.
    pub rail_v: f64,
    /// What follows the clipping stage at TONE noon: a low-pass and two peaking filters (Hz, dB, Q).
    pub post_lp_hz: f64, pub pk: [(f64, f64, f64); 2],
    /// Output gain at LEVEL 5 (dB, includes the 1/8.03 V scale back to the audio level) and the LEVEL curve: gain = (2 * knob)^level_exp.
    pub out_db: f64, pub level_exp: f64,
    /// TONE: a high shelf of +-this many dB at the ends of the knob, starting around this frequency (the lows are not touched, as on the pedal: its tone control
    /// only cuts or boosts the treble). NOT fitted (the captures are all at tone noon).
    pub tone_range_db: f64, pub tone_hz: f64,
}
impl Tuning {
    pub const fn initial() -> Tuning {
        Tuning { in_db: 0.0, is_na: 2.52, ideality: 1.75, taper: 1.0, hp_hz: 720.0, fb_pf: 51.0, rail_v: 4.0, post_lp_hz: 12000.0,
                 pk: [(700.0, 0.0, 1.0), (3000.0, 0.0, 1.0)], out_db: -18.0, level_exp: 2.0, tone_range_db: 10.0, tone_hz: 1500.0 }
    }
    /// Numbers fitted to the three captures by examples/ts10fit.rs (mean band-level error 0.5 to 0.7 dB on the audio it was fitted on, 1.1 to 1.3 dB on other audio;
    /// TECHNICAL.md has the measurements). They are what matched best, not a reading of the real circuit: the feedback capacitor and the low-pass come out far from
    /// their textbook values (they stand in for the tone stage and the op-amp). TONE and its tilt are not fitted.
    pub const fn fitted() -> Tuning {
        Tuning { in_db: 1.055, is_na: 1.0725, ideality: 1.697, taper: 1.7745, hp_hz: 744.1, fb_pf: 227.2, rail_v: 5.9, post_lp_hz: 1052.0,
                 pk: [(303.8, 1.969, 0.673), (4915.0, 0.0, 0.478)], out_db: -19.05, level_exp: 1.4388, tone_range_db: 10.0, tone_hz: 1500.0 }
    }
}

const R_FIXED: f64 = 51e3;
const R_DRIVE: f64 = 500e3;
const R_GROUND: f64 = 4.7e3;
const V_SCALE: f64 = 8.03;
const OS_TAPS: usize = 64;
const OS_CUTOFF: f64 = 0.18;
const MAX_NEWTON: usize = 12;

/// The op-amp stage with its diodes (runs at the oversampled rate).
struct Stage {
    hp_k: f64, hp_x: f64, hp_y: f64,
    v: f64, ic: f64,
    inv_rf: f64, gain: f64, ac: f64,    // inv_rf and gain are set per block from DRIVE
    is: f64, nvt: f64,
    vscale: f64, rail: f64,
}

impl Stage {
    /// Volts in, volts out of the op-amp stage (one oversampled sample; `u` is the audio sample, 1.0 = 0 dBFS).
    #[inline]
    fn run(&mut self, u: f64) -> f64 {
        let vin = u * self.vscale;
        // 4.7 k + 47 nF to ground: the voltage over the 4.7 k is the input, high-passed (bilinear)
        let hp = (vin - self.hp_x - (self.hp_k - 1.0) * self.hp_y) / (1.0 + self.hp_k);
        self.hp_x = vin; self.hp_y = hp;
        let vl = hp * self.gain;                                  // what the feedback network would carry without the diodes
        // v = voltage over the feedback network: C dv/dt + (v - vl)/Rf + 2 Is sinh(v / nVt) = 0, capacitor by the trapezoidal rule
        let (is2, nvt) = (2.0 * self.is, self.nvt);
        let g2 = nvt * (vl.abs() * self.inv_rf / is2).asinh();    // the diodes alone would hold v here
        let mut v = vl.signum() * vl.abs().min(g2);
        for _ in 0..MAX_NEWTON {
            let e = (v / nvt).clamp(-60.0, 60.0).exp();
            let ei = 1.0 / e;
            let f = self.ac * (v - self.v) - self.ic + (v - vl) * self.inv_rf + is2 * 0.5 * (e - ei);
            let df = self.ac + self.inv_rf + is2 / nvt * 0.5 * (e + ei);
            let dv = f / df;
            v = (v - dv).clamp(-1.5, 1.5);
            if dv.abs() < 1e-10 { break; }
        }
        self.ic = self.ac * (v - self.v) - self.ic;
        self.v = v;
        let vo = vin + v;
        self.rail * (vo / self.rail).tanh()
    }
}

/// The whole built-in circuit: an oversampler around the stage, then the base-rate filters. Real-time safe.
pub struct Circuit {
    t: Tuning,
    fs: f64,
    os: crate::fxutil::Os2,
    st: Stage,
    lp_a: f64, lp: f64, pk: [Biquad; 2], hi: Biquad,
    out_g: f64,
}

impl Circuit {
    pub fn new(fs: f64, t: Tuning) -> Self {
        let fo = fs * 2.0;
        let st = Stage {
            hp_k: (std::f64::consts::PI * t.hp_hz / fo).tan(), hp_x: 0.0, hp_y: 0.0, v: 0.0, ic: 0.0,
            inv_rf: 0.0, gain: 0.0, ac: 2.0 * t.fb_pf * 1e-12 * fo,
            is: t.is_na * 1e-9, nvt: t.ideality * 0.025852,
            vscale: V_SCALE * 10f64.powf(t.in_db / 20.0), rail: t.rail_v,
        };
        let mut c = Circuit {
            t, fs, os: crate::fxutil::Os2::new(OS_TAPS, OS_CUTOFF), st,
            lp_a: crate::fxutil::one_pole(t.post_lp_hz, fs), lp: 0.0, pk: [Biquad::identity(); 2], hi: Biquad::identity(), out_g: 1.0,
        };
        for i in 0..2 { let (f, g, q) = t.pk[i]; if g.abs() > 1e-3 { c.pk[i].peaking(fs, f, g, q); } }
        c.set_knobs(0.5, 0.5, 0.5);
        c
    }
    pub fn tuning(&self) -> &Tuning { &self.t }
    pub fn latency_samples(&self) -> f64 { self.os.delay_samples() }
    pub fn reset(&mut self) { self.st.hp_x = 0.0; self.st.hp_y = 0.0; self.st.v = 0.0; self.st.ic = 0.0; self.lp = 0.0; }

    /// DRIVE, TONE, LEVEL (0..1 each). Cheap: called every block.
    pub fn set_knobs(&mut self, drive: f64, tone: f64, level: f64) {
        let rf = R_FIXED + R_DRIVE * drive.clamp(0.0, 1.0).powf(self.t.taper);
        self.st.inv_rf = 1.0 / rf;
        self.st.gain = rf / R_GROUND;
        self.hi.high_shelf(self.fs, self.t.tone_hz, (tone - 0.5) * 2.0 * self.t.tone_range_db);
        let lv = (2.0 * level.clamp(0.0, 1.0)).powf(self.t.level_exp);
        self.out_g = lv * 10f64.powf(self.t.out_db / 20.0);
    }

    #[inline]
    pub fn process(&mut self, x: f64) -> f64 {
        let (os, st) = (&mut self.os, &mut self.st);
        let y = os.process(x, |u| st.run(u));
        self.lp += self.lp_a * (y - self.lp);
        let mut z = self.lp;
        for p in self.pk.iter_mut() { z = p.process(z); }
        z = self.hi.process(z);
        z * self.out_g
    }
    pub fn flush(&mut self) { self.hi.flush(); for p in self.pk.iter_mut() { p.flush(); } if self.lp.abs() < 1e-30 { self.lp = 0.0; } }
}

pub struct Ts10 {
    params: Arc<Params>,
    fs: f64,
    cur: [f64; 3],                    // smoothed input (drive), tone, level
    lo: Biquad, hi: Biquad,
    sw: Switcher,
    dc_x: f64, dc_y: f64,
    mix: f64,
    // built-in engine and the engine switch
    circ: Circuit, circ_dc_x: f64, circ_dc_y: f64, circ_idle: bool,
    want_neural: bool, nam_warm: usize, engine: f64,    // engine: 0 = built-in circuit, 1 = neural capture (smoothed)
}

const NAM_WARM_EXTRA: usize = 256;

impl Ts10 {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self { Self::with_bank(sample_rate, params, crate::nam::global_ts_bank()) }

    /// `bank` = the three captures (None: only the built-in circuit). Models are made for 48 kHz and ignored at other rates.
    pub fn with_bank(sample_rate: f64, params: Arc<Params>, bank: Option<Arc<Bank>>) -> Self { Self::with_tuning(sample_rate, params, bank, Tuning::fitted()) }

    pub fn with_tuning(sample_rate: f64, params: Arc<Params>, bank: Option<Arc<Bank>>, tuning: Tuning) -> Self {
        let mode = setting_of(params.get(P::TsSetting));
        let mut t = Ts10 {
            params, fs: sample_rate, cur: [0.5; 3], lo: Biquad::identity(), hi: Biquad::identity(),
            sw: Switcher::new(bank, 3, sample_rate, mode), dc_x: 0.0, dc_y: 0.0, mix: 0.0,
            circ: Circuit::new(sample_rate, tuning), circ_dc_x: 0.0, circ_dc_y: 0.0, circ_idle: false, want_neural: false, nam_warm: 0, engine: 0.0,
        };
        t.snap_parameters();
        t
    }

    /// True when the neural capture is what you hear: the switch is on and the current SETTING has its model.
    pub fn neural_active(&self) -> bool { self.engine > 0.5 }
    /// Same as `neural_active` (kept for the older name): true when a model is in use.
    pub fn uses_model(&self) -> bool { self.sw.has_model() }
    fn neural_wanted(&self) -> bool { self.params.get(P::TsNeural) >= 0.5 && self.sw.has_model_for(setting_of(self.params.get(P::TsSetting))) }
    fn warm_needed(&self) -> usize { self.sw.receptive_field() + NAM_WARM_EXTRA }
    /// Delay of the built-in circuit's oversampling filters, in samples.
    pub fn circuit_latency_samples(&self) -> f64 { self.circ.latency_samples() }

    fn targets(&self) -> [f64; 3] { [P::TsInput, P::TsTone, P::TsLevel].map(|p| self.params.get(p)) }

    fn update(&mut self, snap: bool) {
        let t = self.targets();
        for i in 0..3 { self.cur[i] = if snap { t[i] } else { self.cur[i] + (t[i] - self.cur[i]) * 0.25 }; }
        let tilt = tone_db(self.cur[1]);
        self.lo.low_shelf(self.fs, TONE_HZ, -tilt);
        self.hi.high_shelf(self.fs, TONE_HZ, tilt);
        self.circ.set_knobs(self.cur[0], self.cur[1], self.cur[2]);
    }

    pub fn snap_parameters(&mut self) {
        self.sw.restore(setting_of(self.params.get(P::TsSetting)));
        self.dc_x = 0.0; self.dc_y = 0.0; self.circ_dc_x = 0.0; self.circ_dc_y = 0.0;
        self.circ.reset();
        self.update(true);
        self.mix = if self.params.get(P::TsBypass) >= 0.5 { 0.0 } else { 1.0 };
        self.want_neural = self.neural_wanted();
        self.nam_warm = if self.want_neural { self.warm_needed() } else { 0 };
        self.engine = if self.want_neural { 1.0 } else { 0.0 };
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        self.update(false);
        let mix_target = if self.params.get(P::TsBypass) >= 0.5 { 0.0 } else { 1.0 };
        let setting = setting_of(self.params.get(P::TsSetting));
        // Engine bookkeeping (per block): the capture is wanted when the switch is on and its model exists; when it has just been wanted it starts from rest
        // and needs its memory full before it is heard (until then the circuit is).
        let neural = self.neural_wanted();
        if neural && !self.want_neural { self.sw.restore(setting); self.dc_x = 0.0; self.dc_y = 0.0; self.nam_warm = 0; }
        if neural { self.sw.request(setting); }
        self.want_neural = neural;
        let warm_need = self.warm_needed();
        let engine_target = if neural && self.nam_warm >= warm_need { 1.0 } else { 0.0 };
        let in_g = 10f64.powf(input_db(self.cur[0]) / 20.0) as f32;
        let lv = 2.0 * self.cur[2];
        let level_g = lv * lv * 10f64.powf(MAKEUP_DB / 20.0);
        for s in buf.iter_mut() {
            let dry = *s as f64;
            self.mix += (mix_target - self.mix) * 0.002;
            // the circuit runs unless the capture is fully heard
            let mut w = if self.engine < 0.999 {
                if self.circ_idle { self.circ.reset(); self.circ_dc_x = 0.0; self.circ_dc_y = 0.0; self.circ_idle = false; }
                let y = self.circ.process(dry);
                let dc = y - self.circ_dc_x + 0.9996 * self.circ_dc_y; self.circ_dc_x = y; self.circ_dc_y = dc;
                soft_limit(dc)
            } else { self.circ_idle = true; 0.0 };
            // the capture runs while it is wanted, plus the ~10 ms it takes to fade out
            if self.want_neural || self.engine > 1e-3 {
                if self.want_neural && self.nam_warm < warm_need { self.nam_warm += 1; }
                match self.sw.tick(*s * in_g) {
                    Some(y) => {
                        let dc = y - self.dc_x + 0.9996 * self.dc_y; self.dc_x = y; self.dc_y = dc;
                        let n = soft_limit(self.hi.process(self.lo.process(dc)) * level_g);
                        self.engine += (engine_target - self.engine) * 0.002;
                        w += (n - w) * self.engine;
                    }
                    None => self.engine = 0.0,
                }
            } else { self.engine = 0.0; }
            *s = (dry + (w - dry) * self.mix) as f32;
        }
        self.lo.flush(); self.hi.flush(); self.circ.flush();
    }
}
