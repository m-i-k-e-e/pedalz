//! The real JB-2: neural captures (Neural Amp Modeler files) of a BOSS JB-2 Angry Driver (a Boss BD-2 Blues Driver side, called "Boss" in the file names, and a
//! JHS Angry Charlie side, called "JHS"). Each file is one snapshot of the pedal's knobs and of its mode, named by whoever made it, e.g.
//! "JB-2 - Boss-JHS 1 - Boss L1, T1, D7. JHS L12, T12, D12.nam": the "Boss-JHS" kind means the Boss side into the JHS side, then the knob positions of each side
//! (L = LEVEL, T = TONE, D = DRIVE) as clock positions ("12" and "1200" are 12 o'clock, "130" is 1:30, "3" is 3 o'clock).
//!
//! Kinds: "Boss" = Blues Driver alone, "JHS" = Angry Charlie alone, "Boss-JHS" = BD into AC, "JHS-Boss" = AC into BD, "Parallel" = both side by side. They are the five
//! positions of this program's MODE selector (jb2.rs), so MODE picks the kind. Within a kind the DRIVE and TONE knobs that differ between its captures pick the
//! nearest capture (distance in dial fractions); the knobs that never differ are baked into every capture of the kind and are not offered. LEVEL is a plain output gain
//! (0.5 = as captured) taken from the knob of the side that is heard last.
//!
//! Clock positions become dial fractions with an assumption: the knobs sweep from 7 o'clock (0) to 5 o'clock (1), so 12 o'clock = 0.5, 1:30 = 0.65, 3 o'clock = 0.8.
//! I have not checked that against the real pedal. The files are not part of this program (their licence forbids redistributing them): see the README.
use crate::jb2::{MODE_AC, MODE_AC_BD, MODE_BD, MODE_BD_AC, MODE_PARALLEL};
use crate::nam::{self, Bank, Quality};
use crate::params::P;
use std::sync::{Arc, OnceLock};

/// (drive, tone, level) of one side as dial fractions 0..1.
pub type Side = [f64; 3];

#[derive(Clone, Debug, PartialEq)]
pub struct Capture {
    pub file: String,
    /// The text after "JB-2 - ", without ".nam", for the panel.
    pub label: String,
    /// One of `jb2::MODE_*`.
    pub mode: usize,
    pub bd: Option<Side>,
    pub ac: Option<Side>,
}

/// "12" / "1200" -> 12 o'clock, "130" -> 1:30, "1" -> 1 o'clock, as a dial fraction (7 o'clock = 0, 5 o'clock = 1).
pub fn clock_fraction(s: &str) -> Option<f64> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) { return None; }
    let (h, m) = if s.len() >= 3 { (s[..s.len() - 2].parse::<f64>().ok()?, s[s.len() - 2..].parse::<f64>().ok()?) } else { (s.parse::<f64>().ok()?, 0.0) };
    if !(1.0..=12.0).contains(&h) || m >= 60.0 { return None; }
    let hours = h + m / 60.0;
    let from7 = if hours >= 7.0 { hours - 7.0 } else { hours + 5.0 };       // 7..12 -> 0..5, 1..5 -> 6..10
    Some((from7 / 10.0).clamp(0.0, 1.0))
}

/// The `L.. T.. D..` triple following `who` ("Boss" or "JHS") in `text`.
fn side_of(text: &str, who: &str) -> Option<Side> {
    let i = text.find(who)?;
    let rest = &text[i + who.len()..];
    let (mut l, mut t, mut d) = (None, None, None);
    for tok in rest.split(|c: char| c == ',' || c == '.' || c.is_whitespace()).filter(|t| !t.is_empty()).take(3) {
        let (k, v) = tok.split_at(1);
        let f = clock_fraction(v)?;
        match k { "L" => l = Some(f), "T" => t = Some(f), "D" => d = Some(f), _ => return None }
    }
    Some([d?, t?, l?])
}

pub fn is_capture_file(name: &str) -> bool { let l = name.to_ascii_lowercase(); l.ends_with(".nam") && l.starts_with("jb-2 - ") }

/// None for a file whose name does not follow the pattern.
pub fn parse_capture(file: &str) -> Option<Capture> {
    let stem = file.strip_suffix(".nam").or_else(|| file.strip_suffix(".NAM"))?;
    let rest = stem.strip_prefix("JB-2 - ").or_else(|| stem.strip_prefix("jb-2 - "))?;
    let (kind, settings) = rest.split_once(" - ")?;
    let k = kind.trim();
    let mode = if k.starts_with("Boss-JHS") { MODE_BD_AC } else if k.starts_with("JHS-Boss") { MODE_AC_BD }
        else if k.starts_with("Parallel") { MODE_PARALLEL } else if k.starts_with("Boss") { MODE_BD } else if k.starts_with("JHS") { MODE_AC } else { return None };
    let (bd, ac) = (side_of(settings, "Boss"), side_of(settings, "JHS"));
    let ok = match mode { MODE_BD => bd.is_some(), MODE_AC => ac.is_some(), _ => bd.is_some() && ac.is_some() };
    if !ok { return None; }
    Some(Capture { file: file.into(), label: rest.trim().to_string(), mode, bd: if mode == MODE_AC { None } else { bd }, ac: if mode == MODE_BD { None } else { ac } })
}

/// The knob that sets the output gain in `mode`: the side that is heard last (parallel: the AC one).
pub fn level_param(mode: usize) -> P { if mode == MODE_BD || mode == MODE_AC_BD { P::JbBdLevel } else { P::JbAcLevel } }
/// The four selecting knobs, in the order of `Capture::dims`.
pub const DIM_PARAMS: [P; 4] = [P::JbBdDrive, P::JbBdTone, P::JbAcDrive, P::JbAcTone];

impl Capture {
    /// (BD drive, BD tone, AC drive, AC tone), None where the side is not in the circuit.
    pub fn dims(&self) -> [Option<f64>; 4] {
        [self.bd.map(|s| s[0]), self.bd.map(|s| s[1]), self.ac.map(|s| s[0]), self.ac.map(|s| s[1])]
    }
}

/// The captures found, loaded. `bank.models[i]` is `caps[i]`.
pub struct JbBank { pub bank: Arc<Bank>, pub caps: Vec<Capture> }

impl JbBank {
    pub fn from_caps(bank: Arc<Bank>, caps: Vec<Capture>) -> JbBank { JbBank { bank, caps } }

    /// All the JB-2 capture files of `dir` that load. None if there are none.
    pub fn from_dir(dir: &std::path::Path) -> Option<JbBank> {
        let (bank, names) = Bank::load_matching(dir, |n| is_capture_file(n) && parse_capture(n).is_some(), Quality::Full)?;
        let caps = names.iter().filter_map(|n| parse_capture(n)).collect();
        Some(JbBank { bank: Arc::new(bank), caps })
    }

    /// The captures of one mode (indices).
    pub fn of_mode(&self, mode: usize) -> Vec<usize> { (0..self.caps.len()).filter(|&i| self.caps[i].mode == mode).collect() }

    /// Which of the four selecting knobs (BD drive, BD tone, AC drive, AC tone) differ between the captures of `mode`.
    pub fn varying(&self, mode: usize) -> [bool; 4] {
        let ids = self.of_mode(mode);
        let mut v = [false; 4];
        for d in 0..4 {
            let vals: Vec<f64> = ids.iter().filter_map(|&i| self.caps[i].dims()[d]).collect();
            v[d] = vals.windows(2).any(|w| (w[0] - w[1]).abs() > 1e-6);
        }
        v
    }

    /// The capture of `mode` nearest the four knobs (the knobs that do not vary within the mode are ignored); the first of two equally near. None if the mode has no capture.
    pub fn pick(&self, mode: usize, knobs: [f64; 4]) -> Option<usize> {
        let ids = self.of_mode(mode);
        let var = self.varying(mode);
        let dist = |i: usize| -> f64 { let d = self.caps[i].dims(); (0..4).filter(|&k| var[k]).map(|k| (d[k].unwrap_or(knobs[k]) - knobs[k]).powi(2)).sum() };
        let mut best: Option<usize> = None;
        for &i in &ids { if best.map_or(true, |b| dist(i) < dist(b) - 1e-12) { best = Some(i); } }
        best
    }
}

static JB_BANK: OnceLock<Option<Arc<JbBank>>> = OnceLock::new();

/// The captures found by `nam::configure`'s search, loaded once. None = disabled, not configured or none found.
pub fn global() -> Option<Arc<JbBank>> {
    let dirs = nam::model_search_dirs()?;
    JB_BANK.get_or_init(|| dirs.iter().filter(|d| d.is_dir()).find_map(|d| JbBank::from_dir(d)).map(Arc::new)).clone()
}

/// One line for the panel: what is loaded.
pub fn status_line() -> String {
    match nam::model_search_dirs() {
        None => "JB-2 captures: switched off (--no-models) or not configured, the built-in circuits are used".into(),
        Some(_) => match global() {
            Some(b) => format!("JB-2 captures: {} loaded from {}", b.caps.len(), b.bank.dir.display()),
            None => "JB-2 captures: none found, the built-in circuits are used (see the README)".into(),
        },
    }
}
