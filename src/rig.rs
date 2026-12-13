//! The AMP and the CAB: the last two stages of the chain (after the reorderable pedals, before the RC-5 looper). Each one plays a neural model
//! (a Neural Amp Modeler ".nam" file, or for the cabinet a ".wav" impulse response) that you pick while the program runs, from a list or with a file dialog: no restart, no click.
//!
//! * `ModelSlot` is the mailbox between the thread that loads a file (never the audio thread) and the audio thread. It also keeps what the screen
//!   shows about the file. It lives in `Params`, so it survives stopping and starting the audio.
//! * `Stage` is the audio side: one slot's model, plus the INPUT / LEVEL gains. A new model is started on the live signal in the background
//!   until its memory is full (its receptive field), then crossfaded in over 10 ms; picking "(none)" fades back to the plain guitar.
//!   Nothing is allocated or freed on the audio thread: models arrive and leave inside boxes, through a `try_lock` that never waits.
//! * With AUTO LEVEL on, each model is brought to the same loudness using the `loudness` number stored in its file (target -18 dB), so that changing
//!   from one capture to another does not change the volume by 20 dB. Files without that number are left as they come.
//! * A stage that is switched off does not run its model at all (an amp costs 15-25 % of a core); switching it on starts the model on the live signal for
//!   its receptive field (~0.1 s) while still passing the plain guitar, then fades in.
//!
//! Models are made for 48 kHz and are ignored at another sample rate.
use crate::ir::Fir;
use crate::nam::{NamModel, Quality};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// What a slot plays: a Neural Amp Modeler model (`.nam`) or a cabinet impulse response (`.wav`, see ir.rs).
#[derive(Clone)]
pub enum Voice { Nam(NamModel), Ir(Fir) }

impl Voice {
    /// `.wav` = impulse response, anything else = Neural Amp Modeler file.
    pub fn load(path: &Path) -> Result<Voice, String> {
        if path.extension().map_or(false, |e| e.eq_ignore_ascii_case("wav")) { Fir::load(path).map(Voice::Ir) } else { NamModel::load(path, Quality::Full).map(Voice::Nam) }
    }
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 { match self { Voice::Nam(m) => m.tick(x), Voice::Ir(f) => f.tick(x) } }
    /// Samples of input needed before the output is complete.
    pub fn receptive_field(&self) -> usize { match self { Voice::Nam(m) => m.receptive_field, Voice::Ir(f) => f.taps } }
    /// The gain AUTO LEVEL applies (1 when it is off).
    pub fn norm(&self, auto: bool) -> f32 { match self { Voice::Nam(m) => norm_gain(m.loudness, auto), Voice::Ir(f) => if auto { f.norm } else { 1.0 } } }
}

/// What the file's `loudness` is brought to when AUTO LEVEL is on (dB).
pub const TARGET_LOUDNESS: f64 = -18.0;
const XFADE_STEP: f32 = 1.0 / 480.0;           // 10 ms at 48 kHz
const WARM_EXTRA: usize = 256;

/// AMP INPUT knob: -18..+18 dB, 5 = 0 dB.
pub fn input_db(knob: f64) -> f64 { (knob - 0.5) * 36.0 }
/// LEVEL knob of the AMP and the CAB: quadratic, 5 = 0 dB, 10 = +12 dB, 0 = off.
pub fn level_gain(knob: f64) -> f64 { let l = 2.0 * knob.clamp(0.0, 1.0); l * l }
pub fn level_db(knob: f64) -> f64 { 20.0 * level_gain(knob).max(1e-4).log10() }
/// Gain that takes a model of loudness `loud` to TARGET_LOUDNESS (1 when unknown or when AUTO LEVEL is off).
pub fn norm_gain(loud: Option<f64>, on: bool) -> f32 {
    match loud { Some(l) if on && l.is_finite() => 10f64.powf((TARGET_LOUDNESS - l).clamp(-40.0, 40.0) / 20.0) as f32, _ => 1.0 }
}

#[derive(Clone, Debug, Default)]
pub struct LoadedInfo {
    pub path: PathBuf, pub name: String, pub loudness: Option<f64>, pub sample_rate: f64, pub kind: String, pub macs: usize, pub receptive_field: usize,
}

/// What the screen shows about a slot.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub loaded: Option<LoadedInfo>,
    pub loading: Option<PathBuf>,
    /// The last file that could not be loaded (the previous model, if any, keeps playing).
    pub error: Option<String>,
}

#[derive(Default)]
struct Mail { serial: u64, incoming: Option<Box<Voice>>, garbage: Option<Box<Voice>>, proto: Option<Box<Voice>> }

#[derive(Default)]
pub struct ModelSlot { mail: Mutex<Mail>, info: Mutex<Info> }

impl ModelSlot {
    pub fn new() -> ModelSlot { ModelSlot::default() }

    /// Read and build the file on the calling thread (call it from a worker, not from the audio thread), then hand it to the audio side.
    /// On failure the previous model keeps playing and the message is kept in `info().error`.
    pub fn load_blocking(&self, path: &Path) -> Result<(), String> {
        self.info.lock().unwrap().loading = Some(path.to_path_buf());
        let r = Voice::load(path);
        let mut info = self.info.lock().unwrap();
        info.loading = None;
        match r {
            Ok(model) => {
                let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let li = match &model {
                    Voice::Nam(m) => LoadedInfo {
                        path: path.to_path_buf(), name: if m.name.is_empty() { stem } else { m.name.clone() },
                        loudness: m.loudness, sample_rate: m.sample_rate, kind: m.describe(), macs: m.macs_per_sample(), receptive_field: m.receptive_field,
                    },
                    Voice::Ir(f) => LoadedInfo { path: path.to_path_buf(), name: stem, loudness: None, sample_rate: 48000.0, kind: f.describe(), macs: f.taps, receptive_field: f.taps },
                };
                let (proto, incoming) = (Box::new(model.clone()), Box::new(model));     // built before the lock is taken: the audio thread only ever try_locks it
                {
                    let mut m = self.mail.lock().unwrap();
                    m.proto = Some(proto);
                    m.incoming = Some(incoming);
                    m.serial += 1;
                }
                info.loaded = Some(li); info.error = None;
                Ok(())
            }
            Err(e) => { info.error = Some(e.clone()); Err(e) }
        }
    }

    /// Same, on a new thread (a big model takes a moment to parse).
    pub fn load_async(self: &Arc<Self>, path: PathBuf) {
        self.info.lock().unwrap().loading = Some(path.clone());
        let slot = self.clone();
        std::thread::spawn(move || { let _ = slot.load_blocking(&path); });
    }

    /// Take the model out: the stage fades back to the plain guitar.
    pub fn unload(&self) {
        {
            let mut m = self.mail.lock().unwrap();
            m.proto = None; m.incoming = None; m.serial += 1;
        }
        let mut i = self.info.lock().unwrap();
        i.loaded = None; i.error = None; i.loading = None;
    }

    pub fn info(&self) -> Info { self.info.lock().unwrap().clone() }

    /// UI thread: free the models the audio thread has retired (so that it never has to).
    pub fn collect_garbage(&self) { if let Ok(mut m) = self.mail.try_lock() { m.garbage = None; } }
}

#[inline]
fn soft_limit(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 { x } else { x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh()) }
}

/// The settings of a stage for one block.
#[derive(Clone, Copy)]
pub struct StageParams { pub on: bool, pub input_gain: f32, pub level: f32, pub auto_level: bool }

/// The audio side of a slot.
pub struct Stage {
    slot: Arc<ModelSlot>,
    usable: bool,
    cur: Option<Box<Voice>>, ng_cur: f32,
    next: Option<Box<Voice>>, ng_next: f32, switching: bool, warm: usize, xfade: f32,
    retired: Option<Box<Voice>>,
    seen: u64,
    idle: bool, idle_warm: usize,
    mix: f32, g_in: f32, g_lv: f32,
}

impl Stage {
    pub fn new(slot: Arc<ModelSlot>, sample_rate: f64, on: bool) -> Stage {
        let usable = (sample_rate - 48000.0).abs() < 1.0;
        let (cur, seen) = { let m = slot.mail.lock().unwrap(); (m.proto.as_ref().filter(|_| usable).map(|p| Box::new((**p).clone())), m.serial) };
        let ng = cur.as_ref().map_or(1.0, |m| m.norm(true));
        Stage { slot, usable, cur, ng_cur: ng, next: None, ng_next: 1.0, switching: false, warm: 0, xfade: 0.0, retired: None, seen,
                idle: !on, idle_warm: 0, mix: if on { 1.0 } else { 0.0 }, g_in: 1.0, g_lv: 1.0 }
    }

    /// Is a model playing (or about to)?
    pub fn has_model(&self) -> bool { self.cur.is_some() || self.next.is_some() }

    /// Back to the rest state for `on` (used when the whole board is snapped to its parameters).
    pub fn snap(&mut self, on: bool) {
        self.idle = !on; self.idle_warm = 0; self.mix = if on { 1.0 } else { 0.0 };
        self.finish_switch();
    }

    fn finish_switch(&mut self) {
        if self.switching {
            if self.retired.is_none() { self.retired = self.cur.take(); }
            self.cur = self.next.take(); self.ng_cur = self.ng_next;
            self.switching = false; self.xfade = 0.0; self.warm = 0;
        }
    }

    /// Once per block: hand back a retired model, take a new one if one was posted. Never blocks (`try_lock`).
    fn poll(&mut self) {
        let Ok(mut m) = self.slot.mail.try_lock() else { return };
        if self.retired.is_some() && m.garbage.is_none() { m.garbage = self.retired.take(); }
        if m.serial != self.seen && self.retired.is_none() && !self.switching {
            self.seen = m.serial;
            let incoming = if self.usable { m.incoming.take() } else { None };
            if self.idle || (self.cur.is_none() && incoming.is_none()) {
                self.retired = self.cur.take();
                self.ng_cur = incoming.as_ref().map_or(1.0, |n| n.norm(true));
                self.cur = incoming;
            } else {
                self.ng_next = incoming.as_ref().map_or(1.0, |n| n.norm(true));
                self.next = incoming; self.switching = true; self.warm = 0; self.xfade = 0.0;
            }
        }
    }

    /// Real-time safe. Processes `buf` in place.
    pub fn process(&mut self, buf: &mut [f32], p: StageParams) {
        self.poll();
        if !self.usable { return; }
        if !p.on && self.mix < 1e-4 {                // switched off: the model sleeps
            self.mix = 0.0; self.idle = true; self.finish_switch();
            return;
        }
        if self.idle {
            self.idle = false;
            self.idle_warm = self.cur.as_ref().map_or(0, |m| m.receptive_field() + WARM_EXTRA);
        }
        if self.cur.is_none() && !self.switching { self.mix = if p.on { 1.0 } else { 0.0 }; return; }
        let target = if p.on && self.idle_warm == 0 { 1.0 } else { 0.0 };
        let (ngc_t, ngn_t) = (self.cur.as_ref().map_or(1.0, |m| m.norm(p.auto_level)), self.next.as_ref().map_or(1.0, |m| m.norm(p.auto_level)));
        let need = self.next.as_ref().map_or(0, |n| n.receptive_field() + WARM_EXTRA);
        for s in buf.iter_mut() {
            let x = *s;
            self.mix += (target - self.mix) * 0.002;
            self.g_in += (p.input_gain - self.g_in) * 0.002;
            self.g_lv += (p.level - self.g_lv) * 0.002;
            self.ng_cur += (ngc_t - self.ng_cur) * 0.002;
            let xin = x * self.g_in;
            let (gc, gl) = (self.ng_cur, self.g_lv);
            let mut y = match self.cur.as_mut() { Some(m) => soft_limit(m.tick(xin) * gc * gl), None => x };
            if self.switching {
                self.ng_next += (ngn_t - self.ng_next) * 0.002;
                let gn = self.ng_next;
                let yn = match self.next.as_mut() { Some(n) => soft_limit(n.tick(xin) * gn * gl), None => x };
                if self.warm < need { self.warm += 1; } else { self.xfade += XFADE_STEP; }
                y += (yn - y) * self.xfade.min(1.0);
                if self.xfade >= 1.0 && self.retired.is_none() { self.finish_switch(); }
            }
            if self.idle_warm > 0 { self.idle_warm -= 1; }
            *s = x + (y - x) * self.mix;
        }
    }
}

/// The files offered for one slot: `<models dir>/<sub>/` (sub = "amps" or "cabs") for each folder of the model search path (`nam::search_dirs`), looking
/// into sub-folders up to three levels down (an IR pack is a folder of WAV files), then the loose `.nam` files in the models folders that are not one of the
/// pedal captures (AC-3, TS10, OD-3). The AMP lists `.nam` files; the CAB lists `.nam` files and `.wav` impulse responses. (label, path), sorted, each file once.
pub fn scan(sub: &str, explicit: Option<&Path>) -> Vec<(String, PathBuf)> {
    use crate::nam::{FILE_NAMES, OD3_FILES, TS10_FILES};
    let pedal_files: Vec<&str> = FILE_NAMES.iter().chain(TS10_FILES.iter()).chain(OD3_FILES.iter()).copied().collect();
    let wav_ok = sub == "cabs";
    let wanted = |p: &Path| p.extension().map_or(false, |x| x.eq_ignore_ascii_case("nam") || (wav_ok && x.eq_ignore_ascii_case("wav")));
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_file() { out.push(p); } else if p.is_dir() && depth > 0 && out.len() < 5000 { walk(&p, depth - 1, out); }
        }
    }
    let mut out: Vec<(String, PathBuf)> = vec![];
    let mut seen: Vec<PathBuf> = vec![];
    let mut add = |label: String, path: PathBuf| {
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !seen.contains(&key) { seen.push(key); out.push((label, path)); }
    };
    for dir in crate::nam::search_dirs(explicit) {
        let own = dir.join(sub);
        let mut files = vec![];
        walk(&own, 3, &mut files);
        for p in files.into_iter().filter(|p| wanted(p)) {
            let rel = p.strip_prefix(&dir).unwrap_or(&p).with_extension("");
            add(rel.to_string_lossy().into_owned(), p);
        }
        let mut loose = vec![];
        walk(&dir, 0, &mut loose);
        for p in loose.into_iter().filter(|p| p.extension().map_or(false, |x| x.eq_ignore_ascii_case("nam"))) {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if pedal_files.contains(&name.as_str()) || crate::mt2neural::is_capture_file(&name) || crate::jb2neural::is_capture_file(&name) { continue; }
            add(p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name), p);
        }
    }
    out
}
