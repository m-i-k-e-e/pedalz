//! Reverb pedal (RV-6 style): decay time, pre-delay, damping, trails, stability.
use pedalz::params::{Params, P};
use pedalz::reverb::{decay_s, Reverb};
use std::sync::Arc;

const FS: f64 = 48000.0;

fn rv(decay: f64, pre: f64, tone: f64, mix: f64, on: bool) -> (Reverb, Arc<Params>) {
    let p = Arc::new(Params::new());
    p.set(P::RvDecay, decay); p.set(P::RvPre, pre); p.set(P::RvTone, tone); p.set(P::RvMix, mix); p.set(P::RvBypass, if on { 0.0 } else { 1.0 });
    let mut r = Reverb::new(FS, p.clone());
    r.snap_parameters();
    (r, p)
}
fn run(r: &mut Reverb, x: &[f32]) -> Vec<f32> {
    let mut y = x.to_vec();
    for w in y.chunks_mut(128) { r.process_in_place(w); }
    y
}
fn impulse(n: usize) -> Vec<f32> { let mut x = vec![0.0f32; n]; x[0] = 1.0; x }
fn noise(n: usize, amp: f32, seed: u64) -> Vec<f32> {
    let mut s = seed;
    (0..n).map(|_| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((s >> 40) as f32 / 8388608.0 - 1.0) * amp }).collect()
}
fn db(r: f64) -> f64 { 20.0 * r.max(1e-12).log10() }
fn rms(x: &[f32]) -> f64 { (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt() }

/// RT60 from the impulse response: Schroeder backward integration, line fit between -5 and -25 dB, extrapolated to -60.
fn rt60(ir: &[f32]) -> f64 {
    let mut edc = vec![0.0f64; ir.len()];
    let mut acc = 0.0;
    for i in (0..ir.len()).rev() { acc += (ir[i] as f64).powi(2); edc[i] = acc; }
    let e0 = edc[0];
    let at = |level: f64| edc.iter().position(|e| 10.0 * (e / e0).log10() < level).unwrap_or(edc.len() - 1) as f64 / FS;
    let (t5, t25) = (at(-5.0), at(-25.0));
    (t25 - t5) * 3.0
}

#[test]
fn bypass_is_bit_exact_and_mix_zero_is_dry() {
    let x = noise(30000, 0.5, 1);
    let (mut r, _) = rv(0.9, 0.5, 0.5, 1.0, false);
    assert_eq!(run(&mut r, &x), x, "bypassed reverb must be transparent");
    let (mut r, _) = rv(0.9, 0.5, 0.5, 0.0, true);
    assert_eq!(run(&mut r, &x), x, "mix 0 is the dry signal");
}

#[test]
fn decay_time_matches_the_knob_and_is_monotonic() {
    let mut measured = vec![];
    for v in [0.1, 0.35, 0.6, 0.85] {
        let (mut r, _) = rv(v, 0.0, 1.0, 1.0, true);
        let mut ir = run(&mut r, &impulse((FS * 14.0) as usize));
        ir[0] = 0.0;                                  // drop the dry sample, keep the tail
        let (want, got) = (decay_s(v), rt60(&ir));
        println!("decay knob {v}: wanted RT60 {want:.2} s, measured {got:.2} s");
        assert!(got > want * 0.85 && got < want * 1.15, "knob {v}: wanted {want:.2} s, measured {got:.2} s");
        measured.push(got);
    }
    assert!(measured.windows(2).all(|w| w[1] > w[0]), "longer knob, longer tail: {measured:?}");
}

#[test]
fn pre_delay_postpones_the_tail() {
    let onset = |pre: f64| {
        let (mut r, _) = rv(0.5, pre, 1.0, 1.0, true);
        let ir = run(&mut r, &impulse(24000));
        (1..ir.len()).find(|i| ir[*i].abs() > 1e-6).unwrap()
    };
    let (a, b) = (onset(0.0), onset(0.5));
    println!("tail starts at {a} samples (no pre-delay) and {b} samples (60 ms)");
    assert!(a > 400, "diffusers and lines already delay the tail ({a})");
    let d = b as f64 - a as f64;
    assert!((d - 0.060 * FS).abs() < 30.0, "pre-delay should add 60 ms = 2880 samples, added {d}");
}

#[test]
fn tone_damps_the_highs_in_the_tail() {
    // spectral tilt of the late tail (0.5 s on): energy around 6-7.5 kHz relative to 300-700 Hz
    let tilt = |tone: f64| {
        let (mut r, _) = rv(0.6, 0.0, tone, 1.0, true);
        let mut ir = run(&mut r, &impulse(96000));
        ir[0] = 0.0;
        let seg = &ir[24000..24000 + 24000];
        let power = |f: f64| {
            let w = 2.0 * std::f64::consts::PI * f / FS;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in seg.iter().enumerate() { re += *v as f64 * (w * i as f64).cos(); im += *v as f64 * (w * i as f64).sin(); }
            re * re + im * im
        };
        let lf: f64 = (0..9).map(|k| power(300.0 + 50.0 * k as f64)).sum();
        let hf: f64 = (0..9).map(|k| power(6000.0 + 190.0 * k as f64)).sum();
        10.0 * (hf / lf).log10()
    };
    let (dark, bright) = (tilt(0.0), tilt(1.0));
    println!("late-tail high/low balance: tone 0 {dark:+.1} dB, tone 1 {bright:+.1} dB");
    assert!(dark < bright - 6.0, "tone 0 must darken the tail by at least 6 dB ({dark:+.1} vs {bright:+.1})");
}

#[test]
fn stable_for_long_loud_input_at_maximum_settings() {
    let (mut r, _) = rv(1.0, 1.0, 1.0, 1.0, true);
    let y = run(&mut r, &noise(48000 * 12, 0.9, 5));
    assert!(y.iter().all(|v| v.is_finite() && v.abs() < 8.0), "reverb must never blow up");
    let (a, b) = (rms(&y[48000 * 4..48000 * 8]), rms(&y[48000 * 8..]));
    println!("steady-state level: {:.3} then {:.3} (input rms {:.3})", a, b, 0.9 / 3f64.sqrt());
    assert!((db(b / a)).abs() < 3.0, "level must not drift: {:+.1} dB", db(b / a));
}

#[test]
fn bypass_lets_the_tail_ring_out_and_then_is_exactly_dry() {
    let (mut r, p) = rv(0.5, 0.0, 1.0, 0.8, true);
    run(&mut r, &noise(24000, 0.5, 9));                       // sound through the engaged reverb
    p.set(P::RvBypass, 1.0);                                 // stomp it off
    let tail = run(&mut r, &vec![0.0; 48000]);
    let early = rms(&tail[2000..9000]);
    println!("tail right after bypass: {:.4}", early);
    assert!(early > 0.005, "the tail must keep ringing after bypass (trails)");
    let rest = run(&mut r, &vec![0.0; 48000 * 14]);
    assert!(rms(&rest[48000 * 12..]) < 1e-6, "and die away");
    let x = noise(20000, 0.4, 3);
    assert_eq!(run(&mut r, &x), x, "once the tail is gone the bypassed reverb is exactly dry again");
}

#[test]
fn engaged_dry_gain_and_wet_level_are_sensible() {
    let (mut r, _) = rv(0.45, 0.15, 0.55, 1.0, true);
    let y = run(&mut r, &impulse(64));
    assert!((y[0] - 0.7).abs() < 1e-6, "at mix 1 the dry part is 0.7: {}", y[0]);
    // wet level for steady noise at default settings is comparable to the dry level, not 20 dB off
    let x = noise(48000 * 6, 0.3, 11);
    let (mut r, _) = rv(0.45, 0.15, 0.55, 1.0, true);
    let y = run(&mut r, &x);
    let d = db(rms(&y[48000 * 2..]) / rms(&x[48000 * 2..]));
    println!("default reverb at mix 100 %: output is {d:+.1} dB vs input");
    assert!(d > -3.0 && d < 6.0);
}

#[test]
fn fast_enough() {
    let (mut r, _) = rv(0.8, 0.3, 0.5, 0.5, true);
    let x = noise(48000 * 4, 0.3, 2);
    let t = std::time::Instant::now();
    let y = run(&mut r, &x);
    let secs = t.elapsed().as_secs_f64();
    println!("reverb: {:.0}x realtime ({:.2} % of one core)", 4.0 / secs, secs / 4.0 * 100.0);
    assert!(y.len() == x.len() && 4.0 / secs > 20.0);
}
