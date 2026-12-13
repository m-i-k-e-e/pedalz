//! RC-5 rhythm section (drum machine) and its ties to the looper (bar-quantized loops, drums restarting with the loop),
//! plus the TRIM button (cut silence at both ends, reversible).
use pedalz::looper::{cmd, state, trim, Looper};
use pedalz::params::{Params, P};
use pedalz::rhythm::{self, Rhythm, LANES, PATTERNS};
use std::f64::consts::PI;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

const FS: f64 = 48000.0;
const BLOCK: usize = 128;
const BAR: usize = 96000;                  // 120 BPM, 16 sixteenths: 2 s

struct Rig { p: Arc<Params>, l: Looper, t: usize }
impl Rig {
    fn new() -> Self {
        let p = Arc::new(Params::new());
        let mut l = Looper::new(FS, p.clone());
        l.rhythm().set_trace(true);
        Rig { p, l, t: 0 }
    }
    fn press(&self) { self.p.looper.send(cmd::PEDAL); }
    fn st(&self) -> pedalz::looper::Status { self.p.looper.status() }
    fn pattern(&self, name: &str) { self.p.set(P::RhPattern, rhythm::pattern_value(PATTERNS.iter().position(|p| p.name == name).unwrap())); }
    fn run(&mut self, n: usize, src: &dyn Fn(usize) -> f32) -> Vec<f32> {
        let n = n.div_ceil(BLOCK) * BLOCK;
        let mut y: Vec<f32> = (0..n).map(|i| src(self.t + i)).collect();
        for c in y.chunks_mut(BLOCK) { self.l.process_in_place(c); }
        self.t += n;
        y
    }
    fn run_until(&mut self, max: usize, src: &dyn Fn(usize) -> f32, done: impl Fn(&Rig) -> bool) -> usize {
        let mut n = 0;
        while n < max && !done(self) { self.run(BLOCK, src); n += BLOCK; }
        n
    }
}
fn silence(_: usize) -> f32 { 0.0 }
fn tone(f: f64, a: f64) -> impl Fn(usize) -> f32 { move |t| (a * (2.0 * PI * f * t as f64 / FS).sin()) as f32 }
fn kink(y: &[f32]) -> f32 { y.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max) }
fn rms(y: &[f32]) -> f64 { (y.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / y.len().max(1) as f64).sqrt() }

#[test]
fn every_drum_voice_is_finite_bounded_and_decays() {
    for lane in 0..LANES {
        let y = Rhythm::audition(FS, lane, 1.0, 12 * 48000);
        assert!(y.iter().all(|v| v.is_finite()), "lane {lane}");
        let peak = y.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(peak > 0.1 && peak < 1.3, "{}: peak {peak}", rhythm::LANE_NAMES[lane]);
        let last = y.iter().rposition(|v| *v != 0.0).unwrap();
        assert!(last < 11 * 48000, "{} must end by itself", rhythm::LANE_NAMES[lane]);
        assert!(y[last].abs() < 5e-4 && y[last].abs() < peak * 0.001, "{} is cut off while still audible: {} at {last}", rhythm::LANE_NAMES[lane], y[last]);
        let ghost = Rhythm::audition(FS, lane, 0.38, 48000);
        let gp = ghost.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(gp < peak * 0.75, "{}: ghost {gp} vs accent {peak}", rhythm::LANE_NAMES[lane]);
    }
}

#[test]
fn drums_sound_like_what_they_are() {
    // kick is a low thump that sweeps down to ~48 Hz
    let k = Rhythm::audition(FS, rhythm::KICK, 1.0, 48000);
    let crossings = k[7200..24000].windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
    let hz = crossings as f64 / 2.0 / (16800.0 / FS);
    assert!((40.0..75.0).contains(&hz), "kick pitch {hz:.0} Hz");
    // closed hat is gone after 60 ms, open hat is still ringing
    let c = Rhythm::audition(FS, rhythm::HAT, 1.0, 48000);
    let o = Rhythm::audition(FS, rhythm::OPEN, 1.0, 48000);
    let tail = |y: &[f32]| rms(&y[4800..9600]);
    assert!(tail(&c) < 0.002 && tail(&o) > 20.0 * tail(&c), "hat {} open {}", tail(&c), tail(&o));
    // hats are bright (more high-frequency than low): compare sample-to-sample change with the level
    let bright = |y: &[f32]| { let d: Vec<f32> = y.windows(2).map(|w| w[1] - w[0]).collect(); rms(&d) / rms(y) };
    assert!(bright(&c[..2400]) > 1.2, "hat brightness {}", bright(&c[..2400]));
    assert!(bright(&k[..9600]) < 0.2, "kick brightness {}", bright(&k[..9600]));
}

#[test]
fn every_pattern_is_well_formed() {
    for p in PATTERNS.iter() {
        for (i, l) in p.lanes.iter().enumerate() {
            assert_eq!(l.len(), p.steps(), "{}: lane {} has {} chars, bar has {} steps", p.name, rhythm::LANE_NAMES[i], l.len(), p.steps());
            assert!(l.bytes().all(|c| b".oxX".contains(&c)), "{}: bad character", p.name);
        }
        assert!((0..LANES).any(|l| (0..p.steps()).any(|s| p.velocity(l, s) > 0.0)), "{} is empty", p.name);
    }
    let names: std::collections::HashSet<_> = PATTERNS.iter().map(|p| p.name).collect();
    assert_eq!(names.len(), PATTERNS.len(), "duplicate pattern names");
    for i in 0..PATTERNS.len() { assert_eq!(rhythm::pattern_index(rhythm::pattern_value(i)), i); }
    for b in [40.0, 77.7, 120.0, 300.0] { assert!((rhythm::bpm_of(rhythm::tempo_of(b)) - b).abs() < 1e-9); }
}

#[test]
fn steps_land_on_the_grid_at_any_tempo() {
    for (bpm, pat) in [(120.0, 1usize), (91.0, 2), (133.3, 14), (60.0, 17), (240.0, 6)] {
        let mut r = Rhythm::new(FS);
        r.set_tempo_pattern(bpm, pat);
        r.set_trace(true);
        r.start();
        let p = r.pattern();
        let sps = FS * 60.0 / bpm / p.spb as f64;
        let n = (3.0 * sps * p.steps() as f64) as usize;
        for _ in 0..n { r.tick(); }
        let mut hits = 0;
        for &(t, lane, vel) in r.trace() {
            // which step is it? nearest multiple of sps (the first sample is t = 1)
            let step_f = (t as f64 - 1.0) / sps;
            let step = step_f.round();
            assert!((step_f - step).abs() * sps < 1.01, "{} @{bpm}: hit at {t} is {:.2} samples off the grid", p.name, (step_f - step) * sps);
            let s = step as usize % p.steps();
            assert_eq!(p.velocity(lane, s), vel, "{}: wrong velocity/lane at step {s}", p.name);
            hits += 1;
        }
        let per_bar: usize = (0..LANES).map(|l| (0..p.steps()).filter(|&s| p.velocity(l, s) > 0.0).count()).sum();
        assert_eq!(hits, 3 * per_bar, "{}: expected 3 bars of hits", p.name);
    }
}

#[test]
fn drums_are_mixed_in_and_stay_below_full_scale() {
    for (i, p) in PATTERNS.iter().enumerate() {
        let rig = Rig::new();
        let mut rig = rig;
        rig.p.set(P::RhPattern, rhythm::pattern_value(i));
        rig.p.set(P::RhLevel, 1.0);
        rig.p.set(P::RhBypass, 0.0);
        rig.l.snap_parameters();
        let y = rig.run(2 * BAR, &silence);
        let peak = y.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(y.iter().all(|v| v.is_finite()) && peak <= 1.0, "{}: peak {peak}", p.name);
        assert!(peak > 0.05, "{} inaudible at full volume: {peak}", p.name);
    }
    // volume 0 is silent, stopped is silent
    let mut rig = Rig::new();
    rig.p.set(P::RhBypass, 0.0); rig.p.set(P::RhLevel, 0.0); rig.l.snap_parameters();
    assert!(rig.run(BAR, &silence).iter().all(|v| v.abs() < 1e-9));
    let mut rig = Rig::new();
    assert!(rig.run(BAR, &silence).iter().all(|v| *v == 0.0), "rhythm is off by default");
}

#[test]
fn loop_closes_on_a_bar_line_when_the_rhythm_is_running() {
    let mut r = Rig::new();
    r.p.set(P::RhBypass, 0.0);
    r.press();
    r.run(BAR * 23 / 10, &tone(220.0, 0.3));              // 2.3 bars in
    assert_eq!(r.st().state, state::RECORDING);
    r.press();
    r.run(BLOCK, &tone(220.0, 0.3));
    assert_eq!(r.st().closing, 1, "it waits for the bar line");
    assert_eq!(r.st().state, state::RECORDING);
    r.run_until(2 * BAR, &tone(220.0, 0.3), |r| r.st().state != state::RECORDING);
    let st = r.st();
    assert_eq!(st.len as usize, 3 * BAR, "{st:?}");
    assert_eq!((st.state, st.closing, st.locked), (state::OVERDUBBING, 0, 1));
    assert!((st.bpm() - 120.0).abs() < 0.01);
    // the tempo knob no longer changes the tempo...
    r.p.set(P::RhTempo, rhythm::tempo_of(200.0));
    r.run(BLOCK, &silence);
    assert!((r.st().bpm() - 120.0).abs() < 0.01, "tempo must stay locked while the loop exists");
    // ... until the loop is cleared
    r.p.looper.send(cmd::CLEAR);
    r.run(2000, &silence);
    r.run(BLOCK, &silence);
    assert_eq!((r.st().state, r.st().locked), (state::EMPTY, 0));
    assert!((r.st().bpm() - 200.0).abs() < 0.05, "tempo free again: {}", r.st().bpm());
}

#[test]
fn short_press_closes_after_exactly_one_bar_and_second_press_overrides() {
    let mut r = Rig::new();
    r.p.set(P::RhBypass, 0.0);
    r.press(); r.run(BAR / 4, &tone(220.0, 0.3)); r.press();
    r.run_until(2 * BAR, &silence, |r| r.st().state != state::RECORDING);
    assert_eq!(r.st().len as usize, BAR, "a quarter of a bar rounds up to one bar");
    // pressing again while it waits closes right now, at the pressed position, and unlocks the tempo
    let mut r = Rig::new();
    r.p.set(P::RhBypass, 0.0);
    r.press(); r.run(BAR * 14 / 10, &silence);
    r.press(); r.run(BLOCK, &silence);
    assert_eq!(r.st().closing, 1);
    r.run(BLOCK * 20, &silence);
    r.press(); r.run(BLOCK, &silence);
    let st = r.st();
    assert_ne!(st.state, state::RECORDING, "{st:?}");
    assert!(st.len as usize % BAR != 0 && (st.len as usize) < 2 * BAR, "closed on the spot: {}", st.len);
    assert_eq!(st.locked, 0);
    // quantize off: exact length of the press, no waiting
    let mut r = Rig::new();
    r.p.set(P::RhBypass, 0.0); r.p.set(P::RhQuant, 0.0);
    r.press(); r.run(BAR * 14 / 10, &silence); r.press(); r.run(BLOCK, &silence);
    let st = r.st();
    assert_eq!((st.closing, st.locked), (0, 0));
    assert_eq!(st.len as usize, (BAR * 14 / 10).div_ceil(BLOCK) * BLOCK);
    // no rhythm running: plain looper
    let mut r = Rig::new();
    r.press(); r.run(30000, &silence); r.press(); r.run(BLOCK, &silence);
    assert_eq!((r.st().closing, r.st().len), (0, 30080));
}

#[test]
fn drums_stay_in_step_across_loop_passes_and_are_not_recorded() {
    let mut r = Rig::new();
    r.pattern("Rock Driving");                                // one crash on beat 1 of every bar
    r.p.set(P::RhBypass, 0.0);
    r.press();
    r.run(BAR * 14 / 10, &tone(220.0, 0.3));
    r.press();
    r.run_until(2 * BAR, &tone(220.0, 0.3), |r| r.st().state == state::OVERDUBBING);
    assert_eq!(r.st().len as usize, 2 * BAR);
    r.press();                                                // back to play
    r.run(6 * BAR, &silence);
    let crashes: Vec<u64> = r.l.rhythm().trace().iter().filter(|h| h.1 == rhythm::CRASH).map(|h| h.0).collect();
    assert!(crashes.len() >= 7, "{}", crashes.len());
    for w in crashes.windows(2) {
        assert!((w[1] as i64 - w[0] as i64 - BAR as i64).abs() <= 1, "bar-to-bar spacing {} (a loop wrap shifted the groove)", w[1] - w[0]);
    }
    // the drums are not in the loop: stop the rhythm and what remains is the recorded tone
    r.p.set(P::RhBypass, 1.0);
    r.run(2 * BAR, &silence);                                 // let the last drum ring out
    let y = r.run(2 * BAR, &silence);
    assert!(rms(&y) > 0.15 && rms(&y) < 0.3, "the loop still plays: {}", rms(&y));
    // The same without drums: the first pass of the loop equals a fresh run of the recorded sine
    let mut base = Rig::new();
    base.p.set(P::RhBypass, 0.0); base.press(); base.run(BAR * 14 / 10, &tone(220.0, 0.3));
    base.p.set(P::RhLevel, 0.0); base.l.snap_parameters();
    base.press();
    base.run_until(2 * BAR, &tone(220.0, 0.3), |r| r.st().state == state::OVERDUBBING);
    base.press();
    base.p.set(P::RhBypass, 1.0);
    base.run(BAR, &silence);
    let ya = base.run(2 * BAR, &silence);
    let a = base.run(2 * BAR, &silence);
    assert!(ya.iter().zip(&a).all(|(x, y)| (x - y).abs() < 1e-6), "loop is stable across passes");
}

#[test]
fn rhythm_turned_on_during_playback_waits_for_the_loop_start() {
    let mut r = Rig::new();
    r.p.looper.rec_action.store(1, Relaxed);
    r.p.set(P::RhQuant, 0.0);
    let t0 = r.t;
    r.press(); r.run(70000, &tone(220.0, 0.3)); r.press();
    r.run(BLOCK, &silence);
    let l = r.st().len as usize;
    assert_eq!(r.st().state, state::PLAYING);
    r.run(20000, &silence);
    r.p.set(P::RhBypass, 0.0);
    r.run(l / 2, &silence);
    assert!(r.l.rhythm().trace().is_empty(), "armed: nothing plays until the loop comes round");
    assert!(r.st().rhythm_armed());
    r.run(l, &silence);
    let first = r.l.rhythm().trace()[0].0 as usize;
    assert_eq!((first - 1 - t0) % l, 0, "first hit at {first}, loop length {l}, loop started at {t0}");
    assert!(!r.st().rhythm_armed() && r.st().rhythm_running());
    // with no loop at all, it just starts
    let mut r = Rig::new();
    r.p.set(P::RhBypass, 0.0);
    r.run(BLOCK, &silence);
    assert!(!r.l.rhythm().trace().is_empty());
}

/// loop of `lead` silent samples, `body` samples of tone, then `tail` of silence; returns the rig playing it
fn recorded(lead: usize, body: usize, tail: usize, soft_edges: bool, rig: Rig) -> Rig {
    let mut r = rig;
    r.p.looper.rec_action.store(1, Relaxed);
    r.press();
    let t = r.t;
    let src = move |i: usize| { let k = i - t; if k >= lead && k < lead + body {
        let env = if soft_edges { (PI * (k - lead) as f64 / body as f64).sin().powi(2) } else { 1.0 };   // a note that fades in and out
        (0.3 * env * (2.0 * PI * 220.0 * k as f64 / FS).sin()) as f32
    } else { 0.0 } };
    r.run(lead + body + tail, &src);
    r.press();
    r.run(BLOCK, &silence);
    r
}

#[test]
fn trim_cuts_silence_at_both_ends_and_untrim_restores_it() {
    let mut r = recorded(24000, 48000, 33600, true, Rig::new());
    let total = r.st().len as usize;
    assert_eq!(total, 105600);
    let p0 = r.st().pos as usize;
    let orig = r.run(total, &silence);
    r.p.looper.send(cmd::TRIM);
    r.run(BLOCK, &silence);
    assert_eq!(r.st().trim_info, trim::SCANNING, "it scans in slices, not all at once");
    r.run_until(20 * total, &silence, |r| r.st().trim_info != trim::SCANNING);
    r.run(2000, &silence);
    let st = r.st();
    assert_eq!((st.trim_info, st.trimmed), (trim::DONE, 1), "{st:?}");
    // 0.5 s lead and 0.7 s tail go, leaving 5 ms before and 20 ms after the sound
    let keep = st.len as usize;
    assert!((45000..=50400).contains(&keep), "kept {keep}");
    assert!((st.trim_head as i64 - 23760).abs() < 2500 && (st.trim_tail as i64 - 32640).abs() < 2500, "{st:?}");
    // what is left is the sound, sample for sample the same as the original, minus the cut-off ends
    let p = r.st().pos as usize;
    let y = r.run(2 * keep, &silence);
    let lo = st.trim_head as usize;
    let trimmed: Vec<f32> = (0..keep).map(|j| y[(j + keep - p) % keep]).collect();
    let worst = (200..keep - 200).map(|j| (trimmed[j] - orig[(lo + j + total - p0) % total]).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-6, "trimmed loop differs from the original: {worst}");
    assert!(trimmed[0].abs() < 0.01 && trimmed[keep - 1].abs() < 0.01, "seam is eased");
    assert!(kink(&y) < 0.004, "seam click {}", kink(&y));
    let first_pass = &y[..keep];
    let again = &y[keep..2 * keep];
    assert!(first_pass.iter().zip(again).all(|(a, b)| (a - b).abs() < 1e-6), "stable across passes");
    // UNTRIM
    r.p.looper.send(cmd::TRIM);
    r.run(BLOCK * 4, &silence);
    let st = r.st();
    assert_eq!((st.len as usize, st.trimmed), (total, 0), "{st:?}");
    let p1 = r.st().pos as usize;
    let y = r.run(total, &silence);
    assert!(kink(&y) < 0.004, "untrim click {}", kink(&y));
    let worst = (0..total).map(|i| (y[i] - orig[(p1 + i + total - p0) % total]).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-6, "untrim must give back the original loop exactly: {worst}");
}

#[test]
fn trim_leaves_nothing_to_do_for_silent_or_tight_loops() {
    // all silence
    let mut r = recorded(40000, 0, 40000, true, Rig::new());
    r.p.looper.send(cmd::TRIM);
    r.run_until(2_000_000, &silence, |r| r.st().trim_info == trim::NOTHING);
    assert_eq!((r.st().trim_info, r.st().trimmed), (trim::NOTHING, 0));
    // sound from end to end (head and tail faded but audible within 5 ms / 20 ms margins)
    let mut r = recorded(100, 47000, 100, false, Rig::new());
    let len = r.st().len;
    r.p.looper.send(cmd::TRIM);
    r.run_until(2_000_000, &silence, |r| r.st().trim_info == trim::NOTHING);
    assert_eq!((r.st().trim_info, r.st().trimmed, r.st().len), (trim::NOTHING, 0, len));
    // cannot trim while recording or while overdubbing
    let mut r = Rig::new();
    r.press(); r.run(20000, &tone(220.0, 0.3));
    r.p.looper.send(cmd::TRIM);
    r.run(BLOCK, &tone(220.0, 0.3));
    assert_ne!(r.st().trim_info, trim::SCANNING);
    // a trim in progress is abandoned if you start overdubbing; nothing is cut
    let mut r = recorded(24000, 48000, 33600, true, Rig::new());
    r.p.looper.send(cmd::TRIM); r.run(BLOCK, &silence);
    r.press(); r.run(BLOCK * 400, &silence);
    assert_eq!(r.st().trimmed, 0);
}

#[test]
fn bar_locked_loops_trim_in_whole_bars_and_the_drums_stay_in_step() {
    let mut r = Rig::new();
    r.pattern("Rock Driving");
    r.p.set(P::RhBypass, 0.0);
    r.p.looper.rec_action.store(1, Relaxed);
    // 4 bars: silent, sound, sound, silent
    r.press();
    let src = |i: usize| if (BAR..3 * BAR).contains(&i) { (0.3 * (2.0 * PI * 220.0 * i as f64 / FS).sin()) as f32 } else { 0.0 };
    r.run(4 * BAR - BLOCK, &src);
    r.press();
    r.run_until(BAR, &src, |r| r.st().state == state::PLAYING);
    assert_eq!(r.st().len as usize, 4 * BAR);
    r.p.looper.send(cmd::TRIM);
    r.run(BLOCK, &silence);
    r.run_until(20 * 4 * BAR, &silence, |r| r.st().trim_info != trim::SCANNING);
    r.run(4000, &silence);
    let st = r.st();
    assert_eq!((st.trim_info, st.trimmed), (trim::DONE, 1), "{st:?}");
    assert_eq!(st.len as usize, 2 * BAR, "whole bars only {st:?}");
    assert_eq!((st.trim_head as usize, st.trim_tail as usize), (BAR, BAR));
    let n0 = r.l.rhythm().trace().len();
    r.run(8 * BAR, &silence);
    let crashes: Vec<u64> = r.l.rhythm().trace()[n0..].iter().filter(|h| h.1 == rhythm::CRASH).map(|h| h.0).collect();
    assert!(crashes.len() >= 7);
    for w in crashes.windows(2) { assert!((w[1] as i64 - w[0] as i64 - BAR as i64).abs() <= 1, "spacing {}", w[1] - w[0]); }
    // untrim returns to 4 bars, still in step
    r.p.looper.send(cmd::TRIM);
    r.run(BLOCK * 4, &silence);
    assert_eq!(r.st().len as usize, 4 * BAR);
    let n1 = r.l.rhythm().trace().len();
    r.run(9 * BAR, &silence);
    let crashes: Vec<u64> = r.l.rhythm().trace()[n1..].iter().filter(|h| h.1 == rhythm::CRASH).map(|h| h.0).collect();
    for w in crashes.windows(2) { assert!((w[1] as i64 - w[0] as i64 - BAR as i64).abs() <= 1, "spacing {}", w[1] - w[0]); }
}
