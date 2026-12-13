//! The built-in TS10 circuit with its fitted numbers (`Tuning::fitted`, tuned against neural captures of a real TS10 by examples/ts10fit.rs).
//! The comparison with the captures skips itself when the capture files are absent (they are not part of the repository).
use pedalz::nam::{Bank, Quality, TS10_FILES};
use pedalz::params::{Params, P};
use pedalz::ts10::{Ts10, Tuning};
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


fn render(tuning: Tuning, k: [f64; 3], x: &[f32]) -> Vec<f32> {
    let p = Arc::new(Params::new());
    p.set(P::TsBypass, 0.0); p.set(P::TsNeural, 0.0); p.set(P::TsInput, k[0]); p.set(P::TsTone, k[1]); p.set(P::TsLevel, k[2]);
    let mut z = Ts10::with_tuning(FS, p, None, tuning);
    let mut out = x.to_vec();
    for ch in out.chunks_mut(128) { z.process_in_place(ch); }
    out
}
/// The pedal playing the captured model at its setting (what the REAL TS10 engine outputs).
fn capture(bank: &Arc<Bank>, setting: f64, k: [f64; 3], x: &[f32]) -> Vec<f32> {
    let p = Arc::new(Params::new());
    p.set(P::TsBypass, 0.0); p.set(P::TsNeural, 1.0); p.set(P::TsSetting, setting); p.set(P::TsInput, 0.5); p.set(P::TsTone, k[1]); p.set(P::TsLevel, 0.5);   // a capture has its own LEVEL (and DRIVE) in the file
    let mut z = Ts10::with_bank(FS, p, Some(bank.clone()));
    assert!(z.neural_active());
    let mut out = x.to_vec();
    for ch in out.chunks_mut(128) { z.process_in_place(ch); }
    out
}

#[test]
fn the_fitted_tuning_is_not_the_textbook_one() {
    let (i, f) = (Tuning::initial(), Tuning::fitted());
    assert_eq!((i.is_na, i.fb_pf, i.hp_hz), (2.52, 51.0, 720.0));
    assert_ne!(f.is_na, i.is_na);
    assert!(f.pk[1].1 == 0.0, "the second peak is unused");
}

#[test]
fn the_fitted_circuit_is_close_to_the_real_pedal() {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    if !TS10_FILES.iter().all(|f| d.join(f).exists()) { eprintln!("TS10 model files not in ./models: skipping"); return; }
    let bank = Arc::new(Bank::load_files(&d, &TS10_FILES, Quality::Full));
    assert_eq!(bank.count(), 3);
    // the three captures and the knob positions they were made at (7-to-5 o'clock sweep): NOON, D10, D9 L3
    let cases = [("NOON", 0.0, [0.5, 0.5, 0.5]), ("D10", 0.5, [0.3, 0.5, 0.5]), ("D9 L3", 1.0, [0.2, 0.5, 0.8])];
    let x = strings(6.0, 0.8);
    let (mut sum_old, mut sum_new, mut n) = (0.0, 0.0, 0.0);
    for (name, setting, k) in cases {
        let target = capture(&bank, setting, k, &x);
        let tb = bands(&target);
        let old = shape_distance(&bands(&render(Tuning::initial(), k, &x)), &tb);
        let new_y = render(Tuning::fitted(), k, &x);
        let new = shape_distance(&bands(&new_y), &tb);
        let lvl = db(rms(&new_y)) - db(rms(&target));
        eprintln!("{name:6} textbook numbers {old:5.2} dB   fitted {new:5.2} dB   level fitted - capture {lvl:+.1} dB");
        assert!(lvl.abs() < 1.5, "{name}: the circuit must be as loud as the capture (got {lvl:+.1} dB)");
        assert!(new < 3.0, "{name}: band-level error {new:.2} dB");
        sum_old += old; sum_new += new; n += 1.0;
    }
    eprintln!("mean: textbook {:.2} dB, fitted {:.2} dB", sum_old / n, sum_new / n);
    assert!(sum_new / n < sum_old / n - 1.0, "the fitted numbers should be clearly closer than the textbook ones");
}

#[test]
fn the_fitted_circuit_follows_the_captures_in_level_dependence() {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    if !TS10_FILES.iter().all(|f| d.join(f).exists()) { eprintln!("TS10 model files not in ./models: skipping"); return; }
    let bank = Arc::new(Bank::load_files(&d, &TS10_FILES, Quality::Full));
    // how much louder the output gets when the input is raised by 12 dB, for the capture and for the circuit
    let slope = |f: &dyn Fn(&[f32]) -> Vec<f32>| { let (q, l) = (strings(5.0, 0.1), strings(5.0, 0.4)); db(rms(&f(&l))) - db(rms(&f(&q))) };
    let cap = slope(&|x| capture(&bank, 0.0, [0.5, 0.5, 0.5], x));
    let cir = slope(&|x| render(Tuning::fitted(), [0.5, 0.5, 0.5], x));
    eprintln!("+12 dB in -> capture {cap:+.1} dB out, circuit {cir:+.1} dB out");
    assert!((cap - cir).abs() < 3.0, "the compression of the circuit must be like the capture's ({cap:+.1} vs {cir:+.1})");
}
