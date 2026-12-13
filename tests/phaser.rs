//! Behavioural tests for the phaser, checked against an independent analytic model of the all-pass cascade.
use pedalz::params::{Params, P};
use pedalz::pedalboard::Pedalboard;
use pedalz::phaser::{allpass_coef, corner_hz, rate_to_hz, stage_count, tuning, Phaser};
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

/// `stage_v`: 0 -> 4 stages ... 1 -> 12 stages.
fn engaged(rate: f64, depth: f64, res: f64, stage_v: f64) -> Arc<Params> {
    let p = Arc::new(Params::new());
    p.set(P::PhBypass, 0.0);
    p.set(P::PhRate, rate); p.set(P::PhDepth, depth); p.set(P::PhRes, res); p.set(P::PhStage, stage_v);
    p
}
fn sine(f: f64, n: usize, amp: f64) -> Vec<f32> { (0..n).map(|i| (amp * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
fn rms(x: &[f32]) -> f64 { (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt() }
fn run(ph: &mut Phaser, input: &[f32]) -> Vec<f32> {
    let mut out = input.to_vec();
    for c in out.chunks_mut(128) { ph.process_in_place(c); }
    out
}
fn noise(n: usize, amp: f32) -> Vec<f32> {
    let mut s = 0x9e37_79b9u32;
    (0..n).map(|_| { s ^= s << 13; s ^= s >> 17; s ^= s << 5; amp * ((s as f32 / u32::MAX as f32) * 2.0 - 1.0) }).collect()
}

/// Independent model: |(1 + H(w)) / 2| for N cascaded first-order all-passes, H = ((a + e^-jw)/(1 + a e^-jw))^N.
fn analytic_gain(f: f64, a: f64, n: usize) -> f64 {
    let w = 2.0 * PI * f / FS;
    let (c, s) = (w.cos(), -w.sin());                         // e^{-jw}
    let (nr, ni) = (a + c, s);
    let (dr, di) = (1.0 + a * c, a * s);
    let den = dr * dr + di * di;
    let (hr, hi) = ((nr * dr + ni * di) / den, (ni * dr - nr * di) / den);   // one stage
    let (mut tr, mut ti) = (1.0, 0.0);
    for _ in 0..n { let r = tr * hr - ti * hi; ti = tr * hi + ti * hr; tr = r; }
    0.5 * ((1.0 + tr).powi(2) + ti * ti).sqrt() * 2.0_f64.sqrt() // x makeup 1/sqrt2 -> (1+H)/sqrt2
}

fn measured_gain(p: &Arc<Params>, f: f64) -> f64 { measured_gain_at(p, f, 0.5) }

fn measured_gain_at(p: &Arc<Params>, f: f64, amp: f64) -> f64 {
    let mut ph = Phaser::new(FS, p.clone());
    let x = sine(f, 9600, amp);
    let y = run(&mut ph, &x);
    rms(&y[4800..]) / rms(&x[4800..])
}

#[test]
fn knob_mappings() {
    assert!((rate_to_hz(0.0) - 0.1).abs() < 1e-9 && (rate_to_hz(1.0) - 10.0).abs() < 1e-9);
    let counts: Vec<usize> = [0.0, 0.25, 0.5, 0.75, 1.0, 0.12, 0.13].iter().map(|v| stage_count(*v)).collect();
    assert_eq!(counts, vec![4, 6, 8, 10, 12, 4, 6]);
    assert!((corner_hz(0.0, 1.0) - tuning::CENTER_HZ).abs() < 1e-9, "depth 0 must not sweep");
    assert!(corner_hz(1.0, 1.0) > tuning::CENTER_HZ * 4.0 && corner_hz(1.0, -1.0) < tuning::CENTER_HZ / 4.0);
}

#[test]
fn bypass_is_transparent() {
    let p = Arc::new(Params::new());
    assert!(p.get(P::PhBypass) >= 0.5, "phaser must start bypassed");
    let mut ph = Phaser::new(FS, p);
    let x = noise(8192, 0.5);
    let y = run(&mut ph, &x);
    assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-6));
}

#[test]
fn notches_are_where_the_allpass_maths_says() {
    for (stage_v, n) in [(0.0, 4usize), (0.5, 8), (1.0, 12)] {
        let p = engaged(0.5, 0.0, 0.0, stage_v);        // depth 0 -> static corner frequency
        let a = allpass_coef(tuning::CENTER_HZ, FS);

        // find the analytic notches / peaks on a 1 Hz grid
        let g: Vec<f64> = (1..22000).map(|f| analytic_gain(f as f64, a, n)).collect();
        let notches: Vec<usize> = (1..g.len() - 1).filter(|&i| g[i] < g[i - 1] && g[i] <= g[i + 1] && g[i] < 0.02).collect();
        let peaks: Vec<usize> = (1..g.len() - 1).filter(|&i| g[i] > g[i - 1] && g[i] >= g[i + 1] && g[i] > 1.38).collect();
        println!("{n} stages: notches at {:?} Hz", notches.iter().map(|i| i + 1).collect::<Vec<_>>());
        assert_eq!(notches.len(), n / 2, "{n} stages should give {} notches", n / 2);

        for i in &notches {
            let gm = measured_gain(&p, (*i + 1) as f64);
            assert!(gm < 0.06, "{n} stages: measured gain {gm} at predicted notch {} Hz", i + 1);
        }
        for i in &peaks {
            let (f, gm) = ((*i + 1) as f64, measured_gain(&p, (*i + 1) as f64));
            assert!((gm - g[*i]).abs() < 0.08, "{n} stages: measured {gm} vs analytic {} at {f} Hz", g[*i]);
        }
        assert!(!peaks.is_empty());
    }
}

#[test]
fn depth_and_rate_modulate_the_sound() {
    let wobble = |depth: f64| {
        let p = engaged(0.5, depth, 0.0, 0.5);          // rate 0.5 -> 1 Hz
        let mut ph = Phaser::new(FS, p);
        let y = run(&mut ph, &sine(600.0, 48000 * 3, 0.5));
        let blocks: Vec<f64> = y[48000..].chunks(480).map(rms).collect();
        let (mx, mn) = blocks.iter().fold((0.0f64, f64::MAX), |(a, b), v| (a.max(*v), b.min(*v)));
        mx / mn.max(1e-9)
    };
    let (flat, deep) = (wobble(0.0), wobble(1.0));
    println!("level wobble: depth 0 -> x{flat:.3}, depth 1 -> x{deep:.1}");
    assert!(flat < 1.02, "static phaser should be steady: x{flat}");
    assert!(deep > 3.0, "swept phaser should wobble: x{deep}");
}

#[test]
fn resonance_sharpens_peaks_and_stays_bounded() {
    let a = allpass_coef(tuning::CENTER_HZ, FS);
    // the analytic peak between the two notches of the 4-stage cascade (332 Hz and 1923 Hz)
    let f_peak = (500..1500).map(|f| f as f64).max_by(|x, y| analytic_gain(*x, a, 4).partial_cmp(&analytic_gain(*y, a, 4)).unwrap()).unwrap();
    // small signal: the feedback path is soft-clipped (by design, to stay bounded), which compresses big levels
    let g = |res: f64| measured_gain_at(&engaged(0.5, 0.0, res, 0.0), f_peak, 0.02);
    let (g0, g1) = (g(0.0), g(0.9));
    println!("peak at {f_peak} Hz: res 0 -> {g0:.2}, res .9 -> {g1:.2}");
    assert!(g1 > g0 * 1.8, "feedback should clearly raise the peaks");

    let x = noise(48000 * 5, 1.0);
    for stage_v in [0.0, 1.0] {
        let mut ph = Phaser::new(FS, engaged(0.9, 1.0, 1.0, stage_v));
        let y = run(&mut ph, &x);
        let peak = y.iter().fold(0.0f32, |m, v| { assert!(v.is_finite()); m.max(v.abs()) });
        assert!(peak < 4.0, "stage_v={stage_v}: peak {peak}");
        let tail = run(&mut ph, &vec![0.0; 48000 * 10]);
        assert!(rms(&tail[tail.len() - 4800..]) < 1e-3, "feedback should decay in silence");
    }
}

#[test]
fn changing_stage_count_does_not_click() {
    let p = engaged(0.3, 0.8, 0.4, 0.0);
    let mut ph = Phaser::new(FS, p.clone());
    let x = sine(200.0, 48000, 0.5);
    let mut y = x.clone();
    let (a, b) = y.split_at_mut(24000);
    for c in a.chunks_mut(128) { ph.process_in_place(c); }
    p.set(P::PhStage, 1.0);                              // 4 -> 12 stages mid-stream
    for c in b.chunks_mut(128) { ph.process_in_place(c); }
    let max_step = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let (before, after) = (max_step(&y[12000..24000]), max_step(&y[24000..30000]));
    println!("max sample step: before switch {before:.4}, after {after:.4}");
    assert!(after < before * 1.5 + 0.01, "stage switch clicked: {after} vs {before}");
}

#[test]
fn full_chain_with_all_three_pedals() {
    let p = Arc::new(Params::new());
    p.set(P::Bypass, 1.0);                               // distortion off, flanger + phaser default off
    let mut board = Pedalboard::new(FS, p.clone());
    board.snap_parameters();
    let x = sine(220.0, 4096, 0.3);
    let render = |board: &mut Pedalboard| {
        let mut y = vec![0.0f32; x.len()];
        for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) { board.process(i, o); }
        y
    };
    let dry = render(&mut board);
    assert!(x.iter().zip(&dry).all(|(a, b)| (a - b).abs() < 1e-4), "all bypassed must be transparent");

    p.set(P::PhBypass, 0.0); p.set(P::PhDepth, 1.0);
    board.snap_parameters();
    let with_phaser = render(&mut board);
    let diff = dry.iter().zip(&with_phaser).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(diff > 0.05, "phaser had no audible effect ({diff})");
    assert!(Params::take(&p.peak_out) > 0.0);
}
