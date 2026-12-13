//! Loop station (RC-5 style), the last stage before the output: it records what comes out of the pedal chain, plays it
//! back in a loop and lets you overdub more layers on top. A built-in drum machine (the rhythm section) plays along.
//!
//! Footswitch cycle:  EMPTY --press--> RECORDING --press--> OVERDUBBING (or PLAYING, see `Link::rec_action`)
//!                    PLAYING --press--> OVERDUBBING --press--> PLAYING        STOPPED --press--> PLAYING
//! Other controls:    STOP (to the loop start), UNDO / REDO of the last layer, CLEAR, TRIM / UNTRIM, loop LEVEL.
//!
//! Design: every overdub is its own *layer* (a pure copy of the live signal); playback is the sum of the active layers.
//! Undo/redo is then just moving a counter, with no big copies in the audio callback. A per-layer block stamp marks which
//! parts of a layer hold valid data, so a layer never needs wiping. Starts, stops, undo, clear, trim and overdub in/out
//! are all ramped over ~2 ms, and the first loop's ends are faded, so none of them clicks.
//! Memory: MAX_LAYERS x MAX_SECONDS of mono f32, allocated zeroed (the OS commits pages only when they are first written).
//!
//! Rhythm: the drums are not recorded. When the rhythm is running they restart at bar 1 whenever a recording starts and at
//! every loop start. If the rhythm is running (and "quantize" is on) when a recording starts, the tempo is locked and the
//! loop closes on the next bar line after you press the footswitch, so its length is a whole number of bars.
//!
//! Trim: removes silence at the start and end of the loop without touching the audio (the loop just plays a window
//! `lo..hi` of what was recorded). Locked-to-bars loops are trimmed in whole bars so the drums stay in step.
use crate::params::{Params, P};
use crate::rhythm::{self, Rhythm};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Arc;

pub const MAX_LAYERS: usize = 8;        // the recorded loop + up to 7 overdubs
pub const MAX_SECONDS: f64 = 60.0;
const BLOCK: usize = 1024;
const FADE: usize = 96;                 // samples (2 ms at 48 kHz)
const STEP: f32 = 1.0 / FADE as f32;
const SCAN_CHUNK: usize = 16384;        // samples examined per audio block while looking for silence
const TRIM_FLOOR: f32 = 0.0015;         // about -56 dBFS
const TRIM_REL: f32 = 0.003;            // -50 dB below the loop's peak

/// Command bits sent from the UI.
pub mod cmd { pub const PEDAL: u32 = 1; pub const STOP: u32 = 2; pub const UNDO: u32 = 4; pub const REDO: u32 = 8; pub const CLEAR: u32 = 16; pub const TRIM: u32 = 32; }
/// Looper states as published in `Link::state`.
pub mod state { pub const EMPTY: u32 = 0; pub const RECORDING: u32 = 1; pub const PLAYING: u32 = 2; pub const OVERDUBBING: u32 = 3; pub const STOPPED: u32 = 4; }
/// `Link::trim_info`.
pub mod trim { pub const NONE: u32 = 0; pub const NOTHING: u32 = 1; pub const DONE: u32 = 2; pub const SCANNING: u32 = 3; }
use state::*;

/// Lock-free link between the UI (commands, status display) and the audio thread.
pub struct Link {
    cmd: AtomicU32,
    pub state: AtomicU32,
    /// Position inside the (possibly trimmed) loop, and its length, in samples.
    pub pos: AtomicU32,
    pub len: AtomicU32,
    pub layers: AtomicU32,
    pub redo: AtomicU32,
    pub fs: AtomicU32,
    /// What the footswitch does at the end of the first recording: 0 = go straight to overdub, 1 = play.
    pub rec_action: AtomicU32,
    /// 1 while a bar-quantized recording is waiting for the bar line to close.
    pub closing: AtomicU32,
    /// 1 when the loop is trimmed (the button then reads UNTRIM).
    pub trimmed: AtomicU32,
    pub trim_info: AtomicU32,
    /// Samples removed at the start / end of the original loop by the last trim.
    pub trim_head: AtomicU32,
    pub trim_tail: AtomicU32,
    /// Rhythm: bit 0 running, bit 1 waiting for the loop start, bits 8..16 current beat, bits 16..24 beats per bar.
    pub rh: AtomicU32,
    /// Tempo the rhythm is actually using, in BPM x 100, and whether it is locked by the loop.
    pub bpm_x100: AtomicU32,
    pub locked: AtomicU32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Status {
    pub state: u32, pub pos: u32, pub len: u32, pub layers: u32, pub redo: u32, pub fs: u32,
    pub closing: u32, pub trimmed: u32, pub trim_info: u32, pub trim_head: u32, pub trim_tail: u32,
    pub rh: u32, pub bpm_x100: u32, pub locked: u32,
}
impl Status {
    pub fn seconds(&self, samples: u32) -> f64 { samples as f64 / self.fs.max(1) as f64 }
    pub fn name(&self) -> &'static str {
        match self.state { RECORDING => "RECORDING", PLAYING => "PLAYING", OVERDUBBING => "OVERDUBBING", STOPPED => "STOPPED", _ => "EMPTY" }
    }
    pub fn rhythm_running(&self) -> bool { self.rh & 1 != 0 }
    pub fn rhythm_armed(&self) -> bool { self.rh & 2 != 0 }
    pub fn rhythm_beat(&self) -> usize { (self.rh >> 8 & 0xff) as usize }
    pub fn rhythm_beats(&self) -> usize { (self.rh >> 16 & 0xff) as usize }
    pub fn bpm(&self) -> f64 { self.bpm_x100 as f64 / 100.0 }
}

impl Link {
    pub fn new() -> Self {
        let z = || AtomicU32::new(0);
        Link { cmd: z(), state: AtomicU32::new(EMPTY), pos: z(), len: z(), layers: z(), redo: z(), fs: AtomicU32::new(48000), rec_action: z(),
               closing: z(), trimmed: z(), trim_info: z(), trim_head: z(), trim_tail: z(), rh: z(), bpm_x100: AtomicU32::new(12000), locked: z() }
    }
    /// Queue a command (`cmd::*`); several can be pending, they run in the order PEDAL, STOP, UNDO, REDO, CLEAR, TRIM.
    pub fn send(&self, c: u32) { self.cmd.fetch_or(c, Relaxed); }
    pub fn status(&self) -> Status {
        Status { state: self.state.load(Relaxed), pos: self.pos.load(Relaxed), len: self.len.load(Relaxed),
                 layers: self.layers.load(Relaxed), redo: self.redo.load(Relaxed), fs: self.fs.load(Relaxed),
                 closing: self.closing.load(Relaxed), trimmed: self.trimmed.load(Relaxed), trim_info: self.trim_info.load(Relaxed),
                 trim_head: self.trim_head.load(Relaxed), trim_tail: self.trim_tail.load(Relaxed),
                 rh: self.rh.load(Relaxed), bpm_x100: self.bpm_x100.load(Relaxed), locked: self.locked.load(Relaxed) }
    }
}
impl Default for Link { fn default() -> Self { Self::new() } }

#[derive(Clone, Copy, PartialEq)]
enum Pending { None, Stop, Clear, Undo, Redo, Trim }
#[derive(Clone, Copy, PartialEq)]
enum Next { Overdub, Play, Stop }

/// Incremental search for the first and last sound in the loop (a slice per audio block, never the whole loop at once).
struct Scan { phase: u8, i: usize, peak: f32, thr: f32, first: usize }

pub struct Looper {
    params: Arc<Params>,
    fs: f64,
    cap: usize,
    layers: Vec<Vec<f32>>,
    stamp: Vec<Vec<u32>>,        // per layer, per BLOCK: generation that last initialised the block
    gen: [u32; MAX_LAYERS],
    active: usize,               // layers 0..active play; active..active+redo can be restored
    redo: usize,
    len: usize,                  // length of what was recorded
    lo: usize,                   // the loop plays lo..hi (trim narrows this window)
    hi: usize,
    pos: usize,
    state: u32,
    pending: Pending,
    play_g: f32,                 // playback gain ramp
    od_gain: f32,                // overdub write gain ramp
    level: f64,
    // rhythm / quantize
    rh: Rhythm,
    rh_restart: bool,
    rh_gain: f64,
    cur_bpm: f64,
    locked_bpm: Option<f64>,     // Some while the loop (or its recording) is tied to a tempo
    quant_bar: f64,              // > 0: the loop is a whole number of bars of this many samples
    rec_until: Option<(usize, Next, f64)>,
    // trim
    scan: Option<Scan>,
    trim_to: Option<(usize, usize)>,
}

/// Transparent below 0.8, then a smooth knee that never exceeds 1.0.
#[inline]
pub fn soft_limit(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()) }
}
/// Eases a 0..1 ramp in and out (zero slope at both ends), so a fade has no corner where it meets full level.
#[inline] fn smooth(g: f32) -> f32 { g * g * (3.0 - 2.0 * g) }

#[inline]
fn approach(v: f32, target: f32) -> f32 {
    if v < target { (v + STEP).min(target) } else { (v - STEP).max(target) }
}

impl Looper {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let cap = (sample_rate * MAX_SECONDS) as usize;
        let mut l = Looper {
            params, fs: sample_rate, cap,
            layers: (0..MAX_LAYERS).map(|_| vec![0.0f32; cap]).collect(),
            stamp: (0..MAX_LAYERS).map(|_| vec![0u32; cap / BLOCK + 2]).collect(),
            gen: [0; MAX_LAYERS], active: 0, redo: 0, len: 0, lo: 0, hi: 0, pos: 0, state: EMPTY, pending: Pending::None,
            play_g: 0.0, od_gain: 0.0, level: 0.0,
            rh: Rhythm::new(sample_rate), rh_restart: false, rh_gain: 0.0, cur_bpm: 120.0, locked_bpm: None, quant_bar: 0.0, rec_until: None,
            scan: None, trim_to: None,
        };
        l.params.looper.fs.store(sample_rate as u32, Relaxed);
        l.level = l.target_level();
        l.rh_gain = l.target_rh_gain();
        l.publish();
        l
    }

    /// Test/inspection access to the drum machine.
    pub fn rhythm(&mut self) -> &mut Rhythm { &mut self.rh }

    fn target_level(&self) -> f64 { let v = (self.params.get(P::LpLevel) * 1.25).clamp(0.0, 1.25); v * v }
    fn target_rh_gain(&self) -> f64 { let v = 2.0 * self.params.get(P::RhLevel).clamp(0.0, 1.0); 0.35 * v * v }

    pub fn snap_parameters(&mut self) { self.level = self.target_level(); self.rh_gain = self.target_rh_gain(); }

    fn publish(&self) {
        let l = &self.params.looper;
        l.state.store(self.state, Relaxed);
        l.pos.store(self.pos.saturating_sub(self.lo) as u32, Relaxed);
        l.len.store((self.hi - self.lo) as u32, Relaxed);
        l.layers.store(self.active as u32, Relaxed);
        l.redo.store(self.redo as u32, Relaxed);
        l.closing.store(self.rec_until.is_some() as u32, Relaxed);
        l.trimmed.store((self.len > 0 && (self.lo > 0 || self.hi < self.len)) as u32, Relaxed);
        let (beat, beats) = self.rh.position();
        l.rh.store(self.rh.running as u32 | (self.rh.armed as u32) << 1 | (beat as u32) << 8 | (beats as u32) << 16, Relaxed);
        l.bpm_x100.store((self.cur_bpm * 100.0).round() as u32, Relaxed);
        l.locked.store(self.locked_bpm.is_some() as u32, Relaxed);
    }

    fn clear_all(&mut self) {
        self.state = EMPTY; self.active = 0; self.redo = 0; self.len = 0; self.lo = 0; self.hi = 0; self.pos = 0;
        self.play_g = 0.0; self.od_gain = 0.0; self.pending = Pending::None;
        self.rec_until = None; self.quant_bar = 0.0; self.locked_bpm = None; self.scan = None; self.trim_to = None;
        self.params.looper.trim_info.store(trim::NONE, Relaxed);
    }

    fn start_overdub(&mut self) {
        if self.active >= MAX_LAYERS { return }
        self.gen[self.active] = self.gen[self.active].wrapping_add(1);
        self.active += 1;
        self.redo = 0;
        self.state = OVERDUBBING;
    }

    fn loop_running(&self) -> bool { self.len > 0 && (self.state == PLAYING || self.state == OVERDUBBING) }

    /// Close the first recording. `quant` is the bar length in samples if it ends on a bar line, else 0.
    fn finish_recording(&mut self, next: Next, quant: f64) {
        let n = self.pos;
        self.rec_until = None;
        if n < 2 * FADE { self.clear_all(); return }          // a blip, not a loop
        self.len = n; self.lo = 0; self.hi = n;
        self.quant_bar = quant;
        if quant == 0.0 { self.locked_bpm = None; }
        for i in 0..FADE { self.layers[0][n - 1 - i] *= smooth(i as f32 * STEP); }   // fade the loop's tail
        self.pos = 0;
        self.play_g = 1.0;
        self.rh_restart = true;                               // the groove starts again with the loop
        match next {
            Next::Stop => { self.state = STOPPED; self.play_g = 0.0 }
            Next::Play => self.state = PLAYING,
            Next::Overdub => { self.state = PLAYING; self.start_overdub(); }
        }
    }

    /// While recording with the rhythm tied in: where (in samples) the loop would end if closed on the next bar line.
    fn bar_target(&self) -> Option<(usize, f64)> {
        self.locked_bpm?;
        let bar = self.rh.bar_samples();
        let bars = ((self.pos as f64 - 0.5) / bar).ceil().max(1.0);
        let target = (bars * bar).round() as usize;
        (target <= self.cap).then_some((target, bar))
    }

    fn close_recording(&mut self, next: Next) {
        match (self.rec_until, self.bar_target()) {
            (Some(_), _) => self.finish_recording(next, 0.0),                        // pressed again while waiting: close right now
            (None, Some((target, bar))) if self.pos < target => self.rec_until = Some((target, next, bar)),
            (None, Some((_, bar))) => self.finish_recording(next, bar),
            (None, None) => self.finish_recording(next, 0.0),
        }
    }

    fn handle_commands(&mut self) {
        let c = self.params.looper.cmd.swap(0, Relaxed);
        if c == 0 { return }
        let idle = self.pending == Pending::None;
        if c & cmd::PEDAL != 0 && idle {
            match self.state {
                EMPTY => {
                    self.gen[0] = self.gen[0].wrapping_add(1);
                    self.active = 1; self.redo = 0; self.len = 0; self.lo = 0; self.hi = 0; self.pos = 0;
                    self.play_g = 0.0; self.od_gain = 0.0; self.quant_bar = 0.0; self.rec_until = None;
                    self.state = RECORDING;
                    let tied = self.rh.running && !self.rh.armed && self.params.get(P::RhQuant) >= 0.5;
                    self.locked_bpm = tied.then_some(self.cur_bpm);
                    if self.rh.running { self.rh_restart = true; }    // bar 1 = the start of the recording
                }
                RECORDING => {
                    let next = if self.params.looper.rec_action.load(Relaxed) == 1 { Next::Play } else { Next::Overdub };
                    self.close_recording(next);
                }
                PLAYING => self.start_overdub(),
                OVERDUBBING => self.state = PLAYING,           // od_gain ramps down on its own
                _ => { self.state = PLAYING; self.pos = self.lo; if self.rh.running { self.rh_restart = true; } }  // STOPPED: play from the start
            }
        }
        let idle = self.pending == Pending::None;
        if c & cmd::STOP != 0 {
            match self.state {
                RECORDING => match self.rec_until {
                    Some((t, _, bar)) => self.rec_until = Some((t, Next::Stop, bar)),
                    None => self.close_recording(Next::Stop),
                },
                PLAYING | OVERDUBBING if idle => self.pending = Pending::Stop,
                _ => {}
            }
        }
        let idle = self.pending == Pending::None;
        if c & cmd::UNDO != 0 && idle && self.state != RECORDING && self.state != EMPTY && self.active > 0 { self.pending = Pending::Undo; }
        let idle = self.pending == Pending::None;
        if c & cmd::REDO != 0 && idle && self.state != RECORDING && self.redo > 0 { self.pending = Pending::Redo; }
        if c & cmd::CLEAR != 0 {
            if self.state == RECORDING { self.clear_all(); }
            else if self.state != EMPTY || self.redo > 0 { self.pending = Pending::Clear; }
        }
        let idle = self.pending == Pending::None;
        if c & cmd::TRIM != 0 && idle && self.scan.is_none() && self.len > 0 && self.active > 0
            && (self.state == PLAYING || self.state == STOPPED) {
            if self.lo > 0 || self.hi < self.len {                     // already trimmed: bring the original back
                self.trim_to = Some((0, self.len));
                self.pending = Pending::Trim;
                self.params.looper.trim_info.store(trim::NONE, Relaxed);
            } else {
                self.scan = Some(Scan { phase: 0, i: self.lo, peak: 0.0, thr: 0.0, first: 0 });
                self.params.looper.trim_info.store(trim::SCANNING, Relaxed);
            }
        }
    }

    fn apply_pending(&mut self) {
        match self.pending {
            Pending::Stop => { self.state = STOPPED; self.pos = self.lo; }
            Pending::Clear => self.clear_all(),
            Pending::Undo => {
                if self.active > 0 {
                    self.active -= 1; self.redo += 1;
                    if self.active == 0 { self.state = EMPTY; self.pos = self.lo; }
                    else if self.state == OVERDUBBING { self.state = PLAYING; }
                }
            }
            Pending::Redo => {
                if self.redo > 0 {
                    self.active += 1; self.redo -= 1;
                    if self.state == EMPTY { self.state = STOPPED; self.pos = self.lo; }
                }
            }
            Pending::Trim => {
                if let Some((a, b)) = self.trim_to.take() { self.lo = a; self.hi = b; self.pos = a; self.rh_restart = self.rh.running; }
            }
            Pending::None => {}
        }
        self.pending = Pending::None;
    }

    /// Sum of all active layers at buffer index `i` (what the loop contains there).
    fn sum_at(&self, i: usize) -> f32 {
        let b = i / BLOCK;
        (0..self.active).map(|l| if self.stamp[l][b] == self.gen[l] { self.layers[l][i] } else { 0.0 }).sum()
    }

    fn finish_scan(&mut self, found: Option<(usize, usize)>) {
        let info = &self.params.looper;
        let Some((first, last)) = found else { info.trim_info.store(trim::NOTHING, Relaxed); return };
        let (mut lo, mut hi);
        if self.quant_bar > 0.0 {
            // locked to bars: only whole silent bars go, so the drums stay in step
            let bar = self.quant_bar;
            // (a tiny tolerance: the bar length is a float, 3.0000000000000004 bars must not become 4)
            lo = (((first as f64 / bar) + 1e-6).floor() * bar).round() as usize;
            hi = ((((last as f64 + 1.0) / bar) - 1e-6).ceil() * bar).round() as usize;
        } else {
            lo = first.saturating_sub((0.005 * self.fs) as usize);
            hi = last + 1 + (0.020 * self.fs) as usize;
        }
        lo = lo.max(self.lo);
        hi = hi.min(self.hi);
        if hi < lo + 4 * FADE || (lo == self.lo && hi == self.hi) { info.trim_info.store(trim::NOTHING, Relaxed); return }
        info.trim_head.store(lo as u32, Relaxed);
        info.trim_tail.store((self.len - hi) as u32, Relaxed);
        info.trim_info.store(trim::DONE, Relaxed);
        self.trim_to = Some((lo, hi));
        self.pending = Pending::Trim;
    }

    /// Advance the silence search by one slice. Dropped if anything else is going on.
    fn scan_step(&mut self) {
        let Some(mut sc) = self.scan.take() else { return };
        if !(self.state == PLAYING || self.state == STOPPED) || self.pending != Pending::None {
            self.params.looper.trim_info.store(trim::NONE, Relaxed);
            return;
        }
        let mut budget = SCAN_CHUNK;
        while budget > 0 {
            match sc.phase {
                0 => {
                    if sc.i >= self.hi {
                        if sc.peak < TRIM_FLOOR { self.finish_scan(None); return }       // the whole loop is silent
                        sc.thr = (sc.peak * TRIM_REL).max(TRIM_FLOOR);
                        sc.phase = 1; sc.i = self.lo;
                        continue;
                    }
                    sc.peak = sc.peak.max(self.sum_at(sc.i).abs());
                }
                1 => {
                    if sc.i >= self.hi { self.finish_scan(None); return }
                    if self.sum_at(sc.i).abs() > sc.thr { sc.first = sc.i; sc.phase = 2; sc.i = self.hi; continue; }
                }
                _ => {
                    // backwards from the end; `sc.i` is exclusive
                    if sc.i <= sc.first + 1 { self.finish_scan(Some((sc.first, sc.first))); return }
                    let j = sc.i - 1;
                    if self.sum_at(j).abs() > sc.thr { self.finish_scan(Some((sc.first, j))); return }
                    sc.i = j; budget -= 1;
                    continue;
                }
            }
            sc.i += 1;
            budget -= 1;
        }
        self.scan = Some(sc);
    }

    #[inline]
    fn tick(&mut self, x: f32, lvl: f32) -> f32 {
        if self.state == RECORDING {
            let v = if self.pos < FADE { x * smooth(self.pos as f32 * STEP) } else { x };
            if self.pos % BLOCK == 0 { self.stamp[0][self.pos / BLOCK] = self.gen[0]; }
            self.layers[0][self.pos] = v;
            self.pos += 1;
            if let Some((t, next, bar)) = self.rec_until {
                if self.pos >= t { self.finish_recording(next, bar); }
            }
            if self.state == RECORDING && self.pos >= self.cap { self.finish_recording(Next::Play, 0.0); }
            return x;
        }
        let idle = self.pending == Pending::None;
        let play_target = if idle && (self.state == PLAYING || self.state == OVERDUBBING) { 1.0 } else { 0.0 };
        let od_target = if idle && self.state == OVERDUBBING { 1.0 } else { 0.0 };
        self.play_g = approach(self.play_g, play_target);
        self.od_gain = approach(self.od_gain, od_target);
        if !idle && self.play_g == 0.0 && self.od_gain == 0.0 { self.apply_pending(); }
        // The loop position keeps advancing whenever the loop is running, even while its gain is ramped to zero
        // (undo/redo/stop ramps), so the loop never slips against the timeline.
        if self.len == 0 || self.active == 0 || !(self.state == PLAYING || self.state == OVERDUBBING) { return x; }

        let b = self.pos / BLOCK;
        let mut sum = 0.0f32;
        for l in 0..self.active {
            if self.stamp[l][b] == self.gen[l] { sum += self.layers[l][self.pos]; }   // read before the write below
        }
        if self.od_gain > 0.0 {
            let top = self.active - 1;
            if self.stamp[top][b] != self.gen[top] {
                let (s, e) = (b * BLOCK, ((b + 1) * BLOCK).min(self.cap));
                self.layers[top][s..e].fill(0.0);
                self.stamp[top][b] = self.gen[top];
            }
            self.layers[top][self.pos] += x * smooth(self.od_gain);
        }
        // a trimmed loop has fresh seams: ease them so the cut points don't click
        if self.lo > 0 || self.hi < self.len {
            let d = (self.pos - self.lo).min(self.hi - 1 - self.pos);
            if d < FADE { sum *= smooth(d as f32 * STEP); }
        }
        self.pos += 1;
        if self.pos >= self.hi { self.pos = self.lo; self.rh_restart = true; }
        soft_limit(x + smooth(self.play_g) * lvl * sum)
    }

    /// Rhythm start/stop, tempo (locked while a bar-quantized loop exists) and pattern.
    fn update_rhythm(&mut self) {
        let want = self.params.get(P::RhBypass) < 0.5;
        if want && !self.rh.running {
            if self.loop_running() { self.rh.arm() } else { self.rh.start() }
        } else if !want && self.rh.running {
            self.rh.stop();
        }
        if self.rh.armed && !self.loop_running() { self.rh.start(); }
        self.cur_bpm = self.locked_bpm.unwrap_or_else(|| rhythm::bpm_of(self.params.get(P::RhTempo)));
        self.rh.set_tempo_pattern(self.cur_bpm, rhythm::pattern_index(self.params.get(P::RhPattern)));
    }

    /// Real-time safe; processes `buf` in place.
    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        self.update_rhythm();
        self.handle_commands();
        self.scan_step();
        self.level += (self.target_level() - self.level) * 0.25;
        self.rh_gain += (self.target_rh_gain() - self.rh_gain) * 0.25;
        let lvl = self.level as f32;
        let rg = self.rh_gain as f32;
        for s in buf.iter_mut() {
            if self.rh_restart { self.rh_restart = false; if self.rh.running { self.rh.restart(); } }
            let mut o = self.tick(*s, lvl);
            let d = self.rh.tick();
            if d != 0.0 { o = soft_limit(o + d * rg); }
            *s = o;
        }
        self.publish();
    }
}
