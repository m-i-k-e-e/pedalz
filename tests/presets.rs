//! Presets: data sanity, apply/capture/serialise round trips, and loudness balance through the real board.
use pedalz::params::{Params, FX_AC3, FX_CHORUS, FX_DIST, FX_DYNEQ, FX_FLANGER, FX_GE7, FX_JB2, FX_MD2, FX_ML2, FX_NS2, FX_OVERDRIVE, FX_PHASER, FX_REVERB, FX_TS10, P};
use pedalz::pedalboard::Pedalboard;
use pedalz::presets::{clean_name, factory, parse, serialize, Preset, PRESET_PARAMS, USER_CATEGORY};
use std::collections::HashSet;
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

/// Sustained E5 power chord (E2 B2 E3) with guitar-like harmonics, ~ -12 dBFS peak (what your iRig showed).
fn chord(seconds: f64) -> Vec<f32> {
    let notes = [82.41, 123.47, 164.81];
    let n = (FS * seconds) as usize;
    let mut x: Vec<f64> = (0..n).map(|i| {
        let t = i as f64 / FS;
        notes.iter().map(|f| (1..=6).map(|h| (1.0 / h as f64) * (2.0 * PI * f * h as f64 * t + h as f64).sin()).sum::<f64>()).sum()
    }).collect();
    let pk = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for v in x.iter_mut() { *v *= 0.25 / pk; }
    x.into_iter().map(|v| v as f32).collect()
}

fn render(preset: &Preset, x: &[f32]) -> Vec<f32> {
    let params = Arc::new(Params::new());
    preset.apply(&params);
    let mut b = Pedalboard::new(FS, params);
    b.snap_parameters();
    let mut y = vec![0.0f32; x.len()];
    for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) { b.process(i, o); }
    y
}
fn rms_db(s: &[f32]) -> f64 { 20.0 * ((s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt() + 1e-12).log10() }
fn peak(s: &[f32]) -> f32 { s.iter().fold(0.0f32, |m, v| m.max(v.abs())) }

#[test]
fn factory_presets_are_well_formed() {
    let list = factory();
    assert!(list.len() >= 30, "expected a decent library, got {}", list.len());
    let mut names = HashSet::new();
    for p in &list {
        assert!(names.insert(p.name.to_lowercase()), "duplicate name {}", p.name);
        assert!(!p.name.is_empty() && p.name == clean_name(&p.name), "name not clean: {:?}", p.name);
        assert!(p.name.len() <= 40 && !p.desc.is_empty() && !p.is_user(), "{}", p.name);
        assert!(p.values.iter().all(|v| (0.0..=1.0).contains(v)), "{}: knob out of range", p.name);
        assert!(pedalz::params::is_permutation(p.order), "{}", p.name);
    }
    let cats: HashSet<_> = list.iter().map(|p| p.category.as_str()).collect();
    println!("{} presets in {} categories: {:?}", list.len(), cats.len(), cats);
    assert!(cats.len() >= 4);
}

#[test]
fn apply_then_matches_and_capture_roundtrip() {
    let params = Params::new();
    for p in factory() {
        assert!(!p.matches(&params) || p.name == "?", "fresh defaults should rarely equal a preset");
        p.apply(&params);
        assert!(p.matches(&params), "{} does not match after apply", p.name);
        let snap = Preset::capture("my copy", &params);
        assert!(snap.is_user() && snap.category == USER_CATEGORY);
        assert_eq!((snap.order, snap.on), (p.order, p.on), "{}", p.name);
        assert!(p.values.iter().zip(snap.values).all(|(a, b)| (a - b).abs() < 1e-12));
    }
    // touching one knob makes it no longer match
    let p = &factory()[7];
    p.apply(&params);
    params.set(P::Dist, (params.get(P::Dist) + 0.1).min(1.0));
    assert!(!p.matches(&params));
    // input trim and the tuner are not part of a preset
    params.set(P::Trim, 0.9); params.set(P::TnRef, 0.1);
    p.apply(&params);
    assert_eq!((params.get(P::Trim), params.get(P::TnRef)), (0.9, 0.1), "presets must not touch trim or the tuner");
    assert_eq!(PRESET_PARAMS.len(), 73);
}

#[test]
fn user_preset_file_roundtrip_and_robust_parsing() {
    let params = Params::new();
    let mut mine = vec![];
    for (i, f) in factory().iter().enumerate().take(5) {
        f.apply(&params);
        mine.push(Preset::capture(&format!("Mine {i} | with pipe\tand tab"), &params));
    }
    let text = serialize(&mine);
    let back = parse(&text);
    assert_eq!(back.len(), 5);
    for (a, b) in mine.iter().zip(&back) {
        assert_eq!((&a.name, a.order, a.on), (&b.name, b.order, b.on));
        assert!(a.values.iter().zip(b.values).all(|(x, y)| (x - y).abs() < 1e-4));
    }
    assert!(back[0].name.contains("with pipe and tab"), "{:?}", back[0].name);
    // garbage lines are skipped, good ones survive, out-of-range values are clamped
    let z14 = vec!["0.5"; 14].join(",");
    let z25 = (0..25).map(|i| format!("{:.2}", i as f64 / 24.0)).collect::<Vec<_>>().join(",");
    let z34 = (0..34).map(|i| format!("{:.2}", i as f64 / 33.0)).collect::<Vec<_>>().join(",");
    let z50 = (0..50).map(|i| format!("{:.2}", i as f64 / 49.0)).collect::<Vec<_>>().join(",");
    let z54 = (0..54).map(|i| format!("{:.2}", i as f64 / 53.0)).collect::<Vec<_>>().join(",");
    let z62 = (0..62).map(|i| format!("{:.2}", i as f64 / 61.0)).collect::<Vec<_>>().join(",");
    let z73 = (0..73).map(|i| format!("{:.2}", i as f64 / 72.0)).collect::<Vec<_>>().join(",");
    let z45 = (0..45).map(|i| format!("{:.2}", i as f64 / 44.0)).collect::<Vec<_>>().join(",");
    let junk = format!("\n\nnot a preset\na|dist,flanger|110|1,2\nb|dist,dist,phaser|110|{z14}\n\
        old|phaser,dist,flanger|101|9,-3,0.5,0.5,0.5,0.5,0.5,0.5,0.5,0.5,0.5,0.5,0.5,0.5\n\
        new|reverb,dist,overdrive,chorus,flanger,phaser|100101|{z25}\n\
        newest|md2,ml2,reverb,dist,overdrive,chorus,flanger,phaser|10010111|{z34}\n\
        short|dist,flanger,phaser,overdrive,chorus,reverb|10010|{z25}\n\
        mixed|dist,flanger,phaser,overdrive,chorus,reverb|100101|{z34}\n\
        tenpedal|ns2,jb2,md2,ml2,reverb,dist,overdrive,chorus,flanger,phaser|1001011111|{z45}\n\
        elevenpedal|ac3,ns2,jb2,md2,ml2,reverb,dist,overdrive,chorus,flanger,phaser|10010111111|{z50}\n\
        twelvepedal|ts10,ac3,ns2,jb2,md2,ml2,reverb,dist,overdrive,chorus,flanger,phaser|100101111111|{z54}\n\
        thirteenpedal|dist,ge7,ts10,ac3,ns2,jb2,md2,ml2,reverb,overdrive,chorus,flanger,phaser|1001011111111|{z62}\n\
        current|dist,dyneq,ge7,ts10,ac3,ns2,jb2,md2,ml2,reverb,overdrive,chorus,flanger,phaser|10010111111111|{z73}\n\
        halfway|ns2,jb2,md2,ml2,reverb,dist,overdrive,chorus,flanger,phaser,ac3|10010111110|{z34}\n{text}");
    let got = parse(&junk);
    assert_eq!(got.len(), 15, "{:?}", got.iter().map(|p| &p.name).collect::<Vec<_>>());
    // an old 3-pedal line loads: the order is expanded (AC-3 in front), the newer pedals are off with default knobs
    let old = got.iter().find(|p| p.name == "old").unwrap();
    assert_eq!((old.values[0], old.values[1]), (1.0, 0.0));
    assert_eq!(old.order, [FX_GE7, FX_DYNEQ, FX_AC3, FX_OVERDRIVE, FX_TS10, FX_JB2, FX_CHORUS, FX_PHASER, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_FLANGER, FX_REVERB]);
    assert_eq!(old.on, [true, false, true, false, false, false, false, false, false, false, false, false, false, false]);
    assert_eq!(old.values[14], P::OdDrive.default_value());
    assert_eq!(old.values[24], P::RvMix.default_value());
    let new = got.iter().find(|p| p.name == "new").unwrap();
    assert_eq!(new.order, [FX_GE7, FX_DYNEQ, FX_AC3, FX_REVERB, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_OVERDRIVE, FX_TS10, FX_JB2, FX_CHORUS, FX_FLANGER, FX_PHASER], "six-name orders gain the MD-2, ML-2, JB-2, NS-2 and AC-3");
    assert_eq!(new.on, [true, false, false, true, false, true, false, false, false, false, false, false, false, false], "the newer pedals are off in a file that predates them");
    assert!((new.values[24] - 1.0).abs() < 1e-9 && new.values[0] == 0.0);
    assert_eq!(new.values[25], P::MdLevel.default_value());
    assert_eq!(new.values[33], P::MlDist.default_value());
    // a line from the eight-pedal version keeps its order, flags and 34 knobs; the JB-2, NS-2 and AC-3 come in off with default knobs
    let newest = got.iter().find(|p| p.name == "newest").unwrap();
    assert_eq!(newest.order, [FX_GE7, FX_DYNEQ, FX_AC3, FX_MD2, FX_ML2, FX_NS2, FX_REVERB, FX_DIST, FX_OVERDRIVE, FX_TS10, FX_JB2, FX_CHORUS, FX_FLANGER, FX_PHASER]);
    assert_eq!(newest.on, [true, false, false, true, false, true, true, true, false, false, false, false, false, false]);
    assert!((newest.values[33] - 1.0).abs() < 1e-9 && (newest.values[25] - 0.76).abs() < 1e-9);
    assert_eq!(newest.values[34], P::JbBdDrive.default_value());
    assert_eq!(newest.values[44], P::NsLoop.default_value());
    assert_eq!(newest.values[45], P::Ac3Body.default_value());
    // a line from the ten-pedal version: ten names, ten flags, 45 knobs; the AC-3 goes in front, off, default knobs
    let ten = got.iter().find(|p| p.name == "tenpedal").unwrap();
    assert_eq!(ten.order, [FX_GE7, FX_DYNEQ, FX_AC3, FX_NS2, FX_JB2, FX_MD2, FX_ML2, FX_REVERB, FX_DIST, FX_OVERDRIVE, FX_TS10, FX_CHORUS, FX_FLANGER, FX_PHASER]);
    assert_eq!(ten.on, [true, false, false, true, false, true, true, true, true, true, false, false, false, false]);
    assert!((ten.values[44] - 1.0).abs() < 1e-9 && (ten.values[34] - 0.77).abs() < 1e-9);
    assert_eq!(ten.values[45], P::Ac3Body.default_value());
    assert_eq!(ten.values[49], P::Ac3Mode.default_value());
    // a line from the eleven-pedal version: the TS10 comes in after the overdrive, off, with default knobs
    let eleven = got.iter().find(|p| p.name == "elevenpedal").unwrap();
    assert_eq!(eleven.order, ten.order);
    assert_eq!(eleven.on, [true, false, false, true, false, true, true, true, true, true, true, false, false, false]);
    assert!((eleven.values[49] - 1.0).abs() < 1e-9 && (eleven.values[45] - 0.92).abs() < 1e-9);
    assert_eq!(eleven.values[50], P::TsInput.default_value());
    assert_eq!(eleven.values[53], P::TsSetting.default_value());
    // a line from the twelve-pedal version: the GE-7 goes in front, off, its sliders flat
    let twelve = got.iter().find(|p| p.name == "twelvepedal").unwrap();
    assert_eq!(&twelve.order[..3], &[FX_GE7, FX_DYNEQ, FX_TS10]);
    assert_eq!(twelve.on, [true, false, false, true, false, true, true, true, true, true, true, true, false, false]);
    assert!((twelve.values[53] - 1.0).abs() < 1e-9 && (twelve.values[49] - 0.92).abs() < 1e-9);
    assert_eq!(twelve.values[54], P::Ge100.default_value());
    assert_eq!(twelve.values[61], P::GeLevel.default_value());
    assert!(PRESET_PARAMS[54..62].iter().all(|p| p.default_value() == 0.5), "a missing GE-7 line must load flat");
    // a line from the thirteen-pedal version: the dynamic EQ comes in right after the GE-7, off, with default knobs
    let thirteen = got.iter().find(|p| p.name == "thirteenpedal").unwrap();
    assert_eq!(&thirteen.order[..3], &[FX_DIST, FX_GE7, FX_DYNEQ]);
    assert_eq!(thirteen.on, [true, false, false, true, false, true, true, true, true, true, true, true, true, false]);
    assert!((thirteen.values[61] - 1.0).abs() < 1e-9 && (thirteen.values[54] - 0.89).abs() < 1e-9 && (thirteen.values[49] - 0.8).abs() < 0.02);
    assert_eq!(thirteen.values[62], P::Dq1Freq.default_value());
    assert_eq!(thirteen.values[72], P::DqRelease.default_value());
    // a current line keeps everything: fourteen names, fourteen flags and all 73 knobs
    let cur = got.iter().find(|p| p.name == "current").unwrap();
    assert_eq!(&cur.order[..3], &[FX_DIST, FX_DYNEQ, FX_GE7]);
    assert_eq!(cur.on, [true, false, false, true, false, true, true, true, true, true, true, true, true, true]);
    assert!((cur.values[72] - 1.0).abs() < 1e-9 && (cur.values[62] - 62.0 / 72.0).abs() < 0.006);
    // eleven flags with only the 34 old knobs also load, the missing knobs take their defaults
    let half = got.iter().find(|p| p.name == "halfway").unwrap();
    assert_eq!(half.on, ten.on);
    assert_eq!(half.order, [FX_GE7, FX_DYNEQ, FX_NS2, FX_JB2, FX_MD2, FX_ML2, FX_REVERB, FX_DIST, FX_OVERDRIVE, FX_TS10, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_AC3]);
    assert_eq!(half.values[40], P::JbMode.default_value());
    // six flags with 34 knobs also load (flags for the new pedals default to off)
    assert!(got.iter().any(|p| p.name == "mixed" && p.on[FX_MD2] == false && p.on[FX_ML2] == false));
    assert!(parse("").is_empty());
}

#[test]
fn every_preset_renders_sanely_and_loudness_is_balanced() {
    let x = chord(4.0);
    let steady = |y: &[f32]| rms_db(&y[(FS as usize)..]);
    let clean_db = steady(&x);
    println!("input chord: {clean_db:.1} dBFS rms, peak {:.3}", peak(&x));
    println!("{:<26} {:>9} {:>8} {:>7}", "preset", "rms dBFS", "vs clean", "peak");
    let (mut gain_levels, mut mod_levels, mut ts_levels) = (vec![], vec![], vec![]);
    // The AC-3's compressor makes its gain automatic around a reference level (guitar peaking at -6 dBFS comes out at the level it went in),
    // so presets that use it are judged with the chord at that level (6 dB hotter than the other presets' chord).
    let hot: Vec<f32> = x.iter().map(|v| v * 2.0).collect();
    let hot_db = steady(&hot);
    for p in factory() {
        let (xin, ref_db) = if p.on[FX_AC3] { (&hot, hot_db) } else { (&x, clean_db) };
        let y = render(&p, xin);
        assert!(y.iter().all(|v| v.is_finite()), "{}", p.name);
        let (db, pk) = (steady(&y), peak(&y));
        println!("{:<26} {:>9.1} {:>+8.1} {:>7.3}", p.name, db, db - ref_db, pk);
        assert!(pk <= 1.0, "{}: output peak {pk} would clip the output", p.name);
        assert!(db > ref_db - 8.0, "{}: way quieter than clean ({db:.1} dB)", p.name);
        let db = db - (ref_db - clean_db);                      // the level relative to the clean chord it was fed, as if it had been the normal chord
        // presets with a gain stage (distortion or overdrive) should sit at the same loudness as each other
        if p.on[FX_DIST] || p.on[FX_OVERDRIVE] || p.on[FX_MD2] || p.on[FX_ML2] || p.on[FX_JB2] || p.on[FX_NS2] { gain_levels.push((p.name.clone(), db)); } else if p.on[FX_TS10] { ts_levels.push((p.name.clone(), db)); } else { mod_levels.push((p.name.clone(), db)); }
    }
    let mean = gain_levels.iter().map(|d| d.1).sum::<f64>() / gain_levels.len() as f64;
    for (n, db) in &gain_levels { assert!((db - mean).abs() <= 2.0, "{n}: {db:.1} dB is {:+.1} from the other gain presets ({mean:.1})", db - mean); }
    // The TS10 presets are gentle drives and boosts (the built-in TS10 plays them when the capture files are absent, as here): near the clean level, not matched to the heavy presets.
    for (n, db) in &ts_levels { assert!(*db <= clean_db + 6.0 && *db >= clean_db - 8.0, "{n}: {db:.1} dB vs clean {clean_db:.1}"); }
    // Presets without gain: modulation never gets louder than clean; a reverb tail adds energy, so allow a little more.
    // Resonant ones notch out harmonics of a steady chord, so they may read a few dB lower (comb filtering, not a level error).
    for (n, db) in &mod_levels { assert!(*db <= clean_db + 3.5 && *db >= clean_db - 6.0, "{n}: {db:.1} dB vs clean {clean_db:.1}"); }
    // gain presets may be louder than clean, but not painfully so
    assert!(mean - clean_db < 9.0, "gain presets average {:+.1} dB over clean", mean - clean_db);
}

#[test]
fn presets_sound_different_from_each_other() {
    let x = chord(2.0);
    let outs: Vec<(String, Vec<f32>)> = factory().into_iter().map(|p| (p.name.clone(), render(&p, &x))).collect();
    for a in 0..outs.len() { for b in a + 1..outs.len() {
        let n = outs[a].1.len();
        let diff = outs[a].1[n / 2..].iter().zip(&outs[b].1[n / 2..]).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
        assert!(diff > 0.005, "'{}' and '{}' are indistinguishable", outs[a].0, outs[b].0);
    } }
}
