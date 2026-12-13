//! GE-7 style graphic equalizer: slider ranges, response of every band, flat = transparent, no clicks, and what it does to a squeak.
use pedalz::ge7::{self, Ge7};
use pedalz::params::{Params, DEFAULT_CHAIN, FX_GE7, P};
use pedalz::pedalboard::Pedalboard;
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

fn db(x: f64) -> f64 { 20.0 * x.max(1e-12).log10() }
fn tone(f: f64, amp: f64, n: usize) -> Vec<f32> { (0..n).map(|i| (amp * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt() }
fn on() -> Arc<Params> { let p = Arc::new(Params::new()); p.set(P::GeBypass, 0.0); p }
fn run(g: &mut Ge7, x: &[f32]) -> Vec<f32> {
    let mut y = x.to_vec();
    for c in y.chunks_mut(128) { g.process_in_place(c); }
    y
}
/// Gain in dB of the pedal for a steady tone at `f` (second half of one second, after the transients).
fn gain_at(p: &Arc<Params>, f: f64) -> f64 {
    let mut g = Ge7::new(FS, p.clone());
    let x = tone(f, 0.1, 48000);
    let y = run(&mut g, &x);
    db(rms(&y[24000..]) / rms(&x[24000..]))
}

#[test]
fn defaults_and_ranges() {
    let p = Params::new();
    assert_eq!(p.get(P::GeBypass), 1.0, "a new pedal starts off");
    for b in ge7::BANDS { assert_eq!(p.get(b), 0.5, "{b:?} starts flat"); assert!(!b.is_switch(), "slider positions are remembered between sessions"); }
    assert_eq!(p.get(P::GeLevel), 0.5);
    assert!(P::GeBypass.is_switch(), "on/off is not remembered");
    assert_eq!((ge7::gain_db(0.0), ge7::gain_db(0.5), ge7::gain_db(1.0)), (-15.0, 0.0, 15.0));
    assert_eq!(ge7::FREQS, [100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0, 6400.0]);
    let labels: Vec<String> = (0..7).map(ge7::band_label).collect();
    assert_eq!(labels, ["100", "200", "400", "800", "1.6k", "3.2k", "6.4k"]);
    let keys: Vec<&str> = [P::GeBypass, P::Ge100, P::Ge200, P::Ge400, P::Ge800, P::Ge1600, P::Ge3200, P::Ge6400, P::GeLevel].iter().map(|p| p.key()).collect();
    assert_eq!(keys, ["geBypass", "ge100", "ge200", "ge400", "ge800", "ge1600", "ge3200", "ge6400", "geLevel"]);
    // the GE-7 is the first pedal of a new board (nearest the guitar)
    assert_eq!(DEFAULT_CHAIN[0], FX_GE7);
    assert_eq!(Params::new().chain_order()[0], FX_GE7);
}

#[test]
fn off_is_bit_exact_and_flat_is_transparent() {
    let x: Vec<f32> = tone(220.0, 0.3, 24000).iter().zip(tone(4100.0, 0.1, 24000)).map(|(a, b)| a + b).collect();
    // off, with the sliders pushed to the extremes: the signal must not change at all
    let p = Arc::new(Params::new());
    for (i, b) in ge7::BANDS.iter().enumerate() { p.set(*b, if i % 2 == 0 { 1.0 } else { 0.0 }); }
    p.set(P::GeLevel, 1.0);
    let mut g = Ge7::new(FS, p.clone());
    assert_eq!(run(&mut g, &x), x, "off must be bit-exact");
    // on with every slider flat: the same signal to within rounding
    let q = on();
    let mut g = Ge7::new(FS, q);
    let y = run(&mut g, &x);
    let err = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    println!("flat GE-7: max |out - in| = {err:e}");
    assert!(err < 1e-6, "flat must be transparent ({err})");
}

#[test]
fn every_band_boosts_and_cuts_by_15_db_at_its_centre_and_little_far_away() {
    for (i, (b, f)) in ge7::BANDS.iter().zip(ge7::FREQS).enumerate() {
        for (v, want) in [(1.0, 15.0), (0.75, 7.5), (0.25, -7.5), (0.0, -15.0)] {
            let p = on();
            p.set(*b, v);
            let got = gain_at(&p, f);
            println!("band {f} Hz slider {v}: {got:+.2} dB at its centre (want {want:+.1})");
            assert!((got - want).abs() < 0.15, "band {i} ({f} Hz) slider {v}: {got:+.2} dB, want {want:+.1}");
        }
        // three octaves away the effect of one slider is below 1 dB
        for far in [f / 8.0, f * 8.0].into_iter().filter(|x| *x > 30.0 && *x < 19000.0) {
            let p = on();
            p.set(*b, 1.0);
            let got = gain_at(&p, far);
            assert!(got.abs() < 1.0, "band {i} at +15 dB still changes {far} Hz by {got:+.2} dB");
        }
    }
}

#[test]
fn level_slider_is_a_plain_gain_of_15_db() {
    for (v, want) in [(1.0, 15.0), (0.75, 7.5), (0.5, 0.0), (0.25, -7.5), (0.0, -15.0)] {
        let p = on();
        p.set(P::GeLevel, v);
        for f in [100.0, 1000.0, 6400.0] {
            let got = gain_at(&p, f);
            assert!((got - want).abs() < 0.05, "LEVEL {v} at {f} Hz: {got:+.3} dB, want {want:+.1}");
        }
    }
}

#[test]
fn drawn_curve_matches_what_the_filters_do() {
    // an arbitrary setting: the response the screen draws must be the one the audio gets
    let v = [0.3, 0.8, 0.5, 0.15, 0.9, 0.35, 0.05];
    let p = on();
    for (b, x) in ge7::BANDS.iter().zip(v) { p.set(*b, x); }
    let freqs = [60.0, 100.0, 150.0, 300.0, 800.0, 1200.0, 2400.0, 3200.0, 5000.0, 6400.0, 9000.0];
    let curve = ge7::curve_db(&v, FS, &freqs);
    for (f, c) in freqs.iter().zip(curve) {
        let got = gain_at(&p, *f);
        assert!((got - c).abs() < 0.1, "{f} Hz: audio {got:+.2} dB, curve {c:+.2} dB");
    }
    let g = Ge7::new(FS, p);
    for f in freqs { assert!((db(g.response_at(f)) - ge7::curve_db(&v, FS, &[f])[0]).abs() < 1e-9); }
}

#[test]
fn moving_a_slider_or_the_switch_while_playing_does_not_click() {
    let x = tone(220.0, 0.3, 48000);
    let step = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let natural = step(&x);
    // sliders thrown from flat to +-15 dB mid-stream
    let p = on();
    let mut g = Ge7::new(FS, p.clone());
    let mut y = run(&mut g, &x[..24000]);
    p.set(P::Ge3200, 1.0); p.set(P::Ge100, 0.0); p.set(P::GeLevel, 0.8);
    y.extend(run(&mut g, &x[24000..]));
    // the tone itself gets louder or quieter with the new sliders, so judge the switch against the steps of the settled sound
    let around = step(&y[23500..25500]);
    let settled = step(&y[y.len() - 8000..]);
    println!("slider jump: max step around the change {around:.4}; the tone's own {natural:.4} before, {settled:.4} once settled");
    assert!(around < natural.max(settled) * 1.15, "moving sliders clicked: {around} vs {natural} / {settled}");
    // the switch: off -> on with big boosts, then back off
    let p = Arc::new(Params::new());
    for b in ge7::BANDS { p.set(b, 1.0); }
    let mut g = Ge7::new(FS, p.clone());
    let mut y = run(&mut g, &x[..16000]);
    p.set(P::GeBypass, 0.0);
    y.extend(run(&mut g, &x[16000..32000]));
    p.set(P::GeBypass, 1.0);
    y.extend(run(&mut g, &x[32000..]));
    let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let worst = step(&y);
    // every slider up makes the 220 Hz note about 12 times louder, so its own steps are 12 times bigger while the pedal is on
    let on_steps = step(&y[26000..31000]);
    println!("switching on and off with every slider at +15 dB: peak {peak:.2}, max step {worst:.4} (the tone's own {natural:.4}, {on_steps:.4} while boosted)");
    assert!(worst < on_steps * 1.1, "switching clicked: {worst} vs {on_steps}");
    assert!(y.iter().all(|v| v.is_finite()));
    // and it ends bit-exact again once it has faded out
    let tail = y.len() - 4000..y.len();
    assert!(y[tail.clone()].iter().zip(&x[tail]).all(|(a, b)| a == b), "the pedal must be transparent again when off");
}

#[test]
fn it_can_cut_the_squeak_band_and_leave_the_notes_alone() {
    // fret and finger squeaks live mostly in the top octaves: cut 6.4 kHz fully and 3.2 kHz by 10 dB, keep the rest flat.
    // (The lowest band is NOT used for this: 100 Hz is where the low E, 82 Hz, and the A, 110 Hz, live.)
    let p = on();
    p.set(P::Ge6400, 0.0); p.set(P::Ge3200, 0.17);
    let notes = [110.0, 196.0, 330.0, 440.0, 659.0];
    let squeaks = [3200.0, 4500.0, 6400.0, 9000.0];
    let worst_note = notes.iter().map(|f| gain_at(&p, *f).abs()).fold(0.0f64, f64::max);
    let best_squeak = squeaks.iter().map(|f| gain_at(&p, *f)).fold(f64::MIN, f64::max);
    println!("notes 110-659 Hz change by at most {worst_note:.2} dB; the 3.2-9 kHz squeak band is cut by at least {:.1} dB", -best_squeak);
    // and the trap: a cut on the 100 Hz band takes the low strings down with it
    let q = on();
    q.set(P::Ge100, 0.3);
    let (e2, a2) = (gain_at(&q, 82.4), gain_at(&q, 110.0));
    println!("100 Hz slider at -6 dB: low E (82.4 Hz) {e2:+.2} dB, A (110 Hz) {a2:+.2} dB");
    assert!(e2 < -3.0 && a2 < -4.0, "the 100 Hz band is expected to cut the low strings");
    assert!(worst_note < 1.0, "the notes themselves were changed by {worst_note} dB");
    assert!(best_squeak < -6.0, "the squeak band is only cut by {} dB", -best_squeak);
}

#[test]
fn board_runs_it_and_it_is_cheap() {
    // in the board, off = the guitar straight through; on with a cut = a changed sound
    let x: Vec<f32> = tone(330.0, 0.2, 24000).iter().zip(tone(5000.0, 0.1, 24000)).map(|(a, b)| a + b).collect();
    let render = |ge_on: bool| {
        let p = Arc::new(Params::new());
        p.set(P::Bypass, 1.0);      // the MT-2 starts on in a new Params
        if ge_on { p.set(P::GeBypass, 0.0); p.set(P::Ge6400, 0.0); p.set(P::Ge3200, 0.0); }
        let mut b = Pedalboard::new(FS, p);
        b.snap_parameters();
        let mut y = vec![0.0f32; x.len()];
        for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) { b.process(i, o); }
        y
    };
    assert_eq!(render(false), x, "a new board with the GE-7 off is transparent");
    let y = render(true);
    let hi = |s: &[f32]| { let h: Vec<f32> = s.windows(2).map(|w| w[1] - w[0]).collect(); rms(&h[12000..]) };
    println!("5 kHz content (difference signal rms): in {:.4}, out {:.4}", hi(&x), hi(&y));
    assert!(hi(&y) < hi(&x) * 0.5, "the cut did not reduce the top end");

    let p = on();
    for (i, b) in ge7::BANDS.iter().enumerate() { p.set(*b, 0.2 + 0.1 * i as f64); }
    let mut g = Ge7::new(FS, p);
    let z = tone(440.0, 0.2, 48000);
    let t = std::time::Instant::now();
    for _ in 0..10 { let _ = run(&mut g, &z); }
    let secs = t.elapsed().as_secs_f64();
    println!("GE-7: {:.0}x realtime ({:.2} % of one core)", 10.0 / secs, secs / 10.0 * 100.0);
    assert!(10.0 / secs > 100.0, "the equalizer should be nearly free: {:.2} % of a core", secs / 10.0 * 100.0);
}
