//! The MT-2 neural engine (captures of a real BOSS Metal Zone MT-2). The tests about names, voicings and falling back always run; the ones that need the
//! capture files use ./models and skip themselves without them (the files are not part of the repository).
use pedalz::dsp::MetalZone;
use pedalz::mt2neural::{self, group, parse_capture, voicing_index, voicing_value, MtBank};
use pedalz::params::{Params, P};
use std::f64::consts::PI;
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }

const NAMES: [&str; 19] = [
    "DRPS BOSS Metal Zone MT-2 Everything 12 0 clock.nam", "DRPS BOSS Metal Zone MT-2 L3 H12 M10 MF10 DIST12.2.nam",
    "DRPS BOSS Metal Zone MT-2 L5 H5 M5 MF5 DIST 10.nam", "DRPS BOSS Metal Zone MT-2 L5 H5 M5 MF5 DIST 3.nam", "DRPS BOSS Metal Zone MT-2 L5 H5 M5 MF5 DIST 8.nam",
    "DRPS BOSS Metal Zone MT-2 L6 H4 M4.8 MF 0 DIST 5.nam", "DRPS BOSS Metal Zone MT-2 L6 H4 M6 MF5 DIST10.nam", "DRPS BOSS Metal Zone MT-2 L6 H4 M6 MF5 DIST2.7.nam",
    "DRPS BOSS Metal Zone MT-2 L6 H4 M6 MF5 DIST2.7_1.nam", "DRPS BOSS Metal Zone MT-2 L6 H4 M6 MF5 DIST4.9.nam", "DRPS BOSS Metal Zone MT-2 L6 H4 M6 MF5 DIST6.nam",
    "DRPS BOSS Metal Zone MT-2 L8 H3.8 M10 MF 5.5 DIST 10.nam", "DRPS BOSS Metal Zone MT-2 L8 H3.8 M10 MF 5.5 DIST 3.nam", "DRPS BOSS Metal Zone MT-2 L8 H3.8 M10 MF 5.5 DIST 4.nam",
    "DRPS BOSS Metal Zone MT-2 L8 H3.8 M10 MF 5.5 DIST 6.nam", "DRPS BOSS Metal Zone MT-2 L9 H7 M7 MF 7.8 DIST 10.nam", "DRPS BOSS Metal Zone MT-2 L9 H7 M7 MF 7.8 DIST 3.nam",
    "DRPS BOSS Metal Zone MT-2 L9 H7 M7 MF 7.8 DIST 5.nam", "DRPS BOSS Metal Zone MT-2 L9 H7 M7 MF 7.8 DIST 7.8.nam",
];

#[test]
fn file_names_are_read_as_a_voicing_and_a_dist_number() {
    let c = parse_capture("DRPS BOSS Metal Zone MT-2 L8 H3.8 M10 MF 5.5 DIST 4.nam");
    assert_eq!((c.voicing.as_str(), c.dist, c.label.as_str()), ("L8 H3.8 M10 MF5.5", Some(4.0), "L8 H3.8 M10 MF 5.5 DIST 4"));
    assert_eq!(parse_capture("DRPS BOSS Metal Zone MT-2 L6 H4 M6 MF5 DIST2.7_1.nam").dist, Some(2.7));
    assert_eq!(parse_capture("DRPS BOSS Metal Zone MT-2 L6 H4 M6 MF5 DIST10.nam").dist, Some(10.0));
    assert_eq!(parse_capture("DRPS BOSS Metal Zone MT-2 L3 H12 M10 MF10 DIST12.2.nam").dist, Some(12.2));
    assert_eq!(parse_capture("DRPS BOSS Metal Zone MT-2 L6 H4 M4.8 MF 0 DIST 5.nam").voicing, "L6 H4 M4.8 MF0");
    let n = parse_capture("DRPS BOSS Metal Zone MT-2 Everything 12 0 clock.nam");
    assert_eq!((n.voicing.as_str(), n.dist), (mt2neural::NOON, Some(5.0)));
    let odd = parse_capture("Something MT-2 weird.nam");
    assert_eq!((odd.dist, odd.voicing.as_str()), (None, "weird"));
}

#[test]
fn the_nineteen_files_make_six_voicings_noon_first() {
    let caps: Vec<_> = NAMES.iter().map(|n| parse_capture(n)).collect();
    let g = group(&caps);
    let names: Vec<&str> = g.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["L5 H5 M5 MF5", "L3 H12 M10 MF10", "L6 H4 M4.8 MF0", "L6 H4 M6 MF5", "L8 H3.8 M10 MF5.5", "L9 H7 M7 MF7.8"]);
    assert_eq!(g.iter().map(|v| v.caps.len()).collect::<Vec<_>>(), [4, 1, 1, 5, 4, 4]);
    // each voicing lists its captures by DIST
    for v in &g { let d: Vec<f64> = v.caps.iter().map(|&i| caps[i].dist.unwrap()).collect(); assert!(d.windows(2).all(|w| w[0] <= w[1]), "{d:?}"); }
}

#[test]
fn dist_picks_the_nearest_capture_of_the_voicing() {
    let caps: Vec<_> = NAMES.iter().map(|n| parse_capture(n)).collect();
    let g = group(&caps);
    let want = |v: usize, knob: f64| caps[mt2neural::pick(&g[v], &caps, knob)].dist.unwrap();
    assert_eq!(want(3, 0.0), 2.7);
    assert_eq!(want(3, 0.3), 2.7);
    assert_eq!(want(3, 0.45), 4.9);
    assert_eq!(want(3, 0.6), 6.0);
    assert_eq!(want(3, 1.0), 10.0);
    assert_eq!(want(4, 0.45), 4.0);
    assert_eq!(want(1, 0.0), 12.2, "a voicing of one capture always plays it");
    assert_eq!(want(0, 0.5), 5.0, "the all-noon capture is DIST 5 of the noon voicing");
}

#[test]
fn the_voicing_knob_round_trips() {
    for n in 1..=7 { for i in 0..n { assert_eq!(voicing_index(voicing_value(i, n), n), i, "{i} of {n}"); } }
    assert_eq!(voicing_index(0.0, 6), 0);
}

#[test]
fn the_capture_files_are_not_offered_as_amps() {
    assert!(mt2neural::is_capture_file(NAMES[3]));
    assert!(!mt2neural::is_capture_file("[AMP] JCM2203-HI+ 13 Yellow Stones - Clean.nam"));
    assert!(!mt2neural::is_capture_file("Boss OD-3 G1.nam"));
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
fn board(mt: Option<Arc<MtBank>>, set: impl Fn(&Params)) -> (Arc<Params>, MetalZone) {
    let p = Arc::new(Params::new());
    p.set(P::Bypass, 0.0);
    set(&p);
    let z = MetalZone::with_captures(FS, p.clone(), mt);
    (p, z)
}
fn run(z: &mut MetalZone, x: &[f32]) -> Vec<f32> { let mut y = vec![0.0; x.len()]; for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) { z.process(i, o); } y }

fn bank() -> Option<Arc<MtBank>> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    match MtBank::from_dir(&d) { Some(b) => Some(Arc::new(b)), None => { eprintln!("MT-2 capture files not in ./models: skipping"); None } }
}

#[test]
fn without_captures_the_switch_changes_nothing() {
    let x = guitar(1.0, 0.3);
    let (_, mut a) = board(None, |p| p.set(P::MtNeural, 1.0));
    let (_, mut b) = board(None, |p| p.set(P::MtNeural, 0.0));
    assert!(!a.neural_active());
    assert_eq!(run(&mut a, &x), run(&mut b, &x));
}

#[test]
fn the_real_captures_load_and_are_heard_when_wanted() {
    let Some(b) = bank() else { return };
    assert!(b.caps.len() >= 19, "{:?}", b.bank.notes);
    let x = guitar(3.0, 0.3);
    let (_, mut neural) = board(Some(b.clone()), |p| p.set(P::MtNeural, 1.0));
    let (_, mut built) = board(Some(b.clone()), |p| p.set(P::MtNeural, 0.0));
    assert!(neural.neural_active() && !built.neural_active());
    let (yn, yb) = (run(&mut neural, &x), run(&mut built, &x));
    let diff = yn.iter().zip(&yb).map(|(a, b)| (a - b).abs() as f64).sum::<f64>() / yn.len() as f64;
    eprintln!("neural rms {:.1} dB, built-in rms {:.1} dB, mean |diff| {diff:.4}", db(rms(&yn[48000..])), db(rms(&yb[48000..])));
    assert!(diff > 0.01, "the two engines should sound different");
    assert!(yn.iter().all(|v| v.is_finite() && v.abs() < 1.0));
}

#[test]
fn levels_of_every_capture_for_calibration() {
    let Some(b) = bank() else { return };
    let x = guitar(2.0, 0.3);
    let (_, mut built) = board(None, |_| {});
    let yb = run(&mut built, &x);
    eprintln!("built-in at defaults: {:.1} dB rms (input {:.1})", db(rms(&yb[24000..])), db(rms(&x[24000..])));
    let mut all = vec![];
    for (i, c) in b.caps.iter().enumerate() {
        let v = b.voicings.iter().position(|g| g.caps.contains(&i)).unwrap();
        let (_, mut z) = board(Some(b.clone()), |p| { p.set(P::MtNeural, 1.0); p.set(P::MtVoicing, voicing_value(v, b.voicings.len())); p.set(P::Dist, (c.dist.unwrap_or(5.0) / 10.0).min(1.0)); p.set(P::Trim, 0.4); });
        let got = &b.caps[z.wanted_capture()];
        assert!(got.voicing == c.voicing && got.dist == c.dist, "{} -> {}", c.label, got.label);   // two files with the same DIST are the same pick
        let y = run(&mut z, &x);
        let l = db(rms(&y[24000..]));
        eprintln!("{:42} {:6.1} dB rms", c.label, l);
        assert!(l > -60.0 && l < 0.0, "{} {l}", c.label);
        all.push(l);
    }
    eprintln!("mean over captures: {:.1} dB", all.iter().sum::<f64>() / all.len() as f64);
}

#[test]
fn dist_and_voicing_switch_captures_without_clicks() {
    let Some(b) = bank() else { return };
    let x = guitar(6.0, 0.3);
    let (p, mut z) = board(Some(b.clone()), |p| { p.set(P::MtNeural, 1.0); p.set(P::Dist, 0.3); });
    let first = z.wanted_capture();
    let mut y = vec![0.0f32; x.len()];
    for (n, (i, o)) in x.chunks(128).zip(y.chunks_mut(128)).enumerate() {
        if n == 400 { p.set(P::Dist, 0.9); }
        if n == 800 { p.set(P::MtVoicing, voicing_value(4, b.voicings.len())); }
        z.process(i, o);
    }
    assert_ne!(z.wanted_capture(), first);
    // the biggest sample-to-sample step after the change must stay within what the guitar-played model itself does (no jump of a different size)
    let steps = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let settled = steps(&y[48000..96000]).max(steps(&y[200000..]));
    let around = steps(&y[400 * 128..400 * 128 + 24000]).max(steps(&y[800 * 128..800 * 128 + 24000]));
    eprintln!("largest step settled {settled:.3}, around the changes {around:.3}");
    assert!(around < settled * 1.6 + 0.02, "{around} vs {settled}");
}

#[test]
fn the_engine_switch_and_the_bypass_do_not_click_and_off_is_the_dry_signal() {
    let Some(b) = bank() else { return };
    let x = guitar(5.0, 0.3);
    let (p, mut z) = board(Some(b.clone()), |p| { p.set(P::MtNeural, 0.0); });
    let mut y = vec![0.0f32; x.len()];
    for (n, (i, o)) in x.chunks(128).zip(y.chunks_mut(128)).enumerate() {
        if n == 500 { p.set(P::MtNeural, 1.0); }
        z.process(i, o);
    }
    assert!(z.neural_active());
    let steps = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let settled = steps(&y[200000..]).max(steps(&y[24000..48000]));
    let around = steps(&y[500 * 128..500 * 128 + 24000]);
    eprintln!("engine switch: settled step {settled:.3}, around {around:.3}");
    assert!(around < settled * 1.6 + 0.02);
    let (_, mut off) = board(Some(b), |p| { p.set(P::MtNeural, 1.0); p.set(P::Bypass, 1.0); });
    let z = run(&mut off, &x);
    assert!(z.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-6), "bypassed = dry");
}

#[test]
fn the_neural_engine_is_cheap_enough() {
    let Some(b) = bank() else { return };
    let x = guitar(10.0, 0.3);
    let (_, mut z) = board(Some(b), |p| p.set(P::MtNeural, 1.0));
    let t = std::time::Instant::now();
    let _ = run(&mut z, &x);
    let rt = 10.0 / t.elapsed().as_secs_f64();
    let (_, mut bi) = board(None, |_| {});
    let t = std::time::Instant::now();
    let _ = run(&mut bi, &x);
    let rt_bi = 10.0 / t.elapsed().as_secs_f64();
    eprintln!("MT-2 neural + built-in: {rt:.0}x realtime; built-in alone: {rt_bi:.0}x");
    assert!(rt > 3.0, "{rt}");   // a loose bound: the test machine is shared; the figure printed above is the measurement
}
