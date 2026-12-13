//! The OD-3's second engine: the ten neural captures of a real OD-3 (./models/Boss OD-3 G1..G10.nam, not part of the repository; the tests that need them
//! pass without them) and the switch between them and the built-in overdrive.
use pedalz::nam::{Bank, Quality, OD3_FILES};
use pedalz::overdrive::{self, Overdrive};
use pedalz::params::{Params, P};
use std::f64::consts::PI;
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }
fn peak(s: &[f32]) -> f32 { s.iter().fold(0.0, |m, v| m.max(v.abs())) }
fn bank() -> Option<Arc<Bank>> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    if !OD3_FILES.iter().all(|f| d.join(f).exists()) { eprintln!("OD-3 model files not in ./models: skipping"); return None; }
    let b = Bank::load_files(&d, &OD3_FILES, Quality::Full);
    assert_eq!(b.count(), 10, "{:?}", b.notes);
    Some(Arc::new(b))
}
fn pluck(secs: f64, peak_level: f64) -> Vec<f32> {
    let n = (secs * FS) as usize;
    let mut x: Vec<f32> = (0..n).map(|i| {
        let t = i as f64 / FS;
        ((-3.0 * (t % 1.0)).exp() * ((2.0 * PI * 110.0 * t).sin() + 0.6 * (2.0 * PI * 165.0 * t).sin() + 0.4 * (2.0 * PI * 220.0 * t).sin() + 0.2 * (2.0 * PI * 330.0 * t).sin())) as f32
    }).collect();
    let m = peak(&x); for v in x.iter_mut() { *v *= peak_level as f32 / m; }
    x
}
fn od(bank: Option<Arc<Bank>>, set: impl Fn(&Params)) -> (Arc<Params>, Overdrive) {
    let p = Arc::new(Params::new());
    p.set(P::OdBypass, 0.0);
    set(&p);
    let o = Overdrive::with_bank(FS, p.clone(), bank);
    (p, o)
}
fn run(o: &mut Overdrive, x: &[f32]) -> Vec<f32> { let mut y = x.to_vec(); for c in y.chunks_mut(128) { o.process_in_place(c); } y }
fn step(y: &[f32]) -> f32 { y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max) }

#[test]
fn drive_picks_the_nearest_of_the_ten_recorded_positions() {
    assert_eq!(overdrive::capture_of(0.0), 0, "DRIVE at 0 uses the lowest capture, G1");
    assert_eq!(overdrive::capture_of(1.0), 9);
    for k in 1..=10 { assert_eq!(overdrive::capture_of(k as f64 / 10.0), k - 1); }
    assert_eq!(overdrive::capture_of(0.44), 3);
    assert_eq!(overdrive::capture_of(0.46), 4);
    let c: Vec<usize> = (0..=100).map(|i| overdrive::capture_of(i as f64 / 100.0)).collect();
    assert!(c.windows(2).all(|w| w[0] <= w[1]), "monotonic");
    assert_eq!(overdrive::tilt_db(0.5), 0.0);
    assert!((overdrive::tilt_db(1.0) - 6.0).abs() < 1e-12);
}

#[test]
fn without_files_or_with_the_switch_off_the_built_in_engine_is_what_you_get() {
    let x = pluck(2.0, 0.5);
    let (_, mut plain) = od(None, |_| {});                                   // no files at all
    let (_, mut a) = od(None, |p| p.set(P::OdNeural, 1.0));
    assert!(!a.neural_active());
    let (ya, yp) = (run(&mut a, &x), run(&mut plain, &x));
    assert_eq!(ya, yp, "switch on but no files: exactly the built-in engine");
    let Some(b) = bank() else { return };
    let (_, mut off) = od(Some(b), |p| p.set(P::OdNeural, 0.0));
    let (_, mut base) = od(None, |_| {});
    assert_eq!(run(&mut off, &x), run(&mut base, &x), "files present but the switch off: exactly the built-in engine");
}

#[test]
fn the_real_captures_are_used_bounded_and_differ_from_the_built_in() {
    let Some(b) = bank() else { return };
    let x = pluck(4.0, 0.5);
    let (_, mut n) = od(Some(b.clone()), |p| p.set(P::OdDrive, 0.5));
    let (_, mut bi) = od(Some(b.clone()), |p| { p.set(P::OdDrive, 0.5); p.set(P::OdNeural, 0.0); });
    let (yn, yb) = (run(&mut n, &x), run(&mut bi, &x));
    assert!(n.neural_active() && !bi.neural_active());
    let diff = yn[48000..].iter().zip(&yb[48000..]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(diff > 0.05, "the two engines must not be the same sound (max difference {diff})");
    println!("captured {:.1} dBFS rms, built-in {:.1}, clean {:.1}", db(rms(&yn[48000..])), db(rms(&yb[48000..])), db(rms(&x[48000..])));
    // every drive position and extreme knob settings: finite, never above full scale, and about as loud as the guitar (the captures set that)
    let clean = db(rms(&x[48000..]));
    for k in 1..=10 {
        let (_, mut o) = od(Some(b.clone()), |p| p.set(P::OdDrive, k as f64 / 10.0));
        let y = run(&mut o, &x);
        let l = db(rms(&y[48000..]));
        println!("G{k}: {:+.1} dB vs clean", l - clean);
        assert!(y.iter().all(|v| v.is_finite()) && peak(&y) <= 1.0);
        assert!(l - clean > -8.0 && l - clean < 8.0, "G{k}: {:+.1} dB vs the clean guitar", l - clean);
    }
    for (d, t, l) in [(1.0, 1.0, 1.0), (0.0, 0.0, 1.0), (1.0, 0.0, 1.0)] {
        let (_, mut o) = od(Some(b.clone()), |p| { p.set(P::OdDrive, d); p.set(P::OdTone, t); p.set(P::OdLevel, l); });
        let y = run(&mut o, &pluck(2.0, 1.0));
        assert!(y.iter().all(|v| v.is_finite()) && peak(&y) <= 1.0, "drive {d} tone {t} level {l}: {}", peak(&y));
    }
}

#[test]
fn level_and_tone_knobs_work_on_the_captures_too() {
    let Some(b) = bank() else { return };
    let x = pluck(4.0, 0.3);
    let at = |set: &dyn Fn(&Params)| { let (_, mut o) = od(Some(b.clone()), |p| set(p)); db(rms(&run(&mut o, &x)[48000..])) };
    let base = at(&|_| {});
    assert!((at(&|p| p.set(P::OdLevel, 1.0)) - base - 12.0).abs() < 1.0);
    assert!((at(&|p| p.set(P::OdLevel, 0.25)) - base + 12.0).abs() < 1.5);
    // TONE: +-6 dB at the fundamental of a quiet 3 kHz / 150 Hz sine (a tilt, whatever the model does to the sine)
    let gain = |f: f64, tone: f64| {
        let s: Vec<f32> = (0..96000).map(|i| (0.02 * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect();
        let (_, mut o) = od(Some(b.clone()), |p| p.set(P::OdTone, tone));
        let y = run(&mut o, &s);
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in y.iter().enumerate().skip(48000) { let w = 2.0 * PI * f * i as f64 / FS; re += *v as f64 * w.cos(); im += *v as f64 * w.sin(); }
        db((re * re + im * im).sqrt())
    };
    let (hb, hm, hd) = (gain(3000.0, 1.0), gain(3000.0, 0.5), gain(3000.0, 0.0));
    println!("TONE 10 / 0 at 3 kHz: {:+.1} / {:+.1} dB", hb - hm, hd - hm);
    assert!(hb - hm > 4.0 && hd - hm < -4.0);
}

#[test]
fn switching_engine_capture_or_bypass_does_not_click() {
    let Some(b) = bank() else { return };
    let x = pluck(10.0, 0.5);
    let cut = |y: &[f32], at: usize| step(&y[at..at + 24000]);
    let (_, mut quiet) = od(Some(b.clone()), |_| {});
    let base = run(&mut quiet, &x);
    let at = 1000 * 128;
    let s0 = cut(&base, at);
    // engine: neural -> built-in -> neural, drive moved, in the middle of the signal
    let (p, mut o) = od(Some(b.clone()), |_| {});
    let mut y = x.clone();
    for (n, c) in y.chunks_mut(128).enumerate() {
        if n == 1000 { p.set(P::OdNeural, 0.0); }
        if n == 2000 { p.set(P::OdNeural, 1.0); }
        if n == 2800 { p.set(P::OdDrive, 0.9); }
        o.process_in_place(c);
    }
    for (name, start) in [("engine off", 1000usize), ("engine on", 2000), ("drive change", 2800)] {
        let s = cut(&y, start * 128);
        println!("{name}: steepest step {s:.3} (no change there: {:.3})", cut(&base, start * 128));
        assert!(s < cut(&base, start * 128).max(s0).max(0.05) * 2.0 + 0.1, "{name} clicks: {s}");
    }
    // after the engine came back on and DRIVE moved the sound really is capture G9 (drive 0.9)
    let (_, mut g9) = od(Some(b), |p| p.set(P::OdDrive, 0.9));
    let want = run(&mut g9, &x);
    let tail = 9 * 48000..10 * 48000;
    let d = db(rms(&y[tail.clone()])) - db(rms(&want[tail]));
    assert!(d.abs() < 1.5, "after the changes it must be G9: {d:+.1} dB");
}

#[test]
fn the_neural_engine_is_cheap_enough_and_bypass_is_transparent() {
    let Some(b) = bank() else { return };
    let x = pluck(4.0, 0.5);
    let (_, mut o) = od(Some(b.clone()), |_| {});
    let t0 = std::time::Instant::now();
    let y = run(&mut o, &x);
    let secs = t0.elapsed().as_secs_f64();
    assert!(y.iter().all(|v| v.is_finite()));
    println!("OD-3 with captures: {:.0}x realtime ({:.1} % of one core)", 4.0 / secs, secs / 4.0 * 100.0);
    assert!(secs < 4.0 / 3.0);
    let p = Arc::new(Params::new());                         // OdBypass defaults to off
    let mut o = Overdrive::with_bank(FS, p, Some(b));
    assert_eq!(run(&mut o, &x), x, "bypassed: bit-exact passthrough");
}
