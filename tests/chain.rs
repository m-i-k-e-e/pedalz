//! Reordering the fourteen effects (GE-7, dynamic EQ, AC-3, overdrive, TS10, JB-2, distortion, MD-2, ML-2, NS-2, chorus, flanger, phaser, reverb).
use pedalz::ac3::{self, Ac3};
use pedalz::chorus::Chorus;
use pedalz::dsp::MetalZone;
use pedalz::dyneq::{self, DynEq};
use pedalz::flanger::Flanger;
use pedalz::ge7::Ge7;
use pedalz::jb2::{self, Jb2};
use pedalz::md2::Md2;
use pedalz::ml2::Ml2;
use pedalz::ns2::Ns2;
use pedalz::overdrive::Overdrive;
use pedalz::params::*;
use pedalz::pedalboard::Pedalboard;
use pedalz::phaser::Phaser;
use pedalz::reverb::Reverb;
use pedalz::ts10::Ts10;
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;
const ALL_BYPASS: [P; 14] = [P::Bypass, P::FlBypass, P::PhBypass, P::OdBypass, P::ChBypass, P::RvBypass, P::MdBypass, P::MlBypass, P::JbBypass, P::NsBypass, P::Ac3Bypass, P::TsBypass, P::GeBypass, P::DqBypass];
const REVERSED: Chain = [13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0];

fn all_on() -> Arc<Params> {
    let p = Arc::new(Params::new());
    for b in ALL_BYPASS { p.set(b, 0.0); }
    p.set(P::FlDepth, 1.0); p.set(P::PhDepth, 1.0); p.set(P::Dist, 0.4); p.set(P::OdDrive, 0.5); p.set(P::ChDepth, 0.8); p.set(P::RvMix, 0.4);
    p.set(P::MdDist, 0.4); p.set(P::MdBoost, 0.2); p.set(P::MlDist, 0.3);
    p.set(P::JbMode, jb2::mode_value(jb2::MODE_BD_AC)); p.set(P::NsThresh, 0.45);
    p.set(P::Ac3Mode, ac3::mode_value(ac3::MODE_JUMBO)); p.set(P::Ac3Reverb, 0.3);
    p.set(P::TsSetting, 0.5);
    p.set(P::Ge100, 0.3); p.set(P::Ge1600, 0.62); p.set(P::Ge6400, 0.2); p.set(P::GeLevel, 0.55);
    p.set(P::Dq1Gain, dyneq::gain_value(-12.0)); p.set(P::Dq1Thresh, dyneq::thresh_value(-40.0)); p.set(P::Dq1Freq, dyneq::freq_value(0, 120.0));
    p
}
fn guitar(n: usize) -> Vec<f32> {
    (0..n).map(|i| { let t = i as f64 / FS; (0.25 * (2.0 * PI * 110.0 * t).sin() + 0.1 * (2.0 * PI * 330.0 * t).sin()) as f32 }).collect()
}
fn run_board(b: &mut Pedalboard, x: &[f32]) -> Vec<f32> {
    let mut y = vec![0.0f32; x.len()];
    for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) { b.process(i, o); }
    y
}
/// Reference: the fourteen effects as separate objects, applied in `order` (no looper activity, so it is idle).
fn manual(order: Chain, p: &Arc<Params>, x: &[f32]) -> Vec<f32> {
    let mut d = MetalZone::new(FS, p.clone());
    let (mut f, mut h, mut o, mut c, mut r) = (Flanger::new(FS, p.clone()), Phaser::new(FS, p.clone()), Overdrive::new(FS, p.clone()), Chorus::new(FS, p.clone()), Reverb::new(FS, p.clone()));
    let (mut m, mut l) = (Md2::new(FS, p.clone()), Ml2::new(FS, p.clone()));
    let (mut j, mut n) = (Jb2::new(FS, p.clone()), Ns2::new(FS, p.clone()));
    let mut a = Ac3::new(FS, p.clone());
    let mut t = Ts10::new(FS, p.clone());
    let mut g = Ge7::new(FS, p.clone());
    let mut q = DynEq::new(FS, p.clone());
    d.snap_parameters(); f.snap_parameters(); h.snap_parameters(); o.snap_parameters(); c.snap_parameters(); r.snap_parameters(); m.snap_parameters(); l.snap_parameters(); j.snap_parameters(); n.snap_parameters(); t.snap_parameters(); a.snap_parameters(); g.snap_parameters(); q.snap_parameters();
    let mut out = vec![0.0f32; x.len()];
    for (i, w) in x.chunks(128).zip(out.chunks_mut(128)) {
        w.copy_from_slice(i);
        for id in order {
            match id {
                FX_DIST => { let tmp = w.to_vec(); d.process(&tmp, w); }
                FX_FLANGER => f.process_in_place(w),
                FX_PHASER => h.process_in_place(w),
                FX_OVERDRIVE => o.process_in_place(w),
                FX_CHORUS => c.process_in_place(w),
                FX_MD2 => m.process_in_place(w),
                FX_ML2 => l.process_in_place(w),
                FX_JB2 => j.process_in_place(w),
                FX_NS2 => n.process_in_place(w, i),
                FX_AC3 => a.process_in_place(w),
                FX_TS10 => t.process_in_place(w),
                FX_GE7 => g.process_in_place(w),
                FX_DYNEQ => q.process_in_place(w),
                _ => r.process_in_place(w),
            }
        }
    }
    out
}
/// A random order (Fisher-Yates with a small LCG; 10! = 3,628,800 orders are too many to list).
fn shuffled(seed: &mut u64) -> Chain {
    let mut o: Chain = std::array::from_fn(|i| i);
    for i in (1..FX_COUNT).rev() {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        o.swap(i, (*seed >> 33) as usize % (i + 1));
    }
    o
}
fn sample_orders() -> Vec<Chain> {
    let mut v = vec![DEFAULT_CHAIN, REVERSED, std::array::from_fn(|i| i), [2, 0, 5, 12, 7, 11, 1, 13, 9, 6, 10, 4, 8, 3]];
    let mut s = 12345u64;
    while v.len() < 12 { v.push(shuffled(&mut s)); }
    v
}

#[test]
fn order_is_always_a_valid_permutation() {
    let p = Params::new();
    assert_eq!(p.chain_order(), DEFAULT_CHAIN);
    let mut s = 1u64;
    for _ in 0..20000 { let o = shuffled(&mut s); p.set_chain_order(o); assert_eq!(p.chain_order(), o); assert!(is_permutation(o)); }
    p.set_chain_order(REVERSED);
    for bad in [[0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], [14, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13], [0, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], [2; 14], [13; 14], [15; 14]] {
        assert!(!is_permutation(bad));
        p.set_chain_order(bad);
        assert_eq!(p.chain_order(), REVERSED, "invalid order {bad:?} must be ignored");
    }
    assert_eq!(FX_NAMES.len(), FX_COUNT);
}

#[test]
fn board_applies_effects_in_the_chosen_order() {
    let x = guitar(48000);
    let orders = sample_orders();
    let mut results = vec![];
    for order in &orders {
        let p = all_on();
        p.set_chain_order(*order);
        let mut board = Pedalboard::new(FS, p.clone());
        board.snap_parameters();
        let got = run_board(&mut board, &x);
        let want = manual(*order, &p, &x);
        let err = got.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        println!("order {order:?}: max |board - reference| = {err:e}");
        assert!(err < 1e-5, "order {order:?}: board does not match the reference chain (err {err})");
        results.push(got);
    }
    for a in 0..results.len() { for b in a + 1..results.len() {
        let d = results[a].iter().zip(&results[b]).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
        assert!(d > 0.005, "orders {:?} and {:?} are indistinguishable ({d})", orders[a], orders[b]);
    } }
}

#[test]
fn changing_order_while_playing_does_not_click() {
    // distortion/overdrive off so the signal is smooth and a click would be obvious
    let p = Arc::new(Params::new());
    for b in [P::FlBypass, P::PhBypass, P::ChBypass] { p.set(b, 0.0); }
    p.set(P::FlDepth, 0.8); p.set(P::PhDepth, 0.8); p.set(P::ChDepth, 0.8);
    let mut board = Pedalboard::new(FS, p.clone());
    board.snap_parameters();
    let x = guitar(48000 * 3);
    let half = x.len() / 2;
    let before_order = p.chain_order();
    let at = before_order.iter().position(|id| *id == FX_CHORUS).unwrap();
    let after_order = moved(moved(before_order, at, 1), at + 1, 1);     // chorus, flanger, phaser -> flanger, phaser, chorus
    assert_ne!(before_order, after_order);
    let mut y = run_board(&mut board, &x[..half]);
    p.set_chain_order(after_order);                                // mid-note
    y.extend(run_board(&mut board, &x[half..]));

    let step = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let before = step(&y[half - 24000..half]);
    let after = step(&y[y.len() - 24000..]);
    let around = step(&y[half..half + 2400]);
    let peak = y[half - 24000..half].iter().chain(&y[y.len() - 24000..]).map(|v| v.abs()).fold(0.0f32, f32::max);
    let allowed = before.max(after) * 1.05 + peak * (1.0 / 240.0);   // the fade ramp itself adds at most peak/240 per sample
    println!("max sample step: old order {before:.4}, new order {after:.4}, around the switch {around:.4}, allowed {allowed:.4} (a click would be ~{peak:.2})");
    assert!(around <= allowed, "order change clicked: {around} vs allowed {allowed}");

    // the new order is in effect afterwards: it matches a board that always had that order
    let q = Arc::new(Params::new());
    for b in [P::FlBypass, P::PhBypass, P::ChBypass] { q.set(b, 0.0); }
    q.set(P::FlDepth, 0.8); q.set(P::PhDepth, 0.8); q.set(P::ChDepth, 0.8);
    q.set_chain_order(after_order);
    let mut fresh = Pedalboard::new(FS, q);
    fresh.snap_parameters();
    let z = run_board(&mut fresh, &x);
    let tail = y.len() - 24000..y.len();
    let diff = y[tail.clone()].iter().zip(&z[tail]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    println!("after settling, switched board vs always-new-order board: max diff {diff:e}");
    assert!(diff < 2e-3, "switch did not land on the new order (diff {diff})");
}

#[test]
fn rapid_reordering_stays_finite_and_ends_on_the_last_order() {
    let p = all_on();
    let mut board = Pedalboard::new(FS, p.clone());
    board.snap_parameters();
    let x = guitar(128);
    let mut s = 99u64;
    for _ in 0..300 {
        p.set_chain_order(shuffled(&mut s));
        let y = run_board(&mut board, &x);
        assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 4.0));
    }
    p.set_chain_order(REVERSED);
    for _ in 0..40 { run_board(&mut board, &x); }
    let y = run_board(&mut board, &x);
    assert!(y.iter().map(|v| v.abs()).fold(0.0f32, f32::max) > 0.05, "output must be audible again after the fades");
}

#[test]
fn order_text_roundtrip_legacy_names_and_moves() {
    let mut seed = 7u64;
    for _ in 0..2000 { let o = shuffled(&mut seed); assert_eq!(parse_chain(&format_chain(o)), Some(o)); }
    assert_eq!(format_chain(DEFAULT_CHAIN), "ge7,dyneq,ac3,overdrive,ts10,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb");
    // older forms expand: AC-3 first, overdrive next, chorus before the first modulation pedal, reverb last, the MD-2 and
    // ML-2 right after the distortion, the JB-2 after the overdrive and the NS-2 after the ML-2
    assert_eq!(parse_chain("dist,flanger,phaser"), Some(DEFAULT_CHAIN));
    assert_eq!(parse_chain("phaser,dist,flanger"), Some([FX_GE7, FX_DYNEQ, FX_AC3, FX_OVERDRIVE, FX_TS10, FX_JB2, FX_CHORUS, FX_PHASER, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_FLANGER, FX_REVERB]));
    assert_eq!(parse_chain("flanger,phaser,dist"), Some([FX_GE7, FX_DYNEQ, FX_AC3, FX_OVERDRIVE, FX_TS10, FX_JB2, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_REVERB]));
    assert_eq!(parse_chain("overdrive,dist,chorus,flanger,phaser,reverb"), Some(DEFAULT_CHAIN));
    assert_eq!(parse_chain(" reverb , dist ,overdrive,chorus,flanger,phaser"), Some([FX_GE7, FX_DYNEQ, FX_AC3, FX_REVERB, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_OVERDRIVE, FX_TS10, FX_JB2, FX_CHORUS, FX_FLANGER, FX_PHASER]));
    assert_eq!(parse_chain("overdrive,dist,md2,ml2,chorus,flanger,phaser,reverb"), Some(DEFAULT_CHAIN));
    assert_eq!(parse_chain("md2,ml2,reverb,dist,overdrive,chorus,flanger,phaser"), Some([FX_GE7, FX_DYNEQ, FX_AC3, 6, 7, 9, 5, 0, 3, FX_TS10, 8, 4, 1, 2]));
    // the ten-name form of an older version gets the AC-3 in front and the TS10 after the overdrive
    assert_eq!(parse_chain("overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb"), Some(DEFAULT_CHAIN));
    assert_eq!(parse_chain("reverb,ns2,jb2,dist,md2,ml2,overdrive,chorus,flanger,phaser"), Some([FX_GE7, FX_DYNEQ, FX_AC3, FX_REVERB, FX_NS2, FX_JB2, FX_DIST, FX_MD2, FX_ML2, FX_OVERDRIVE, FX_TS10, FX_CHORUS, FX_FLANGER, FX_PHASER]));
    // the eleven-name form of the previous version can put the AC-3 anywhere; the TS10 follows the overdrive
    assert_eq!(parse_chain("overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb,ac3"), Some([FX_GE7, FX_DYNEQ, FX_OVERDRIVE, FX_TS10, FX_JB2, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_REVERB, FX_AC3]));
    // the twelve-name form of the previous version can put everything anywhere; the GE-7 goes first, nearest the guitar
    assert_eq!(parse_chain("ts10,overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb,ac3"), Some([FX_GE7, FX_DYNEQ, FX_TS10, FX_OVERDRIVE, FX_JB2, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_REVERB, FX_AC3]));
    // the thirteen-name form of the previous version can put everything anywhere; the dynamic EQ follows the GE-7
    assert_eq!(parse_chain("ts10,overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb,ge7,ac3"), Some([FX_TS10, FX_OVERDRIVE, FX_JB2, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_REVERB, FX_GE7, FX_DYNEQ, FX_AC3]));
    // and the fourteen-name form can put everything anywhere
    assert_eq!(parse_chain("dyneq,ts10,overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb,ac3,ge7"), Some([FX_DYNEQ, FX_TS10, FX_OVERDRIVE, FX_JB2, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_REVERB, FX_AC3, FX_GE7]));
    assert_eq!(parse_chain("ts10,overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb,ac3,ge7"), Some([FX_TS10, FX_OVERDRIVE, FX_JB2, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_REVERB, FX_AC3, FX_GE7, FX_DYNEQ]));
    for bad in ["", "dist", "dist,flanger", "dist,dist,flanger", "dist,flanger,phaser,dist", "dist,fuzz,phaser", "0,1,2",
                "dist,flanger,phaser,overdrive", "overdrive,overdrive,chorus,flanger,phaser,reverb", "dist,flanger,phaser,overdrive,chorus",
                "md2,ml2,dist,flanger,phaser,overdrive,chorus", "md2,md2,dist,flanger,phaser,overdrive,chorus,reverb", "md2,dist,flanger,phaser,overdrive,chorus",
                "overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser",                    // nine names
                "overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,phaser",              // ten, one repeated
                "ac3,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb",                    // ten names but the AC-3 is in, the overdrive is not
                "overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb,reverb",       // eleven, one repeated
                "ac3,overdrive,ts10,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb,reverb",   // thirteen, one repeated and no GE-7
                "ge7,ge7,ac3,overdrive,ts10,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb",  // fourteen, one repeated and no dynamic EQ
                "dyneq,dyneq,ge7,ac3,overdrive,ts10,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb",  // fifteen
                "ac3,overdrive,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb,reverb",   // twelve, one repeated and no TS10
                "jb2,jb2,dist,md2,ml2,chorus,flanger,phaser", "ns2,dist,md2,ml2,chorus,flanger,phaser,reverb"] {
        assert_eq!(parse_chain(bad), None, "{bad:?} must be rejected");
    }
    let id: Chain = std::array::from_fn(|i| i);
    assert_eq!(moved(id, 0, 1), [1, 0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]);
    assert_eq!(moved(id, 13, -1), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 12]);
    assert_eq!(moved(id, 0, -1), id, "can't move the first one towards the guitar");
    assert_eq!(moved(id, 13, 1), id, "can't move the last one towards the output");
    assert_eq!(moved(id, 14, 1), id);
    let mut o = DEFAULT_CHAIN;
    for k in 0..500usize { o = moved(o, k % FX_COUNT, if k % 3 == 0 { 1 } else { -1 }); assert!(is_permutation(o)); }
}

#[test]
fn whole_board_fits_in_the_realtime_budget() {
    // everything on, looper recording then playing with overdubs: the audio callback must stay far below real time
    let p = all_on();
    let mut board = Pedalboard::new(FS, p.clone());
    board.snap_parameters();
    p.looper.rec_action.store(1, std::sync::atomic::Ordering::Relaxed);
    let x = guitar(48000);
    let t = std::time::Instant::now();
    p.looper.send(pedalz::looper::cmd::PEDAL);
    for _ in 0..2 { run_board(&mut board, &x); }
    p.looper.send(pedalz::looper::cmd::PEDAL);            // play
    for _ in 0..2 { run_board(&mut board, &x); }
    p.looper.send(pedalz::looper::cmd::PEDAL);            // overdub
    for _ in 0..4 { run_board(&mut board, &x); }
    let secs = t.elapsed().as_secs_f64();
    println!("all fourteen effects + looper: {:.0}x realtime ({:.1} % of one core)", 8.0 / secs, secs / 8.0 * 100.0);
    // measured alone: ~10x realtime (~10 % of a core). The test binary runs its tests in parallel, which can halve that, so the
    // bound only has to prove "far below the audio deadline" (5x = 20 % of a core).
    assert!(8.0 / secs > 5.0, "the full board uses too much CPU: {:.1} % of a core", secs / 8.0 * 100.0);
}
