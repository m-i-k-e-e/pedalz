//! JB-2 style angry driver and NS-2 style noise suppressor: bypass, bounds, what each control and mode does, timing, cost.
use pedalz::jb2::{self, Jb2};
use pedalz::ns2::{self, Ns2};
use pedalz::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

fn tone(f: f64, a: f64, n: usize) -> Vec<f32> { (0..n).map(|i| (a * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
fn dbfs(rms_amp: f64) -> f64 { 20.0 * (rms_amp + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn amp_db(d: f64) -> f64 { 10f64.powf(d / 20.0) }
/// White noise (uniform) with the given rms.
fn noise(rms_amp: f64, n: usize, seed: u64) -> Vec<f32> {
    let mut s = seed;
    (0..n).map(|_| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) * rms_amp * 3f64.sqrt() }).map(|v| v as f32).collect()
}
fn bin(s: &[f32], f: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in s.iter().enumerate() { let w = 2.0 * PI * f * i as f64 / FS; re += *v as f64 * w.cos(); im += *v as f64 * w.sin(); }
    2.0 * (re * re + im * im).sqrt() / s.len() as f64
}
fn thd(s: &[f32], f: f64) -> f64 { ((2..=10).map(|h| bin(s, f * h as f64).powi(2)).sum::<f64>()).sqrt() / bin(s, f) }
fn add(a: &[f32], b: &[f32]) -> Vec<f32> { a.iter().zip(b).map(|(x, y)| x + y).collect() }

// ------------------------------------------------------------------------------------------------ JB-2

fn jb(mode: usize, set: impl Fn(&Params)) -> (Arc<Params>, Jb2) {
    let p = Arc::new(Params::new());
    p.set(P::JbBypass, 0.0); p.set(P::JbMode, jb2::mode_value(mode)); set(&p);
    let mut m = Jb2::new(FS, p.clone()); m.snap_parameters();
    (p, m)
}
/// The original (hand-made) circuit numbers.
fn jb_legacy(mode: usize, set: impl Fn(&Params)) -> (Arc<Params>, Jb2) {
    let p = Arc::new(Params::new());
    p.set(P::JbBypass, 0.0); p.set(P::JbMode, jb2::mode_value(mode)); set(&p);
    let mut m = Jb2::with_tuning(FS, p.clone(), None, jb2::Tuning::legacy()); m.snap_parameters();
    (p, m)
}
fn run_jb(m: &mut Jb2, x: &[f32]) -> Vec<f32> { let mut y = x.to_vec(); for c in y.chunks_mut(128) { m.process_in_place(c); } y }
fn max_diff(a: &[f32], b: &[f32]) -> f32 { a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max) }

#[test]
fn jb2_bypass_is_bit_exact_and_silence_stays_silent() {
    let x = tone(220.0, 0.4, 24000);
    for mode in 0..5 {
        let p = Arc::new(Params::new());
        p.set(P::JbMode, jb2::mode_value(mode));
        let mut m = Jb2::new(FS, p); m.snap_parameters();
        assert_eq!(run_jb(&mut m, &x), x, "bypass must be transparent in mode {mode}");
        let (_, mut m) = jb(mode, |p| { p.set(P::JbBdDrive, 1.0); p.set(P::JbAcDrive, 1.0); });
        assert!(run_jb(&mut m, &vec![0.0; 48000]).iter().all(|v| *v == 0.0), "mode {mode}");
    }
}

#[test]
fn jb2_mode_helpers() {
    assert_eq!(jb2::MODES.len(), 5);
    for m in 0..5 { assert_eq!(jb2::mode_of(jb2::mode_value(m)), m); }
    assert_eq!((jb2::mode_of(-1.0), jb2::mode_of(2.0), jb2::mode_of(0.37)), (0, 4, 1));
    assert_eq!(Params::new().get(P::JbMode), 0.0, "starts on the Blues Driver side");
}

#[test]
fn jb2_stays_bounded_and_finite_at_extreme_settings() {
    let loud: Vec<f32> = add(&tone(110.0, 0.6, 48000), &tone(3300.0, 0.4, 48000));
    for mode in 0..5 {
        for (d, t, l) in [(1.0, 1.0, 1.0), (0.0, 0.0, 0.0), (1.0, 0.0, 1.0), (0.0, 1.0, 1.0)] {
            let (_, mut m) = jb(mode, |p| for q in [P::JbBdDrive, P::JbAcDrive] { p.set(q, d) });
            let (_, mut m2) = jb(mode, |p| {
                for q in [P::JbBdDrive, P::JbAcDrive] { p.set(q, d) }
                for q in [P::JbBdTone, P::JbAcTone] { p.set(q, t) }
                for q in [P::JbBdLevel, P::JbAcLevel] { p.set(q, l) }
            });
            for fx in [&mut m, &mut m2] {
                let y = run_jb(fx, &loud);
                assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "mode {mode} drive {d} tone {t} level {l}");
            }
        }
    }
}

#[test]
fn jb2_each_mode_uses_only_the_sides_it_should() {
    let x = tone(196.0, 0.15, 24000);
    let play = |mode: usize, set: &dyn Fn(&Params)| { let (_, mut m) = jb(mode, |p| set(p)); run_jb(&mut m, &x) };
    // BD alone ignores every AC knob, AC alone ignores every BD knob (bit for bit)
    let a = play(jb2::MODE_BD, &|_| {});
    let b = play(jb2::MODE_BD, &|p| { p.set(P::JbAcDrive, 1.0); p.set(P::JbAcTone, 0.0); p.set(P::JbAcLevel, 1.0); });
    assert_eq!(a, b, "BD mode must ignore the AC knobs");
    let c = play(jb2::MODE_AC, &|_| {});
    let d = play(jb2::MODE_AC, &|p| { p.set(P::JbBdDrive, 1.0); p.set(P::JbBdTone, 0.0); p.set(P::JbBdLevel, 1.0); });
    assert_eq!(c, d, "AC mode must ignore the BD knobs");
    assert!(max_diff(&a, &c) > 0.05, "the two sides must sound different");
    // every other mode reacts to both sides' knobs
    for mode in [jb2::MODE_BD_AC, jb2::MODE_AC_BD, jb2::MODE_PARALLEL] {
        let base = play(mode, &|_| {});
        let bd = play(mode, &|p| p.set(P::JbBdDrive, 0.9));
        let ac = play(mode, &|p| p.set(P::JbAcLevel, 0.9));
        assert!(max_diff(&base, &bd) > 0.01 && max_diff(&base, &ac) > 0.01, "mode {mode} must use both sides");
    }
    // the series orders differ from each other and from the parallel mode
    let (s1, s2, par) = (play(jb2::MODE_BD_AC, &|_| {}), play(jb2::MODE_AC_BD, &|_| {}), play(jb2::MODE_PARALLEL, &|_| {}));
    assert!(max_diff(&s1, &s2) > 0.02 && max_diff(&s1, &par) > 0.02 && max_diff(&s2, &par) > 0.02);
}

#[test]
fn jb2_drive_adds_distortion_and_the_angry_side_is_the_heavier_one() {
    let x = tone(220.0, 0.15, 48000);
    let thd_at = |mode: usize, drive: f64| {
        let (_, mut m) = jb(mode, |p| { p.set(P::JbBdDrive, drive); p.set(P::JbAcDrive, drive); });
        thd(&run_jb(&mut m, &x)[24000..], 220.0)
    };
    for mode in [jb2::MODE_BD, jb2::MODE_AC] {
        let mut last = 0.0;
        for d in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let t = thd_at(mode, d);
            println!("{}: drive {d}: THD {:.1} %", jb2::MODES[mode], t * 100.0);
            assert!(t >= last - 0.005, "{}: distortion must not drop as DRIVE goes up", jb2::MODES[mode]);
            last = t;
        }
    }
    // "BD = lower-gain side (boost to overdrive), AC = medium-high overdrive up to distortion": the original numbers were made that way.
    let legacy_thd = |mode: usize, drive: f64| {
        let (_, mut m) = jb_legacy(mode, |p| { p.set(P::JbBdDrive, drive); p.set(P::JbAcDrive, drive); });
        thd(&run_jb(&mut m, &x)[24000..], 220.0)
    };
    for d in [0.3, 0.5, 0.7] {
        let (bd, ac) = (legacy_thd(jb2::MODE_BD, d), legacy_thd(jb2::MODE_AC, d));
        println!("original numbers, drive {d}: BD {:.1} %, AC {:.1} %", bd * 100.0, ac * 100.0);
        assert!(ac > bd * 1.3, "AC should be the more distorted side at drive {d} ({ac:.3} vs {bd:.3})");
    }
    // the fitted numbers (what the captures showed) keep the two sides in the same league at mid drive and the AC side clearly heavier at the top
    for d in [0.3, 0.5, 0.7] {
        let (bd, ac) = (thd_at(jb2::MODE_BD, d), thd_at(jb2::MODE_AC, d));
        println!("fitted numbers, drive {d}: BD {:.1} %, AC {:.1} %", bd * 100.0, ac * 100.0);
        assert!(ac > bd * 0.7 && ac < bd * 2.5, "the two sides should stay comparable at drive {d} ({ac:.3} vs {bd:.3})");
    }
    assert!(legacy_thd(jb2::MODE_BD, 0.0) < 0.12, "BD at minimum drive is a gentle boost (the original numbers)");
    assert!(thd_at(jb2::MODE_BD, 0.0) < 0.2, "BD at minimum drive stays milder than the heavy side (the fitted numbers)");
    assert!(thd_at(jb2::MODE_AC, 1.0) > 0.25, "AC at full drive is a distortion");
}

#[test]
fn jb2_blues_side_is_dynamic_and_the_series_mode_boosts() {
    // touch sensitivity: a soft pick is much cleaner than a hard one, which is what "cleans up with the volume knob" means
    let at = |a: f64| { let (_, mut m) = jb(jb2::MODE_BD, |p| p.set(P::JbBdDrive, 0.5)); thd(&run_jb(&mut m, &tone(220.0, a, 48000))[24000..], 220.0) };
    let (soft, hard) = (at(0.02), at(0.3));
    println!("BD at drive 5: THD {:.1} % soft pick, {:.1} % hard pick", soft * 100.0, hard * 100.0);
    assert!(soft < hard * 0.5, "the Blues Driver side must clean up when played softly ({soft} vs {hard})");
    // BD into AC: the BD side's level is the booster, so raising it pushes the AC side harder
    let quiet = tone(220.0, 0.02, 48000);
    let series = |bd_level: f64| { let (_, mut m) = jb(jb2::MODE_BD_AC, |p| { p.set(P::JbBdDrive, 0.3); p.set(P::JbBdLevel, bd_level); p.set(P::JbAcDrive, 0.3); });
        thd(&run_jb(&mut m, &quiet)[24000..], 220.0) };
    let ac_alone = { let (_, mut m) = jb(jb2::MODE_AC, |p| p.set(P::JbAcDrive, 0.3)); thd(&run_jb(&mut m, &quiet)[24000..], 220.0) };
    let (lo, hi) = (series(0.3), series(0.9));
    println!("quiet note, AC drive 3: AC alone THD {:.1} %, BD>AC with BD level 3: {:.1} %, level 9: {:.1} %", ac_alone * 100.0, lo * 100.0, hi * 100.0);
    assert!(hi > lo + 0.03, "a hotter first stage must drive the second one harder ({lo} -> {hi})");
    assert!(hi > ac_alone + 0.03, "the series connection must add gain over the Angry Charlie side alone");
}

#[test]
fn jb2_tone_knobs_work_on_each_side() {
    let x = add(&tone(196.0, 0.12, 48000), &tone(3136.0, 0.04, 48000));
    for (mode, tone_p) in [(jb2::MODE_BD, P::JbBdTone), (jb2::MODE_AC, P::JbAcTone)] {
        let top = |v: f64| { let (_, mut m) = jb(mode, |p| p.set(tone_p, v)); let y = run_jb(&mut m, &x); (8..=24).map(|h| bin(&y[24000..], 196.0 * h as f64).powi(2)).sum::<f64>().sqrt() };
        let (dark, bright) = (top(0.0), top(1.0));
        println!("{}: TONE 0 -> 10 raises the upper harmonics by {:+.1} dB", jb2::MODES[mode], db(bright / dark));
        // (the TONE ends are not fitted: only their middle is, so the BD side's TONE is gentle on this test signal)
        assert!(db(bright / dark) > 2.0, "{}: TONE does too little", jb2::MODES[mode]);
    }
    let f = jb2::Tuning::fitted();
    assert!((jb2::bd_tone_hz(0.0) - f.bd_tone_hz.0).abs() < 1e-6 && (jb2::bd_tone_hz(1.0) - f.bd_tone_hz.1).abs() < 1e-6);
    assert!((jb2::ac_tone_hz(0.0) - f.ac_tone_hz.0).abs() < 1e-6 && (jb2::ac_tone_hz(1.0) - f.ac_tone_hz.1).abs() < 1e-6);
    assert!(jb2::bd_tone_hz(1.0) > 3.0 * jb2::bd_tone_hz(0.0) && jb2::ac_tone_hz(1.0) > 3.0 * jb2::ac_tone_hz(0.0), "TONE must span a wide range");
}

#[test]
fn jb2_changing_mode_while_playing_does_not_click() {
    let x = tone(220.0, 0.3, 48000);
    let (p, mut m) = jb(jb2::MODE_BD, |p| { p.set(P::JbBdDrive, 0.6); p.set(P::JbAcDrive, 0.6); });
    let mut y = run_jb(&mut m, &x[..24000]);
    p.set(P::JbMode, jb2::mode_value(jb2::MODE_AC_BD));
    y.extend(run_jb(&mut m, &x[24000..]));
    assert!(y.iter().all(|v| v.is_finite()));
    let step = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let (before, after, around) = (step(&y[12000..24000]), step(&y[36000..]), step(&y[24000..26400]));
    let peak = y.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    let allowed = before.max(after) * 1.1 + peak / 240.0;
    println!("max sample step: before {before:.4}, after {after:.4}, around the switch {around:.4} (allowed {allowed:.4})");
    assert!(around <= allowed, "mode change clicked");
    // and the new mode is really in effect afterwards
    let (_, mut fresh) = jb(jb2::MODE_AC_BD, |p| { p.set(P::JbBdDrive, 0.6); p.set(P::JbAcDrive, 0.6); });
    let z = run_jb(&mut fresh, &x);
    assert!(max_diff(&y[40000..], &z[40000..]) < 0.02, "the switched board must land on the new mode");
}

#[test]
fn jb2_has_little_aliasing_and_no_dc_and_low_cost() {
    for mode in [jb2::MODE_BD, jb2::MODE_AC, jb2::MODE_BD_AC] {
        let x = tone(1000.0, 0.3, 96000);
        let (_, mut m) = jb(mode, |p| { p.set(P::JbBdDrive, 1.0); p.set(P::JbAcDrive, 1.0); });
        let y = run_jb(&mut m, &x);
        let dc = y[48000..].iter().map(|v| *v as f64).sum::<f64>() / 48000.0;
        assert!(dc.abs() < 0.01, "{}: DC {dc}", jb2::MODES[mode]);
        // the 5th harmonic of 7.3 kHz is 36.5 kHz: without oversampling it would fold back to 11.5 kHz
        let x = tone(7300.0, 0.3, 96000);
        let (_, mut m) = jb(mode, |p| { p.set(P::JbBdDrive, 1.0); p.set(P::JbAcDrive, 1.0); p.set(P::JbBdTone, 1.0); p.set(P::JbAcTone, 1.0); });
        let y = run_jb(&mut m, &x);
        let (fund, alias) = (bin(&y[48000..], 7300.0), bin(&y[48000..], 48000.0 - 5.0 * 7300.0));
        println!("{}: alias at 11.5 kHz is {:.1} dB below the 7.3 kHz fundamental", jb2::MODES[mode], db(fund / alias));
        assert!(db(fund / alias) > 35.0, "{}: alias only {:.1} dB down", jb2::MODES[mode], db(fund / alias));
    }
    let (_, m) = jb(jb2::MODE_PARALLEL, |_| {});
    let ms = m.latency_samples() / FS * 1000.0;
    println!("JB-2 latency {ms:.2} ms (same in every mode)");
    assert!(ms < 0.7);
    for mode in [jb2::MODE_BD, jb2::MODE_PARALLEL] {
        let (_, mut m) = jb(mode, |p| { p.set(P::JbBdDrive, 1.0); p.set(P::JbAcDrive, 1.0); });
        let x = tone(196.0, 0.2, 48000);
        let t = std::time::Instant::now();
        run_jb(&mut m, &x);
        let rt = 1.0 / t.elapsed().as_secs_f64();
        println!("JB-2 {}: {rt:.0}x realtime ({:.1} % of a core)", jb2::MODES[mode], 100.0 / rt);
        assert!(rt > 30.0);
    }
}

// ------------------------------------------------------------------------------------------------ NS-2

fn ns(set: impl Fn(&Params)) -> (Arc<Params>, Ns2) {
    let p = Arc::new(Params::new());
    p.set(P::NsBypass, 0.0); set(&p);
    let mut n = Ns2::new(FS, p.clone()); n.snap_parameters();
    (p, n)
}
/// Run `x` through the pedal in 128-sample blocks, with `guitar` as the clean guitar it can listen to.
fn run_ns(n: &mut Ns2, x: &[f32], guitar: &[f32]) -> Vec<f32> {
    let mut y = x.to_vec();
    for (c, g) in y.chunks_mut(128).zip(guitar.chunks(128)) { n.process_in_place(c, g); }
    y
}

#[test]
fn ns2_mappings_and_reduction_curve() {
    assert_eq!((ns2::thresh_db(0.0), ns2::thresh_db(1.0)), (-80.0, -25.0));
    assert!((ns2::decay_s(0.0) - 0.03).abs() < 1e-9 && (ns2::decay_s(1.0) - 1.5).abs() < 1e-9);
    // soft-knee downward expander: nothing above the threshold, continuous, monotonic, capped at 60 dB
    assert_eq!(ns2::reduction_db(-30.0, -50.0), 0.0);
    assert_eq!(ns2::reduction_db(-47.0, -50.0), 0.0, "3 dB above the threshold is where the knee ends");
    let mut last = 0.0;
    for k in 0..=1500 {
        let level = -20.0 - k as f64 * 0.05;
        let r = ns2::reduction_db(level, -50.0);
        assert!(r >= last - 1e-12 && r - last < 0.2, "curve must be monotonic and continuous at {level} dB");
        assert!(r <= 60.0 + 1e-12);
        last = r;
    }
    assert_eq!(ns2::reduction_db(-120.0, -50.0), 60.0);
    assert!(ns2::reduction_db(-60.0, -50.0) > 15.0, "10 dB below the threshold: well reduced");
}

#[test]
fn ns2_bypass_is_bit_exact_and_a_loud_note_passes_untouched() {
    let x = tone(220.0, 0.3, 48000);
    let p = Arc::new(Params::new());              // starts bypassed
    let mut n = Ns2::new(FS, p); n.snap_parameters();
    assert_eq!(run_ns(&mut n, &x, &x), x);
    // engaged, but the note is far above the threshold: unchanged apart from the first few samples
    let (_, mut n) = ns(|p| p.set(P::NsThresh, 0.5));
    let y = run_ns(&mut n, &x, &x);
    assert!(max_diff(&y[4800..], &x[4800..]) < 1e-5, "a note above the threshold must pass untouched");
    assert!(max_diff(&y[..96], &x[..96]) < 0.3);
}

#[test]
fn ns2_cuts_noise_below_the_threshold_and_not_a_note_above_it() {
    // threshold knob 0.45 = -55.25 dB
    let thr = ns2::thresh_db(0.45);
    let hiss = noise(amp_db(-75.0), 96000, 1);
    let (_, mut n) = ns(|p| p.set(P::NsThresh, 0.45));
    let y = run_ns(&mut n, &hiss, &hiss);
    let cut = dbfs(rms(&hiss[48000..])) - dbfs(rms(&y[48000..]));
    println!("threshold {thr:.0} dB: hiss at -75 dBFS reduced by {cut:.1} dB");
    assert!(cut > 25.0, "hiss well below the threshold must be cut hard ({cut:.1} dB)");
    // hiss ABOVE the threshold is left alone
    let loud = noise(amp_db(-35.0), 96000, 2);
    let (_, mut n) = ns(|p| p.set(P::NsThresh, 0.45));
    let y = run_ns(&mut n, &loud, &loud);
    let cut = dbfs(rms(&loud[48000..])) - dbfs(rms(&y[48000..]));
    println!("hiss at -35 dBFS (above the threshold): reduced by {cut:.2} dB");
    assert!(cut < 0.5);
    // a higher threshold reduces a given low-level signal more
    let sig = noise(amp_db(-60.0), 96000, 3);
    let mut last = -1.0;
    for t in [0.1, 0.3, 0.5, 0.7] {
        let (_, mut n) = ns(|p| p.set(P::NsThresh, t));
        let y = run_ns(&mut n, &sig, &sig);
        let cut = dbfs(rms(&sig[48000..])) - dbfs(rms(&y[48000..]));
        println!("threshold knob {t}: reduction {cut:.1} dB");
        assert!(cut >= last - 0.2, "reduction must not shrink as THRESHOLD rises");
        last = cut;
    }
    assert!(last > 20.0);
}

#[test]
fn ns2_decay_sets_how_long_the_fade_takes() {
    // a note, then only a very quiet hum (below the threshold). How long until the hum has been pulled down by 20 dB?
    let hum_amp = amp_db(-75.0);
    let n_note = 24000;
    let mut x = tone(220.0, 0.2, n_note);
    x.extend(tone(1000.0, hum_amp, 48000 * 3));
    let t20 = |decay_v: f64| {
        let (_, mut n) = ns(|p| { p.set(P::NsThresh, 0.45); p.set(P::NsDecay, decay_v); });
        let y = run_ns(&mut n, &x, &x);
        let reference = rms(&x[n_note + 2000..n_note + 2480]);
        for k in (n_note..y.len() - 240).step_by(48) {
            if rms(&y[k..k + 240]) < reference * 0.1 { return (k - n_note) as f64 / FS; }
        }
        f64::INFINITY
    };
    let (short_v, long_v) = (0.0, 0.9);
    let (short, long) = (t20(short_v), t20(long_v));
    let (ds, dl) = (ns2::decay_s(short_v), ns2::decay_s(long_v));
    println!("DECAY {ds:.2} s: hum is 20 dB down after {:.0} ms; DECAY {dl:.2} s: after {:.0} ms", short * 1000.0, long * 1000.0);
    // 20 dB of a 60 dB fade takes a third of the decay time, plus the detector's release (20 ms)
    assert!(short < 0.08, "a short decay must be quick ({short})");
    assert!(long > short * 6.0, "a long decay must be much slower ({long} vs {short})");
    assert!(long > dl / 3.0 * 0.6 && long < dl / 3.0 * 1.6 + 0.05, "20 dB down should take about decay/3 = {:.0} ms, got {:.0} ms", dl / 3.0 * 1000.0, long * 1000.0);
}

#[test]
fn ns2_opens_fast_on_a_new_note() {
    // after a silent gap the gate is closed (-60 dB); a note must come through almost immediately
    let mut x = noise(amp_db(-80.0), 48000, 4);
    x.extend(tone(220.0, 0.2, 9600));
    let (_, mut n) = ns(|p| { p.set(P::NsThresh, 0.45); p.set(P::NsDecay, 0.3); });
    let y = run_ns(&mut n, &x, &x);
    let at = |from_ms: f64, to_ms: f64| { let a = 48000 + (from_ms * 48.0) as usize; let b = 48000 + (to_ms * 48.0) as usize; (rms(&y[a..b]), rms(&x[a..b])) };
    let (o, i) = at(5.0, 15.0);
    println!("5-15 ms after the note starts: output {:.1} dB vs input", db(o / i));
    assert!(db(o / i) > -1.5, "the gate must be open within 5 ms");
    let (o, i) = at(0.0, 3.0);
    println!("first 3 ms: output {:.1} dB vs input", db(o / i));
    assert!(db(o / i) > -8.0, "the attack of the note must not be swallowed");
}

#[test]
fn ns2_loop_listens_to_the_guitar_not_to_the_noisy_pedals() {
    // the "pedals before" add loud hiss (-30 dBFS) while the guitar is silent, then a note plays
    let n = 96000;
    let guitar_silence = vec![0.0f32; n];
    let hiss = noise(amp_db(-30.0), n, 5);
    let (_, mut with_loop) = ns(|p| { p.set(P::NsThresh, 0.45); p.set(P::NsLoop, 1.0); });
    let y_loop = run_ns(&mut with_loop, &hiss, &guitar_silence);
    let (_, mut no_loop) = ns(|p| { p.set(P::NsThresh, 0.45); p.set(P::NsLoop, 0.0); });
    let y_own = run_ns(&mut no_loop, &hiss, &guitar_silence);
    let cut = |y: &[f32]| dbfs(rms(&hiss[48000..])) - dbfs(rms(&y[48000..]));
    println!("hiss from the pedals at -30 dBFS: LOOP on cuts {:.1} dB, LOOP off cuts {:.1} dB", cut(&y_loop), cut(&y_own));
    assert!(cut(&y_loop) > 30.0, "with LOOP on the hiss must be suppressed while the guitar is silent");
    assert!(cut(&y_own) < 1.0, "with LOOP off, hiss above the threshold keeps the pedal open");
    // while the guitar plays, the (distorted) sound passes with LOOP on
    let note = tone(220.0, 0.2, n);
    let distorted: Vec<f32> = note.iter().map(|v| (v * 8.0).tanh() * 0.5).collect();
    let (_, mut l) = ns(|p| { p.set(P::NsThresh, 0.45); p.set(P::NsLoop, 1.0); });
    let y = run_ns(&mut l, &distorted, &note);
    assert!(max_diff(&y[4800..], &distorted[4800..]) < 1e-4, "the note must pass untouched with LOOP on");
}

#[test]
fn ns2_mute_mode_silences_with_the_pedal_switch() {
    let x = tone(220.0, 0.3, 96000);
    // MUTE mode, pedal off: the suppression runs but the note passes
    let (p, mut n) = ns(|p| { p.set(P::NsMode, 1.0); p.set(P::NsBypass, 1.0); p.set(P::NsThresh, 0.4); });
    let y = run_ns(&mut n, &x[..24000], &x[..24000]);
    assert!(max_diff(&y[4800..], &x[4800..24000]) < 1e-4, "MUTE mode, switch off: the note passes");
    // switch on: silent within ~25 ms, no click
    p.set(P::NsBypass, 0.0);
    let z = run_ns(&mut n, &x[24000..72000], &x[24000..72000]);
    assert!(rms(&z[600..]) < amp_db(-80.0), "MUTE engaged: output must be silent ({:.1} dB)", dbfs(rms(&z[600..])));
    let step = z.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let normal = x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(step <= normal + 0.3 / 480.0 * 1.1, "muting must not click (step {step} vs normal {normal})");
    // switch off again: back at full level
    p.set(P::NsBypass, 1.0);
    let w = run_ns(&mut n, &x[72000..], &x[72000..]);
    assert!(max_diff(&w[4800..], &x[72000 + 4800..]) < 1e-4, "unmuting restores the note");
    // in REDUCTION mode, engaging the pedal does NOT mute
    let (_, mut r) = ns(|p| { p.set(P::NsMode, 0.0); p.set(P::NsThresh, 0.4); });
    let y = run_ns(&mut r, &x[..24000], &x[..24000]);
    assert!(rms(&y[4800..]) > 0.15);
}

#[test]
fn ns2_reports_its_gain_reduction_to_the_lamp_and_is_cheap() {
    let (p, mut n) = ns(|p| p.set(P::NsThresh, 0.5));
    let hiss = noise(amp_db(-80.0), 48000, 6);
    run_ns(&mut n, &hiss, &hiss);
    let gr = Params::take(&p.ns_reduction);
    println!("lamp: reducing {gr:.0} dB, last block {:.0} dB", n.last_reduction_db);
    assert!(gr > 25.0 && n.last_reduction_db > 25.0);
    let loud = tone(220.0, 0.3, 48000);
    run_ns(&mut n, &loud, &loud);
    let _ = Params::take(&p.ns_reduction);
    run_ns(&mut n, &loud, &loud);
    assert!(Params::take(&p.ns_reduction) < 1.0, "the lamp stays dark while the note plays");
    // bypassed (REDUCTION mode, pedal off): nothing is reported
    let (p, mut n) = ns(|p| { p.set(P::NsBypass, 1.0); p.set(P::NsThresh, 0.5); });
    run_ns(&mut n, &hiss, &hiss);
    assert_eq!(Params::take(&p.ns_reduction), 0.0);
    let (_, mut n) = ns(|p| p.set(P::NsThresh, 0.5));
    let x = noise(amp_db(-40.0), 48000, 7);
    let t = std::time::Instant::now();
    run_ns(&mut n, &x, &x);
    let rt = 1.0 / t.elapsed().as_secs_f64();
    println!("NS-2: {rt:.0}x realtime ({:.2} % of a core)", 100.0 / rt);
    assert!(rt > 100.0);
}
