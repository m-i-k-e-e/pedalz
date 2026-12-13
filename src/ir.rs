//! Cabinet impulse responses (WAV files, e.g. the IR packs on TONE3000): a plain FIR filter, run sample by sample with no latency and no allocation.
//!
//! The file is read with `wavio::parse_wav` (8/16/24/32-bit PCM or float, any rate, any number of channels: only the first channel is used), resampled to 48 kHz
//! with a windowed sinc if it was recorded at another rate, cut to `MAX_TAPS` samples (85 ms: a guitar cabinet's response is over long before) with a short fade
//! at the cut so that the cut makes no click, and scaled by `norm` so that its average gain over 100 Hz to 5 kHz (the band of a guitar) is 0 dB, which is
//! what AUTO LEVEL uses so that IRs of very different recording levels play at the same volume.
use crate::wavio::parse_wav;
use std::path::Path;

pub const MAX_TAPS: usize = 4096;
const RATE: f64 = 48000.0;

#[derive(Clone)]
pub struct Fir {
    /// The taps in reverse order (zero padded to a multiple of 8) so that the output is a dot product with a contiguous slice of the history.
    rev: Vec<f32>,
    hist: Vec<f32>, pos: usize, n: usize,
    /// Gain that makes the average response over 100 Hz - 5 kHz 0 dB (applied by AUTO LEVEL).
    pub norm: f32,
    pub taps: usize,
    pub source_rate: u32,
    pub resampled: bool,
}

fn sinc(x: f64) -> f64 { if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) } }

/// Windowed-sinc resampling of `h` from `from` Hz to 48 kHz.
fn resample(h: &[f32], from: f64) -> Vec<f32> {
    let ratio = RATE / from;
    let out_len = ((h.len() as f64) * ratio).ceil() as usize;
    let cutoff = ratio.min(1.0);                 // low-pass at the lower of the two Nyquist frequencies
    let radius = 24.0f64;
    (0..out_len).map(|m| {
        let t = m as f64 / ratio;
        let (lo, hi) = (((t - radius).ceil().max(0.0)) as usize, ((t + radius).floor() as usize).min(h.len().saturating_sub(1)));
        let mut s = 0.0f64;
        for k in lo..=hi {
            let d = t - k as f64;
            let w = 0.5 + 0.5 * (std::f64::consts::PI * d / radius).cos();
            s += h[k] as f64 * cutoff * sinc(d * cutoff) * w;
        }
        (s / ratio) as f32            // an impulse response keeps its gain (its sum, its response) when the sample rate changes: 1/ratio
    }).collect()
}

/// Average power gain of the taps over 100 Hz - 5 kHz (48 points, log spaced), as a linear amplitude.
fn band_gain(h: &[f32]) -> f64 {
    let points = 48;
    let mut acc = 0.0;
    for p in 0..points {
        let f = 100.0 * (5000.0f64 / 100.0).powf(p as f64 / (points - 1) as f64);
        let w = 2.0 * std::f64::consts::PI * f / RATE;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (k, v) in h.iter().enumerate() { re += *v as f64 * (w * k as f64).cos(); im -= *v as f64 * (w * k as f64).sin(); }
        acc += re * re + im * im;
    }
    (acc / points as f64).sqrt()
}

impl std::fmt::Debug for Fir {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Fir({} taps)", self.taps) }
}

impl Fir {
    /// From taps already at 48 kHz.
    pub fn from_taps(taps: &[f32], source_rate: u32, resampled: bool) -> Fir {
        let mut h: Vec<f32> = taps.iter().copied().take(MAX_TAPS).collect();
        if taps.len() > MAX_TAPS {                                          // fade the last 10 %
            let fade = MAX_TAPS / 10;
            for i in 0..fade { h[MAX_TAPS - fade + i] *= 0.5 + 0.5 * (std::f32::consts::PI * (i as f32 + 0.5) / fade as f32).cos(); }
        }
        while h.last().map_or(false, |v| v.abs() < 1e-7) && h.len() > 1 { h.pop(); }       // trailing digital silence costs time for nothing
        let g = band_gain(&h);
        let norm = if g > 1e-9 { (1.0 / g) as f32 } else { 1.0 };
        let n = (h.len() + 7) / 8 * 8;
        let mut rev = vec![0.0f32; n];
        for (j, v) in h.iter().enumerate() { rev[n - 1 - j] = *v; }
        Fir { rev, hist: vec![0.0; 2 * n], pos: 0, n, norm, taps: h.len(), source_rate, resampled }
    }

    pub fn from_wav_bytes(bytes: &[u8]) -> Result<Fir, String> {
        let wav = parse_wav(bytes)?;
        let first = wav.channels.first().filter(|c| c.len() >= 2).ok_or("the WAV file is empty")?;
        if wav.rate < 8000 || wav.rate > 384_000 { return Err(format!("{} Hz is not a usable sample rate for an impulse response", wav.rate)); }
        if first.iter().any(|v| !v.is_finite()) { return Err("the WAV file contains invalid numbers".into()); }
        if first.iter().all(|v| v.abs() < 1e-9) { return Err("the impulse response is silent".into()); }
        let src_cap = ((MAX_TAPS as f64 * 1.05) * wav.rate as f64 / RATE).ceil() as usize;       // no need to resample what will be cut anyway
        let src = &first[..first.len().min(src_cap.max(16))];
        let resampled = (wav.rate as f64 - RATE).abs() > 0.5;
        let h = if resampled { resample(src, wav.rate as f64) } else { src.to_vec() };
        Ok(Fir::from_taps(&h, wav.rate, resampled))
    }

    pub fn load(path: &Path) -> Result<Fir, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Self::from_wav_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Silence the history (the filter then starts as if nothing had been played).
    pub fn reset(&mut self) { self.hist.fill(0.0); self.pos = 0; }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let (n, i) = (self.n, self.pos);
        self.hist[i] = x;
        self.hist[i + n] = x;
        let window = &self.hist[i + 1..i + 1 + n];
        let mut acc = [0.0f32; 8];
        for (h, w) in self.rev.chunks_exact(8).zip(window.chunks_exact(8)) { for k in 0..8 { acc[k] += h[k] * w[k]; } }
        self.pos = if i + 1 == n { 0 } else { i + 1 };
        (acc[0] + acc[4]) + (acc[1] + acc[5]) + ((acc[2] + acc[6]) + (acc[3] + acc[7]))
    }

    pub fn describe(&self) -> String {
        format!("Impulse response, {} taps ({:.0} ms){}", self.taps, self.taps as f64 / RATE * 1000.0, if self.resampled { format!(", resampled from {:.1} kHz", self.source_rate as f64 / 1000.0) } else { String::new() })
    }
}
