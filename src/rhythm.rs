//! Rhythm section of the RC-5: a small synthesised drum machine (kick, snare, hats, ride, rim, tom, crash) that plays
//! step patterns at a given tempo. Everything is synthesised per sample (no samples, no allocation while playing).
//!
//! The sequencer only knows "restart at bar 1" and "tick"; the looper uses `restart()` to lock the groove to the loop
//! (at the start of a recording and at every loop wrap). The drums are mixed in after the loop, they are not recorded.
use std::f64::consts::PI;

pub const LANES: usize = 8;
pub const KICK: usize = 0;
pub const SNARE: usize = 1;
pub const HAT: usize = 2;
pub const OPEN: usize = 3;
pub const RIDE: usize = 4;
pub const RIM: usize = 5;
pub const TOM: usize = 6;
pub const CRASH: usize = 7;
pub const LANE_NAMES: [&str; LANES] = ["kick", "snare", "hat", "open hat", "ride", "rim", "tom", "crash"];

pub const BPM_MIN: f64 = 40.0;
pub const BPM_MAX: f64 = 300.0;
pub fn bpm_of(v: f64) -> f64 { BPM_MIN * (BPM_MAX / BPM_MIN).powf(v.clamp(0.0, 1.0)) }
pub fn tempo_of(bpm: f64) -> f64 { ((bpm / BPM_MIN).ln() / (BPM_MAX / BPM_MIN).ln()).clamp(0.0, 1.0) }

/// One bar of a groove. Each lane string has `beats * spb` characters: `.` rest, `o` ghost, `x` normal, `X` accent.
pub struct Pattern {
    pub name: &'static str,
    pub group: &'static str,
    pub beats: usize,
    pub spb: usize,                       // steps per beat (4 = sixteenth notes, 3 = triplets, 2 = eighths)
    pub lanes: [&'static str; LANES],     // order: kick, snare, hat, open hat, ride, rim, tom, crash
}
impl Pattern {
    pub fn steps(&self) -> usize { self.beats * self.spb }
    pub fn velocity(&self, lane: usize, step: usize) -> f32 {
        match self.lanes[lane].as_bytes().get(step) { Some(b'X') => 1.0, Some(b'x') => 0.78, Some(b'o') => 0.38, _ => 0.0 }
    }
}

const R: &str = "................";
pub const PATTERNS: [Pattern; 18] = [
    Pattern { name: "Metronome", group: "Click", beats: 4, spb: 1, lanes: ["....", "....", "....", "....", "....", "Xxxx", "....", "...."] },
    Pattern { name: "Rock Basic", group: "Rock", beats: 4, spb: 4, lanes: ["X.......X.x.....", "....X.......X...", "x.x.x.x.x.x.x.x.", R, R, R, R, R] },
    Pattern { name: "Rock Driving", group: "Rock", beats: 4, spb: 4, lanes: ["X.....x.X.x...x.", "....X.......X...", "XxxxXxxxXxxxXxxx", R, R, R, R, "X..............."] },
    Pattern { name: "Hard Rock", group: "Rock", beats: 4, spb: 4, lanes: ["X.....x.X.x...x.", "....X.......X..o", "x.x.x.x.x.x.x.x.", "..............x.", R, R, R, "X..............."] },
    Pattern { name: "Punk", group: "Rock", beats: 4, spb: 4, lanes: ["X.x.X.x.X.x.X.x.", "....X.......X...", "XxXxXxXxXxXxXxXx", R, R, R, R, R] },
    Pattern { name: "Pop", group: "Rock", beats: 4, spb: 4, lanes: ["X.......x.x.....", "....X.......X...", "x.x.x.x.x.x.x.x.", R, R, "..............o.", R, R] },
    Pattern { name: "Metal Double-Kick", group: "Metal", beats: 4, spb: 4, lanes: ["XxXxXxXxXxXxXxXx", "....X.......X...", R, R, R, R, R, "X..............."] },
    Pattern { name: "Thrash Gallop", group: "Metal", beats: 4, spb: 4, lanes: ["X.xxX.xxX.xxX.xx", "....X.......X...", R, "x.x.x.x.x.x.x.x.", R, R, R, "X..............."] },
    Pattern { name: "Half-Time", group: "Metal", beats: 4, spb: 4, lanes: ["X.......x.......", "........X.......", "x.x.x.x.x.x.x.x.", R, R, R, R, "X..............."] },
    Pattern { name: "Funk", group: "Groove", beats: 4, spb: 4, lanes: ["X..x..x...x...x.", "....X..o.o..X..o", "x.xxx.xxx.xxx.xx", R, R, R, R, R] },
    Pattern { name: "Disco", group: "Groove", beats: 4, spb: 4, lanes: ["X...X...X...X...", "....X.......X...", "x.x.x.x.x.x.x.x.", "..x...x...x...x.", R, R, R, R] },
    Pattern { name: "Hip-Hop", group: "Groove", beats: 4, spb: 4, lanes: ["X.....x...x.....", "....X.......X...", "x.x.x.x.x.x.x.x.", R, R, R, R, R] },
    Pattern { name: "Reggae One-Drop", group: "Groove", beats: 4, spb: 4, lanes: ["........X.......", R, "x.x.x.x.x.x.x.x.", R, R, "........X.......", R, R] },
    Pattern { name: "Bossa Nova", group: "Groove", beats: 4, spb: 4, lanes: ["X.....x.X.....x.", R, "x.x.x.x.x.x.x.x.", R, R, "X..x..x...x..x..", R, R] },
    Pattern { name: "Blues Shuffle", group: "Blues & jazz", beats: 4, spb: 3, lanes: ["X.....X.....", "...X.....X..", "x.xx.xx.xx.x", "............", "............", "............", "............", "............"] },
    Pattern { name: "Jazz Swing", group: "Blues & jazz", beats: 4, spb: 3, lanes: ["o.....o.....", "............", "...x.....x..", "............", "x..x.xx..x.x", "............", "............", "............"] },
    Pattern { name: "Ballad 6/8", group: "Blues & jazz", beats: 2, spb: 3, lanes: ["X.....", "...X..", "xxxxxx", "......", "......", "......", "......", "......"] },
    Pattern { name: "Waltz 3/4", group: "Blues & jazz", beats: 3, spb: 2, lanes: ["X.....", "..x.x.", "x.x.x.", "......", "......", "......", "......", "......"] },
];
pub fn pattern_index(v: f64) -> usize { ((v.clamp(0.0, 1.0) * (PATTERNS.len() - 1) as f64).round() as usize).min(PATTERNS.len() - 1) }
pub fn pattern_value(i: usize) -> f64 { i as f64 / (PATTERNS.len() - 1) as f64 }

#[derive(Clone, Copy, Default)]
struct Voice { on: bool, n: u32, vel: f32, phase: f64, lp: f64, lp2: f64 }

pub struct Rhythm {
    fs: f64,
    pattern: usize,
    sps: f64,                    // samples per step
    pub running: bool,
    /// Waiting for `restart()` (the looper starts the groove at the next loop start).
    pub armed: bool,
    step: usize,
    acc: f64,
    fire: bool,
    voices: [Voice; LANES],
    rng: u32,
    t: u64,
    trace: Option<Vec<(u64, usize, f32)>>,
    c_hp1: f64,
    c_hp2: f64,
    c_snare: f64,
}

#[inline] fn one_pole(fc: f64, fs: f64) -> f64 { 1.0 - (-2.0 * PI * fc.min(fs * 0.45) / fs).exp() }

impl Rhythm {
    pub fn new(fs: f64) -> Self {
        let mut r = Rhythm {
            fs, pattern: 1, sps: fs * 60.0 / 120.0 / 4.0, running: false, armed: false, step: 0, acc: 0.0, fire: false,
            voices: [Voice::default(); LANES], rng: 0x1234_5678, t: 0, trace: None,
            c_hp1: one_pole(7000.0, fs), c_hp2: one_pole(3500.0, fs), c_snare: one_pole(1500.0, fs),
        };
        r.set_tempo_pattern(120.0, 1);
        r
    }

    /// Set tempo and pattern (called once per audio block). Changing pattern keeps the position in the bar where possible.
    pub fn set_tempo_pattern(&mut self, bpm: f64, pattern: usize) {
        self.pattern = pattern.min(PATTERNS.len() - 1);
        let p = &PATTERNS[self.pattern];
        self.sps = self.fs * 60.0 / bpm.clamp(BPM_MIN, BPM_MAX) / p.spb as f64;
        if self.step >= p.steps() { self.step %= p.steps(); }
    }
    pub fn bar_samples(&self) -> f64 { self.sps * PATTERNS[self.pattern].steps() as f64 }
    pub fn pattern(&self) -> &'static Pattern { &PATTERNS[self.pattern] }
    /// (beat within the bar, beats per bar)
    pub fn position(&self) -> (usize, usize) { let p = self.pattern(); (self.step / p.spb, p.beats) }

    /// Begin (or begin again) at bar 1, beat 1: the first step sounds on the next sample.
    pub fn restart(&mut self) { self.running = true; self.armed = false; self.step = 0; self.acc = 0.0; self.fire = true; }
    /// Start from bar 1 now.
    pub fn start(&mut self) { self.restart(); }
    /// Switch on but wait for the looper's next `restart()`.
    pub fn arm(&mut self) { self.running = true; self.armed = true; }
    pub fn stop(&mut self) { self.running = false; self.armed = false; }

    pub fn set_trace(&mut self, on: bool) { self.trace = if on { Some(vec![]) } else { None }; }
    pub fn trace(&self) -> &[(u64, usize, f32)] { self.trace.as_deref().unwrap_or(&[]) }

    fn trigger_lane(&mut self, lane: usize, vel: f32) {
        if let Some(t) = &mut self.trace { t.push((self.t, lane, vel)); }
        if lane == HAT { self.voices[OPEN].on = false; }                 // a closed hat chokes the open one
        if lane == OPEN { self.voices[OPEN].on = false; }
        self.voices[lane] = Voice { on: true, n: 0, vel, phase: 0.0, lp: 0.0, lp2: 0.0 };
    }
    fn trigger_step(&mut self) {
        let p = &PATTERNS[self.pattern];
        for lane in 0..LANES {
            let v = p.velocity(lane, self.step);
            if v > 0.0 { self.trigger_lane(lane, v); }
        }
    }

    #[inline]
    fn noise(&mut self) -> f64 {
        self.rng ^= self.rng << 13; self.rng ^= self.rng >> 17; self.rng ^= self.rng << 5;
        self.rng as f64 / 2147483648.0 - 1.0
    }

    /// One sample of the drums (before the level knob); advances the sequencer.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        self.t += 1;
        if self.running && !self.armed {
            if self.fire { self.fire = false; self.acc = 0.0; self.trigger_step(); }
            else {
                self.acc += 1.0;
                if self.acc >= self.sps {
                    self.acc -= self.sps;
                    self.step = (self.step + 1) % PATTERNS[self.pattern].steps();
                    self.trigger_step();
                }
            }
        }
        let mut sum = 0.0;
        for lane in 0..LANES { if self.voices[lane].on { sum += self.render(lane); } }
        sum as f32
    }

    fn render(&mut self, lane: usize) -> f64 {
        let fs = self.fs;
        let mut v = self.voices[lane];
        let tt = v.n as f64 / fs;
        let vel = v.vel as f64;
        let nz = self.noise();
        let out = match lane {
            KICK => {
                let f = 48.0 + 100.0 * (-tt / 0.035).exp();
                v.phase += 2.0 * PI * f / fs;
                let body = v.phase.sin() * (-tt / 0.22).exp();
                let click = if tt < 0.003 { nz * (1.0 - tt / 0.003) * 0.25 } else { 0.0 };
                if tt > 2.0 { v.on = false; }
                (body * 0.95 + click) * vel
            }
            SNARE => {
                v.lp += self.c_snare * (nz - v.lp);
                let hp = nz - v.lp;
                v.phase += 2.0 * PI * 190.0 / fs;
                if tt > 1.1 { v.on = false; }
                (hp * (-tt / 0.11).exp() * 0.6 + v.phase.sin() * (-tt / 0.06).exp() * 0.45) * vel
            }
            HAT | OPEN => {
                v.lp += self.c_hp1 * (nz - v.lp);  let a = nz - v.lp;
                v.lp2 += self.c_hp1 * (a - v.lp2); let hp = a - v.lp2;
                let (decay, limit, gain) = if lane == HAT { (0.022, 0.25, 0.9) } else { (0.22, 2.1, 0.8) };
                if tt > limit { v.on = false; }
                hp * (-tt / decay).exp() * gain * vel
            }
            RIDE => {
                v.lp += self.c_hp2 * (nz - v.lp);
                let hp = nz - v.lp;
                v.phase += 2.0 * PI * 410.0 / fs;
                let metal: f64 = [1.0, 1.4, 1.85, 2.3, 3.1, 3.9].iter().map(|r| (v.phase * r).sin()).sum::<f64>() * 0.1;
                if tt > 6.5 { v.on = false; }
                (metal * (-tt / 0.7).exp() + hp * (-tt / 0.25).exp() * 0.25) * vel
            }
            RIM => {
                v.phase += 2.0 * PI * (1200.0 + 1200.0 * vel) / fs;
                if tt > 0.15 { v.on = false; }
                v.phase.sin() * (-tt / 0.012).exp() * 0.7 * vel
            }
            TOM => {
                let f = 95.0 + 90.0 * (-tt / 0.05).exp();
                v.phase += 2.0 * PI * f / fs;
                if tt > 2.4 { v.on = false; }
                v.phase.sin() * (-tt / 0.25).exp() * 0.8 * vel
            }
            _ => { // CRASH
                v.lp += self.c_hp2 * (nz - v.lp);
                let hp = nz - v.lp;
                if tt > 10.5 { v.on = false; }
                hp * (-tt / 1.1).exp() * 0.5 * vel
            }
        };
        v.n += 1;
        self.voices[lane] = v;
        out
    }

    /// Render one isolated hit of `lane` (for tests and auditioning).
    pub fn audition(fs: f64, lane: usize, vel: f32, samples: usize) -> Vec<f32> {
        let mut r = Rhythm::new(fs);
        r.trigger_lane(lane, vel);
        (0..samples).map(|_| r.tick()).collect()
    }
}
