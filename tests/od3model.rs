//! The built-in OD-3 overdrive with its fitted numbers (`overdrive::Tuning::fitted`, tuned against the ten neural captures of a real OD-3 by examples/od3fit.rs).
//! The comparison with the captures skips itself when the capture files are absent (they are not part of the repository).
use pedalz::nam::{Bank, Quality, OD3_FILES};
use pedalz::overdrive::{Overdrive, Tuning};
use pedalz::params::{Params, P};
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s[24000..].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (s.len() - 24000) as f64).sqrt() }

/// A broad guitar-like signal: the six open strings with 30 harmonics each (1/n roll-off), plucked every 0.7 s, peak `peak`.
fn strings(secs: f64, peak: f64) -> Vec<f32> {
    let n = (secs * FS) as usize;
    let notes = [82.4, 110.0, 146.8, 196.0, 246.9, 329.6];
    let mut x = vec![0f64; n];
    for (si, f0) in notes.iter().enumerate() {
        for pluck in 0..(secs / 0.7) as usize {
            let start = ((pluck as f64 * 0.7 + si as f64 * 0.04) * FS) as usize;
            for i in start..n.min(start + (0.7 * FS) as usize) {
                let t = (i - start) as f64 / FS;
                let env = (-3.0 * t).exp();
                let mut v = 0.0;
                for h in 1..=30 { let f = f0 * h as f64; if f < 15000.0 { v += (2.0 * std::f64::consts::PI * f * (i as f64 / FS)).sin() / h as f64; } }
                x[i] += env * v;
            }
        }
    }
    let m = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter().map(|v| (v / m * peak) as f32).collect()
}

fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n { let mut bit = n >> 1; while j & bit != 0 { j ^= bit; bit >>= 1; } j |= bit; if i < j { re.swap(i, j); im.swap(i, j); } }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        for s in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = ((ang * k as f64).cos(), (ang * k as f64).sin());
                let (a, b) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - tr; im[b] = im[a] - ti; re[a] += tr; im[a] += ti;
            }
        }
        len <<= 1;
    }
}
/// Long-term level of each 1/3-octave band (80 Hz to 16 kHz), in dB.
fn bands(x: &[f32]) -> Vec<f64> {
    const N: usize = 4096;
    let mut p = vec![0f64; N / 2];
    let mut pos = 24000;
    while pos + N <= x.len() {
        let mut re: Vec<f64> = (0..N).map(|i| x[pos + i] as f64 * (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / N as f64).cos())).collect();
        let mut im = vec![0f64; N];
        fft(&mut re, &mut im);
        for k in 0..N / 2 { p[k] += re[k] * re[k] + im[k] * im[k]; }
        pos += 2048;
    }
    let mut out = vec![];
    let mut f = 80.0;
    while f < 16000.0 {
        let hi = f * 2f64.powf(1.0 / 3.0);
        let s: f64 = (1..N / 2).filter(|&k| { let fk = k as f64 * FS / N as f64; fk >= f && fk < hi }).map(|k| p[k]).sum();
        out.push(10.0 * (s + 1e-20).log10());
        f = hi;
    }
    out
}
/// Mean |difference| between two band spectra, after removing their overall level difference (dB).
fn shape_distance(a: &[f64], b: &[f64]) -> f64 {
    let off = a.iter().zip(b).map(|(x, y)| x - y).sum::<f64>() / a.len() as f64;
    a.iter().zip(b).map(|(x, y)| (x - y - off).abs()).sum::<f64>() / a.len() as f64
}



fn render(tuning: Tuning, drive: f64, x: &[f32]) -> Vec<f32> {
    let p = Arc::new(Params::new());
    p.set(P::OdBypass, 0.0); p.set(P::OdNeural, 0.0); p.set(P::OdDrive, drive); p.set(P::OdTone, 0.5); p.set(P::OdLevel, 0.5);
    let mut z = Overdrive::with_tuning(FS, p, None, tuning);
    let mut out = x.to_vec();
    for ch in out.chunks_mut(128) { z.process_in_place(ch); }
    out
}
fn capture(bank: &Arc<Bank>, drive: f64, x: &[f32]) -> Vec<f32> {
    let p = Arc::new(Params::new());
    p.set(P::OdBypass, 0.0); p.set(P::OdNeural, 1.0); p.set(P::OdDrive, drive); p.set(P::OdTone, 0.5); p.set(P::OdLevel, 0.5);
    let mut z = Overdrive::with_bank(FS, p, Some(bank.clone()));
    assert!(z.neural_active());
    let mut out = x.to_vec();
    for ch in out.chunks_mut(128) { z.process_in_place(ch); }
    out
}

#[test]
fn the_original_numbers_are_still_there_and_the_fitted_ones_differ() {
    let (l, f) = (Tuning::legacy(), Tuning::fitted());
    assert_eq!((l.drive_db, l.neg_softness, l.in_db), ((3.0, 40.0), 0.8, 0.0));
    assert!(l.pk.iter().all(|p| p.1 == 0.0), "the extra filters are off in the original");
    assert_ne!(l, f);
    assert_eq!(Tuning::default(), f);
}

#[test]
fn the_fitted_overdrive_is_closer_to_the_real_pedal_than_the_original() {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    if !OD3_FILES.iter().all(|f| d.join(f).exists()) { eprintln!("OD-3 model files not in ./models: skipping"); return; }
    let bank = Arc::new(Bank::load_files(&d, &OD3_FILES, Quality::Full));
    assert_eq!(bank.count(), 10);
    let x = strings(6.0, 0.8);
    let (mut sum_old, mut sum_new, mut worse, mut n) = (0.0, 0.0, 0, 0.0);
    for g in 1..=10 {
        let drive = g as f64 / 10.0;
        let target = capture(&bank, drive, &x);
        let tb = bands(&target);
        let old = shape_distance(&bands(&render(Tuning::legacy(), drive, &x)), &tb);
        let new_y = render(Tuning::fitted(), drive, &x);
        let new = shape_distance(&bands(&new_y), &tb);
        let lvl = db(rms(&new_y)) - db(rms(&target));
        eprintln!("G{g:<2} original {old:5.2} dB   fitted {new:5.2} dB   level fitted - capture {lvl:+.1} dB");
        sum_old += old; sum_new += new; n += 1.0;
        if new > old + 0.5 { worse += 1; }
    }
    eprintln!("mean: original {:.2} dB, fitted {:.2} dB", sum_old / n, sum_new / n);
    assert!(sum_new / n < sum_old / n - 1.0, "the fitted overdrive should be clearly closer on average");
    assert!(worse == 0, "{worse} captures got worse");
}

#[test]
fn it_stays_finite_and_under_full_scale_at_the_extremes() {
    let x = strings(3.0, 1.0);
    for drive in [0.0, 0.5, 1.0] { for (tone, level) in [(0.0, 0.0), (1.0, 1.0), (0.5, 1.0)] {
        let p = Arc::new(Params::new());
        p.set(P::OdBypass, 0.0); p.set(P::OdNeural, 0.0); p.set(P::OdDrive, drive); p.set(P::OdTone, tone); p.set(P::OdLevel, level);
        let mut z = Overdrive::new(FS, p);
        let mut y = x.clone();
        for ch in y.chunks_mut(128) { z.process_in_place(ch); }
        assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0001), "drive {drive} tone {tone} level {level}");
    } }
}
