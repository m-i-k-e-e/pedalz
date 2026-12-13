//! The built-in AC-3 voicings with their fitted numbers (`ac3::Tuning::fitted`, tuned against the four neural captures of a real AC-3 by examples/ac3fit.rs),
//! and the ENGINE switch. The comparison with the captures skips itself when the capture files are absent (they are not part of the repository).
use pedalz::ac3::{self, Ac3, Tuning};
use pedalz::nam::{Bank, Quality, FILE_NAMES};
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



fn bank() -> Option<Arc<Bank>> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    if !FILE_NAMES.iter().all(|f| d.join(f).exists()) { eprintln!("AC-3 model files not in ./models: skipping"); return None; }
    let b = Bank::load_files(&d, &FILE_NAMES, Quality::Full);
    assert_eq!(b.count(), 4, "{:?}", b.notes);
    Some(Arc::new(b))
}
fn pedal(bank: Option<Arc<Bank>>, tuning: Tuning, mode: usize, set: impl Fn(&Params)) -> (Arc<Params>, Ac3) {
    let p = Arc::new(Params::new());
    p.set(P::Ac3Bypass, 0.0); p.set(P::Ac3Mode, ac3::mode_value(mode)); p.set(P::Ac3Reverb, 0.0); set(&p);
    let mut a = Ac3::with_tuning(FS, p.clone(), bank, tuning);
    a.snap_parameters();
    (p, a)
}
fn run(a: &mut Ac3, x: &[f32]) -> Vec<f32> { let mut y = x.to_vec(); for c in y.chunks_mut(128) { a.process_in_place(c); } y }

#[test]
fn the_original_voicings_are_still_there_and_the_fitted_ones_differ() {
    let (l, f) = (Tuning::legacy(), Tuning::fitted());
    assert_eq!(l.voices[0].body_hz, 105.0);
    assert!(l.voices.iter().all(|v| v.exc_db < -150.0), "the exciter is off in the original");
    assert_ne!(l, f);
    assert_eq!(Tuning::default(), f);
}

#[test]
fn the_fitted_voicings_are_closer_to_the_real_pedal_than_the_original() {
    let Some(b) = bank() else { return };
    let x = strings(6.0, 0.5);
    let (mut sum_old, mut sum_new, mut n) = (0.0, 0.0, 0.0);
    for mode in 0..4 {
        let (_, mut cap) = pedal(Some(b.clone()), Tuning::fitted(), mode, |_| {});
        assert!(cap.uses_model());
        let target = run(&mut cap, &x);
        let tb = bands(&target);
        let (_, mut old) = pedal(None, Tuning::legacy(), mode, |_| {});
        let (_, mut new) = pedal(None, Tuning::fitted(), mode, |_| {});
        let (yo, yn) = (run(&mut old, &x), run(&mut new, &x));
        let (d_old, d_new) = (shape_distance(&bands(&yo), &tb), shape_distance(&bands(&yn), &tb));
        let lvl = db(rms(&yn)) - db(rms(&target));
        eprintln!("{:<9} original {d_old:5.2} dB   fitted {d_new:5.2} dB   level fitted - capture {lvl:+.1} dB", ac3::MODES[mode]);
        assert!(lvl.abs() < 2.5, "mode {mode}: level {lvl:+.1} dB from the capture");
        sum_old += d_old; sum_new += d_new; n += 1.0;
    }
    eprintln!("mean: original {:.2} dB, fitted {:.2} dB", sum_old / n, sum_new / n);
    assert!(sum_new / n < sum_old / n - 1.5, "the fitted voicings should be clearly closer on average");
}

#[test]
fn engine_switch() {
    let Some(b) = bank() else { return };
    let x = strings(6.0, 0.5);
    for mode in 0..4 {
        let (_, mut neural) = pedal(Some(b.clone()), Tuning::fitted(), mode, |p| p.set(P::Ac3Neural, 1.0));
        let (_, mut voicing) = pedal(Some(b.clone()), Tuning::fitted(), mode, |p| p.set(P::Ac3Neural, 0.0));
        let (_, mut alone) = pedal(None, Tuning::fitted(), mode, |_| {});
        assert!(neural.uses_model() && !voicing.uses_model());
        let (yn, yv, ya) = (run(&mut neural, &x), run(&mut voicing, &x), run(&mut alone, &x));
        assert_eq!(yv, ya, "switch off: exactly the voicing (mode {mode})");
        assert!(yn != yv);
    }
    // switching live in both directions does not click: around each change the steepest step stays near that of the two engines left alone
    let play = |schedule: &dyn Fn(usize, &Params)| {
        let (p, mut t) = pedal(Some(b.clone()), Tuning::fitted(), 0, |p| p.set(P::Ac3Neural, 0.0));
        let mut y = x.clone();
        for (n, c) in y.chunks_mut(128).enumerate() { schedule(n, &p); t.process_in_place(c); }
        y
    };
    let switching = play(&|n, p| { if n == 600 { p.set(P::Ac3Neural, 1.0); } if n == 1500 { p.set(P::Ac3Neural, 0.0); } });
    let always_on = play(&|n, p| { if n == 0 { p.set(P::Ac3Neural, 1.0); } });
    let always_off = play(&|_, _| {});
    let step = |y: &[f32], at: usize| y[at * 128 - 200..at * 128 + 2400].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    for at in [600, 1500] {
        let (s, a, o) = (step(&switching, at), step(&always_on, at), step(&always_off, at));
        eprintln!("around block {at}: switching {s:.3}, neural alone {a:.3}, voicing alone {o:.3}");
        assert!(s < a.max(o) * 1.5 + 0.03, "engine change clicks at block {at}: {s} vs {a} / {o}");
    }
}

#[test]
fn the_fitted_voicings_stay_finite_and_bounded_and_do_not_blow_up_hiss() {
    let loud: Vec<f32> = strings(3.0, 1.0);
    for mode in 0..4 { for (b, t, r, l) in [(1.0, 1.0, 1.0, 1.0), (0.0, 0.0, 0.0, 0.0), (1.0, 0.0, 1.0, 1.0)] {
        let (_, mut a) = pedal(None, Tuning::fitted(), mode, |p| { p.set(P::Ac3Body, b); p.set(P::Ac3Top, t); p.set(P::Ac3Reverb, r); p.set(P::Ac3Level, l); });
        let y = run(&mut a, &loud);
        assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "mode {mode}");
    } }
    // hiss: white noise at -80 dBFS rms (a quiet guitar's noise floor) must not come out above -45 dBFS: the voicing must not amplify the treble without limit
    let mut s = 7u64;
    let noise: Vec<f32> = (0..96000).map(|_| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (((s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) * 1e-4 * 3f64.sqrt()) as f32 }).collect();
    for mode in 0..4 {
        let (_, mut a) = pedal(None, Tuning::fitted(), mode, |_| {});
        let y = run(&mut a, &noise);
        let out = db(rms(&y));
        eprintln!("{}: -80 dBFS noise comes out at {out:.1} dBFS rms", ac3::MODES[mode]);
        assert!(out < -45.0, "mode {mode}: hiss amplified to {out:.1} dBFS");
    }
}
