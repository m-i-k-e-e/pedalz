//! The built-in MT-2 circuit model with its fitted numbers (`Tuning::fitted`, tuned against neural captures of a real MT-2 by examples/mt2fit.rs).
//! The comparison with the captures skips itself when the capture files are absent (they are not part of the repository).
use pedalz::dsp::{MetalZone, Tuning};
use pedalz::mt2neural::{Capture, MtBank};
use pedalz::params::{Params, P};
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }

fn render(t: Tuning, k: [f64; 5], x: &[f32]) -> Vec<f32> {
    let p = Arc::new(Params::new());
    p.set(P::Bypass, 0.0); p.set(P::Low, k[0]); p.set(P::High, k[1]); p.set(P::Mid, k[2]); p.set(P::MidFreq, k[3]); p.set(P::Dist, k[4]); p.set(P::Level, 0.5); p.set(P::Trim, 0.4);
    let mut z = MetalZone::with_tuning(FS, p, None, t);
    z.snap_parameters();
    let mut out = vec![0f32; x.len()];
    for (i, o) in x.chunks(128).zip(out.chunks_mut(128)) { z.process(i, o); }
    out
}

#[test]
fn the_original_tuning_is_still_there_and_is_not_the_default() {
    let (l, d) = (Tuning::legacy(), Tuning::default());
    assert_eq!(l.a_db, (6.0, 36.0));
    assert_eq!(l.b_hp_hz, 720.0);
    assert_ne!(l, d);
    assert_eq!(d, Tuning::fitted());
    // the structural extras are off in the fitted tuning: the clips are the original ones, symmetric, and the extra filters are not there
    assert_eq!((d.clip_a_n, d.clip_b_n, d.asym_a, d.asym_b, d.dist_curve), (2.0, 4.0, 1.0, 1.0, 1.0));
    assert!(d.res.iter().all(|r| r.1 == 0.0));
}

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

fn knobs_of(c: &Capture) -> Option<[f64; 5]> {
    let (mut l, mut h, mut m, mut mf) = (None, None, None, None);
    for tok in c.voicing.split_whitespace() {
        if let Some(v) = tok.strip_prefix("MF") { mf = v.parse::<f64>().ok(); }
        else if let Some(v) = tok.strip_prefix('L') { l = v.parse::<f64>().ok(); }
        else if let Some(v) = tok.strip_prefix('H') { h = v.parse::<f64>().ok(); }
        else if let Some(v) = tok.strip_prefix('M') { m = v.parse::<f64>().ok(); }
    }
    let k = [l?, h?, m?, mf?, c.dist?];
    if k.iter().any(|v| *v > 10.0 || *v < 0.0) { return None; }
    Some(k.map(|v| v / 10.0))
}

#[test]
fn the_fitted_model_is_closer_to_the_real_pedal_than_the_original() {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    let Some(bank) = MtBank::from_dir(&d) else { eprintln!("MT-2 capture files not in ./models: skipping"); return };
    let x = strings(6.0, 0.8);
    let (mut sum_old, mut sum_new, mut n, mut worse) = (0.0, 0.0, 0.0, 0);
    for (i, c) in bank.caps.iter().enumerate() {
        if c.label.contains("_1") { continue; }
        let Some(k) = knobs_of(c) else { continue };
        let mut m = bank.bank.models[i].as_ref().unwrap().clone();
        let mut target = x.clone();
        for ch in target.chunks_mut(128) { m.process_in_place(ch); }
        let tb = bands(&target);
        let old = shape_distance(&bands(&render(Tuning::legacy(), k, &x)), &tb);
        let new = shape_distance(&bands(&render(Tuning::fitted(), k, &x)), &tb);
        eprintln!("{:34} original {old:5.2} dB   fitted {new:5.2} dB", c.label);
        sum_old += old; sum_new += new; n += 1.0;
        if new > old + 0.5 { worse += 1; }
    }
    eprintln!("mean: original {:.2} dB, fitted {:.2} dB over {n} captures", sum_old / n, sum_new / n);
    assert!(n >= 10.0);
    assert!(sum_new / n < sum_old / n - 1.0, "the fitted model should be clearly closer on average");
    assert!(worse <= 1, "{worse} captures got clearly worse");
}

/// Gain of the whole pedal at `hz` in dB for a very quiet sine (the clips are not reached, the tone section is linear).
fn tone_gain(k: [f64; 5], hz: f64) -> f64 {
    let x: Vec<f32> = (0..(FS as usize)).map(|i| (3e-4 * (2.0 * std::f64::consts::PI * hz * i as f64 / FS).sin()) as f32).collect();
    let y = render(Tuning::fitted(), k, &x);
    db(rms(&y[24000..])) - db(rms(&x[24000..]))
}

#[test]
fn the_tone_knobs_still_have_a_wide_range() {
    let base = [0.5, 0.5, 0.5, 0.5, 0.0];
    let swing = |idx: usize, hz: f64| { let (mut lo, mut hi) = (base, base); lo[idx] = 0.0; hi[idx] = 1.0; tone_gain(hi, hz) - tone_gain(lo, hz) };
    let (low, high, mid) = (swing(0, 80.0), swing(1, 8000.0), swing(2, 811.0));
    eprintln!("LOW 0 to 10 at 80 Hz: {low:+.1} dB, HIGH at 8 kHz: {high:+.1} dB, MID at 811 Hz (MID FREQ 5): {mid:+.1} dB");
    assert!(low > 12.0 && high > 12.0 && mid > 10.0, "{low} {high} {mid}");
    // each knob turns its own band the right way
    assert!(tone_gain([1.0, 0.5, 0.5, 0.5, 0.0], 80.0) > tone_gain(base, 80.0) && tone_gain(base, 80.0) > tone_gain([0.0, 0.5, 0.5, 0.5, 0.0], 80.0));
    assert!(tone_gain([0.5, 1.0, 0.5, 0.5, 0.0], 8000.0) > tone_gain(base, 8000.0) && tone_gain(base, 8000.0) > tone_gain([0.5, 0.0, 0.5, 0.5, 0.0], 8000.0));
}

#[test]
fn it_stays_finite_and_under_full_scale_at_the_extremes() {
    let x = strings(3.0, 1.0);
    for dist in [0.0, 0.5, 1.0] { for knob in [0.0, 1.0] {
        let y = render(Tuning::fitted(), [knob, knob, knob, knob, dist], &x);
        assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0001), "dist {dist} knobs {knob}");
    } }
}

#[test]
fn hiss_at_full_distortion_is_reported() {
    // 1 s of white noise at -80 dBFS rms through the pedal at DIST 10: how much it is lifted (printed, with the original for comparison)
    let mut s = 1u64;
    let x: Vec<f32> = (0..(FS as usize)).map(|_| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; ((s >> 11) as f64 / (1u64 << 53) as f64 - 0.5) as f32 * 2.0 * 1e-4 * 1.732 }).collect();
    let k = [0.5, 0.5, 0.5, 0.5, 1.0];
    let (old, new) = (db(rms(&render(Tuning::legacy(), k, &x)[24000..])), db(rms(&render(Tuning::fitted(), k, &x)[24000..])));
    eprintln!("white noise {:.1} dB rms in: original {old:.1} dB out, fitted {new:.1} dB out", db(rms(&x)));
    assert!(new < 0.0 && old < 0.0);
}
