//! The built-in JB-2 circuits with their fitted numbers (`jb2::Tuning::fitted`, tuned against the twelve neural captures of a real JB-2 by examples/jb2fit.rs).
//! The comparison with the captures skips itself when the capture files are absent (they are not part of the repository).
use pedalz::jb2::{self, Jb2, Tuning};
use pedalz::jb2neural::JbBank;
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



fn set_knobs(p: &Params, mode: usize, bd: [f64; 3], ac: [f64; 3]) {
    p.set(P::JbBypass, 0.0); p.set(P::JbMode, jb2::mode_value(mode));
    p.set(P::JbBdDrive, bd[0]); p.set(P::JbBdTone, bd[1]); p.set(P::JbBdLevel, bd[2]); p.set(P::JbAcDrive, ac[0]); p.set(P::JbAcTone, ac[1]); p.set(P::JbAcLevel, ac[2]);
}
fn render(t: Tuning, mode: usize, bd: [f64; 3], ac: [f64; 3], x: &[f32]) -> Vec<f32> {
    let p = Arc::new(Params::new());
    set_knobs(&p, mode, bd, ac); p.set(P::JbNeural, 0.0);
    let mut z = Jb2::with_tuning(FS, p, None, t);
    let mut out = x.to_vec();
    for ch in out.chunks_mut(128) { z.process_in_place(ch); }
    out
}
/// The pedal playing capture `i` as the REAL JB-2 engine, with the knobs at the capture's own positions (its LEVEL is then baked in, so the pedal's LEVEL is left at 5).
fn capture(b: &Arc<JbBank>, i: usize, x: &[f32]) -> Vec<f32> {
    let c = &b.caps[i];
    let p = Arc::new(Params::new());
    set_knobs(&p, c.mode, c.bd.unwrap_or([0.5; 3]), c.ac.unwrap_or([0.5; 3]));
    p.set(P::JbNeural, 1.0); p.set(P::JbBdLevel, 0.5); p.set(P::JbAcLevel, 0.5);
    let mut z = Jb2::with_captures(FS, p, Some(b.clone()));
    assert!(z.neural_active() && z.wanted_capture() == Some(i), "capture {i} must be the one playing");
    let mut out = x.to_vec();
    for ch in out.chunks_mut(128) { z.process_in_place(ch); }
    out
}

#[test]
fn the_original_numbers_are_still_there_and_the_fitted_ones_differ() {
    let (l, f) = (Tuning::legacy(), Tuning::fitted());
    assert_eq!((l.bd_db, l.ac_db, l.bd_neg, l.in_db), ((2.0, 34.0), (14.0, 46.0), 0.8, 0.0));
    assert!(l.bd_pk.1 == 0.0 && l.ac_pk.1 == 0.0, "the extra filters are off in the original");
    assert_ne!(l, f);
    assert_eq!(Tuning::default(), f);
}

#[test]
fn the_fitted_circuits_are_closer_to_the_real_pedal_than_the_original() {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    let Some(b) = JbBank::from_dir(&d) else { eprintln!("JB-2 capture files not in ./models: skipping"); return };
    let b = Arc::new(b);
    let x = strings(6.0, 0.5);
    let (mut sum_old, mut sum_new, mut n, mut worse) = (0.0, 0.0, 0.0, 0);
    for (i, c) in b.caps.iter().enumerate() {
        let (bd, ac) = (c.bd.unwrap_or([0.5; 3]), c.ac.unwrap_or([0.5; 3]));
        // the capture at the pedal's LEVEL 5 has its own LEVEL baked in; the circuits get the capture's LEVEL positions instead
        let target = capture(&b, i, &x);
        let tb = bands(&target);
        let old = shape_distance(&bands(&render(Tuning::legacy(), c.mode, bd, ac, &x)), &tb);
        let new_y = render(Tuning::fitted(), c.mode, bd, ac, &x);
        let new = shape_distance(&bands(&new_y), &tb);
        let lvl = db(rms(&new_y)) - db(rms(&target));
        eprintln!("{:<52} original {old:5.2} dB   fitted {new:5.2} dB   level fitted - capture {lvl:+.1} dB", c.label);
        sum_old += old; sum_new += new; n += 1.0;
        if new > old + 0.5 { worse += 1; }
    }
    eprintln!("mean: original {:.2} dB, fitted {:.2} dB over {n} captures", sum_old / n, sum_new / n);
    assert!(sum_new / n < sum_old / n - 1.0, "the fitted circuits should be clearly closer on average");
    assert!(worse <= 1, "{worse} captures got clearly worse");
}

#[test]
fn it_stays_finite_and_under_full_scale_at_the_extremes() {
    let x = strings(3.0, 1.0);
    for mode in 0..5 { for k in [0.0, 1.0] {
        let p = Arc::new(Params::new());
        set_knobs(&p, mode, [k; 3], [k; 3]); p.set(P::JbNeural, 0.0);
        let mut z = Jb2::new(FS, p);
        let mut y = x.clone();
        for ch in y.chunks_mut(128) { z.process_in_place(ch); }
        assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0001), "mode {mode} knobs {k}");
    } }
}
