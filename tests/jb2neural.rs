//! The JB-2 neural engine (captures of a real BOSS JB-2 Angry Driver). The tests about names, picking and falling back always run; the ones that need the capture
//! files use ./models and skip themselves without them (the files are not part of the repository).
use pedalz::jb2::{self, Jb2, MODE_AC, MODE_AC_BD, MODE_BD, MODE_BD_AC, MODE_PARALLEL};
use pedalz::jb2neural::{self, clock_fraction, parse_capture, Capture, JbBank};
use pedalz::nam::Bank;
use pedalz::params::{Params, P};
use std::f64::consts::PI;
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }

const NAMES: [&str; 12] = [
    "JB-2 - Boss - Boss L12 T12 D1200.nam", "JB-2 - Boss - Boss L12 T12 D130.nam", "JB-2 - Boss - Boss L12 T12 D3.nam",
    "JB-2 - Boss-JHS 1 - Boss L1, T1, D7. JHS L12, T12, D12.nam", "JB-2 - Boss-JHS 2 - Boss L1, T3, D7. JHS L12, T12, D12.nam",
    "JB-2 - JHS 1 - JHS L12, T12, D12.nam", "JB-2 - JHS 2 - JHS L12, T3, D12.nam", "JB-2 - JHS 3 - JHS L12, T12, D130.nam", "JB-2 - JHS 4 - JHS L12, T3, D130.nam",
    "JB-2 - JHS-Boss - Boss L1, T12, D7. JHS L12, T12, D12.nam",
    "JB-2 - Parallel 2 - Boss L12, T130, D130. JHS L12, T2, D130.nam", "JB-2 - Parallel - Boss L130, T12, D130. JHS L12, T12, D1.nam",
];

fn caps() -> Vec<Capture> { NAMES.iter().map(|n| parse_capture(n).unwrap_or_else(|| panic!("{n}"))).collect() }
fn synthetic() -> JbBank { JbBank::from_caps(Arc::new(Bank { models: vec![], dir: PathBuf::new(), notes: vec![] }), caps()) }
fn close(a: f64, b: f64) -> bool { (a - b).abs() < 1e-9 }

#[test]
fn clock_positions_become_dial_fractions() {
    for (s, v) in [("12", 0.5), ("1200", 0.5), ("130", 0.65), ("1", 0.6), ("2", 0.7), ("3", 0.8), ("7", 0.0), ("5", 1.0), ("9", 0.2)] {
        assert!(close(clock_fraction(s).unwrap(), v), "{s} -> {:?}", clock_fraction(s));
    }
    assert_eq!(clock_fraction(""), None);
    assert_eq!(clock_fraction("x"), None);
    assert_eq!(clock_fraction("13"), None);
    assert_eq!(clock_fraction("1275"), None);
}

#[test]
fn the_twelve_names_are_read_as_a_mode_and_knob_positions() {
    let c = caps();
    let modes: Vec<usize> = c.iter().map(|c| c.mode).collect();
    assert_eq!(modes, [MODE_BD, MODE_BD, MODE_BD, MODE_BD_AC, MODE_BD_AC, MODE_AC, MODE_AC, MODE_AC, MODE_AC, MODE_AC_BD, MODE_PARALLEL, MODE_PARALLEL]);
    // Boss alone: drive 12, 1:30, 3; tone and level at 12; no JHS side
    assert_eq!(c[0].bd.map(|s| s.map(|v| (v * 100.0).round() as i32)), Some([50, 50, 50]));
    assert_eq!(c[1].bd.unwrap()[0], 0.65);
    assert_eq!(c[2].bd.unwrap()[0], 0.8);
    assert!(c[0].ac.is_none());
    // JHS alone: no Boss side
    assert!(c[5].bd.is_none());
    assert_eq!(c[8].ac.map(|s| s.map(|v| (v * 100.0).round() as i32)), Some([65, 80, 50]));
    // Boss into JHS: Boss L1 T1 D7 = (drive 0, tone 0.6, level 0.6); JHS all at noon
    assert_eq!(c[3].bd.map(|s| s.map(|v| (v * 100.0).round() as i32)), Some([0, 60, 60]));
    assert_eq!(c[3].ac.map(|s| s.map(|v| (v * 100.0).round() as i32)), Some([50, 50, 50]));
    // parallel: JHS D1 = 0.6; Boss L130 = level 0.65
    assert_eq!(c[11].ac.unwrap()[0], 0.6);
    assert_eq!(c[11].bd.unwrap()[2], 0.65);
    assert_eq!(c[10].bd.unwrap()[1], 0.65);
    assert_eq!(c[10].ac.unwrap()[1], 0.7);
    assert!(parse_capture("JB-2 - Weird - nothing.nam").is_none());
    assert!(parse_capture("JB-2 - Boss - Boss L12 T12.nam").is_none(), "a side without a DRIVE is refused");
}

#[test]
fn only_the_knobs_that_differ_between_captures_pick_one() {
    let b = synthetic();
    assert_eq!(b.varying(MODE_BD), [true, false, false, false]);
    assert_eq!(b.varying(MODE_AC), [false, false, true, true]);
    assert_eq!(b.varying(MODE_BD_AC), [false, true, false, false]);
    assert_eq!(b.varying(MODE_AC_BD), [false; 4]);
    assert_eq!(b.varying(MODE_PARALLEL), [false, true, true, true]);
}

#[test]
fn the_nearest_capture_is_picked() {
    let b = synthetic();
    let drive = |k: f64| b.caps[b.pick(MODE_BD, [k, 0.5, 0.5, 0.5]).unwrap()].bd.unwrap()[0];
    assert_eq!((drive(0.0), drive(0.55), drive(0.62), drive(0.75), drive(1.0)), (0.5, 0.5, 0.65, 0.8, 0.8));
    // Angry Charlie: tone and drive both count; the other side's knobs do not
    let ac = |d: f64, t: f64| { let c = &b.caps[b.pick(MODE_AC, [0.0, 0.0, d, t]).unwrap()]; (c.ac.unwrap()[0], c.ac.unwrap()[1]) };
    assert_eq!(ac(0.5, 0.5), (0.5, 0.5));
    assert_eq!(ac(0.5, 0.8), (0.5, 0.8));
    assert_eq!(ac(0.65, 0.5), (0.65, 0.5));
    assert_eq!(ac(1.0, 1.0), (0.65, 0.8));
    // series: Boss tone 0.6 or 0.8; a mode with one capture always plays it; parallel picks the nearer of its two
    let s = |t: f64| b.caps[b.pick(MODE_BD_AC, [0.0, t, 0.5, 0.5]).unwrap()].label.clone();
    assert!(s(0.5).starts_with("Boss-JHS 1") && s(0.9).starts_with("Boss-JHS 2"));
    assert!(b.caps[b.pick(MODE_AC_BD, [0.9, 0.9, 0.9, 0.9]).unwrap()].label.starts_with("JHS-Boss"));
    assert!(b.caps[b.pick(MODE_PARALLEL, [0.5, 0.5, 0.6, 0.5]).unwrap()].label.starts_with("Parallel -"));
    assert!(b.caps[b.pick(MODE_PARALLEL, [0.5, 0.65, 0.65, 0.7]).unwrap()].label.starts_with("Parallel 2"));
    // a mode without a capture has none to pick
    let partial = JbBank::from_caps(b.bank.clone(), b.caps.iter().filter(|c| c.mode != MODE_AC).cloned().collect());
    assert_eq!(partial.pick(MODE_AC, [0.5; 4]), None);
}

#[test]
fn level_comes_from_the_side_heard_last() {
    assert_eq!(jb2neural::level_param(MODE_BD), P::JbBdLevel);
    assert_eq!(jb2neural::level_param(MODE_AC), P::JbAcLevel);
    assert_eq!(jb2neural::level_param(MODE_BD_AC), P::JbAcLevel);
    assert_eq!(jb2neural::level_param(MODE_AC_BD), P::JbBdLevel);
    assert!(jb2neural::is_capture_file(NAMES[0]));
    assert!(!jb2neural::is_capture_file("[AMP] JCM2203.nam") && !jb2neural::is_capture_file("Boss OD-3 G1.nam"));
}

fn guitar(secs: f64, peak: f64) -> Vec<f32> {
    let n = (secs * FS) as usize;
    let mut x: Vec<f32> = (0..n).map(|i| {
        let t = i as f64 / FS;
        let env = (-3.0 * (t % 1.0)).exp();
        (env * ((2.0 * PI * 110.0 * t).sin() + 0.6 * (2.0 * PI * 165.0 * t).sin() + 0.4 * (2.0 * PI * 220.0 * t).sin() + 0.2 * (2.0 * PI * 330.0 * t).sin())) as f32
    }).collect();
    let m = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    for v in x.iter_mut() { *v *= peak as f32 / m; }
    x
}
fn pedal(jb: Option<Arc<JbBank>>, set: impl Fn(&Params)) -> (Arc<Params>, Jb2) {
    let p = Arc::new(Params::new());
    p.set(P::JbBypass, 0.0);
    set(&p);
    let z = Jb2::with_captures(FS, p.clone(), jb);
    (p, z)
}
fn run(z: &mut Jb2, x: &[f32]) -> Vec<f32> { let mut y = x.to_vec(); for c in y.chunks_mut(128) { z.process_in_place(c); } y }
fn bank() -> Option<Arc<JbBank>> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    match JbBank::from_dir(&d) { Some(b) => Some(Arc::new(b)), None => { eprintln!("JB-2 capture files not in ./models: skipping"); None } }
}

#[test]
fn without_captures_the_switch_changes_nothing() {
    let x = guitar(1.0, 0.3);
    let (_, mut a) = pedal(None, |p| p.set(P::JbNeural, 1.0));
    let (_, mut b) = pedal(None, |p| p.set(P::JbNeural, 0.0));
    assert!(!a.neural_active());
    assert_eq!(run(&mut a, &x), run(&mut b, &x));
}

#[test]
fn the_real_captures_load_and_are_heard_in_every_mode() {
    let Some(b) = bank() else { return };
    assert!(b.caps.len() >= 12, "{:?}", b.bank.notes);
    let x = guitar(3.0, 0.3);
    for mode in 0..5 {
        let (_, mut neural) = pedal(Some(b.clone()), |p| { p.set(P::JbNeural, 1.0); p.set(P::JbMode, jb2::mode_value(mode)); });
        let (_, mut built) = pedal(Some(b.clone()), |p| { p.set(P::JbNeural, 0.0); p.set(P::JbMode, jb2::mode_value(mode)); });
        assert!(neural.neural_active() && !built.neural_active(), "mode {mode}");
        let (yn, yb) = (run(&mut neural, &x), run(&mut built, &x));
        let diff = yn.iter().zip(&yb).map(|(a, b)| (a - b).abs() as f64).sum::<f64>() / yn.len() as f64;
        eprintln!("{:14} neural {:6.1} dB rms, built-in {:6.1} dB rms, mean |diff| {diff:.4}", jb2::MODES[mode], db(rms(&yn[48000..])), db(rms(&yb[48000..])));
        assert!(diff > 0.01, "mode {mode}: the two engines should sound different");
        assert!(yn.iter().all(|v| v.is_finite() && v.abs() < 1.0));
    }
}

#[test]
fn levels_of_every_capture_for_calibration() {
    let Some(b) = bank() else { return };
    let x = guitar(2.0, 0.3);
    let input = db(rms(&x[24000..]));
    let mut all = vec![];
    for (i, c) in b.caps.iter().enumerate() {
        let (_, mut z) = pedal(Some(b.clone()), |p| {
            p.set(P::JbNeural, 1.0); p.set(P::JbMode, jb2::mode_value(c.mode));
            let d = c.dims();
            for (k, prm) in jb2neural::DIM_PARAMS.iter().enumerate() { if let Some(v) = d[k] { p.set(*prm, v); } }
        });
        assert_eq!(z.wanted_capture(), Some(i), "{}", c.label);
        let l = db(rms(&run(&mut z, &x)[24000..]));
        eprintln!("{:68} {:6.1} dB rms ({:+.1} against the guitar)", c.label, l, l - input);
        assert!(l > -60.0 && l < 0.0, "{} {l}", c.label);
        all.push(l - input);
    }
    eprintln!("mean over captures: {:+.1} dB against the guitar ({input:.1} dB rms)", all.iter().sum::<f64>() / all.len() as f64);
}

#[test]
fn changing_mode_knobs_and_engine_does_not_click() {
    let Some(b) = bank() else { return };
    let x = guitar(8.0, 0.3);
    let (p, mut z) = pedal(Some(b), |p| { p.set(P::JbNeural, 0.0); p.set(P::JbBdDrive, 0.5); });
    let mut y = vec![0.0f32; x.len()];
    let steps = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    for (n, (i, o)) in x.chunks(128).zip(y.chunks_mut(128)).enumerate() {
        if n == 300 { p.set(P::JbNeural, 1.0); }
        if n == 600 { p.set(P::JbBdDrive, 0.8); }
        if n == 900 { p.set(P::JbMode, jb2::mode_value(MODE_PARALLEL)); }
        o.copy_from_slice(i);
        z.process_in_place(o);
    }
    let settled = steps(&y[100000..120000]).max(steps(&y[20000..40000]));
    let around: Vec<f32> = [300, 600, 900].iter().map(|n| steps(&y[n * 128..n * 128 + 24000])).collect();
    eprintln!("largest step settled {settled:.3}, around the engine / drive / mode changes {around:?}");
    for a in around { assert!(a < settled * 1.6 + 0.02, "{a} vs {settled}"); }
}

#[test]
fn bypassed_is_the_dry_signal_and_it_is_cheap_enough() {
    let Some(b) = bank() else { return };
    let x = guitar(10.0, 0.3);
    let (_, mut off) = pedal(Some(b.clone()), |p| { p.set(P::JbNeural, 1.0); p.set(P::JbBypass, 1.0); });
    let z = run(&mut off, &x);
    assert!(z.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-6), "bypassed = dry");
    let (_, mut z) = pedal(Some(b), |p| p.set(P::JbNeural, 1.0));
    let t = std::time::Instant::now();
    let _ = run(&mut z, &x);
    let rt = 10.0 / t.elapsed().as_secs_f64();
    eprintln!("JB-2 neural + built-in: {rt:.0}x realtime");
    assert!(rt > 3.0, "{rt}");
}
