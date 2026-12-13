//! Behavioural tests for the flanger and the pedalboard chain.
use pedalz::flanger::{manual_to_ms, rate_to_hz, Flanger};
use pedalz::params::{Params, P};
use pedalz::pedalboard::Pedalboard;
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

fn engaged(manual: f64, depth: f64, rate: f64, res: f64) -> Arc<Params> {
    let p = Arc::new(Params::new());
    p.set(P::FlBypass, 0.0);
    p.set(P::FlManual, manual); p.set(P::FlDepth, depth); p.set(P::FlRate, rate); p.set(P::FlRes, res);
    p
}

fn sine(f: f64, n: usize, amp: f64) -> Vec<f32> { (0..n).map(|i| (amp * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
fn rms(x: &[f32]) -> f64 { (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt() }

fn run(fl: &mut Flanger, input: &[f32]) -> Vec<f32> {
    let mut out = input.to_vec();
    for c in out.chunks_mut(128) { fl.process_in_place(c); }
    out
}

/// Tiny deterministic noise source.
fn noise(n: usize, amp: f32) -> Vec<f32> {
    let mut s = 0x1234_5678u32;
    (0..n).map(|_| { s ^= s << 13; s ^= s >> 17; s ^= s << 5; amp * ((s as f32 / u32::MAX as f32) * 2.0 - 1.0) }).collect()
}

#[test]
fn knob_ranges() {
    assert!((manual_to_ms(0.0) - 0.5).abs() < 1e-9 && (manual_to_ms(1.0) - 10.0).abs() < 1e-9);
    assert!((rate_to_hz(0.0) - 0.05).abs() < 1e-9 && (rate_to_hz(1.0) - 10.0).abs() < 1e-9);
}

#[test]
fn bypass_is_transparent() {
    let p = Arc::new(Params::new());          // flanger defaults to bypassed
    assert!(p.get(P::FlBypass) >= 0.5);
    let mut fl = Flanger::new(FS, p);
    let x = noise(8192, 0.5);
    let y = run(&mut fl, &x);
    let err = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(err < 1e-6, "bypassed flanger changed the signal by {err}");
}

#[test]
fn static_delay_makes_a_comb_filter() {
    // depth 0 -> fixed delay d. Notches at odd multiples of fs/(2d), peaks at multiples of fs/d.
    let p = engaged(0.5, 0.0, 0.5, 0.0);
    let d = manual_to_ms(0.5) * 1e-3 * FS;           // samples
    let (f_notch, f_peak) = (FS / (2.0 * d) * 3.0, FS / d * 2.0);
    let gain = |f: f64| {
        let mut fl = Flanger::new(FS, p.clone());
        let x = sine(f, 48000, 0.5);
        let y = run(&mut fl, &x);
        rms(&y[24000..]) / rms(&x[24000..])
    };
    let (gn, gp) = (gain(f_notch), gain(f_peak));
    println!("comb: notch {f_notch:.0} Hz gain {gn:.4}, peak {f_peak:.0} Hz gain {gp:.3}");
    assert!(gn < 0.05, "notch not deep enough: {gn}");
    assert!(gp > 1.25, "peak not boosted: {gp}");
}

#[test]
fn depth_and_rate_modulate_the_sound() {
    // A steady 1 kHz tone through a swept comb: its level should wobble at the LFO rate.
    let wobble = |depth: f64| {
        let p = engaged(0.5, depth, 0.696, 0.0);      // 0.696 -> ~2 Hz
        let mut fl = Flanger::new(FS, p);
        let y = run(&mut fl, &sine(1000.0, 48000 * 3, 0.5));
        let blocks: Vec<f64> = y[48000..].chunks(480).map(rms).collect();
        let (mx, mn) = blocks.iter().fold((0.0f64, f64::MAX), |(a, b), v| (a.max(*v), b.min(*v)));
        (mx / mn.max(1e-9), blocks)
    };
    let (flat, _) = wobble(0.0);
    let (deep, blocks) = wobble(1.0);
    println!("level wobble: depth 0 -> x{flat:.3}, depth 1 -> x{deep:.1}");
    assert!(flat < 1.02, "static flanger should be steady, got x{flat}");
    assert!(deep > 4.0, "swept flanger should wobble, got x{deep}");

    // count LFO cycles: number of downward crossings of the median level over 2 s should be ~ rate * 2 * (notch passes per cycle)
    let mut sorted = blocks.clone(); sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = sorted[sorted.len() / 2];
    let crossings = blocks.windows(2).filter(|w| w[0] > med && w[1] <= med).count();
    assert!(crossings >= 4, "expected several sweeps in 2 s, saw {crossings}");
}

#[test]
fn feedback_is_bounded_and_adds_resonance() {
    let x = noise(48000 * 5, 1.0);
    for res in [0.0, 0.5, 1.0] {
        let mut fl = Flanger::new(FS, engaged(0.3, 1.0, 0.9, res));
        let y = run(&mut fl, &x);
        let peak = y.iter().fold(0.0f32, |m, v| { assert!(v.is_finite()); m.max(v.abs()) });
        assert!(peak < 3.0, "res={res}: peak {peak}");
    }
    // at a comb peak, more feedback -> higher gain
    let gain = |res: f64| {
        let p = engaged(0.5, 0.0, 0.5, res);
        let d = manual_to_ms(0.5) * 1e-3 * FS;
        let f = FS / d * 2.0;
        let mut fl = Flanger::new(FS, p);
        let x = sine(f, 48000, 0.1);
        let y = run(&mut fl, &x);
        rms(&y[24000..]) / rms(&x[24000..])
    };
    let (g0, g1) = (gain(0.0), gain(0.8));
    println!("resonance at a peak: res 0 -> {g0:.2}, res .8 -> {g1:.2}");
    // The output is deliberately scaled down as Res rises (1/(1+0.8*fb)) to keep loudness steady, so the
    // net boost at a comb peak is modest (~ +3 dB at Res .8) rather than the raw 1/(1-fb).
    assert!(g1 > g0 * 1.3, "regeneration should still sharpen/boost the peaks");
}

#[test]
fn survives_extreme_settings_and_silence() {
    for (m, d) in [(0.0, 1.0), (1.0, 1.0), (0.0, 0.0)] {
        let mut fl = Flanger::new(FS, engaged(m, d, 1.0, 1.0));
        let y = run(&mut fl, &noise(48000, 1.0));
        assert!(y.iter().all(|v| v.is_finite()), "manual={m} depth={d}");
        let tail = run(&mut fl, &vec![0.0; 48000 * 10]);   // let the feedback ring out
        assert!(rms(&tail[tail.len() - 4800..]) < 1e-3, "feedback should decay in silence");
    }
}

#[test]
fn pedalboard_chain_order_and_meters() {
    // Both pedals bypassed -> dry passthrough.
    let p = Arc::new(Params::new());
    p.set(P::Bypass, 1.0);
    let mut board = Pedalboard::new(FS, p.clone());
    board.snap_parameters();
    let x = sine(220.0, 4096, 0.3);
    let mut y = vec![0.0f32; x.len()];
    for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) { board.process(i, o); }
    let err = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(err < 1e-4, "both bypassed should be transparent, err {err}");
    let (pin, pout) = (Params::take(&p.peak_in), Params::take(&p.peak_out));
    assert!((pin - 0.3).abs() < 0.01 && (pout - 0.3).abs() < 0.01, "meters {pin} {pout}");

    // Engaging the flanger on top of the (bypassed) distortion changes the sound.
    p.set(P::FlBypass, 0.0); p.set(P::FlDepth, 1.0);
    board.snap_parameters();
    let mut z = vec![0.0f32; x.len()];
    for (i, o) in x.chunks(128).zip(z.chunks_mut(128)) { board.process(i, o); }
    let diff = y.iter().zip(&z).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(diff > 0.05, "flanger had no audible effect ({diff})");
    // The output meter reads the *final* output, not the distortion's.
    assert!(Params::take(&p.peak_out) > 0.0);
}
