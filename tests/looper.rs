//! RC-5 style looper: state machine, exact record/playback, overdub layers, undo/redo, clear, stop, no clicks.
use pedalz::looper::{cmd, state, Looper, MAX_LAYERS, MAX_SECONDS};
use pedalz::params::{Params, P};
use pedalz::pedalboard::Pedalboard;
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;
const BLOCK: usize = 128;

struct Rig { p: Arc<Params>, l: Looper, t: usize }
impl Rig {
    fn new() -> Self { let p = Arc::new(Params::new()); let l = Looper::new(FS, p.clone()); Rig { p, l, t: 0 } }
    fn press(&self) { self.p.looper.send(cmd::PEDAL); }
    fn send(&self, c: u32) { self.p.looper.send(c); }
    fn st(&self) -> pedalz::looper::Status { self.p.looper.status() }
    /// Run about `n` samples (rounded up to whole 128-sample blocks) of the live signal `src(t)`; returns (input, output).
    fn run(&mut self, n: usize, src: &dyn Fn(usize) -> f32) -> (Vec<f32>, Vec<f32>) {
        let n = n.div_ceil(BLOCK) * BLOCK;
        let x: Vec<f32> = (0..n).map(|i| src(self.t + i)).collect();
        let mut y = x.clone();
        for c in y.chunks_mut(BLOCK) { self.l.process_in_place(c); }
        self.t += n;
        (x, y)
    }
}
fn silence(_: usize) -> f32 { 0.0 }
fn tone(f: f64, a: f64) -> impl Fn(usize) -> f32 { move |t| (a * (2.0 * PI * f * t as f64 / FS).sin()) as f32 }
fn max_step(y: &[f32]) -> f32 { y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max) }
fn max_kink(y: &[f32]) -> f32 { y.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max) }
fn max_diff(a: &[f32], b: &[f32]) -> f32 { a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max) }
const SEC: usize = 48000;                  // 375 blocks

#[test]
fn records_then_plays_back_exactly() {
    let mut r = Rig::new();
    r.p.looper.rec_action.store(1, std::sync::atomic::Ordering::Relaxed);     // after recording: PLAY
    assert_eq!(r.st().state, state::EMPTY);
    r.press();
    let (x, y) = r.run(SEC, &tone(220.0, 0.3));
    assert_eq!(r.st().state, state::RECORDING);
    assert_eq!(y, x, "while recording you hear only yourself");
    r.press();
    let (_, y1) = r.run(SEC, &silence);
    let st = r.st();
    assert_eq!((st.state, st.len, st.layers), (state::PLAYING, SEC as u32, 1), "{st:?}");
    // playback reproduces the recording (the loop's two ends are faded by 2 ms to avoid a click at the seam)
    assert!(max_diff(&y1[96..SEC - 96], &x[96..SEC - 96]) < 1e-6, "playback differs from what was recorded");
    assert!(y1[0].abs() < 0.01 && y1[SEC - 1].abs() < 0.01, "loop ends are faded");
    // and it keeps looping, identically
    let (_, y2) = r.run(SEC, &silence);
    assert!(max_diff(&y1, &y2) < 1e-7, "second pass must equal the first");
    // the live signal is heard on top of the loop
    let (x3, y3) = r.run(SEC, &tone(997.0, 0.1));
    let want: Vec<f32> = x3.iter().zip(&y1).map(|(a, b)| a + b).collect();
    assert!(max_diff(&y3, &want) < 1e-6, "live + loop");
}

#[test]
fn rec_action_overdub_goes_straight_to_overdubbing() {
    let mut r = Rig::new();                       // default: REC -> OVERDUB
    r.press(); r.run(SEC, &tone(220.0, 0.3));
    r.press(); r.run(BLOCK, &silence);
    let st = r.st();
    assert_eq!((st.state, st.layers), (state::OVERDUBBING, 2), "{st:?}");
}

#[test]
fn overdub_adds_a_layer_and_undo_redo_walk_through_layers() {
    let mut r = Rig::new();
    r.p.looper.rec_action.store(1, std::sync::atomic::Ordering::Relaxed);
    let a = tone(220.0, 0.3);
    r.press(); r.run(SEC, &a);                                 // record A
    r.press(); r.run(BLOCK, &silence);                        // -> PLAYING
    let (_, base) = r.run(SEC - BLOCK, &silence); let _ = base;
    // overdub B (330 Hz) over exactly one pass, starting at the loop start
    let b = tone(330.0, 0.2);
    r.press();                                                // PLAYING -> OVERDUBBING (takes effect at the next block, pos = start of block)
    let pos_at_overdub = r.st().pos;
    let (xb, _) = r.run(SEC, &|t| b(t));
    r.press();                                                // -> PLAYING
    let (_, y) = r.run(SEC, &silence);
    let st = r.st();
    assert_eq!((st.state, st.layers, st.redo), (state::PLAYING, 2, 0), "{st:?} (overdub began at pos {pos_at_overdub})");
    // the loop now holds A (loop content) + B (what we played during the overdub pass), aligned to the loop position
    let mut want = vec![0.0f32; SEC];
    for i in 0..SEC {
        let pos = i;                                          // after one full pass of silence the position is back at 0 + whole loops
        let a_i = a(pos);
        let b_i = { let k = (pos + SEC - (pos_at_overdub as usize)) % SEC; xb[k] };
        want[pos] = (a_i * if !(96..SEC - 96).contains(&pos) { 0.0 } else { 1.0 }) + b_i;
    }
    // compare the interior, away from the faded loop ends and the 2 ms overdub ramps
    let lo = 400; let hi = SEC - 400;
    let probe: Vec<f32> = (lo..hi).map(|i| y[i] - want[i]).collect();
    assert!(probe.iter().map(|v| v.abs()).fold(0.0, f32::max) < 1e-5, "loop must be A + B, max err {}", probe.iter().map(|v| v.abs()).fold(0.0, f32::max));

    // UNDO removes B, leaving only A
    r.send(cmd::UNDO);
    r.run(2 * BLOCK, &silence);
    let st = r.st();
    assert_eq!((st.layers, st.redo, st.state), (1, 1, state::PLAYING), "{st:?}");
    r.run(SEC - 2 * BLOCK, &silence);                         // back to the loop start so indices line up
    assert_eq!(r.st().pos, 0);
    let (_, y_undo) = r.run(SEC, &silence);
    let a_only = (lo..hi).map(|i| (y_undo[i] - a(i)).abs()).fold(0.0, f32::max);
    assert!(a_only < 1e-5, "after undo only A remains ({a_only})");
    // REDO brings B back
    r.send(cmd::REDO);
    r.run(2 * BLOCK, &silence);
    let st = r.st();
    assert_eq!((st.layers, st.redo), (2, 0), "{st:?}");
    r.run(SEC - 2 * BLOCK, &silence);
    assert_eq!(r.st().pos, 0);
    let (_, y_redo) = r.run(SEC, &silence);
    assert!(max_diff(&y_redo[lo..hi], &y[lo..hi]) < 1e-5, "redo restores the same sound");
    // undo twice: nothing left -> EMPTY but redo is available
    r.send(cmd::UNDO); r.run(2 * BLOCK, &silence);
    r.send(cmd::UNDO); r.run(2 * BLOCK, &silence);
    let st = r.st();
    assert_eq!((st.state, st.layers, st.redo), (state::EMPTY, 0, 2), "{st:?}");
    let (xs, ys) = r.run(SEC, &tone(500.0, 0.2));
    assert_eq!(xs, ys, "empty looper is transparent");
    r.send(cmd::REDO); r.run(2 * BLOCK, &silence);
    assert_eq!((r.st().state, r.st().layers), (state::STOPPED, 1));
    r.press(); r.run(2 * BLOCK, &silence);
    assert_eq!(r.st().state, state::PLAYING);
}

#[test]
fn stop_restart_and_clear() {
    let mut r = Rig::new();
    r.p.looper.rec_action.store(1, std::sync::atomic::Ordering::Relaxed);
    let a = tone(220.0, 0.3);
    r.press(); r.run(SEC, &a); r.press(); r.run(SEC / 2, &silence);
    r.send(cmd::STOP); r.run(2 * BLOCK, &silence);
    let st = r.st();
    assert_eq!((st.state, st.pos), (state::STOPPED, 0), "{st:?}");
    let (xs, ys) = r.run(SEC, &tone(500.0, 0.1));
    assert_eq!(xs, ys, "stopped looper is silent apart from the live signal");
    // restart: plays from the top of the loop
    r.press();
    let (_, y) = r.run(SEC, &silence);
    assert_eq!(r.st().state, state::PLAYING);
    // from the start of the loop, after the 2 ms fade-in of the restart
    let e = (200..SEC - 200).map(|i| (y[i] - a(i)).abs()).fold(0.0, f32::max);
    assert!(e < 1e-5, "restart must replay from position 0 ({e})");
    // clear
    r.send(cmd::CLEAR); r.run(2 * BLOCK, &silence);
    let st = r.st();
    assert_eq!((st.state, st.len, st.layers, st.redo), (state::EMPTY, 0, 0, 0), "{st:?}");
    let (xs, ys) = r.run(SEC, &tone(500.0, 0.1));
    assert_eq!(xs, ys);
    // a new recording works after a clear, with a different length
    r.press(); r.run(187 * BLOCK, &tone(300.0, 0.2)); r.press(); r.run(BLOCK, &silence);
    assert_eq!(r.st().len as usize, 187 * BLOCK);
}

#[test]
fn nothing_clicks_through_a_whole_session() {
    // The live input is a continuous 220 Hz sine for the whole session; the loop is a copy of it (exactly 1 s = 220 cycles),
    // so every step in the output is either the sine's own slope or a looper artefact. A click would be ~0.3.
    let mut r = Rig::new();
    let live = tone(220.0, 0.3);
    let mut out = vec![];
    let mut go = |r: &mut Rig, n: usize| { let (_, y) = r.run(n, &live); out.extend(y); };
    go(&mut r, SEC / 2);
    r.press(); go(&mut r, SEC);                      // record 1 s
    r.press(); go(&mut r, SEC + 3 * BLOCK);          // overdub (REC->OVERDUB), mid-loop
    r.press(); go(&mut r, SEC);                      // -> play
    r.press(); go(&mut r, SEC / 3 + 5 * BLOCK);      // overdub again at an odd spot
    r.press(); go(&mut r, SEC / 2);                  // -> play
    r.send(cmd::UNDO); go(&mut r, SEC / 4);
    r.send(cmd::REDO); go(&mut r, SEC / 4);
    r.send(cmd::STOP); go(&mut r, SEC / 4);
    r.press(); go(&mut r, SEC / 2 + 7 * BLOCK);      // restart
    r.press(); go(&mut r, SEC / 5);                  // overdub, then stop it mid-overdub
    r.send(cmd::STOP); go(&mut r, SEC / 4);
    r.press(); go(&mut r, SEC / 3);
    r.send(cmd::CLEAR); go(&mut r, SEC / 2);
    let own = max_step(&(0..SEC).map(|t| live(t)).collect::<Vec<_>>());
    let worst = max_step(&out);
    let kink = max_kink(&out);
    let own_kink = max_kink(&(0..SEC).map(|t| live(t)).collect::<Vec<_>>());
    println!("largest sample step in the session: {worst:.4} (the sine alone: {own:.4}; a click would be ~0.3); largest second difference {kink:.5} (sine alone {own_kink:.5})");
    let mut ks: Vec<(usize, f32)> = out.windows(3).enumerate().map(|(i, w)| (i + 1, (w[2] - 2.0 * w[1] + w[0]).abs())).collect();
    ks.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    let mut shown: Vec<usize> = vec![];
    for (i, k) in ks.iter() { if shown.iter().all(|j| (*j as i64 - *i as i64).abs() > 300) && shown.len() < 8 { shown.push(*i); println!("  kink {k:.4} at sample {i} (t = {:.3} s, block offset {})", *i as f64 / FS, i % BLOCK); } }
    assert!(kink < 0.004, "a discontinuity hides in the output: second difference {kink}");
    assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    // live + loop(s) can sum to a few times the sine's own slope; a click would be 10x that
    assert!(worst < own * 4.5, "clicks in the looper output: {worst} vs {own}");
}

#[test]
fn recording_stops_at_capacity_and_blips_are_ignored() {
    let mut r = Rig::new();
    r.p.looper.rec_action.store(1, std::sync::atomic::Ordering::Relaxed);
    r.press();
    r.run(((MAX_SECONDS + 1.0) * FS) as usize / BLOCK * BLOCK, &tone(100.0, 0.2));
    let st = r.st();
    assert_eq!(st.state, state::PLAYING, "auto-stops recording at the limit and starts playing");
    assert_eq!(st.len as f64, MAX_SECONDS * FS);
    // a "blip" shorter than ~4 ms is not a loop
    let mut r = Rig::new();
    r.press(); r.run(BLOCK, &tone(100.0, 0.2)); r.press(); r.run(BLOCK, &silence);
    assert_eq!(r.st().state, state::EMPTY, "{:?}", r.st());
}

#[test]
fn layer_limit_and_redo_reset() {
    let mut r = Rig::new();
    r.p.looper.rec_action.store(1, std::sync::atomic::Ordering::Relaxed);
    r.press(); r.run(SEC / 2, &tone(220.0, 0.1)); r.press(); r.run(BLOCK, &silence);
    for k in 1..MAX_LAYERS {
        r.press(); r.run(2 * BLOCK, &silence);                    // overdub on
        assert_eq!((r.st().state, r.st().layers as usize), (state::OVERDUBBING, k + 1));
        r.press(); r.run(2 * BLOCK, &silence);                    // overdub off
    }
    assert_eq!(r.st().layers as usize, MAX_LAYERS);
    r.press(); r.run(2 * BLOCK, &silence);
    assert_eq!((r.st().state, r.st().layers as usize), (state::PLAYING, MAX_LAYERS), "no 9th layer: stays in play");
    // undo, then a new overdub discards the redo history
    r.send(cmd::UNDO); r.run(2 * BLOCK, &silence);
    assert_eq!(r.st().redo, 1);
    r.press(); r.run(2 * BLOCK, &silence);
    assert_eq!((r.st().layers as usize, r.st().redo), (MAX_LAYERS, 0));
}

#[test]
fn loop_level_scales_playback_and_output_is_limited() {
    let a = tone(220.0, 0.3);
    let amp = |level: f64| {
        let mut r = Rig::new();
        r.p.set(P::LpLevel, level); r.l.snap_parameters();
        r.p.looper.rec_action.store(1, std::sync::atomic::Ordering::Relaxed);
        r.press(); r.run(SEC, &a); r.press(); r.run(SEC, &silence);
        let (_, y) = r.run(SEC, &silence);
        y.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    };
    let (full, half, zero) = (amp(0.8), amp(0.4), amp(0.0));
    println!("loop peak: level 0.8 -> {full:.3}, 0.4 -> {half:.3}, 0 -> {zero:.4}");
    assert!((full - 0.3).abs() < 0.005, "0.8 is unity ({full})");
    assert!((half - 0.075).abs() < 0.003, "0.4 is -12 dB ({half})");
    assert!(zero < 1e-6);
    // a hot loop plus a hot live signal never exceeds full scale
    let mut r = Rig::new();
    r.p.set(P::LpLevel, 1.0); r.l.snap_parameters();
    let hot = tone(220.0, 0.95);
    r.p.looper.rec_action.store(1, std::sync::atomic::Ordering::Relaxed);
    r.press(); r.run(SEC, &hot); r.press();
    let (_, y) = r.run(SEC, &hot);
    assert!(y.iter().all(|v| v.abs() <= 1.0), "limiter must keep the sum within +-1");
}

#[test]
fn the_loop_records_the_processed_sound_through_the_pedalboard() {
    // distortion on: the loop must contain what came out of the chain, and replay it after the input stops
    let p = Arc::new(Params::new());
    let mut b = Pedalboard::new(FS, p.clone());
    b.snap_parameters();
    p.looper.rec_action.store(1, std::sync::atomic::Ordering::Relaxed);
    let guitar = |t: usize| (0.2 * (2.0 * PI * 196.0 * t as f64 / FS).sin() + 0.08 * (2.0 * PI * 587.0 * t as f64 / FS).sin()) as f32;
    let run = |b: &mut Pedalboard, n: usize, src: &dyn Fn(usize) -> f32, t0: usize| -> Vec<f32> {
        let x: Vec<f32> = (0..n).map(|i| src(t0 + i)).collect();
        let mut y = vec![0.0f32; n];
        for (i, o) in x.chunks(BLOCK).zip(y.chunks_mut(BLOCK)) { b.process(i, o); }
        y
    };
    run(&mut b, SEC / 2, &guitar, 0);                       // warm up the distortion's filters
    p.looper.send(cmd::PEDAL);
    let rec = run(&mut b, SEC, &guitar, SEC / 2);          // processed sound while recording
    p.looper.send(cmd::PEDAL);
    let play = run(&mut b, SEC, &|_| 0.0, 0);              // input silent: only the loop (and the distortion's dying tail)
    assert_eq!(p.looper.status().state, state::PLAYING);
    let e = (400..SEC - 400).map(|i| (play[i] - rec[i]).abs()).fold(0.0, f32::max);
    let peak = rec.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    println!("loop replays the distorted sound: max difference {e:.5} (signal peak {peak:.3})");
    assert!(peak > 0.1 && e < 0.01, "difference {e}");
}
