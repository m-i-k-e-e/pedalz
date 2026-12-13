//! Chorus pedal (CH-1 style).
use pedalz::chorus::Chorus;
use pedalz::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

fn ch(rate: f64, depth: f64, tone: f64, level: f64, on: bool) -> Chorus {
    let p = Arc::new(Params::new());
    p.set(P::ChRate, rate); p.set(P::ChDepth, depth); p.set(P::ChTone, tone); p.set(P::ChLevel, level); p.set(P::ChBypass, if on { 0.0 } else { 1.0 });
    let mut c = Chorus::new(FS, p);
    c.snap_parameters();
    c
}
fn run(c: &mut Chorus, x: &[f32]) -> Vec<f32> {
    let mut y = x.to_vec();
    for w in y.chunks_mut(128) { c.process_in_place(w); }
    y
}
fn sine(f: f64, amp: f64, n: usize) -> Vec<f32> { (0..n).map(|i| (amp * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
fn rms(x: &[f32]) -> f64 { (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt() }
fn db(r: f64) -> f64 { 20.0 * r.max(1e-12).log10() }
fn guitarish(n: usize) -> Vec<f32> {
    (0..n).map(|i| { let t = i as f64 / FS; (0..6).map(|h| (1.0 / (h + 1) as f64) * (2.0 * PI * 196.0 * (h + 1) as f64 * t + h as f64).sin()).sum::<f64>() as f32 * 0.15 }).collect()
}

#[test]
fn bypass_is_bit_exact() {
    let mut c = ch(0.5, 1.0, 0.7, 1.0, false);
    let x = guitarish(30000);
    assert_eq!(run(&mut c, &x), x);
}

#[test]
fn level_is_kept_close_to_the_dry_level() {
    let x = guitarish(48000 * 3);
    for level in [0.3, 0.6, 1.0] {
        let mut c = ch(0.4, 0.7, 0.7, level, true);
        let y = run(&mut c, &x);
        let d = db(rms(&y[24000..]) / rms(&x[24000..]));
        println!("level {level}: {d:+.2} dB vs dry");
        assert!(d.abs() < 2.5, "level {level}: {d:+.2} dB");
    }
}

#[test]
fn depth_modulates_and_depth_zero_is_static() {
    // a steady 2 kHz tone: a moving comb makes the amplitude wobble at the LFO rate; a fixed delay does not
    let wobble = |depth: f64| {
        let mut c = ch(1.0, depth, 1.0, 1.0, true);
        let y = run(&mut c, &sine(2000.0, 0.3, 48000 * 4));
        let env: Vec<f64> = y[48000..].chunks(480).map(|w| rms(w)).collect();
        let m = env.iter().sum::<f64>() / env.len() as f64;
        (env.iter().map(|e| (e - m).powi(2)).sum::<f64>() / env.len() as f64).sqrt() / m
    };
    let (still, moving) = (wobble(0.0), wobble(1.0));
    println!("amplitude wobble: depth 0 -> {:.2} %, depth 1 -> {:.1} %", still * 100.0, moving * 100.0);
    assert!(still < 0.01, "depth 0 must be static ({still})");
    assert!(moving > 0.05, "depth 1 must audibly modulate ({moving})");
}

#[test]
fn two_voices_at_the_expected_delays_and_no_feedback() {
    // impulse through a chorus with depth 0: two taps near 9 ms and 12.5 ms, then nothing (no regeneration)
    let mut c = ch(0.3, 0.0, 1.0, 1.0, true);
    let mut x = vec![0.0f32; 24000]; x[100] = 1.0;
    let y = run(&mut c, &x);
    let ms = |s: usize| (s as f64 - 100.0) / FS * 1000.0;
    let peak_near = |t: f64| (0..y.len()).filter(|i| (ms(*i) - t).abs() < 1.0).max_by(|a, b| y[*a].abs().partial_cmp(&y[*b].abs()).unwrap()).unwrap();
    for t in [9.0, 12.5] {
        let i = peak_near(t);
        println!("tap near {t} ms: found at {:.2} ms, height {:.3}", ms(i), y[i]);
        assert!((ms(i) - t).abs() < 0.3, "voice should sit near {t} ms, found {:.2}", ms(i));
        assert!(y[i].abs() > 0.05);
    }
    let tail = y[100 + (0.060 * FS) as usize..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(tail < 1e-4, "no feedback: nothing may ring after the voices ({tail})");
}

#[test]
fn bass_stays_solid_and_tone_filters_the_effect() {
    // 50 Hz: the effect signal is high-passed, so the sound is just the dry signal times the makeup gain
    let mut c = ch(0.5, 0.8, 1.0, 1.0, true);
    let x = sine(50.0, 0.3, 48000 * 3);
    let y = run(&mut c, &x);
    let g = db(rms(&y[48000..]) / rms(&x[48000..]));
    println!("gain at 50 Hz: {g:+.2} dB (makeup for level 1 is {:+.2} dB)", db(1.0 / 1.4));
    assert!((g - db(1.0 / 1.4)).abs() < 1.0, "bass gain {g:+.2} dB");
    // 8 kHz: tone 0 (1.5 kHz low-pass) suppresses the wet part, so the output hugs the scaled dry signal
    let x = sine(8000.0, 0.2, 48000 * 3);
    let off = |tone: f64| {
        let mut c = ch(0.5, 0.8, tone, 1.0, true);
        let y = run(&mut c, &x);
        let d: Vec<f32> = y.iter().zip(&x).map(|(a, b)| a - b / 1.4).collect();
        rms(&d[48000..])
    };
    let (dark, bright) = (off(0.0), off(1.0));
    println!("wet amount at 8 kHz: tone 0 {dark:.4}, tone 1 {bright:.4}");
    assert!(dark < bright * 0.3);
}

#[test]
fn stable_and_fast() {
    let mut c = ch(1.0, 1.0, 1.0, 1.0, true);
    let x = guitarish(48000 * 4);
    let t = std::time::Instant::now();
    let y = run(&mut c, &x);
    let secs = t.elapsed().as_secs_f64();
    println!("chorus: {:.0}x realtime ({:.2} % of one core)", 4.0 / secs, secs / 4.0 * 100.0);
    assert!(y.iter().all(|v| v.is_finite() && v.abs() < 2.0));
    assert!(4.0 / secs > 50.0);
}
