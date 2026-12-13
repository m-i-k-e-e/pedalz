//! The TS10 tube screamer (neural captures of a real Ibanez TS10). Tests that need the model files use ./models and pass without them
//! (the files are not part of the repository); the ones about falling back without models always run.
use pedalz::nam::{Bank, Quality, TS10_FILES};
use pedalz::params::{Params, P};
use pedalz::ts10::{self, Ts10};
use std::f64::consts::PI;
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }
fn peak(s: &[f32]) -> f32 { s.iter().fold(0.0, |m, v| m.max(v.abs())) }

fn bank() -> Option<Arc<Bank>> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    if !TS10_FILES.iter().all(|f| d.join(f).exists()) { eprintln!("TS10 model files not in ./models: skipping"); return None; }
    let b = Bank::load_files(&d, &TS10_FILES, Quality::Full);
    assert_eq!(b.count(), 3, "{:?}", b.notes);
    Some(Arc::new(b))
}
/// A guitar-like signal: a plucked chord-ish mix with a decaying envelope, `peak` as its highest sample.
fn pluck(secs: f64, peak_level: f64) -> Vec<f32> {
    let n = (secs * FS) as usize;
    let mut x: Vec<f32> = (0..n).map(|i| {
        let t = i as f64 / FS;
        let env = (-3.0 * (t % 1.0)).exp();
        (env * ((2.0 * PI * 110.0 * t).sin() + 0.6 * (2.0 * PI * 165.0 * t).sin() + 0.4 * (2.0 * PI * 220.0 * t).sin() + 0.2 * (2.0 * PI * 330.0 * t).sin())) as f32
    }).collect();
    let m = peak(&x); for v in x.iter_mut() { *v *= (peak_level as f32) / m; }
    x
}
fn pedal(bank: Option<Arc<Bank>>, set: impl Fn(&Params)) -> (Arc<Params>, Ts10) {
    let p = Arc::new(Params::new());
    p.set(P::TsBypass, 0.0);
    set(&p);
    let t = Ts10::with_bank(FS, p.clone(), bank);
    (p, t)
}
fn run(t: &mut Ts10, x: &[f32]) -> Vec<f32> { let mut y = x.to_vec(); for c in y.chunks_mut(128) { t.process_in_place(c); } y }
fn level_of(b: &Arc<Bank>, x: &[f32], set: impl Fn(&Params)) -> f64 {
    let (_, mut t) = pedal(Some(b.clone()), set);
    let y = run(&mut t, x);
    db(rms(&y[48000..]))
}

#[test]
fn without_model_files_the_built_in_circuit_plays_and_the_setting_does_nothing() {
    let x = pluck(2.0, 0.5);
    let (_, mut t) = pedal(None, |p| p.set(P::TsLevel, 0.9));
    assert!(!t.uses_model() && !t.neural_active());
    let y = run(&mut t, &x);
    assert!(y != x && y.iter().all(|v| v.is_finite()), "no model: the circuit processes the signal");
    // SETTING only picks a capture: the circuit sounds the same whatever it is
    let a = { let (_, mut t) = pedal(None, |p| p.set(P::TsSetting, 0.0)); run(&mut t, &x) };
    let b = { let (_, mut t) = pedal(None, |p| p.set(P::TsSetting, 1.0)); run(&mut t, &x) };
    assert_eq!(a, b);
    // the engine switch is not needed to get the circuit
    let c = { let (_, mut t) = pedal(None, |p| p.set(P::TsNeural, 0.0)); run(&mut t, &x) };
    assert_eq!(a, c);
}

#[test]
fn setting_knobs_are_consistent() {
    for i in 0..3 { assert_eq!(ts10::setting_of(ts10::setting_value(i)), i); }
    assert_eq!(ts10::setting_of(-1.0), 0);
    assert_eq!(ts10::setting_of(7.0), 2);
    assert_eq!(ts10::SETTINGS.len(), 3);
    assert_eq!(ts10::SETTING_NOTES.len(), 3);
    assert!((ts10::input_db(0.5)).abs() < 1e-12 && (ts10::input_db(1.0) - 12.0).abs() < 1e-12 && (ts10::input_db(0.0) + 12.0).abs() < 1e-12);
    assert_eq!(ts10::tone_db(0.5), 0.0);
}

#[test]
fn bypassed_the_pedal_is_transparent() {
    let Some(b) = bank() else { return };
    let x = pluck(2.0, 0.5);
    let p = Arc::new(Params::new());                         // TsBypass defaults to 1 (off)
    let mut t = Ts10::with_bank(FS, p, Some(b));
    let y = run(&mut t, &x);
    assert_eq!(x, y, "bypassed: bit-exact passthrough");
}

#[test]
fn captures_are_loud_enough_bounded_and_clip_like_an_overdrive() {
    let Some(b) = bank() else { return };
    let x = pluck(4.0, 0.5);
    let clean = db(rms(&x[48000..]));
    let noon = level_of(&b, &x, |p| p.set(P::TsSetting, 0.0));
    let d10 = level_of(&b, &x, |p| p.set(P::TsSetting, 0.5));
    let d9l3 = level_of(&b, &x, |p| p.set(P::TsSetting, 1.0));
    println!("clean {clean:.1}  noon {noon:+.1}  d10 {d10:+.1}  d9l3 {d9l3:+.1} (dBFS rms)");
    assert!((noon - clean).abs() < 3.0, "NOON should sit near the bypassed level, got {:+.1} dB", noon - clean);
    assert!((d10 - clean).abs() < 3.0, "D10 should sit near the bypassed level, got {:+.1} dB", d10 - clean);
    assert!(d9l3 - noon > 3.0 && d9l3 - noon < 9.0, "D9 L3 has the level knob at 3 o'clock: a boost over noon, got {:+.1}", d9l3 - noon);
    // it is an overdrive: 12 dB more in gives much less than 12 dB more out
    let hotter = pluck(4.0, 1.0);
    let hot_out = level_of(&b, &hotter, |p| p.set(P::TsSetting, 0.0));
    let step = hot_out - noon;
    println!("+6 dB in -> {step:+.1} dB out");
    assert!(step > 0.5 && step < 5.0, "+6 dB in must compress (got {step:+.1} dB out)");
    // and the output never exceeds full scale, whatever the knobs
    for (s, i, l) in [(0.0, 1.0, 1.0), (1.0, 1.0, 1.0), (0.5, 0.0, 1.0)] {
        let (_, mut t) = pedal(Some(b.clone()), |p| { p.set(P::TsSetting, s); p.set(P::TsInput, i); p.set(P::TsLevel, l); });
        let y = run(&mut t, &pluck(2.0, 1.0));
        assert!(y.iter().all(|v| v.is_finite()) && peak(&y) <= 1.0, "setting {s} input {i} level {l}: peak {}", peak(&y));
    }
}

#[test]
fn level_input_and_tone_knobs_do_what_they_say() {
    let Some(b) = bank() else { return };
    let x = pluck(4.0, 0.3);
    let base = level_of(&b, &x, |_| {});
    let lvl10 = level_of(&b, &x, |p| p.set(P::TsLevel, 1.0));
    let lvl25 = level_of(&b, &x, |p| p.set(P::TsLevel, 0.25));
    println!("LEVEL 10: {:+.1} dB, LEVEL 2.5: {:+.1} dB", lvl10 - base, lvl25 - base);
    assert!((lvl10 - base - 12.0).abs() < 1.0 && (lvl25 - base + 12.0).abs() < 1.5);
    let in_hi = level_of(&b, &x, |p| p.set(P::TsInput, 1.0));
    let in_lo = level_of(&b, &x, |p| p.set(P::TsInput, 0.0));
    assert!(in_hi > base + 1.0 && in_lo < base - 3.0, "INPUT: {:+.1} / {:+.1} dB", in_hi - base, in_lo - base);
    // TONE is a tilt after the model: measure it at the fundamental of a quiet sine, once low (150 Hz) and once high (3 kHz).
    let tone_gain = |f: f64, tone: f64| {
        let sine: Vec<f32> = (0..96000).map(|i| (0.02 * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect();
        let (_, mut t) = pedal(Some(b.clone()), |p| p.set(P::TsTone, tone));
        let y = run(&mut t, &sine);
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in y.iter().enumerate().skip(48000) { let w = 2.0 * PI * f * i as f64 / FS; re += *v as f64 * w.cos(); im += *v as f64 * w.sin(); }
        db((re * re + im * im).sqrt())
    };
    let (lo_dark, lo_mid, lo_bright) = (tone_gain(150.0, 0.0), tone_gain(150.0, 0.5), tone_gain(150.0, 1.0));
    let (hi_dark, hi_mid, hi_bright) = (tone_gain(3000.0, 0.0), tone_gain(3000.0, 0.5), tone_gain(3000.0, 1.0));
    println!("TONE 0/5/10 at 150 Hz: {:+.1}/0/{:+.1} dB; at 3 kHz: {:+.1}/0/{:+.1} dB", lo_dark - lo_mid, lo_bright - lo_mid, hi_dark - hi_mid, hi_bright - hi_mid);
    assert!(hi_bright - hi_mid > 4.0 && hi_dark - hi_mid < -4.0, "TONE must open and close the highs");
    assert!(lo_bright - lo_mid < -4.0 && lo_dark - lo_mid > 4.0, "and tilt the lows the other way");
}

#[test]
fn switching_capture_does_not_click_and_every_capture_is_reachable() {
    let Some(b) = bank() else { return };
    let x = pluck(6.0, 0.5);
    let (p, mut t) = pedal(Some(b.clone()), |_| {});
    let mut y = x.clone();
    for (n, c) in y.chunks_mut(128).enumerate() {
        if n == 1000 { p.set(P::TsSetting, 1.0); }
        t.process_in_place(c);
    }
    let step = |y: &[f32]| y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let (_, mut t0) = pedal(Some(b.clone()), |_| {});
    let base = run(&mut t0, &x);
    let around = 1000 * 128..1000 * 128 + 24000;
    let (s, s0) = (step(&y[around.clone()]), step(&base[around]));
    println!("steepest step around the switch: {s:.3} (no switch: {s0:.3})");
    assert!(s < s0.max(0.05) * 2.0 + 0.05, "the capture change clicks: {s} vs {s0}");
    // after the change it is really the other capture
    let (_, mut t1) = pedal(Some(b), |p| p.set(P::TsSetting, 1.0));
    let want = run(&mut t1, &x);
    let tail = 5 * 48000..6 * 48000;
    let d = db(rms(&y[tail.clone()])) - db(rms(&want[tail]));
    assert!(d.abs() < 1.5, "after the switch the level must be the new capture's: {d:+.1} dB");
}

#[test]
fn the_whole_pedal_is_cheap_enough() {
    let Some(b) = bank() else { return };
    let x = pluck(4.0, 0.5);
    let (_, mut t) = pedal(Some(b), |_| {});
    let t0 = std::time::Instant::now();
    let y = run(&mut t, &x);
    let secs = t0.elapsed().as_secs_f64();
    assert!(y.iter().all(|v| v.is_finite()));
    println!("TS10: {:.0}x realtime ({:.1} % of one core)", 4.0 / secs, secs / 4.0 * 100.0);
    assert!(secs < 4.0 / 3.0, "must run at least 3x faster than realtime: took {secs:.2} s for 4 s");
}
