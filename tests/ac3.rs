//! AC-3 style acoustic simulator: bypass, bounds, what the modes, BODY, TOP, REVERB and LEVEL do, no delay, cost.
use pedalz::ac3::{self, Ac3};
use pedalz::fxutil::Biquad;
use pedalz::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

fn tone(f: f64, a: f64, n: usize) -> Vec<f32> { (0..n).map(|i| (a * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }
fn ac(mode: usize, set: impl Fn(&Params)) -> (Arc<Params>, Ac3) {
    let p = Arc::new(Params::new());
    p.set(P::Ac3Bypass, 0.0); p.set(P::Ac3Mode, ac3::mode_value(mode)); p.set(P::Ac3Reverb, 0.0); set(&p);
    // These structural tests were written for the original voicings (Tuning::legacy): what their modes, knobs and compressor do. The fitted voicings are in tests/ac3model.rs.
    let mut a = Ac3::with_tuning(FS, p.clone(), None, ac3::Tuning::legacy()); a.snap_parameters();
    (p, a)
}
fn run(a: &mut Ac3, x: &[f32]) -> Vec<f32> { let mut y = x.to_vec(); for c in y.chunks_mut(128) { a.process_in_place(c); } y }
/// Gain of the whole pedal at `f` Hz for a small signal, measured on a sine (after it has settled).
fn gain_at(mode: usize, f: f64, set: &dyn Fn(&Params)) -> f64 {
    let (_, mut a) = ac(mode, |p| set(p));
    let x = tone(f, 0.01, 48000);
    let y = run(&mut a, &x);
    db(rms(&y[24000..]) / rms(&x[24000..]))
}
fn noise(rms_amp: f64, n: usize) -> Vec<f32> {
    let mut s = 3u64;
    (0..n).map(|_| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (((s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) * rms_amp * 3f64.sqrt()) as f32 }).collect()
}

#[test]
fn bypass_is_bit_exact_and_silence_stays_silent() {
    let x = tone(220.0, 0.4, 24000);
    for mode in 0..4 {
        let p = Arc::new(Params::new());
        p.set(P::Ac3Mode, ac3::mode_value(mode));
        let mut a = Ac3::new(FS, p); a.snap_parameters();
        assert_eq!(run(&mut a, &x), x, "bypass must be transparent in mode {mode}");
        let (_, mut a) = ac(mode, |p| { p.set(P::Ac3Reverb, 1.0); p.set(P::Ac3Body, 1.0); p.set(P::Ac3Top, 1.0); });
        assert!(run(&mut a, &vec![0.0; 48000]).iter().all(|v| *v == 0.0), "mode {mode}");
    }
}

#[test]
fn mode_helpers_and_voices() {
    assert_eq!(ac3::MODES, ["STANDARD", "JUMBO", "ENHANCED", "PIEZO"]);
    for m in 0..4 { assert_eq!(ac3::mode_of(ac3::mode_value(m)), m); }
    assert_eq!((ac3::mode_of(-1.0), ac3::mode_of(2.0), ac3::mode_of(0.4)), (0, 3, 1));
    // BODY and TOP: 0 = nothing, 5 = the mode as designed, 10 = twice
    for m in 0..4 {
        let v = ac3::Tuning::fitted().voices[m];
        assert_eq!(ac3::body_gain_db(m, 0.0), 0.0);
        assert!((ac3::body_gain_db(m, 0.5) - v.body_db).abs() < 1e-12);
        assert!((ac3::top_gain_db(m, 1.0) - 2.0 * v.top_db).abs() < 1e-12);
    }
}

#[test]
fn stays_bounded_and_finite_at_extreme_settings() {
    let loud: Vec<f32> = tone(110.0, 0.7, 48000).iter().zip(tone(3300.0, 0.3, 48000)).map(|(a, b)| a + b).collect();
    for mode in 0..4 {
        for (b, t, r, l) in [(1.0, 1.0, 1.0, 1.0), (0.0, 0.0, 0.0, 0.0), (1.0, 0.0, 1.0, 1.0), (0.0, 1.0, 0.5, 1.0)] {
            let (_, mut a) = ac(mode, |p| { p.set(P::Ac3Body, b); p.set(P::Ac3Top, t); p.set(P::Ac3Reverb, r); p.set(P::Ac3Level, l); });
            let y = run(&mut a, &loud);
            assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "mode {mode} body {b} top {t} reverb {r} level {l}");
        }
    }
}

#[test]
fn the_four_modes_have_their_own_voicing() {
    let freqs = [60.0, 85.0, 105.0, 200.0, 500.0, 1700.0, 2800.0, 3500.0, 8000.0, 12000.0];
    let curves: Vec<Vec<f64>> = (0..4).map(|m| freqs.iter().map(|f| gain_at(m, *f, &|_| {})).collect()).collect();
    for (m, c) in curves.iter().enumerate() {
        println!("{:<9} {}", ac3::MODES[m], c.iter().zip(freqs).map(|(g, f)| format!("{f:.0}Hz {g:+.1}")).collect::<Vec<_>>().join("  "));
    }
    // all modes are distinct (a clear difference somewhere in the spectrum)
    for a in 0..4 { for b in a + 1..4 {
        let d = curves[a].iter().zip(&curves[b]).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
        assert!(d > 3.0, "{} and {} are too alike ({d:.1} dB)", ac3::MODES[a], ac3::MODES[b]);
    } }
    let g = |m: usize, f: f64| curves[m][freqs.iter().position(|x| *x == f).unwrap()];
    // JUMBO: a deeper body than STANDARD (more at 85 Hz, relatively)
    assert!(g(ac3::MODE_JUMBO, 85.0) - g(ac3::MODE_JUMBO, 500.0) > g(ac3::MODE_STANDARD, 85.0) - g(ac3::MODE_STANDARD, 500.0) + 2.0);
    // ENHANCED: more air than STANDARD
    assert!(g(ac3::MODE_ENHANCED, 8000.0) > g(ac3::MODE_STANDARD, 8000.0) + 2.0);
    // PIEZO: thin lows and a peak around 1.7 kHz
    assert!(g(ac3::MODE_PIEZO, 60.0) < g(ac3::MODE_STANDARD, 60.0) - 5.0, "the piezo is thin");
    assert!(g(ac3::MODE_PIEZO, 1700.0) > g(ac3::MODE_PIEZO, 500.0) + 4.0, "the piezo quacks around 1.7 kHz");
}

#[test]
fn body_and_top_scale_the_two_resonances() {
    for m in 0..4 {
        let v = &ac3::VOICES[m];
        let body = |k: f64| gain_at(m, v.body_hz, &|p| { p.set(P::Ac3Body, k); });
        let (b0, b5, b10) = (body(0.0), body(0.5), body(1.0));
        println!("{}: BODY 0/5/10 at {:.0} Hz: {b0:+.1} / {b5:+.1} / {b10:+.1} dB", ac3::MODES[m], v.body_hz);
        assert!(b5 - b0 > v.body_db * 0.6 && b10 - b5 > v.body_db * 0.6, "BODY must add its resonance in steps ({m})");
        let top = |k: f64| gain_at(m, v.top_hz, &|p| { p.set(P::Ac3Top, k); });
        let (t0, t5, t10) = (top(0.0), top(0.5), top(1.0));
        println!("{}: TOP 0/5/10 at {:.0} Hz: {t0:+.1} / {t5:+.1} / {t10:+.1} dB", ac3::MODES[m], v.top_hz);
        assert!(t5 - t0 > v.top_db * 0.6 && t10 - t5 > v.top_db * 0.6, "TOP must add its resonance in steps ({m})");
        // each knob leaves the other region alone
        let off_body = gain_at(m, 8000.0, &|p| p.set(P::Ac3Body, 1.0)) - gain_at(m, 8000.0, &|p| p.set(P::Ac3Body, 0.0));
        assert!(off_body.abs() < 1.0, "BODY must not change 8 kHz ({off_body:.2} dB)");
    }
}

#[test]
fn level_and_the_compressor() {
    // LEVEL is a plain gain, quadratic like the other pedals: knob 5 is the reference, 10 is 12 dB up
    let at = |l: f64| gain_at(ac3::MODE_STANDARD, 1000.0, &|p| p.set(P::Ac3Level, l));
    let (l0, l5, l10) = (at(0.0), at(0.5), at(1.0));
    println!("LEVEL 0 / 5 / 10 at 1 kHz: {l0:.1} / {l5:+.1} / {l10:+.1} dB");
    assert!(l0 < -60.0 && (l10 - l5 - 12.0).abs() < 0.3);
    // the compressor evens out dynamics: 20 dB more input gives clearly less than 20 dB more output (PIEZO harder than STANDARD)
    let spread = |m: usize| {
        let out = |a: f64| { let (_, mut x) = ac(m, |_| {}); let y = run(&mut x, &tone(1000.0, a, 48000)); db(rms(&y[24000..])) };
        out(0.5) - out(0.05)
    };
    let (s_std, s_piezo) = (spread(ac3::MODE_STANDARD), spread(ac3::MODE_PIEZO));
    println!("20 dB more input -> {s_std:.1} dB more output (standard), {s_piezo:.1} dB (piezo)");
    assert!(s_std < 19.0 && s_std > 8.0 && s_piezo < s_std, "compression: standard {s_std}, piezo {s_piezo}");
}

#[test]
fn reverb_knob_adds_a_tail_and_zero_adds_none() {
    // a short burst, then silence: with REVERB the sound rings on, without it it stops
    let mut x = tone(330.0, 0.2, 4800);
    x.extend(vec![0.0f32; 48000]);
    let tail = |r: f64| { let (_, mut a) = ac(ac3::MODE_STANDARD, |p| p.set(P::Ac3Reverb, r)); let y = run(&mut a, &x); rms(&y[4800 + 14400..4800 + 38400]) };
    let (t0, t3, t10) = (tail(0.0), tail(0.3), tail(1.0));
    println!("tail after the burst: reverb 0 {:.1} dBFS, 3 {:.1} dBFS, 10 {:.1} dBFS", db(t0), db(t3), db(t10));
    assert!(db(t0) < -90.0, "no reverb, no tail");
    assert!(db(t3) > -75.0 && db(t10) > db(t3) + 3.0 && db(t10) > -60.0, "the reverb tail must grow with the knob");
    // the tail is about a second: it has mostly gone after 2 s of silence
    let (_, mut a) = ac(ac3::MODE_STANDARD, |p| p.set(P::Ac3Reverb, 0.5));
    let mut long = x.clone(); long.extend(vec![0.0f32; 96000]);
    let y = run(&mut a, &long);
    assert!(db(rms(&y[y.len() - 9600..])) < db(rms(&y[4800 + 4800..4800 + 14400])) - 20.0);
}

#[test]
fn changing_mode_while_playing_does_not_click_and_there_is_no_delay() {
    let x = tone(220.0, 0.3, 48000);
    let (p, mut a) = ac(ac3::MODE_STANDARD, |_| {});
    let mut y = run(&mut a, &x[..24000]);
    p.set(P::Ac3Mode, ac3::mode_value(ac3::MODE_PIEZO));
    y.extend(run(&mut a, &x[24000..]));
    assert!(y.iter().all(|v| v.is_finite()));
    let step = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let (before, after, around) = (step(&y[12000..24000]), step(&y[36000..]), step(&y[24000..26400]));
    let peak = y.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    let allowed = before.max(after) * 1.1 + peak / 240.0;
    println!("max sample step: before {before:.4}, after {after:.4}, around the switch {around:.4} (allowed {allowed:.4})");
    assert!(around <= allowed, "mode change clicked");
    // no latency: an impulse comes out at once (minimum-phase filters)
    let (_, mut a) = ac(ac3::MODE_ENHANCED, |_| {});
    let mut imp = vec![0.0f32; 480]; imp[0] = 0.5;
    let y = run(&mut a, &imp);
    let first = y.iter().position(|v| v.abs() > 0.01).unwrap();
    assert!(first <= 1, "the first output sample appears at {first}");
}

#[test]
fn it_is_cheap_and_the_filter_helpers_are_sane() {
    for mode in 0..4 {
        let (_, mut a) = ac(mode, |p| p.set(P::Ac3Reverb, 0.5));
        let x = noise(0.1, 48000);
        let t = std::time::Instant::now();
        run(&mut a, &x);
        let rt = 1.0 / t.elapsed().as_secs_f64();
        println!("AC-3 {}: {rt:.0}x realtime ({:.2} % of a core)", ac3::MODES[mode], 100.0 / rt);
        assert!(rt > 50.0);
    }
    let mut b = Biquad::identity();
    b.peaking(FS, 105.0, 6.0, 1.4);
    assert!((db(b.gain_at(FS, 105.0)) - 6.0).abs() < 0.05);
}

#[test]
fn a_hard_played_guitar_keeps_its_level_and_soft_playing_is_lifted() {
    // The make-up gain is automatic: a signal peaking at -6 dBFS comes out about as loud as it went in, in every mode (before, a hot
    // guitar came out 8-10 dB quieter than it went in); softer playing is lifted towards it, never the other way round.
    let gain = |m: usize, peak_db: f64| {
        let (_, mut a) = ac(m, |_| {});
        let x = tone(1000.0, 10f64.powf(peak_db / 20.0), 48000);
        let y = run(&mut a, &x);
        db(rms(&y[24000..]) / rms(&x[24000..]))
    };
    for m in 0..4 {
        let (g0, g6, g12, g24) = (gain(m, -0.0), gain(m, -6.0), gain(m, -12.0), gain(m, -24.0));
        println!("{}: gain at peak 0 / -6 / -12 / -24 dBFS = {g0:+.1} / {g6:+.1} / {g12:+.1} / {g24:+.1} dB", ac3::MODES[m]);
        assert!(g6.abs() < 3.0, "{}: a -6 dBFS guitar changes by {g6:+.1} dB", ac3::MODES[m]);
        assert!(g0 > g6 - 7.0, "{}: a full-scale guitar is crushed ({g0:+.1} vs {g6:+.1})", ac3::MODES[m]);
        assert!(g12 > g6 + 2.0 && g24 > g12 + 2.0, "{}: soft playing is not lifted ({g24:+.1}, {g12:+.1}, {g6:+.1})", ac3::MODES[m]);
        assert!(g24 < g6 + 13.0, "{}: soft playing lifted too much ({g24:+.1})", ac3::MODES[m]);
    }
}

#[test]
fn enhance_has_a_sharper_attack_than_the_standard_voicing() {
    // Boss: ENHANCE "propose une attaque plus franche que les timbres standards". A tone burst: how far the level 5 to 15 ms in sticks out
    // above the steady part. A slower compressor attack lets the pick through, so ENHANCE sticks out more than STANDARD / JUMBO / PIEZO.
    let sticks_out = |m: usize| {
        let (_, mut a) = ac(m, |_| {});
        let mut x = vec![0.0f32; 4800]; x.extend(tone(1000.0, 0.5, 48000));
        let y = run(&mut a, &x);
        let early = rms(&y[4800 + 240..4800 + 720]);              // 5 to 15 ms after the note starts
        let steady = rms(&y[4800 + 24000..]);
        db(early / steady)
    };
    let v: Vec<f64> = (0..4).map(sticks_out).collect();
    println!("attack sticks out by {:.1} / {:.1} / {:.1} / {:.1} dB (standard / jumbo / enhance / piezo)", v[0], v[1], v[2], v[3]);
    assert!(v[2] > v[0] + 1.5 && v[2] > v[1] + 1.5 && v[2] > v[3] + 1.5, "enhance attack is not sharper: {v:?}");
}
