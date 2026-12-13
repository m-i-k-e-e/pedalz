//! Chromatic tuner: McLeod Pitch Method (normalised square-difference function + peak picking +
//! parabolic interpolation) running on a background thread, fed by a lock-free ring buffer that the
//! audio thread writes. The audio thread never computes pitch.
use crate::params::{Params, P};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Acquire, Relaxed, Release}};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

pub const WINDOW: usize = 4096;      // analysed samples (~85 ms at 48 kHz): enough to separate a low E from its 2nd harmonic
const MPM_WINDOW: usize = 2048;      // the (cheaper) coarse stage only looks at the newest 2048 of them
pub const HOP: usize = 1024;         // re-analyse every 1024 new samples (~21 ms)
const RING: usize = 8192;            // power of two, >> WINDOW
pub const MIN_HZ: f64 = 55.0;
pub const MAX_HZ: f64 = 1500.0;
const MIN_LEVEL: f64 = 0.002;        // RMS gate (about -54 dBFS)
const MIN_CLARITY: f64 = 0.85;
const PEAK_K: f64 = 0.9;             // MPM: pick the first peak within 90 % of the highest (avoids octave errors)

/// Reference pitch for A4 from the knob (0..1 -> 430..450 Hz in whole Hz steps).
pub fn ref_hz(v: f64) -> f64 { (430.0 + 20.0 * v.clamp(0.0, 1.0)).round() }

// ---------------------------------------------------------------- ring buffer (single producer)

pub struct Ring { buf: Vec<AtomicU32>, head: AtomicU64 }

impl Ring {
    pub fn new() -> Self { Ring { buf: (0..RING).map(|_| AtomicU32::new(0)).collect(), head: AtomicU64::new(0) } }

    /// Audio thread only. Real-time safe (stores + one release store).
    pub fn push(&self, x: &[f32]) {
        let mut h = self.head.load(Relaxed);
        for v in x { self.buf[h as usize & (RING - 1)].store(v.to_bits(), Relaxed); h += 1; }
        self.head.store(h, Release);
    }

    pub fn head(&self) -> u64 { self.head.load(Acquire) }

    /// Copies the most recent `out.len()` samples; returns the head it was taken at.
    pub fn snapshot(&self, out: &mut [f32]) -> u64 {
        let h = self.head.load(Acquire);
        let n = out.len() as u64;
        for (i, o) in out.iter_mut().enumerate() {
            let idx = (h + i as u64).wrapping_sub(n) as usize & (RING - 1);
            *o = f32::from_bits(self.buf[idx].load(Relaxed));
        }
        h
    }
}

impl Default for Ring { fn default() -> Self { Self::new() } }

// ---------------------------------------------------------------- pitch detection

#[derive(Debug, Clone, Copy)]
pub struct Detection { pub hz: f64, pub clarity: f64 }

/// Two stages. (1) McLeod Pitch Method on the newest 2048 samples picks the octave and a coarse pitch.
/// (2) The fundamental *partial* is then located in the Blackman-windowed spectrum of the whole window. Stage 2 matters
/// because real strings are inharmonic (overtones run sharp), which drags an autocorrelation estimate up by several
/// cents; a tuner must report the fundamental itself. `None` if too quiet or not clearly pitched.
pub fn detect(x: &[f32], fs: f64) -> Option<Detection> {
    let mut d = detect_mpm(&x[x.len().saturating_sub(MPM_WINDOW)..], fs)?;
    if x.len() >= WINDOW {
        if let Some(f) = refine_fundamental(x, fs, d.hz) { d.hz = f; }
    }
    Some(d)
}

/// Locate the spectral peak of the fundamental near `f_c` (+-3 %): Goertzel scan of a Blackman-windowed copy, then a
/// parabola through log-magnitudes. Returns `None` if there is no interior peak (fundamental missing) so the caller
/// keeps the coarse estimate.
fn refine_fundamental(x: &[f32], fs: f64, f_c: f64) -> Option<f64> {
    let n = x.len();
    let mean = x.iter().map(|v| *v as f64).sum::<f64>() / n as f64;
    let xw: Vec<f64> = x.iter().enumerate()
        .map(|(i, v)| {
            // Blackman: sidelobes < -58 dB and falling fast, so a loud 2nd harmonic cannot bias a weak fundamental
            let t = 2.0 * PI * i as f64 / (n - 1) as f64;
            (*v as f64 - mean) * (0.42 - 0.5 * t.cos() + 0.08 * (2.0 * t).cos())
        })
        .collect();
    const STEP: f64 = 0.001;
    const HALF: i32 = 30;
    let mag = |f: f64| -> f64 {
        let w = 2.0 * PI * f / fs;
        let coeff = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0f64, 0.0f64);
        for v in &xw { let s0 = v + coeff * s1 - s2; s2 = s1; s1 = s0; }
        (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(1e-300).sqrt()
    };
    let m: Vec<f64> = (-HALF..=HALF).map(|i| mag(f_c * (1.0 + i as f64 * STEP))).collect();
    let k = (0..m.len()).max_by(|a, b| m[*a].partial_cmp(&m[*b]).unwrap())?;
    if k == 0 || k == m.len() - 1 { return None; }
    let (a, b, c) = (m[k - 1].ln(), m[k].ln(), m[k + 1].ln());
    let denom = a - 2.0 * b + c;
    let delta = if denom.abs() < 1e-12 { 0.0 } else { 0.5 * (a - c) / denom };
    Some(f_c * (1.0 + ((k as i32 - HALF) as f64 + delta) * STEP))
}

/// McLeod Pitch Method on one window.
fn detect_mpm(x: &[f32], fs: f64) -> Option<Detection> {
    let n = x.len();
    let mean = x.iter().map(|v| *v as f64).sum::<f64>() / n as f64;
    let xs: Vec<f64> = x.iter().map(|v| *v as f64 - mean).collect();
    let rms = (xs.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt();
    if rms < MIN_LEVEL { return None; }

    let tau_min = ((fs / MAX_HZ).floor() as usize).max(2);
    let tau_max = ((fs / MIN_HZ).ceil() as usize).min(n / 2);
    if tau_max <= tau_min + 2 { return None; }

    // prefix sums of squares for the normalisation term m(tau)
    let mut pre = vec![0.0f64; n + 1];
    for i in 0..n { pre[i + 1] = pre[i] + xs[i] * xs[i]; }

    let mut nsdf = vec![0.0f64; tau_max + 2];
    for tau in 0..nsdf.len() {
        let mut r = 0.0;
        for j in 0..n - tau { r += xs[j] * xs[j + tau]; }
        let m = pre[n - tau] + (pre[n] - pre[tau]);
        nsdf[tau] = if m > 0.0 { 2.0 * r / m } else { 0.0 };
    }

    // key maxima: the highest point of each positive region after the first negative excursion
    let mut i = 1;
    while i < nsdf.len() && nsdf[i] > 0.0 { i += 1; }       // skip the lag-0 lobe
    let mut peaks: Vec<(usize, f64)> = vec![];
    while i < nsdf.len() - 1 {
        while i < nsdf.len() - 1 && nsdf[i] <= 0.0 { i += 1; }
        let mut best = (i, f64::MIN);
        while i < nsdf.len() - 1 && nsdf[i] > 0.0 { if nsdf[i] > best.1 { best = (i, nsdf[i]); } i += 1; }
        if best.1 > f64::MIN && best.0 >= tau_min && best.0 <= tau_max { peaks.push(best); }
    }
    let top = peaks.iter().map(|p| p.1).fold(f64::MIN, f64::max);
    let &(t, _) = peaks.iter().find(|p| p.1 >= PEAK_K * top)?;

    // parabolic interpolation around the chosen peak
    let (a, b, c) = (nsdf[t - 1], nsdf[t], nsdf[t + 1]);
    let denom = a - 2.0 * b + c;
    let delta = if denom.abs() < 1e-12 { 0.0 } else { 0.5 * (a - c) / denom };
    let clarity = b - 0.25 * (a - c) * delta;
    if clarity < MIN_CLARITY { return None; }
    Some(Detection { hz: fs / (t as f64 + delta), clarity })
}

// ---------------------------------------------------------------- note naming

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note { pub name: &'static str, pub octave: i32, pub cents: f64, pub target_hz: f64 }

const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// Nearest equal-tempered note for `hz` with A4 = `a4`; `cents` is how sharp (+) or flat (-) it is.
pub fn note_from_freq(hz: f64, a4: f64) -> Note {
    let midi = 69.0 + 12.0 * (hz / a4).log2();
    let near = midi.round();
    let n = near as i32;
    Note { name: NAMES[n.rem_euclid(12) as usize], octave: n.div_euclid(12) - 1, cents: (midi - near) * 100.0,
           target_hz: a4 * 2f64.powf((near - 69.0) / 12.0) }
}

// ---------------------------------------------------------------- analysis thread

pub struct Analyzer { stop: Arc<AtomicBool>, handle: Option<JoinHandle<()>> }

impl Analyzer {
    /// Runs only while the tuner is engaged (`TnBypass < 0.5`). Publishes a median-filtered frequency
    /// in `params.tuner_hz` (0 when nothing is detected for ~60 ms).
    pub fn spawn(ring: Arc<Ring>, params: Arc<Params>, fs: f64) -> Analyzer {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = std::thread::Builder::new().name("mt2-tuner".into()).spawn(move || {
            let mut buf = vec![0.0f32; WINDOW];
            let mut last = ring.head();
            let mut recent: Vec<f64> = Vec::with_capacity(5);
            let mut misses = 0u32;
            while !flag.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
                if params.get(P::TnBypass) >= 0.5 {
                    last = ring.head(); recent.clear(); misses = 0;
                    params.tuner_hz.store(0, Relaxed);
                    continue;
                }
                let h = ring.head();
                if h < WINDOW as u64 || h - last < HOP as u64 { continue; }
                ring.snapshot(&mut buf);
                last = h;
                match detect(&buf, fs) {
                    Some(d) => {
                        misses = 0;
                        if recent.len() == 5 { recent.remove(0); }
                        recent.push(d.hz);
                        let mut sorted = recent.clone();
                        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
                        params.tuner_hz.store(sorted[sorted.len() / 2].to_bits(), Relaxed);
                        params.tuner_clarity.store(d.clarity.to_bits(), Relaxed);
                    }
                    None => {
                        misses += 1;
                        if misses >= 6 { recent.clear(); params.tuner_hz.store(0, Relaxed); }
                    }
                }
            }
        }).expect("spawn tuner thread");
        Analyzer { stop, handle: Some(handle) }
    }
}

impl Drop for Analyzer {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(h) = self.handle.take() { let _ = h.join(); }
    }
}
