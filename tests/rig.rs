//! The AMP and the CAB (src/rig.rs): models picked while the program runs. No model files are needed: small synthetic WaveNets are written to a
//! temporary folder and loaded like a user's files would be.
use pedalz::params::{Params, P};
use pedalz::pedalboard::Pedalboard;
use pedalz::rig::{self, ModelSlot, Stage, StageParams};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

struct Rng(u64);
impl Rng { fn next(&mut self) -> f64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((self.0 >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0 } }

/// A standard-style WaveNet (two layer arrays of 6 and 4 channels, tanh) with random weights, written to `dir/name.nam`.
/// `scale` is the head scale (the output level), `loudness` what the file claims about itself.
fn write_model(dir: &std::path::Path, name: &str, seed: u64, scale: f64, loudness: Option<f64>) -> PathBuf {
    let mut r = Rng(seed);
    let (c0, h0, c1, n) = (6usize, 4usize, 4usize, 6usize);
    let ds: Vec<usize> = (0..n).map(|i| 1 << i).collect();
    let mut w: Vec<f64> = vec![];
    let mut push = |count: usize, w: &mut Vec<f64>| for _ in 0..count { w.push(r.next() * 0.3); };
    push(c0, &mut w);                                                      // rechannel 1 -> 6
    for _ in 0..n { push(c0 * c0 * 3 + c0 + c0 + c0 * c0 + c0, &mut w); }
    push(h0 * c0, &mut w);
    push(c0 * c1, &mut w);                                                 // rechannel 6 -> 4
    for _ in 0..n { push(c1 * c1 * 3 + c1 + c1 + c1 * c1 + c1, &mut w); }
    push(c1, &mut w); w.push(0.0);                                         // head 4 -> 1 and its bias
    w.push(scale);
    let mut meta = json!({"name": name});
    if let Some(l) = loudness { meta["loudness"] = json!(l); }
    let j = json!({"version": "0.5.4", "architecture": "WaveNet", "sample_rate": 48000, "metadata": meta, "weights": w,
        "config": {"layers": [
            {"input_size": 1, "condition_size": 1, "head_size": h0, "channels": c0, "kernel_size": 3, "dilations": ds, "activation": "Tanh", "gated": false, "head_bias": false},
            {"input_size": c0, "condition_size": 1, "head_size": 1, "channels": c1, "kernel_size": 3, "dilations": ds, "activation": "Tanh", "gated": false, "head_bias": true}],
            "head": null, "head_scale": scale}});
    let p = dir.join(format!("{name}.nam"));
    std::fs::write(&p, j.to_string()).unwrap();
    p
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pedalz-rig-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn guitar(n: usize, amp: f64) -> Vec<f32> {
    (0..n).map(|i| { let t = i as f64 / 48000.0; (amp * ((2.0 * std::f64::consts::PI * 110.0 * t).sin() + 0.5 * (2.0 * std::f64::consts::PI * 247.0 * t).sin()) * (0.6 + 0.4 * (t * 3.0).sin())) as f32 }).collect()
}
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }
fn on(auto: bool) -> StageParams { StageParams { on: true, input_gain: 1.0, level: 1.0, auto_level: auto } }
fn run(st: &mut Stage, x: &[f32], p: StageParams) -> Vec<f32> { let mut y = x.to_vec(); for c in y.chunks_mut(128) { st.process(c, p); } y }
fn steepest(y: &[f32]) -> f32 { y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max) }

#[test]
fn a_stage_without_a_model_or_switched_off_leaves_the_guitar_alone() {
    let slot = Arc::new(ModelSlot::new());
    let x = guitar(20000, 0.5);
    let mut st = Stage::new(slot.clone(), 48000.0, true);
    assert_eq!(run(&mut st, &x, on(true)), x, "on, but no model: bit-exact");
    let dir = temp_dir("off");
    slot.load_blocking(&write_model(&dir, "amp", 1, 2.0, Some(-20.0))).unwrap();
    let mut st = Stage::new(slot.clone(), 48000.0, false);
    assert!(st.has_model());
    let off = StageParams { on: false, ..on(true) };
    assert_eq!(run(&mut st, &x, off), x, "model loaded but switched off: bit-exact");
}

#[test]
fn a_model_loaded_while_playing_is_crossfaded_in_without_a_click_and_removing_it_fades_back() {
    let dir = temp_dir("live");
    let slot = Arc::new(ModelSlot::new());
    let mut st = Stage::new(slot.clone(), 48000.0, true);
    let x = guitar(48000 * 2, 0.4);
    let n = 48000 / 2;
    let mut y = run(&mut st, &x[..n], on(true));                   // 0.5 s with nothing loaded
    assert_eq!(y, &x[..n]);
    slot.load_blocking(&write_model(&dir, "amp", 2, 1.5, Some(-18.0))).unwrap();
    y.extend(run(&mut st, &x[n..3 * n], on(true)));                // 1 s: warm-up, crossfade, then the model
    let (a, b) = (rms(&y[3 * n / 2..]), rms(&x[3 * n / 2..3 * n]));
    assert!((a - b).abs() / b > 0.05 || y[3 * n / 2..] != x[3 * n / 2..3 * n], "the model must change the sound ({a} vs {b})");
    let dry_step = steepest(&x);
    let step = steepest(&y);
    println!("steepest step: guitar {dry_step:.4}, with the model arriving {step:.4}");
    assert!(step < dry_step * 4.0 + 0.05, "no click while the model arrives: steepest step {step}");
    // now take it out: back to the guitar, exactly, after the fade
    slot.unload();
    let z = run(&mut st, &x[3 * n..], on(true));
    let tail = z.len() - 4000;
    assert_eq!(&z[tail..], &x[3 * n + tail..], "after unloading the guitar passes through unchanged");
    assert!(steepest(&z) < dry_step * 4.0 + 0.05, "no click while the model leaves: steepest step {}", steepest(&z));
}

#[test]
fn switching_from_one_model_to_another_is_glitch_free() {
    let dir = temp_dir("swap");
    let slot = Arc::new(ModelSlot::new());
    slot.load_blocking(&write_model(&dir, "a", 3, 1.0, Some(-18.0))).unwrap();
    let mut st = Stage::new(slot.clone(), 48000.0, true);
    let x = guitar(48000 * 3, 0.4);
    let mut y = run(&mut st, &x[..48000], on(false));
    let before = steepest(&y);
    slot.load_blocking(&write_model(&dir, "b", 4, 1.0, Some(-18.0))).unwrap();
    y.extend(run(&mut st, &x[48000..], on(false)));
    let after = steepest(&y[48000..]);
    println!("steepest step before the change {before:.4}, during and after {after:.4}");
    assert!(after < before * 2.0 + 0.02, "swapping models must not click: {after} vs {before}");
    assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
}

#[test]
fn auto_level_brings_models_of_different_loudness_together() {
    let dir = temp_dir("auto");
    let x = guitar(48000, 0.1);
    let level_of = |loud: Option<f64>, auto: bool| {
        let slot = Arc::new(ModelSlot::new());
        slot.load_blocking(&write_model(&dir, "m", 7, 0.05, loud)).unwrap();      // the same network each time: only the number in the file differs
        let mut st = Stage::new(slot, 48000.0, true);
        let y = run(&mut st, &x, on(auto));
        rms(&y[24000..])
    };
    let (quiet, loud) = (level_of(Some(-40.0), true), level_of(Some(-10.0), true));
    let ratio_db = 20.0 * (loud / quiet).log10();
    println!("same network claiming -40 and -10 dB: with AUTO LEVEL the outputs differ by {ratio_db:.2} dB (30 dB less than the files' claims differ)");
    assert!((ratio_db + 30.0).abs() < 0.5, "the model that claims to be 30 dB louder must be turned down 30 dB: {ratio_db}");
    let (a, b) = (level_of(Some(-40.0), false), level_of(Some(-10.0), false));
    // (the gains glide to their targets in f32, which stops within ~3e-5 of them: far below anything audible)
    assert!((a / b - 1.0).abs() < 1e-3, "with AUTO LEVEL off the number in the file is ignored");
    assert!((level_of(None, true) / level_of(None, false) - 1.0).abs() < 1e-3, "no number in the file: left as it is");
}

#[test]
fn switching_the_stage_on_warms_the_model_first_and_never_clicks() {
    let dir = temp_dir("engage");
    let slot = Arc::new(ModelSlot::new());
    slot.load_blocking(&write_model(&dir, "a", 5, 2.0, Some(-18.0))).unwrap();
    let mut st = Stage::new(slot, 48000.0, false);
    let x = guitar(48000, 0.4);
    let off = StageParams { on: false, ..on(true) };
    let mut y = run(&mut st, &x[..12000], off);
    y.extend(run(&mut st, &x[12000..], on(true)));
    let rf = 1 << 7;   // far shorter than this model's memory: by 0.1 s in the sound is the dry guitar still
    assert_eq!(&y[12000..12000 + rf], &x[12000..12000 + rf], "while the model warms up the guitar passes");
    assert!(y[40000..] != x[40000..], "then the model is heard");
    assert!(steepest(&y) < steepest(&x) * 4.0 + 0.05, "no click on engaging: {}", steepest(&y));
}

#[test]
fn no_model_is_used_at_other_sample_rates() {
    let dir = temp_dir("rate");
    let slot = Arc::new(ModelSlot::new());
    slot.load_blocking(&write_model(&dir, "a", 6, 2.0, Some(-18.0))).unwrap();
    let mut st = Stage::new(slot, 44100.0, true);
    let x = guitar(10000, 0.4);
    assert_eq!(run(&mut st, &x, on(true)), x);
}

#[test]
fn a_bad_file_keeps_the_previous_model_and_says_why() {
    let dir = temp_dir("bad");
    let slot = Arc::new(ModelSlot::new());
    let good = write_model(&dir, "good", 8, 1.0, Some(-18.0));
    slot.load_blocking(&good).unwrap();
    let junk = dir.join("junk.nam");
    std::fs::write(&junk, "{\"version\":\"0.5.4\",\"architecture\":\"ConvNet\",\"config\":{},\"weights\":[]}").unwrap();
    let e = slot.load_blocking(&junk).unwrap_err();
    assert!(e.contains("not supported"), "{e}");
    let info = slot.info();
    assert_eq!(info.loaded.as_ref().map(|l| l.path.clone()), Some(good.clone()), "the good model stays");
    assert!(info.error.is_some());
    assert!(slot.load_blocking(&dir.join("missing.nam")).unwrap_err().contains("cannot read"));
    slot.load_blocking(&good).unwrap();
    assert!(slot.info().error.is_none(), "a successful load clears the error");
    slot.unload();
    assert!(slot.info().loaded.is_none());
}

#[test]
fn the_folders_are_listed_without_the_pedal_captures() {
    let dir = temp_dir("scan");
    std::fs::create_dir_all(dir.join("amps")).unwrap();
    std::fs::create_dir_all(dir.join("cabs")).unwrap();
    for f in ["amps/Plexi.nam", "amps/notes.txt", "cabs/Greenback.nam", "Loose Amp.nam", "Boss OD-3 G1.nam", "BOSS-AC-3-StandardV2.nam", "Ibanez TS10 All 12 o'Clock.nam"] {
        std::fs::write(dir.join(f), "x").unwrap();
    }
    let labels = |sub: &str| rig::scan(sub, Some(&dir)).into_iter().filter(|(_, p)| p.starts_with(&dir)).map(|(l, _)| l).collect::<Vec<_>>();
    assert_eq!(labels("amps"), vec!["amps/Plexi", "Loose Amp"]);
    assert_eq!(labels("cabs"), vec!["cabs/Greenback", "Loose Amp"]);
}

#[test]
fn the_pedalboard_runs_amp_and_cab_last_and_presets_leave_them_alone() {
    let dir = temp_dir("board");
    let params = Arc::new(Params::new());
    pedalz::wavio::clean_board(&params);
    params.amp.load_blocking(&write_model(&dir, "amp", 9, 2.0, Some(-18.0))).unwrap();
    params.cab.load_blocking(&write_model(&dir, "cab", 10, 1.5, Some(-18.0))).unwrap();
    let x = guitar(48000, 0.3);
    let board = |p: &Arc<Params>| { let mut b = Pedalboard::new(48000.0, p.clone()); b.snap_parameters(); let mut y = vec![0.0; x.len()]; for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) { b.process(i, o); } y };
    let clean = board(&params);
    assert_eq!(clean, x, "both stages off: the board is transparent");
    params.set(P::AmpBypass, 0.0);
    let amp_only = board(&params);
    params.set(P::CabBypass, 0.0);
    let both = board(&params);
    assert!(amp_only != clean && both != amp_only, "each stage changes the sound");
    // a preset never touches them
    let clean_preset = pedalz::presets::factory().into_iter().find(|p| p.name == "Clean").unwrap();
    clean_preset.apply(&params);
    assert!(params.get(P::AmpBypass) < 0.5 && params.get(P::CabBypass) < 0.5, "presets leave AMP and CAB as they are");
    assert_eq!(board(&params), both);
    assert!(P::AmpBypass.is_switch() && P::CabBypass.is_switch() && !P::RigNorm.is_switch());
}

#[test]
fn the_knob_scales() {
    assert_eq!(rig::input_db(0.5), 0.0);
    assert!((rig::input_db(1.0) - 18.0).abs() < 1e-9 && (rig::input_db(0.0) + 18.0).abs() < 1e-9);
    assert!((rig::level_db(0.5)).abs() < 1e-9 && (rig::level_db(1.0) - 12.04).abs() < 0.01);
    assert!((20.0 * (rig::norm_gain(Some(-30.0), true) as f64).log10() - 12.0).abs() < 1e-3);
    assert_eq!(rig::norm_gain(Some(-30.0), false), 1.0);
    assert_eq!(rig::norm_gain(None, true), 1.0);
}
