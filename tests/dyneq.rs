//! Dynamic EQ: knob mappings, flat/off transparency, threshold and knee, cut and boost, band selectivity, attack and release times,
//! what the screen is told, no clicks, and that the drawn curve is the one the filters make.
use pedalz::dyneq::{self, DynEq};
use pedalz::params::{Params, DEFAULT_CHAIN, FX_DYNEQ, P};
use pedalz::pedalboard::Pedalboard;
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

fn db(x: f64) -> f64 { 20.0 * x.max(1e-12).log10() }
fn amp(db: f64) -> f64 { 10f64.powf(db / 20.0) }
fn tone(f: f64, a: f64, n: usize) -> Vec<f32> { (0..n).map(|i| (a * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt() }
/// A pedal that is on with every band flat (gain 0), a given attack and release.
fn flat() -> Arc<Params> {
    let p = Arc::new(Params::new());
    p.set(P::DqBypass, 0.0);
    for b in 0..3 { p.set(dyneq::GAIN[b], dyneq::gain_value(0.0)); }
    p
}
fn band(p: &Params, b: usize, hz: f64, thresh_db: f64, gain_db: f64) {
    p.set(dyneq::FREQ[b], dyneq::freq_value(b, hz));
    p.set(dyneq::THRESH[b], dyneq::thresh_value(thresh_db));
    p.set(dyneq::GAIN[b], dyneq::gain_value(gain_db));
}
fn run(g: &mut DynEq, x: &[f32]) -> Vec<f32> {
    let mut y = x.to_vec();
    for c in y.chunks_mut(128) { g.process_in_place(c); }
    y
}
/// Gain in dB for a steady tone of `a` (linear peak) at `f`, measured over the last half second.
fn gain_at(p: &Arc<Params>, f: f64, a: f64) -> f64 {
    let mut g = DynEq::new(FS, p.clone());
    let x = tone(f, a, 48000);
    let y = run(&mut g, &x);
    db(rms(&y[24000..]) / rms(&x[24000..]))
}

#[test]
fn mappings_defaults_and_names() {
    for b in 0..3 {
        let (lo, hi) = dyneq::FREQ_RANGE[b];
        assert!((dyneq::freq_hz(b, 0.0) - lo).abs() < 1e-9 && (dyneq::freq_hz(b, 1.0) - hi).abs() < 1e-6);
        for hz in [lo * 1.5, (lo * hi).sqrt(), hi * 0.9] { assert!((dyneq::freq_hz(b, dyneq::freq_value(b, hz)) - hz).abs() < 1e-6 * hz); }
    }
    assert_eq!((dyneq::thresh_db(0.0), dyneq::thresh_db(1.0)), (-60.0, 0.0));
    assert_eq!((dyneq::gain_db(0.0), dyneq::gain_db(0.5), dyneq::gain_db(1.0)), (-15.0, 0.0, 15.0));
    assert!((dyneq::attack_ms(0.0) - 0.5).abs() < 1e-9 && (dyneq::attack_ms(1.0) - 30.0).abs() < 1e-9);
    assert!((dyneq::release_ms(0.0) - 20.0).abs() < 1e-9 && (dyneq::release_ms(1.0) - 500.0).abs() < 1e-9);
    for ms in [1.0, 2.0, 10.0] { assert!((dyneq::attack_ms(dyneq::attack_value(ms)) - ms).abs() < 1e-9); }
    for ms in [30.0, 100.0, 400.0] { assert!((dyneq::release_ms(dyneq::release_value(ms)) - ms).abs() < 1e-9); }
    // the soft knee: nothing below the threshold, half the gain 3 dB above it, all of it from 6 dB above
    assert_eq!((dyneq::amount(-40.0, -30.0), dyneq::amount(-30.0, -30.0), dyneq::amount(-27.0, -30.0), dyneq::amount(-24.0, -30.0), dyneq::amount(0.0, -30.0)), (0.0, 0.0, 0.5, 1.0, 1.0));

    let p = Params::new();
    assert_eq!(p.get(P::DqBypass), 1.0, "starts off");
    assert!(P::DqBypass.is_switch());
    for q in [P::Dq1Freq, P::Dq1Thresh, P::Dq1Gain, P::DqAttack, P::DqRelease] { assert!(!q.is_switch(), "{q:?} is remembered between sessions"); }
    // defaults: bands 1 and 2 flat, band 3 = the squeak setting (5 kHz, cuts 9 dB above -36 dB); attack 2 ms, release 100 ms
    assert!((dyneq::freq_hz(0, p.get(P::Dq1Freq)) - 250.0).abs() < 0.01 && (dyneq::freq_hz(1, p.get(P::Dq2Freq)) - 1200.0).abs() < 0.01);
    assert!((dyneq::freq_hz(2, p.get(P::Dq3Freq)) - 5000.0).abs() < 0.01);
    assert!(dyneq::gain_db(p.get(P::Dq1Gain)).abs() < 1e-9 && dyneq::gain_db(p.get(P::Dq2Gain)).abs() < 1e-9);
    assert!((dyneq::gain_db(p.get(P::Dq3Gain)) + 9.0).abs() < 1e-9 && (dyneq::thresh_db(p.get(P::Dq3Thresh)) + 36.0).abs() < 1e-9);
    assert!((dyneq::attack_ms(p.get(P::DqAttack)) - 2.0).abs() < 1e-9 && (dyneq::release_ms(p.get(P::DqRelease)) - 100.0).abs() < 1e-9);
    let keys: Vec<&str> = [P::DqBypass, P::Dq1Freq, P::Dq1Thresh, P::Dq1Gain, P::Dq2Freq, P::Dq2Thresh, P::Dq2Gain, P::Dq3Freq, P::Dq3Thresh, P::Dq3Gain, P::DqAttack, P::DqRelease].iter().map(|p| p.key()).collect();
    assert_eq!(keys, ["dqBypass", "dq1Freq", "dq1Thresh", "dq1Gain", "dq2Freq", "dq2Thresh", "dq2Gain", "dq3Freq", "dq3Thresh", "dq3Gain", "dqAttack", "dqRelease"]);
    assert_eq!(DEFAULT_CHAIN[1], FX_DYNEQ, "second in a new board, right after the GE-7");
}

#[test]
fn off_is_bit_exact_and_flat_bands_are_transparent() {
    let x: Vec<f32> = tone(220.0, 0.3, 24000).iter().zip(tone(5000.0, 0.2, 24000)).map(|(a, b)| a + b).collect();
    // off, with every band set to cut hard on everything: nothing changes
    let p = Arc::new(Params::new());
    for b in 0..3 { band(&p, b, 1000.0, -60.0, -15.0); }
    let mut g = DynEq::new(FS, p);
    assert_eq!(run(&mut g, &x), x, "off must be bit-exact");
    // on, all gains 0: the same signal
    let mut g = DynEq::new(FS, flat());
    let y = run(&mut g, &x);
    let err = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    println!("all gains 0: max |out - in| = {err:e}");
    assert!(err < 1e-6, "{err}");
}

#[test]
fn a_cut_acts_only_above_its_threshold() {
    let p = flat();
    band(&p, 2, 5000.0, -30.0, -12.0);
    // levels are the peak of the tone in the band (the detector has 0 dB gain at its centre)
    let table: Vec<(f64, f64)> = [-50.0, -40.0, -31.0, -30.0, -27.0, -24.0, -15.0, -6.0].iter().map(|l| (*l, gain_at(&p, 5000.0, amp(*l)))).collect();
    for (l, g) in &table { println!("5 kHz tone at {l:+.0} dB: gain {g:+.2} dB"); }
    let g = |l: f64| table.iter().find(|(x, _)| *x == l).unwrap().1;
    assert!(g(-50.0).abs() < 0.2 && g(-40.0).abs() < 0.2, "far below the threshold the band is flat");
    assert!(g(-31.0) > -1.0, "just under the threshold it barely acts ({})", g(-31.0));
    assert!((g(-27.0) + 6.0).abs() < 1.2, "3 dB over: about half the cut ({})", g(-27.0));
    assert!((g(-24.0) + 12.0).abs() < 1.0 && (g(-15.0) + 12.0).abs() < 1.0 && (g(-6.0) + 12.0).abs() < 1.0, "6 dB over and more: the whole cut");
}

#[test]
fn a_boost_works_the_same_way_and_other_bands_are_left_alone() {
    let p = flat();
    band(&p, 1, 1200.0, -30.0, 9.0);
    let (quiet, loud) = (gain_at(&p, 1200.0, amp(-45.0)), gain_at(&p, 1200.0, amp(-10.0)));
    println!("boost band 1.2 kHz: quiet {quiet:+.2} dB, loud {loud:+.2} dB");
    assert!(quiet.abs() < 0.2 && (loud - 9.0).abs() < 1.0);
    // a loud 200 Hz tone and a loud 12 kHz tone are far from the band and its detector: untouched
    for f in [150.0, 12000.0] { let g = gain_at(&p, f, amp(-10.0)); assert!(g.abs() < 1.0, "{f} Hz changed by {g:+.2} dB"); }
    // the same cut on the 5 kHz band does not touch a loud note at 220 Hz
    let q = flat();
    band(&q, 2, 5000.0, -40.0, -15.0);
    assert!(gain_at(&q, 220.0, amp(-10.0)).abs() < 0.2, "a loud low note must not trigger the high band");
    assert!(gain_at(&q, 5000.0, amp(-10.0)) < -13.0);
}

#[test]
fn a_squeak_is_pulled_down_while_it_lasts_and_the_sound_comes_back() {
    // 0.3 s of a quiet 5 kHz component, 0.3 s loud (the squeak), 0.3 s quiet again
    let p = flat();
    band(&p, 2, 5000.0, -30.0, -12.0);
    p.set(P::DqRelease, dyneq::release_value(30.0));
    let (q, l) = (amp(-45.0), amp(-12.0));
    let mut x = tone(5000.0, q, 14400);
    x.extend(tone(5000.0, l, 14400));
    x.extend(tone(5000.0, q, 14400));
    let mut g = DynEq::new(FS, p);
    let y = run(&mut g, &x);
    let gain = |a: usize, b: usize| db(rms(&y[a..b]) / rms(&x[a..b]));
    let (before, during, after) = (gain(7200, 14400), gain(14400 + 7200, 28800), gain(28800 + 9600, 43200));
    println!("quiet part before: {before:+.2} dB, squeak: {during:+.2} dB (full cut -12), quiet part after it: {after:+.2} dB");
    assert!(before.abs() < 0.3 && (during + 12.0).abs() < 1.5 && after.abs() < 0.6);
}

#[test]
fn a_loud_low_note_does_not_trigger_a_high_band() {
    // the case that showed up in an offline render: a note at 196 + 392 Hz (-14 dB) with a faint 5 kHz part (-48 dB) and the band-3 defaults
    // (threshold -36 dB, cut 9 dB). The note's skirts in the 5 kHz detector must stay far below the threshold.
    let p = flat();
    band(&p, 2, 5000.0, -36.0, -9.0);
    let n = 48000;
    let x: Vec<f32> = (0..n).map(|i| { let t = i as f64 / FS; (0.2 * (2.0 * PI * 196.0 * t).sin() + 0.15 * (2.0 * PI * 392.0 * t).sin() + amp(-48.0) * (2.0 * PI * 5000.0 * t).sin()) as f32 }).collect();
    let mut g = DynEq::new(FS, p);
    let y = run(&mut g, &x);
    let (a, b) = (g.applied_db()[2], g.level_db()[2]);
    // the 5 kHz part alone, to compare
    let only: Vec<f32> = tone(5000.0, amp(-48.0), n);
    let hf = |s: &[f32]| { let h: Vec<f32> = s.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect(); rms(&h[24000..]) };
    let change = db(hf(&y) / hf(&x));
    println!("loud low note + faint 5 kHz: band 3 sees {b:.1} dB, applies {a:+.2} dB; high-frequency content changes by {change:+.2} dB (only the 5 kHz part alone: {:.1} dB)", db(hf(&only)));
    // the detector hears the faint 5 kHz part itself (-48 dB): anything the note adds on top of that must be under 1.5 dB
    assert!(b < -46.5, "the low note leaks into the 5 kHz detector: {b} dB");
    assert!(a.abs() < 0.05 && change.abs() < 0.3, "the high band acted on a low note: {a} dB / {change} dB");
}

#[test]
fn attack_and_release_times() {
    // a steady tone 6.5 dB above the threshold: the follower has to climb to 6 dB above it for the full cut
    let time_to_full = |attack_ms: f64| {
        let p = flat();
        band(&p, 2, 5000.0, -30.0, -12.0);
        p.set(P::DqAttack, dyneq::attack_value(attack_ms));
        let mut g = DynEq::new(FS, p);
        let x = tone(5000.0, amp(-23.5), 24000);
        for (i, c) in x.chunks(16).enumerate() {
            let mut b = c.to_vec();
            g.process_in_place(&mut b);
            if g.applied_db()[2] <= -11.0 { return Some((i + 1) as f64 * 16.0 / FS * 1000.0); }
        }
        None
    };
    let (fast, slow) = (time_to_full(0.5).expect("fast attack never reached the cut"), time_to_full(30.0).expect("slow attack never reached the cut"));
    println!("time to the full cut: attack 0.5 ms -> {fast:.1} ms, attack 30 ms -> {slow:.1} ms");
    assert!(fast < 8.0, "fast attack took {fast} ms");
    assert!(slow > 40.0 && slow < 250.0, "a 30 ms attack took {slow} ms");
    assert!(slow > 6.0 * fast);

    // release: after a loud burst ends, the cut is still half there after a fraction of the release time and gone after several
    let release_curve = |release_ms: f64| {
        let p = flat();
        band(&p, 2, 5000.0, -30.0, -12.0);
        p.set(P::DqRelease, dyneq::release_value(release_ms));
        let mut g = DynEq::new(FS, p);
        run(&mut g, &tone(5000.0, amp(-12.0), 9600));
        assert!(g.applied_db()[2] < -11.9);
        let mut out = vec![];
        let silence = vec![0.0f32; 480];                      // 10 ms steps
        for _ in 0..80 { run(&mut g, &silence); out.push(g.applied_db()[2]); }
        out
    };
    let ms_until = |c: &[f64], limit: f64| c.iter().position(|v| *v > limit).map(|i| (i + 1) as f64 * 10.0);
    let (r_fast, r_slow) = (release_curve(20.0), release_curve(400.0));
    let (t_fast, t_slow) = (ms_until(&r_fast, -2.0), ms_until(&r_slow, -2.0));
    println!("time for the cut to shrink from -12 dB to -2 dB: release 20 ms -> {t_fast:?} ms, release 400 ms -> {t_slow:?} ms");
    assert!(t_fast.unwrap() <= 120.0, "{t_fast:?}");
    assert!(t_slow.map_or(true, |t| t >= 400.0), "a 400 ms release let go after {t_slow:?} ms");
}

#[test]
fn the_screen_is_told_what_is_happening() {
    let p = flat();
    band(&p, 2, 5000.0, -30.0, -12.0);
    let mut g = DynEq::new(FS, p.clone());
    run(&mut g, &tone(5000.0, amp(-12.0), 9600));
    let (gain, level) = (pedalz::params::Params::take(&p.dq_gain[2]), pedalz::params::Params::take(&p.dq_level[2]) - dyneq::LEVEL_OFFSET);
    println!("published for band 3: gain change {gain:.2} dB, level {level:.1} dB (the tone is -12 dB)");
    assert!(gain > 11.0 && gain <= 12.01, "{gain}");
    assert!((level + 12.0).abs() < 1.5, "{level}");
    assert_eq!(pedalz::params::Params::take(&p.dq_gain[2]), 0.0, "taking it resets it");
    // bands 1 and 2 saw nothing at 5 kHz at -12 dB... band 2 (1.2 kHz) hears it faintly, but has no gain to apply
    assert!(pedalz::params::Params::take(&p.dq_gain[0]) < 0.01 && pedalz::params::Params::take(&p.dq_gain[1]) < 0.01);
    assert!(g.level_db()[2] > -20.0 && g.level_db()[0] < -35.0, "{:?}", g.level_db());
}

#[test]
fn moving_knobs_or_the_switch_while_playing_does_not_click() {
    let x = tone(220.0, 0.3, 48000);
    let step = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let natural = step(&x);
    // band 1 on the note, then its gain and threshold are thrown mid-stream
    let p = flat();
    band(&p, 0, 220.0, -20.0, 0.0);
    let mut g = DynEq::new(FS, p.clone());
    let mut y = run(&mut g, &x[..24000]);
    band(&p, 0, 220.0, -40.0, -15.0);
    y.extend(run(&mut g, &x[24000..]));
    let (around, settled) = (step(&y[23500..30000]), step(&y[y.len() - 8000..]));
    println!("knob jump: max step around the change {around:.4}; the note's own {natural:.4} before, {settled:.4} once settled");
    assert!(around < natural.max(settled) * 1.15 + 1e-4, "knobs clicked: {around} vs {natural} / {settled}");
    // frequency of a band moved across the note
    let p = flat();
    band(&p, 1, 400.0, -50.0, -15.0);
    let mut g = DynEq::new(FS, p.clone());
    let mut y = run(&mut g, &x[..24000]);
    p.set(dyneq::FREQ[1], dyneq::freq_value(1, 2500.0));
    y.extend(run(&mut g, &x[24000..]));
    assert!(step(&y[23500..30000]) < natural.max(step(&y[y.len() - 8000..])) * 1.2 + 1e-4);
    // the switch, with a heavy cut on
    let p = Arc::new(Params::new());
    band(&p, 0, 220.0, -60.0, -15.0);
    let mut g = DynEq::new(FS, p.clone());
    let mut y = run(&mut g, &x[..16000]);
    p.set(P::DqBypass, 0.0);
    y.extend(run(&mut g, &x[16000..32000]));
    p.set(P::DqBypass, 1.0);
    y.extend(run(&mut g, &x[32000..]));
    assert!(y.iter().all(|v| v.is_finite()));
    let worst = step(&y);
    assert!(worst < natural * 1.1, "switching clicked: {worst} vs {natural}");
    let tail = y.len() - 4000..y.len();
    assert!(y[tail.clone()].iter().zip(&x[tail]).all(|(a, b)| a == b), "off again must be bit-exact");
}

#[test]
fn the_drawn_curve_is_the_curve_the_filters_make() {
    // thresholds at the minimum and loud tones: every band is fully in, so the static curve must match the audio
    let p = flat();
    band(&p, 0, 180.0, -60.0, -9.0);
    band(&p, 1, 900.0, -60.0, 6.0);
    band(&p, 2, 4500.0, -60.0, -12.0);
    let freqs = [100.0, 180.0, 400.0, 900.0, 2000.0, 4500.0, 9000.0];
    let curve = dyneq::curve_db([180.0, 900.0, 4500.0], [-9.0, 6.0, -12.0], FS, &freqs);
    for (f, c) in freqs.iter().zip(curve) {
        let got = gain_at(&p, *f, amp(-8.0));
        assert!((got - c).abs() < 0.6, "{f} Hz: audio {got:+.2} dB, curve {c:+.2} dB");
    }
}

#[test]
fn in_the_board_a_quiet_5k_part_passes_and_a_loud_one_is_cut_and_it_is_cheap() {
    let render = |dq_on: bool, a: f64| {
        let p = Arc::new(Params::new());
        p.set(P::Bypass, 1.0);                       // the MT-2 starts on in a new Params
        if dq_on { p.set(P::DqBypass, 0.0); }        // band 3's defaults: 5 kHz, -9 dB above -36 dB
        let mut b = Pedalboard::new(FS, p);
        b.snap_parameters();
        let x: Vec<f32> = tone(330.0, 0.2, 48000).iter().zip(tone(5000.0, a, 48000)).map(|(x, y)| x + y).collect();
        let mut y = vec![0.0f32; x.len()];
        for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) { b.process(i, o); }
        (x, y)
    };
    let hf = |s: &[f32]| { let h: Vec<f32> = s.windows(2).map(|w| w[1] - w[0]).collect(); rms(&h[24000..]) };
    let (xq, off) = render(false, amp(-50.0));
    assert_eq!(off, xq, "off: transparent");
    let (_, yq) = render(true, amp(-50.0));
    let (xl, yl) = render(true, amp(-20.0));
    let (qr, lr) = (hf(&yq) / hf(&xq), hf(&yl) / hf(&xl));
    println!("high-frequency content kept: quiet 5 kHz part {:.2} ({:+.1} dB), loud 5 kHz part {:.2} ({:+.1} dB)", qr, db(qr), lr, db(lr));
    assert!(qr > 0.9, "a quiet 5 kHz part must pass ({qr})");
    assert!(lr < 0.5, "a loud 5 kHz part must be cut ({lr})");

    let p = flat();
    for b in 0..3 { band(&p, b, [250.0, 1200.0, 5000.0][b], -50.0, -6.0); }
    let mut g = DynEq::new(FS, p);
    let z = tone(440.0, 0.2, 48000);
    let t = std::time::Instant::now();
    for _ in 0..10 { let _ = run(&mut g, &z); }
    let secs = t.elapsed().as_secs_f64();
    println!("dynamic EQ: {:.0}x realtime ({:.2} % of one core)", 10.0 / secs, secs / 10.0 * 100.0);
    assert!(10.0 / secs > 50.0, "{:.2} % of a core", secs / 10.0 * 100.0);
}
