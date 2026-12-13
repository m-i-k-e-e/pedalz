//! Overdrive pedal (OD-3 style): transparency, clipping character, tone/level, aliasing, safety.
use pedalz::overdrive::Overdrive;
use pedalz::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

fn od(drive: f64, tone: f64, level: f64, on: bool) -> (Overdrive, Arc<Params>) {
    let p = Arc::new(Params::new());
    p.set(P::OdDrive, drive); p.set(P::OdTone, tone); p.set(P::OdLevel, level); p.set(P::OdBypass, if on { 0.0 } else { 1.0 });
    let mut o = Overdrive::new(FS, p.clone());
    o.snap_parameters();
    (o, p)
}
fn run(o: &mut Overdrive, x: &[f32]) -> Vec<f32> {
    let mut y = x.to_vec();
    for c in y.chunks_mut(128) { o.process_in_place(c); }
    y
}
fn sine(f: f64, amp: f64, n: usize) -> Vec<f32> { (0..n).map(|i| (amp * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
/// Magnitude of one frequency (Goertzel) over an integer number of cycles, as a sine-equivalent amplitude.
fn mag(x: &[f32], f: f64) -> f64 {
    let w = 2.0 * PI * f / FS;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() { re += *v as f64 * (w * i as f64).cos(); im += *v as f64 * (w * i as f64).sin(); }
    2.0 * (re * re + im * im).sqrt() / x.len() as f64
}
fn rms(x: &[f32]) -> f64 { (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt() }
fn db(r: f64) -> f64 { 20.0 * r.max(1e-12).log10() }

#[test]
fn bypass_is_bit_exact() {
    let (mut o, _) = od(0.9, 0.5, 0.8, false);
    let x = sine(220.0, 0.4, 20000);
    assert_eq!(run(&mut o, &x), x, "a bypassed overdub must not change the signal at all");
}

#[test]
fn clips_and_stays_bounded() {
    let (mut o, _) = od(1.0, 1.0, 1.0, true);
    let mut s = 7u64;
    let x: Vec<f32> = (0..96000).map(|_| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((s >> 40) as f32 / 8388608.0 - 1.0) * 1.5 }).collect();
    let y = run(&mut o, &x);
    assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "output must stay within +-1 even at maximum settings");
    assert!(y.iter().map(|v| v.abs()).fold(0.0f32, f32::max) > 0.5, "should still be loud at maximum");
}

#[test]
fn distortion_grows_with_drive_and_has_even_harmonics() {
    let n = 48000;                                     // 1 s of 440 Hz = integer cycles
    let thd = |drive: f64| {
        let (mut o, _) = od(drive, 1.0, 0.5, true);
        let y = run(&mut o, &sine(440.0, 0.2, n * 2));
        let y = &y[n..];
        let f = mag(y, 440.0);
        let harm: f64 = (2..=6).map(|h| mag(y, 440.0 * h as f64).powi(2)).sum::<f64>().sqrt();
        (harm / f, mag(y, 880.0) / f, mag(y, 1320.0) / f)
    };
    let (lo, _, _) = thd(0.05);
    let (mid, h2, h3) = thd(0.6);
    let (hi, _, _) = thd(1.0);
    println!("THD: drive 0.05 -> {:.1} %, 0.6 -> {:.1} %, 1.0 -> {:.1} %; at 0.6: 2nd {:.1} %, 3rd {:.1} %", lo * 100.0, mid * 100.0, hi * 100.0, h2 * 100.0, h3 * 100.0);
    assert!(lo < mid && mid < hi, "more drive must mean more harmonics");
    // the fitted pedal never gets clean: its DRIVE at minimum is still about 25 dB of gain with the input stage (the captures say so), so "low" means clearly less than mid
    assert!(lo < 0.3 && lo < mid * 0.75, "low drive should be the mildest ({lo})");
    assert!(mid > 0.15, "mid drive should clearly distort ({mid})");
    assert!(h2 > 0.03, "asymmetric clipping must produce a 2nd harmonic ({h2})");
}

#[test]
fn compresses_dynamics_like_an_overdrive() {
    let n = 48000;
    let level = |amp: f64| { let (mut o, _) = od(0.6, 0.6, 0.5, true); let y = run(&mut o, &sine(330.0, amp, n)); rms(&y[n / 2..]) };
    let (soft, loud) = (level(0.02), level(0.4));
    println!("input 20x louder -> output {:.1}x louder", loud / soft);
    assert!(loud / soft < 10.0, "should compress: 20x input gave {:.1}x", loud / soft);
}

#[test]
fn tone_darkens_and_level_scales() {
    let n = 48000;
    let x = sine(440.0, 0.15, n * 2);
    let hf = |tone: f64| { let (mut o, _) = od(0.7, tone, 0.5, true); let y = run(&mut o, &x); (4..=10).map(|h| mag(&y[n..], 440.0 * h as f64).powi(2)).sum::<f64>().sqrt() };
    let (dark, bright) = (hf(0.0), hf(1.0));
    println!("harmonics 4-10: tone 0 {:.4}, tone 1 {:.4} ({:+.1} dB)", dark, bright, db(dark / bright));
    assert!(dark < bright * 0.5, "tone 0 must remove at least 6 dB of upper harmonics ({:+.1} dB)", db(dark / bright));

    let lv = |l: f64| { let (mut o, _) = od(0.5, 0.5, l, true); let y = run(&mut o, &x); rms(&y[n..]) };
    let (a, b, c) = (lv(0.25), lv(0.5), lv(0.75));
    assert!(a < b && b < c, "level must be monotonic: {a} {b} {c}");
    assert!(lv(0.0) < 1e-3, "level 0 is silent");
}

#[test]
fn no_dc_offset_and_silence_stays_silent() {
    let (mut o, _) = od(1.0, 0.5, 0.5, true);
    let y = run(&mut o, &sine(110.0, 0.5, 96000));
    let mean = y[48000..].iter().map(|v| *v as f64).sum::<f64>() / 48000.0;
    assert!(mean.abs() < 0.01, "asymmetric clipping leaves DC; the blocker must remove it ({mean})");
    let z = run(&mut o, &vec![0.0; 96000]);
    assert!(z[48000..].iter().all(|v| v.abs() < 1e-9), "silence in, silence out (no limit cycle / denormal noise)");
}

#[test]
fn aliasing_is_suppressed() {
    // 11 kHz at full drive: its 3rd harmonic (33 kHz) would fold to 15 kHz without oversampling
    let n = 48000;
    let (mut o, _) = od(1.0, 1.0, 0.5, true);
    let y = run(&mut o, &sine(11000.0, 0.3, n * 2));
    let y = &y[n..];
    let (f, alias) = (mag(y, 11000.0), mag(y, 15000.0));
    println!("alias at 15 kHz: {:.1} dB re the 11 kHz fundamental", db(alias / f));
    assert!(db(alias / f) < -35.0, "alias products too strong: {:.1} dB", db(alias / f));
}

#[test]
fn fast_enough() {
    let (mut o, _) = od(0.8, 0.5, 0.5, true);
    let x = sine(220.0, 0.3, 48000 * 4);
    let t = std::time::Instant::now();
    let y = run(&mut o, &x);
    let secs = t.elapsed().as_secs_f64();
    println!("overdrive: {:.0}x realtime ({:.2} % of one core)", 4.0 / secs, secs / 4.0 * 100.0);
    assert!(y.len() == x.len() && 4.0 / secs > 20.0);
}
