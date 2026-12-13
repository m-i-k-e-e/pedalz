//! The built-in TS10 circuit (op-amp stage, clipping diodes, tone, level): what its knobs do, that it is stable and cheap, and how the engine
//! switch behaves. Tests that compare it with the real captures are in tests/ts10model.rs.
use pedalz::nam::{Bank, Quality, TS10_FILES};
use pedalz::params::{Params, P};
use pedalz::ts10::{Circuit, Ts10, Tuning};
use std::f64::consts::PI;
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }
fn peak(s: &[f32]) -> f32 { s.iter().fold(0.0, |m, v| m.max(v.abs())) }
fn sine(f: f64, amp: f64, secs: f64) -> Vec<f32> { (0..(secs * FS) as usize).map(|i| (amp * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
fn bank() -> Option<Arc<Bank>> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    if !TS10_FILES.iter().all(|f| d.join(f).exists()) { eprintln!("TS10 model files not in ./models: skipping"); return None; }
    let b = Bank::load_files(&d, &TS10_FILES, Quality::Full);
    assert_eq!(b.count(), 3, "{:?}", b.notes);
    Some(Arc::new(b))
}
fn pedal(bank: Option<Arc<Bank>>, set: impl Fn(&Params)) -> (Arc<Params>, Ts10) {
    let p = Arc::new(Params::new());
    p.set(P::TsBypass, 0.0);
    set(&p);
    let t = Ts10::with_bank(FS, p.clone(), bank);
    (p, t)
}
fn run(t: &mut Ts10, x: &[f32]) -> Vec<f32> { let mut y = x.to_vec(); for c in y.chunks_mut(128) { t.process_in_place(c); } y }
/// Amplitude (dBFS) of the component at `f` Hz in the second half of `y`.
fn tone_at(y: &[f32], f: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    let half = y.len() / 2;
    for (i, v) in y.iter().enumerate().skip(half) { let w = 2.0 * PI * f * i as f64 / FS; re += *v as f64 * w.cos(); im += *v as f64 * w.sin(); }
    db(2.0 * (re * re + im * im).sqrt() / (y.len() - half) as f64)
}
fn circuit_pedal(drive: f64, tone: f64, level: f64) -> Ts10 { pedal(None, |p| { p.set(P::TsInput, drive); p.set(P::TsTone, tone); p.set(P::TsLevel, level); }).1 }
/// Steady-state gain (dB) at `f` for a sine of `amp`.
fn gain_db(f: f64, amp: f64, drive: f64, tone: f64, level: f64) -> f64 {
    let mut t = circuit_pedal(drive, tone, level);
    let y = run(&mut t, &sine(f, amp, 1.5));
    tone_at(&y, f) - db(amp)
}

#[test]
fn drive_raises_the_gain_and_the_mid_hump_is_there() {
    // a quiet signal stays in the linear region of the stage, so these are small-signal gains. In the schematic the gain is 1 + Rf/Zg with Zg = 4.7 k + 47 nF:
    // it rises 6 dB/octave up to the corner (~720 Hz) and is flat above it, so DRIVE (Rf) raises everything, and at low DRIVE the lows are well under the mids.
    let g = |f, d| gain_db(f, 0.002, d, 0.5, 0.5);
    let row = |d| [100.0, 400.0, 1000.0, 3000.0, 8000.0].map(|f| g(f, d));
    let (r0, r5, r10) = (row(0.0), row(0.5), row(1.0));
    println!("gain (dB) at 100/400/1k/3k/8k Hz: DRIVE 0 {r0:.1?}  DRIVE 5 {r5:.1?}  DRIVE 10 {r10:.1?}");
    // (above DRIVE 5 the feedback capacitor and the fitted roll-off flatten the rise at the mids, hence the loose upper bound)
    for i in 0..5 { assert!(r10[i] > r5[i] - 0.1 && r5[i] > r0[i] + 1.0, "DRIVE must raise the gain at every frequency (band {i}): {:.1} {:.1} {:.1}", r0[i], r5[i], r10[i]); }
    assert!(r10[2] - r0[2] > 6.0, "DRIVE 10 vs 0 at 1 kHz: {:+.1} dB", r10[2] - r0[2]);
    assert!(r0[2] > r0[0] + 3.0, "at low DRIVE the stage is a mid boost: 1 kHz {:.1} dB over 100 Hz", r0[2] - r0[0]);
}

#[test]
fn it_clips_like_an_overdrive_symmetrically() {
    // a sine: the diodes flatten it when it is loud; the clipper is symmetrical, so the odd harmonics appear and the even ones stay far below
    let third_over_first = |amp: f64| {
        let mut t = circuit_pedal(0.7, 0.5, 0.5);
        let y = run(&mut t, &sine(440.0, amp, 2.0));
        (tone_at(&y, 880.0), tone_at(&y, 1320.0) - tone_at(&y, 440.0))
    };
    let (_, quiet) = third_over_first(0.0001);
    let (h2, loud) = third_over_first(0.2);
    println!("3rd harmonic over the fundamental: {quiet:.1} dB quiet, {loud:.1} dB loud (2nd harmonic {h2:.1} dBFS)");
    assert!(loud > quiet + 10.0, "the harmonics must grow with the level: {quiet:.1} -> {loud:.1} dB");
    assert!(h2 < -120.0, "symmetric clipping leaves the 2nd harmonic at the noise floor ({h2:.1} dBFS)");
    // compression: +12 dB in gives a lot less than +12 dB out
    let quiet = { let mut t = circuit_pedal(0.7, 0.5, 0.5); rms(&run(&mut t, &sine(440.0, 0.05, 2.0))[48000..]) };
    let loud = { let mut t = circuit_pedal(0.7, 0.5, 0.5); rms(&run(&mut t, &sine(440.0, 0.2, 2.0))[48000..]) };
    println!("+12 dB in gives {:+.1} dB out", db(loud) - db(quiet));
    assert!(db(loud) - db(quiet) < 9.0 && db(loud) > db(quiet), "must compress");
}

#[test]
fn level_and_tone_knobs() {
    let base = gain_db(1000.0, 0.01, 0.5, 0.5, 0.5);
    let l10 = gain_db(1000.0, 0.01, 0.5, 0.5, 1.0) - base;
    let l0 = gain_db(1000.0, 0.01, 0.5, 0.5, 0.0);
    println!("LEVEL 10: {l10:+.1} dB; LEVEL 0: {l0:.0} dB");
    assert!(l10 > 6.0 && l10 < 20.0, "LEVEL 10 is a boost: {l10:+.1} dB");
    assert!(l0 < base - 60.0, "LEVEL 0 is silence ({l0:.0} dB)");
    let g = |f, tone| gain_db(f, 0.01, 0.5, tone, 0.5);
    let (lo0, lo5, lo10) = (g(150.0, 0.0), g(150.0, 0.5), g(150.0, 1.0));
    let (hi0, hi5, hi10) = (g(4000.0, 0.0), g(4000.0, 0.5), g(4000.0, 1.0));
    println!("TONE 0/5/10 at 150 Hz: {:+.1}/0/{:+.1}; at 4 kHz: {:+.1}/0/{:+.1} dB", lo0 - lo5, lo10 - lo5, hi0 - hi5, hi10 - hi5);
    assert!(hi10 - hi5 > 5.0 && hi0 - hi5 < -5.0, "TONE opens and closes the highs");
    assert!((lo10 - lo5).abs() < 1.0 && (lo0 - lo5).abs() < 1.0, "and leaves the lows alone, as the pedal's tone control does");
}

#[test]
fn stable_bounded_and_finite_everywhere() {
    let loud_noise: Vec<f32> = { let mut s = 12345u32; (0..96000).map(|_| { s = s.wrapping_mul(1664525).wrapping_add(1013904223); ((s >> 8) as f32 / 8388608.0 - 1.0) * 0.9 }).collect() };
    let square: Vec<f32> = (0..96000).map(|i| if (i / 55) % 2 == 0 { 1.0 } else { -1.0 }).collect();
    for (d, tn, l) in [(0.0, 0.0, 1.0), (1.0, 1.0, 1.0), (1.0, 0.0, 1.0), (0.5, 0.5, 0.5), (0.0, 1.0, 0.0)] {
        for x in [&loud_noise, &square] {
            let mut t = circuit_pedal(d, tn, l);
            let y = run(&mut t, x);
            assert!(y.iter().all(|v| v.is_finite()) && peak(&y) <= 1.0, "drive {d} tone {tn} level {l}: peak {}", peak(&y));
        }
    }
    // silence in, silence out (no hiss, no DC)
    let mut t = circuit_pedal(1.0, 0.5, 1.0);
    let y = run(&mut t, &vec![0.0; 48000]);
    assert!(peak(&y) < 1e-6, "silence must stay silent: {}", peak(&y));
}

#[test]
fn knob_moves_do_not_click() {
    let x = sine(220.0, 0.1, 4.0);
    let (p, mut t) = pedal(None, |_| {});
    let mut y = x.clone();
    for (n, c) in y.chunks_mut(128).enumerate() {
        if n == 500 { p.set(P::TsInput, 1.0); p.set(P::TsTone, 0.9); p.set(P::TsLevel, 0.8); }
        t.process_in_place(c);
    }
    let step = |y: &[f32]| y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let around = 500 * 128 - 2000..500 * 128 + 8000;
    let after = 3 * 48000..4 * 48000;
    let (s, settled) = (step(&y[around]), step(&y[after]));
    println!("steepest step around the knob move {s:.3} (settled {settled:.3})");
    assert!(s < settled * 1.5 + 0.05, "knob jump clicks: {s} vs {settled}");
}

#[test]
fn bypassed_and_the_circuit_alone_is_cheap() {
    let x = sine(196.0, 0.3, 4.0);
    let p = Arc::new(Params::new());                         // TsBypass defaults to 1 (off)
    let mut t = Ts10::with_bank(FS, p, None);
    assert_eq!(run(&mut t, &x), x, "bypassed: bit-exact passthrough");
    let (_, mut t) = pedal(None, |p| p.set(P::TsInput, 1.0));
    let t0 = std::time::Instant::now();
    let y = run(&mut t, &x);
    let secs = t0.elapsed().as_secs_f64();
    assert!(y.iter().all(|v| v.is_finite()));
    println!("built-in TS10: {:.0}x realtime ({:.1} % of one core)", 4.0 / secs, secs / 4.0 * 100.0);
    assert!(secs < 4.0 / 5.0, "must run at least 5x faster than realtime: took {secs:.2} s for 4 s");
}

#[test]
fn the_diode_solver_converges_with_a_residual_far_below_the_signal() {
    // drive the circuit directly (without the pedal) with the worst case: full scale square at maximum DRIVE
    let mut c = Circuit::new(FS, Tuning::fitted());
    c.set_knobs(1.0, 0.5, 0.5);
    let mut worst = 0.0f64;
    for i in 0..48000 { let x = if (i / 40) % 2 == 0 { 1.0 } else { -1.0 }; let y = c.process(x); assert!(y.is_finite()); worst = worst.max(y.abs()); }
    assert!(worst < 4.0, "bounded output: {worst}");
}

#[test]
fn engine_switch_with_the_captures() {
    let Some(b) = bank() else { return };
    let x = { let mut x = sine(196.0, 0.3, 4.0); for (i, v) in x.iter_mut().enumerate() { *v *= (0.6 + 0.4 * (i as f64 / 9000.0).sin()) as f32; } x };
    let (_, mut neural) = pedal(Some(b.clone()), |p| p.set(P::TsNeural, 1.0));
    let (_, mut built) = pedal(Some(b.clone()), |p| p.set(P::TsNeural, 0.0));
    let (_, mut alone) = pedal(None, |_| {});
    assert!(neural.neural_active() && !built.neural_active());
    let (yn, yb, ya) = (run(&mut neural, &x), run(&mut built, &x), run(&mut alone, &x));
    assert_eq!(yb, ya, "switch off: exactly the circuit, the captures play no part");
    assert!(yn != yb, "the engines differ");
    // switching live in both directions does not click
    let (p, mut t) = pedal(Some(b), |p| p.set(P::TsNeural, 0.0));
    let mut y = x.clone();
    for (n, c) in y.chunks_mut(128).enumerate() {
        if n == 600 { p.set(P::TsNeural, 1.0); }
        if n == 1200 { p.set(P::TsNeural, 0.0); }
        t.process_in_place(c);
    }
    let step = |y: &[f32]| y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let settled = step(&y[170_000..190_000]);
    let (a, bb) = (step(&y[600 * 128 - 500..600 * 128 + 20000]), step(&y[1200 * 128 - 500..1200 * 128 + 8000]));
    println!("steepest steps: on {a:.3}, off {bb:.3}, settled {settled:.3}");
    assert!(a < settled * 2.0 + 0.1 && bb < settled * 2.0 + 0.1, "engine change clicks: {a} {bb} vs {settled}");
    // the circuit makes the same loudness as the capture at the middle settings (within 3 dB)
    let lev = |y: &[f32]| db(rms(&y[48000..]));
    println!("circuit {:.1} dB, capture {:.1} dB", lev(&yb), lev(&yn));
    assert!((lev(&yb) - lev(&yn)).abs() < 3.0);
}
