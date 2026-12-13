//! The real MT-2: neural captures (Neural Amp Modeler files) of a BOSS Metal Zone MT-2, found by their names. Each file is one snapshot of the pedal's
//! knobs, named by whoever made it, e.g. "DRPS BOSS Metal Zone MT-2 L8 H3.8 M10 MF 5.5 DIST 6.nam": L = LOW, H = HIGH, M = MID, MF = MID FREQ, DIST.
//! Nothing in the files says on which scale those numbers are; I only read them as written.
//!
//! The files fall into **voicings**: all the captures that share the same LOW, HIGH, MID and MID FREQ and differ in DIST (a sweep of the DIST knob).
//! The pedal's VOICING selection picks one voicing and its DIST knob picks the capture of that voicing whose DIST is nearest (the way the OD-3's DRIVE
//! picks one of its ten). "Everything 12 0 clock" (all knobs at noon) is taken to be the L5 H5 M5 MF5 voicing at DIST 5: an assumption, the file does
//! not say it. Files whose names carry no DIST number are a voicing of one capture, and DIST does nothing for them.
//!
//! The files are not part of this program (their licence forbids redistributing them): see the README for where they go. Without them, or with
//! `--no-models`, the pedal is the built-in distortion only.
use crate::nam::{self, Bank, Quality};
use std::path::Path;
use std::sync::{Arc, OnceLock};

/// The voicing that comes first in the list (and is the default): every EQ knob at noon.
pub const NOON: &str = "L5 H5 M5 MF5";

#[derive(Clone, Debug, PartialEq)]
pub struct Capture {
    pub file: String,
    /// What follows "MT-2" in the file name, without ".nam".
    pub label: String,
    /// The EQ part of the name ("L5 H5 M5 MF5").
    pub voicing: String,
    /// The DIST number of the name, if there is one.
    pub dist: Option<f64>,
}

/// "L8 H3.8 M10 MF 5.5" -> "L8 H3.8 M10 MF5.5" (the name is written with and without a space after MF).
fn normalise(s: &str) -> String {
    let words: Vec<&str> = s.split_whitespace().collect();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < words.len() {
        if words[i].eq_ignore_ascii_case("MF") && i + 1 < words.len() { out.push(format!("MF{}", words[i + 1])); i += 2; } else { out.push(words[i].to_string()); i += 1; }
    }
    out.join(" ")
}

pub fn parse_capture(file: &str) -> Capture {
    let stem = file.strip_suffix(".nam").or_else(|| file.strip_suffix(".NAM")).unwrap_or(file);
    let lower = stem.to_ascii_lowercase();
    let label = match lower.find("mt-2") { Some(i) => stem[i + 4..].trim().to_string(), None => stem.to_string() };
    let l = label.to_ascii_lowercase();
    if l.starts_with("everything 12") { return Capture { file: file.into(), label, voicing: NOON.into(), dist: Some(5.0) }; }
    if let Some(i) = l.find("dist") {
        let after = label[i + 4..].trim_start();
        let num: String = after.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        if let Ok(d) = num.trim_end_matches('.').parse::<f64>() {
            return Capture { file: file.into(), voicing: normalise(label[..i].trim()), label, dist: Some(d) };
        }
    }
    Capture { file: file.into(), voicing: normalise(&label), label, dist: None }
}

/// One voicing: its name and the captures that have it (indices into the capture list), in order of their DIST.
#[derive(Clone, Debug, PartialEq)]
pub struct Voicing { pub name: String, pub caps: Vec<usize> }

/// The voicings of a list of captures: the noon one first, then by name.
pub fn group(caps: &[Capture]) -> Vec<Voicing> {
    let mut v: Vec<Voicing> = vec![];
    for (i, c) in caps.iter().enumerate() {
        match v.iter_mut().find(|g| g.name == c.voicing) { Some(g) => g.caps.push(i), None => v.push(Voicing { name: c.voicing.clone(), caps: vec![i] }) }
    }
    for g in &mut v { g.caps.sort_by(|a, b| caps[*a].dist.unwrap_or(5.0).partial_cmp(&caps[*b].dist.unwrap_or(5.0)).unwrap_or(std::cmp::Ordering::Equal)); }
    v.sort_by_key(|g| (g.name != NOON, g.name.clone()));
    v
}

/// VOICING knob 0..1 -> which of `n` voicings.
pub fn voicing_index(v: f64, n: usize) -> usize { if n <= 1 { 0 } else { (v.clamp(0.0, 1.0) * (n - 1) as f64).round() as usize } }
pub fn voicing_value(i: usize, n: usize) -> f64 { if n <= 1 { 0.0 } else { i.min(n - 1) as f64 / (n - 1) as f64 } }

/// The capture of `voicing` whose DIST number is nearest the DIST knob (0..1 = 0..10); the first of two equally near. A capture without a DIST number counts as 5.
pub fn pick(voicing: &Voicing, caps: &[Capture], dist_knob: f64) -> usize {
    let target = dist_knob.clamp(0.0, 1.0) * 10.0;
    let mut best = voicing.caps[0];
    for &i in &voicing.caps {
        if (caps[i].dist.unwrap_or(5.0) - target).abs() < (caps[best].dist.unwrap_or(5.0) - target).abs() - 1e-9 { best = i; }
    }
    best
}

/// The captures found, loaded, with their voicings. `bank.models[i]` is `caps[i]`.
pub struct MtBank { pub bank: Arc<Bank>, pub caps: Vec<Capture>, pub voicings: Vec<Voicing> }

pub fn is_capture_file(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.ends_with(".nam") && l.contains("metal zone") && l.contains("mt-2")
}

impl MtBank {
    /// All the MT-2 capture files of `dir` (by name), loaded; files that do not load are left out and reported in `notes`. None if there are none.
    pub fn from_dir(dir: &Path) -> Option<MtBank> {
        let (bank, names) = Bank::load_matching(dir, is_capture_file, Quality::Full)?;
        let caps: Vec<Capture> = names.iter().map(|n| parse_capture(n)).collect();
        let voicings = group(&caps);
        Some(MtBank { bank: Arc::new(bank), caps, voicings })
    }

    /// The capture index for the pedal's VOICING and DIST knobs.
    pub fn pick(&self, voicing_knob: f64, dist_knob: f64) -> usize {
        pick(&self.voicings[voicing_index(voicing_knob, self.voicings.len())], &self.caps, dist_knob)
    }
}

static MT_BANK: OnceLock<Option<Arc<MtBank>>> = OnceLock::new();

/// The captures found by `nam::configure`'s search, loaded once. None = disabled, not configured or none found.
pub fn global() -> Option<Arc<MtBank>> {
    let dirs = nam::model_search_dirs()?;
    MT_BANK.get_or_init(|| dirs.iter().filter(|d| d.is_dir()).find_map(|d| MtBank::from_dir(d)).map(Arc::new)).clone()
}

/// One line for the panel: what is loaded.
pub fn status_line() -> String {
    match nam::model_search_dirs() {
        None => "MT-2 captures: switched off (--no-models) or not configured, the built-in distortion is used".into(),
        Some(_) => match global() {
            Some(b) => format!("MT-2 captures: {} in {} voicings, from {}", b.caps.len(), b.voicings.len(), b.bank.dir.display()),
            None => "MT-2 captures: none found, the built-in distortion is used (see the README)".into(),
        },
    }
}
