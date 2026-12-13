//! Neural models (.nam) and the AC-3's model path.
//! The first group needs no model files: a small synthetic network is run both by `nam.rs` and by a deliberately naive, whole-signal
//! implementation written straight from the format description (weights read as [out][in][tap], zero history before t = 0). The second
//! group uses the real TONE3000 files if they are in ./models (they are not part of the repository; the tests say so and pass without them).
use pedalz::ac3::{self, Ac3};
use pedalz::nam::{Bank, NamModel, Quality};
use pedalz::params::{Params, P};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }

struct Rng(u64);
impl Rng { fn next(&mut self) -> f64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((self.0 >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0 } }

struct Spec { c: usize, ks: Vec<usize>, ds: Vec<usize>, hk: usize, act: &'static str }

fn weight_count(s: &Spec) -> usize { let c = s.c; c + s.ks.iter().map(|k| c * c * k + c + c + c * c + c).sum::<usize>() + c * s.hk + 1 + 1 }

fn model_json(s: &Spec, weights: &[f32]) -> Value {
    let act = if s.act == "LeakyReLU" { json!({"type": "LeakyReLU", "negative_slope": 0.05}) } else { json!(s.act) };
    json!({
        "version": "0.7.0", "architecture": "WaveNet", "sample_rate": 48000,
        "metadata": {"loudness": -30.0, "name": "synthetic"},
        "config": {
            "layers": [{
                "input_size": 1, "condition_size": 1, "channels": s.c, "bottleneck": s.c,
                "head": {"out_channels": 1, "kernel_size": s.hk, "bias": true},
                "kernel_sizes": s.ks, "dilations": s.ds, "activation": vec![act; s.ks.len()],
                "head1x1": {"active": false, "out_channels": 1, "groups": 1},
                "layer1x1": {"active": true, "groups": 1},
                "gating_mode": vec!["none"; s.ks.len()],
                "conv_pre_film": {"active": false, "shift": true, "groups": 1},
                "groups_input": 1, "groups_input_mixin": 1
            }],
            "head": null, "head_scale": 0.5
        },
        "weights": weights
    })
}

fn random_weights(s: &Spec, seed: u64) -> Vec<f32> {
    let mut r = Rng(seed);
    (0..weight_count(s)).map(|i| if i == weight_count(s) - 1 { 0.37 } else { (r.next() * 0.45) as f32 }).collect()
}

fn act(name: &str, x: f64) -> f64 {
    match name { "LeakyReLU" => if x > 0.0 { x } else { 0.05 * x }, "Tanh" => x.tanh(), "ReLU" => x.max(0.0), _ => unreachable!() }
}

/// Whole-signal reference, straight from the format description. `x` is processed as one block with zeros before it.
fn reference(s: &Spec, w: &[f32], x: &[f64]) -> Vec<f64> {
    let (c, n) = (s.c, x.len());
    let mut it = w.iter().map(|v| *v as f64);
    let mut next = || it.next().unwrap();
    let re: Vec<f64> = (0..c).map(|_| next()).collect();
    let mut h: Vec<Vec<f64>> = (0..n).map(|t| (0..c).map(|o| re[o] * x[t]).collect()).collect();
    let mut head_in = vec![vec![0.0f64; c]; n];
    for (&k, &d) in s.ks.iter().zip(&s.ds) {
        let mut conv = vec![vec![vec![0.0f64; k]; c]; c];                     // [out][in][tap], as flattened in the file
        for o in 0..c { for i in 0..c { for t in 0..k { conv[o][i][t] = next(); } } }
        let b: Vec<f64> = (0..c).map(|_| next()).collect();
        let mix: Vec<f64> = (0..c).map(|_| next()).collect();
        let mut l1 = vec![vec![0.0f64; c]; c];                                // [out][in]
        for o in 0..c { for i in 0..c { l1[o][i] = next(); } }
        let l1b: Vec<f64> = (0..c).map(|_| next()).collect();
        let mut new_h = h.clone();
        for t in 0..n {
            let mut z = vec![0.0f64; c];
            for o in 0..c {
                let mut a = b[o] + mix[o] * x[t];
                for i in 0..c { for tap in 0..k {
                    let back = d * (k - 1 - tap);
                    if t >= back { a += conv[o][i][tap] * h[t - back][i]; }
                } }
                z[o] = act(s.act, a);
            }
            for o in 0..c { head_in[t][o] += z[o]; }
            for o in 0..c { let mut a = l1b[o]; for i in 0..c { a += l1[o][i] * z[i]; } new_h[t][o] = h[t][o] + a; }
        }
        h = new_h;
    }
    let mut hw = vec![vec![0.0f64; s.hk]; c];                                 // [in][tap]
    for i in 0..c { for t in 0..s.hk { hw[i][t] = next(); } }
    let hb = next(); let scale = next();
    (0..n).map(|t| {
        let mut y = hb;
        for i in 0..c { for tap in 0..s.hk { let back = s.hk - 1 - tap; if t >= back { y += hw[i][tap] * head_in[t - back][i]; } } }
        y * scale
    }).collect()
}

fn check_against_reference(s: Spec, seed: u64) {
    let w = random_weights(&s, seed);
    let text = model_json(&s, &w).to_string();
    let mut m = NamModel::from_json(&text, Quality::Full).unwrap_or_else(|e| panic!("{e}"));
    let rf: usize = s.ks.iter().zip(&s.ds).map(|(k, d)| (k - 1) * d).sum::<usize>() + s.hk;
    let pre = rf + 64;                                                         // what NamModel::reset() runs through the model
    let mut r = Rng(seed ^ 0x5555);
    let sig: Vec<f64> = (0..1500).map(|i| 0.6 * (i as f64 * 0.05).sin() + 0.3 * r.next()).collect();
    let mut full = vec![0.0f64; pre]; full.extend(&sig);
    let want = reference(&s, &w, &full);
    let mut worst: f64 = 0.0;
    for (i, v) in sig.iter().enumerate() {
        let got = m.tick(*v as f32) as f64;
        worst = worst.max((got - want[pre + i]).abs() / (want[pre + i].abs() + 0.05));
    }
    println!("synthetic {}-channel net, {} layers, head {}: worst relative difference {worst:.2e}", s.c, s.ks.len(), s.hk);
    assert!(worst < 2e-4, "streaming model differs from the reference ({worst})");
}

#[test]
fn streaming_model_matches_a_naive_reference_3_channels() {
    check_against_reference(Spec { c: 3, ks: vec![6, 3, 6, 15, 2], ds: vec![1, 3, 7, 1, 13], hk: 16, act: "LeakyReLU" }, 1);
}

#[test]
fn streaming_model_matches_a_naive_reference_8_channels_and_other_activations() {
    check_against_reference(Spec { c: 8, ks: vec![6, 6, 3, 6], ds: vec![1, 3, 41, 239], hk: 16, act: "LeakyReLU" }, 2);
    check_against_reference(Spec { c: 3, ks: vec![3, 3, 3], ds: vec![1, 2, 4], hk: 5, act: "Tanh" }, 3);
}

#[test]
fn the_weight_count_decides_and_unsupported_files_are_refused() {
    let s = Spec { c: 3, ks: vec![3, 3], ds: vec![1, 2], hk: 4, act: "LeakyReLU" };
    let w = random_weights(&s, 9);
    assert!(NamModel::from_json(&model_json(&s, &w).to_string(), Quality::Full).is_ok());
    let mut short = w.clone(); short.pop();
    assert!(NamModel::from_json(&model_json(&s, &short).to_string(), Quality::Full).unwrap_err().contains("ran out"));
    let mut long = w.clone(); long.push(0.0);
    assert!(NamModel::from_json(&model_json(&s, &long).to_string(), Quality::Full).unwrap_err().contains("more weights"));
    let mut j = model_json(&s, &w);
    j["version"] = json!("0.9.0");
    assert!(NamModel::from_json(&j.to_string(), Quality::Full).unwrap_err().contains("version"));
    let mut j = model_json(&s, &w);
    j["config"]["layers"][0]["gating_mode"] = json!(["gated", "none"]);       // a gated layer needs a different weight count: the general engine says so
    assert!(NamModel::from_json(&j.to_string(), Quality::Full).unwrap_err().contains("weights"));
    let mut j = model_json(&s, &w);
    j["config"]["layers"][0]["head1x1"]["active"] = json!(true);
    assert!(NamModel::from_json(&j.to_string(), Quality::Full).is_err());
    let mut j = model_json(&s, &w);
    j["architecture"] = json!("LSTM");
    assert!(NamModel::from_json(&j.to_string(), Quality::Full).is_err());
    assert!(NamModel::from_json("not json at all", Quality::Full).is_err());
    assert!(NamModel::from_json("{}", Quality::Full).is_err());
    let s5 = Spec { c: 5, ks: vec![3], ds: vec![1], hk: 2, act: "LeakyReLU" };
    // five channels is not what the fast engine is written for, but the general engine runs it
    assert!(NamModel::from_json(&model_json(&s5, &random_weights(&s5, 4)).to_string(), Quality::Full).is_ok());
}

#[test]
fn a_slimmable_container_gives_the_small_or_the_big_model() {
    let lite = Spec { c: 3, ks: vec![3, 3], ds: vec![1, 2], hk: 4, act: "LeakyReLU" };
    let full = Spec { c: 8, ks: vec![3, 3], ds: vec![1, 2], hk: 4, act: "LeakyReLU" };
    let container = json!({
        "version": "0.7.0", "architecture": "SlimmableContainer", "sample_rate": 48000, "metadata": {"name": "box"},
        "config": {"submodels": [
            {"max_value": 0.5, "model": model_json(&lite, &random_weights(&lite, 5))},
            {"max_value": 1, "model": model_json(&full, &random_weights(&full, 6))}]},
        "weights": []
    }).to_string();
    let (a, b) = (NamModel::from_json(&container, Quality::Lite).unwrap(), NamModel::from_json(&container, Quality::Full).unwrap());
    assert!(a.macs_per_sample() < b.macs_per_sample() / 3, "{} vs {}", a.macs_per_sample(), b.macs_per_sample());
}

#[test]
fn restoring_a_model_gives_exactly_the_state_of_a_fresh_one_and_silence_stays_quiet() {
    let s = Spec { c: 3, ks: vec![6, 6, 15], ds: vec![1, 7, 13], hk: 16, act: "LeakyReLU" };
    let text = model_json(&s, &random_weights(&s, 11)).to_string();
    let pristine = NamModel::from_json(&text, Quality::Full).unwrap();
    let mut used = pristine.clone();
    let mut r = Rng(1);
    let noise: Vec<f32> = (0..3000).map(|_| (r.next() * 0.5) as f32).collect();
    let mut a = noise.clone(); used.process_in_place(&mut a);
    used.restore_from(&pristine);
    let mut fresh = pristine.clone();
    let (mut b, mut c) = (noise.clone(), noise.clone());
    used.process_in_place(&mut b); fresh.process_in_place(&mut c);
    assert_eq!(b, c, "restore_from must give the state of a fresh copy");
    assert_eq!(a, c, "and the same output as the first run");
    // after the prewarm, silence in gives a steady value out (no drift, no ringing)
    let mut quiet = pristine.clone();
    let mut z = vec![0.0f32; 2000]; quiet.process_in_place(&mut z);
    assert!(z.iter().all(|v| (v - z[0]).abs() < 1e-6), "silence must give a steady output");
}

// ---- the real files, if present -------------------------------------------------------------------------------------------------------

fn models_dir() -> Option<PathBuf> {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    if Bank::load(&d, Quality::Full).count() == 4 { Some(d) } else { println!("(the TONE3000 AC-3 model files are not in {} - the tests that need them are skipped)", d.display()); None }
}

fn chord(n: usize, peak: f64) -> Vec<f32> {
    let mut v: Vec<f64> = (0..n).map(|i| { let t = i as f64 / FS; [98.0, 146.8, 196.0].iter().map(|f| (1..=6).map(|h| (1.0 / h as f64) * (2.0 * std::f64::consts::PI * f * h as f64 * t + h as f64).sin()).sum::<f64>()).sum() }).collect();
    let m = v.iter().fold(0.0f64, |a, b| a.max(b.abs()));
    for x in v.iter_mut() { *x *= peak / m; }
    v.into_iter().map(|x| x as f32).collect()
}

#[test]
fn the_real_models_load_are_linear_in_level_and_quiet_at_rest() {
    let Some(dir) = models_dir() else { return };
    for q in [Quality::Lite, Quality::Full] {
        let bank = Bank::load(&dir, q);
        for (i, m) in bank.models.iter().enumerate() {
            let mut m = m.clone().unwrap();
            assert_eq!((m.sample_rate, m.receptive_field > 5000), (48000.0, true), "{}", m.name);
            let gain = |m: &mut NamModel, peak_db: f64| {
                m.reset();
                let x = chord(48000, 10f64.powf(peak_db / 20.0));
                let mut y = x.clone(); m.process_in_place(&mut y);
                assert!(y.iter().all(|v| v.is_finite()));
                db(rms(&y[24000..])) - db(rms(&x[24000..]))
            };
            let g: Vec<f64> = [-40.0, -20.0, -6.0, 0.0].iter().map(|p| gain(&mut m, *p)).collect();
            println!("{:?} {}: gain at peak -40/-20/-6/0 dBFS = {:+.2} / {:+.2} / {:+.2} / {:+.2} dB", q, pedalz::nam::FILE_NAMES[i], g[0], g[1], g[2], g[3]);
            assert!(g.iter().all(|v| (v - g[1]).abs() < 1.0), "the captured pedal is level-independent, the model is not: {g:?}");
            assert!(g[1] > -20.0 && g[1] < 5.0);
            m.reset();
            let mut z = vec![0.0f32; 4800]; m.process_in_place(&mut z);
            assert!(rms(&z) < 0.001, "{}: rests at {:.1} dBFS", m.name, db(rms(&z)));
        }
    }
}

#[test]
fn the_full_models_fit_in_the_real_time_budget() {
    let Some(dir) = models_dir() else { return };
    let bank = Bank::load(&dir, Quality::Full);
    let mut m = bank.models[1].clone().unwrap();
    let mut x = chord(48000 * 4, 0.3);
    let t = std::time::Instant::now();
    m.process_in_place(&mut x);
    let secs = t.elapsed().as_secs_f64();
    println!("full model: {} multiply-adds per sample, {:.1} % of one core ({:.1}x real time)", m.macs_per_sample(), 25.0 * secs, 4.0 / secs);
    assert!(secs < 4.0 / 3.0, "the full model needs {:.0} % of a core", 25.0 * secs);
}

fn ac_with_models(dir: &PathBuf, mode: usize, set: impl Fn(&Params)) -> (Arc<Params>, Ac3) {
    let p = Arc::new(Params::new());
    p.set(P::Ac3Bypass, 0.0); p.set(P::Ac3Mode, ac3::mode_value(mode)); p.set(P::Ac3Reverb, 0.0); set(&p);
    let bank = Arc::new(Bank::load(dir, Quality::Full));
    let mut a = Ac3::with_bank(FS, p.clone(), Some(bank)); a.snap_parameters();
    (p, a)
}
fn run(a: &mut Ac3, x: &[f32]) -> Vec<f32> { let mut y = x.to_vec(); for c in y.chunks_mut(128) { a.process_in_place(c); } y }

#[test]
fn the_ac3_runs_the_model_and_keeps_its_promises() {
    let Some(dir) = models_dir() else { return };
    let x = chord(48000 * 2, 0.3);
    let mut levels = vec![];
    for m in 0..4 {
        let (p, mut a) = ac_with_models(&dir, m, |_| {});
        assert!(a.uses_model(), "mode {m}");
        let y = run(&mut a, &x);
        assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
        levels.push(db(rms(&y[48000..])) - db(rms(&x[48000..])));
        // bypass is bit-exact
        p.set(P::Ac3Bypass, 1.0);
        let mut b = Ac3::with_bank(FS, p.clone(), Some(Arc::new(Bank::load(&dir, Quality::Full)))); b.snap_parameters();
        assert_eq!(run(&mut b, &x), x, "bypass must not touch the signal (mode {m})");
    }
    println!("level of the four modes on a chord: {levels:.2?} dB");
    let (lo, hi) = (levels.iter().cloned().fold(f64::MAX, f64::min), levels.iter().cloned().fold(f64::MIN, f64::max));
    assert!(hi - lo < 2.5, "the four modes should be about equally loud at LEVEL 5 (spread {:.1} dB)", hi - lo);
    // LEVEL is a quadratic gain: 12 dB from 5 to 10
    let at = |l: f64| { let (_, mut a) = ac_with_models(&dir, 0, |p| p.set(P::Ac3Level, l)); let y = run(&mut a, &x); db(rms(&y[48000..])) };
    let (l5, l10) = (at(0.5), at(1.0));
    assert!((l10 - l5 - 12.0).abs() < 0.8, "LEVEL 5 -> 10 changed the level by {:.1} dB", l10 - l5);
}

#[test]
fn body_and_top_are_neutral_at_noon_and_move_around_it() {
    let Some(dir) = models_dir() else { return };
    let x = chord(48000 * 2, 0.2);
    let band = |y: &[f32], f: f64| {          // level of one frequency (a single DFT bin on the second second)
        let n = 24000; let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in y[24000..24000 + n].iter().enumerate() { let ph = 2.0 * std::f64::consts::PI * f * i as f64 / FS; re += *v as f64 * ph.cos(); im += *v as f64 * ph.sin(); }
        db((re * re + im * im).sqrt() / n as f64)
    };
    let sine = |f: f64| -> Vec<f32> { (0..48000 * 2).map(|i| (0.1 * (2.0 * std::f64::consts::PI * f * i as f64 / FS).sin()) as f32).collect() };
    let gain_at = |f: f64, set: &dyn Fn(&Params)| { let (_, mut a) = ac_with_models(&dir, 1, |p| set(p)); let s = sine(f); let y = run(&mut a, &s); band(&y, f) - band(&s, f) };
    // JUMBO: the model plays and BODY / TOP move the fitted voicing's two peaks: neutral at noon, one voicing step (body_db, top_db) per half turn
    let v = ac3::Tuning::fitted().voices[ac3::MODE_JUMBO];
    let g = |f: f64, p: P, k: f64| gain_at(f, &|pp| pp.set(p, k));
    let (b0, b5, b10) = (g(v.body_hz, P::Ac3Body, 0.0), g(v.body_hz, P::Ac3Body, 0.5), g(v.body_hz, P::Ac3Body, 1.0));
    let (t0, t5, t10) = (g(v.top_hz, P::Ac3Top, 0.0), g(v.top_hz, P::Ac3Top, 0.5), g(v.top_hz, P::Ac3Top, 1.0));
    println!("BODY 0/5/10 at {:.0} Hz: {b0:.1} / {b5:.1} / {b10:.1} dB (step {:.1}), TOP 0/5/10 at {:.0} Hz: {t0:.1} / {t5:.1} / {t10:.1} dB (step {:.1})", v.body_hz, v.body_db, v.top_hz, v.top_db);
    assert!((b5 - b0 - v.body_db).abs() < 1.5 && (b10 - b5 - v.body_db).abs() < 1.5, "BODY steps");
    assert!((t5 - t0 - v.top_db).abs() < 1.5 && (t10 - t5 - v.top_db).abs() < 1.5, "TOP steps");
    let _ = x;
}

#[test]
fn changing_mode_with_models_does_not_click_and_is_cheap() {
    let Some(dir) = models_dir() else { return };
    let x = chord(48000 * 4, 0.3);
    // the same chord without any mode change: the steepest step the signal itself makes after the start-up
    let (_, mut a0) = ac_with_models(&dir, 0, |_| {});
    let y0 = run(&mut a0, &x);
    let own: f32 = y0[9600..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    let (p, mut a) = ac_with_models(&dir, 0, |_| {});
    let mut y = x.clone();
    let (mut slowest, mut at_switch) = (0.0f64, 0usize);
    for (n, c) in y.chunks_mut(128).enumerate() {
        if n == 200 { p.set(P::Ac3Mode, ac3::mode_value(ac3::MODE_PIEZO)); }
        if n == 400 { p.set(P::Ac3Mode, ac3::mode_value(ac3::MODE_JUMBO)); }
        if n == 401 { p.set(P::Ac3Mode, ac3::mode_value(ac3::MODE_ENHANCED)); }      // changed its mind straight away
        let t = std::time::Instant::now();
        a.process_in_place(c);
        let dt = t.elapsed().as_secs_f64();
        if dt > slowest { slowest = dt; at_switch = n; }
    }
    let worst = y[9600..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    println!("steepest step {worst:.3} with mode changes, {own:.3} without; slowest 128-sample block {:.2} ms (block {at_switch})", slowest * 1000.0);
    assert!(y.iter().all(|v| v.is_finite()));
    assert!(worst < own * 1.6 + 0.02, "a click of {worst} (the signal's own steepest step is {own})");
    assert_eq!(a.uses_model(), true);
    // the last request (ENHANCED) must have been honoured: the end of the run sounds like a run that was in ENHANCED all along
    let (_, mut e) = ac_with_models(&dir, ac3::MODE_ENHANCED, |_| {});
    let ye = run(&mut e, &x);
    let tail = |s: &[f32]| db(rms(&s[48000 * 3..]));
    assert!((tail(&y) - tail(&ye)).abs() < 0.5, "ended in the wrong mode: {:.1} vs {:.1} dB", tail(&y), tail(&ye));
    assert!(slowest < 0.0027, "a block took {:.2} ms (a 128-frame block lasts 2.67 ms)", slowest * 1000.0);
}
