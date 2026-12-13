//! Whole-board presets: every pedal's knobs, which pedals are on, and the order. Factory presets are written in
//! real units (drive 0-10, EQ dB, Hz, ms) and converted to the 0..1 knob values. Input trim and the tuner are
//! deliberately NOT part of a preset: they depend on your guitar and interface, not on the sound.
use crate::params::{format_chain, legacy_chain, parse_chain, Chain, Params, DEFAULT_CHAIN, FX_AC3, FX_COUNT, FX_JB2, FX_MD2, FX_ML2, FX_TS10, P};
use crate::{chorus, flanger, phaser, reverb};

pub const USER_CATEGORY: &str = "My presets";

/// Knobs a preset stores.
pub const PRESET_PARAMS: [P; 73] = [
    P::Dist, P::Level, P::Low, P::Mid, P::MidFreq, P::High,
    P::FlManual, P::FlDepth, P::FlRate, P::FlRes,
    P::PhRate, P::PhDepth, P::PhRes, P::PhStage,
    P::OdDrive, P::OdTone, P::OdLevel,
    P::ChRate, P::ChDepth, P::ChTone, P::ChLevel,
    P::RvDecay, P::RvPre, P::RvTone, P::RvMix,
    P::MdLevel, P::MdTone, P::MdBottom, P::MdDist, P::MdBoost,
    P::MlLevel, P::MlLow, P::MlHigh, P::MlDist,
    P::JbBdDrive, P::JbBdTone, P::JbBdLevel, P::JbAcDrive, P::JbAcTone, P::JbAcLevel, P::JbMode,
    P::NsThresh, P::NsDecay, P::NsMode, P::NsLoop,
    P::Ac3Body, P::Ac3Top, P::Ac3Reverb, P::Ac3Level, P::Ac3Mode,
    P::TsInput, P::TsTone, P::TsLevel, P::TsSetting,
    P::Ge100, P::Ge200, P::Ge400, P::Ge800, P::Ge1600, P::Ge3200, P::Ge6400, P::GeLevel,
    P::Dq1Freq, P::Dq1Thresh, P::Dq1Gain, P::Dq2Freq, P::Dq2Thresh, P::Dq2Gain, P::Dq3Freq, P::Dq3Thresh, P::Dq3Gain, P::DqAttack, P::DqRelease,
];
/// Files written before the overdrive/chorus/reverb existed hold only the first 14 knobs and a 3-pedal on/off string;
/// files from before the MD-2 and ML-2 hold 25 knobs and 6 flags; files from before the JB-2 and NS-2 hold 34 knobs and 8 flags; files from before the AC-3 hold 45 knobs and 10 flags; files from before the TS10 hold 50 knobs and 11 flags; files from before the GE-7 hold 54 knobs and 12 flags (its sliders then load flat); files from before the dynamic EQ hold 62 knobs and 13 flags.
const LEGACY_KNOBS: usize = 14;
const SIX_PEDAL_KNOBS: usize = 25;
const EIGHT_PEDAL_KNOBS: usize = 34;
const TEN_PEDAL_KNOBS: usize = 45;
const ELEVEN_PEDAL_KNOBS: usize = 50;
const TWELVE_PEDAL_KNOBS: usize = 54;
const THIRTEEN_PEDAL_KNOBS: usize = 62;
const BYPASS: [P; FX_COUNT] = [P::Bypass, P::FlBypass, P::PhBypass, P::OdBypass, P::ChBypass, P::RvBypass, P::MdBypass, P::MlBypass, P::JbBypass, P::NsBypass, P::Ac3Bypass, P::TsBypass, P::GeBypass, P::DqBypass];   // indexed by effect id

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub category: String,
    pub desc: String,
    pub order: Chain,
    pub on: [bool; FX_COUNT],                // indexed by effect id: dist, flanger, phaser, overdrive, chorus, reverb, md2, ml2, jb2, ns2, ac3, ts10, ge7, dyneq
    pub values: [f64; PRESET_PARAMS.len()],  // same order as PRESET_PARAMS
}

impl Preset {
    pub fn is_user(&self) -> bool { self.category == USER_CATEGORY }

    /// Put the whole board in this preset's state.
    pub fn apply(&self, params: &Params) {
        for (p, v) in PRESET_PARAMS.iter().zip(self.values) { params.set(*p, v); }
        for (b, on) in BYPASS.iter().zip(self.on) { params.set(*b, if on { 0.0 } else { 1.0 }); }
        params.set_chain_order(self.order);
    }

    /// Snapshot of the current board.
    pub fn capture(name: &str, params: &Params) -> Preset {
        let mut values = [0.0; PRESET_PARAMS.len()];
        for (v, p) in values.iter_mut().zip(PRESET_PARAMS) { *v = params.get(p); }
        Preset {
            name: clean_name(name), category: USER_CATEGORY.into(), desc: "Saved by you.".into(),
            order: params.chain_order(), on: BYPASS.map(|b| params.get(b) < 0.5), values,
        }
    }

    /// Does the board currently sit exactly on this preset (knobs within storage precision)?
    pub fn matches(&self, params: &Params) -> bool {
        params.chain_order() == self.order
            && BYPASS.iter().zip(self.on).all(|(b, on)| (params.get(*b) < 0.5) == on)
            && PRESET_PARAMS.iter().zip(self.values).all(|(p, v)| (params.get(*p) - v).abs() < 0.002)
    }
}

pub fn clean_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || c == '|' { ' ' } else { c }).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect()
}

// ---------------------------------------------------------------- user preset file ("name|order|on-flags|v1,v2,...")

pub fn serialize(list: &[Preset]) -> String {
    list.iter().map(|p| {
        let on: String = p.on.iter().map(|b| if *b { '1' } else { '0' }).collect();
        let vals: Vec<String> = p.values.iter().map(|v| format!("{v:.4}")).collect();
        format!("{}|{}|{}|{}\n", p.name, format_chain(p.order), on, vals.join(","))
    }).collect()
}

/// Lenient: malformed lines are skipped, values clamped to 0..1. Older lines (3, 6, 8, 10, 11, 12 or 13 flags, 14, 25, 34, 45, 50, 54 or 62 knobs, 3, 6, 8, 10, 11, 12 or 13 names) load too; the pedals they predate are off.
pub fn parse(text: &str) -> Vec<Preset> {
    text.lines().filter_map(|line| {
        let f: Vec<&str> = line.split('|').collect();
        if f.len() != 4 { return None; }
        let name = clean_name(f[0]);
        let order = parse_chain(f[1])?;
        let on: Vec<bool> = f[2].chars().map(|c| c == '1').collect();
        let vals: Vec<f64> = f[3].split(',').map(|v| v.trim().parse::<f64>().ok()).collect::<Option<_>>()?;
        let flags_ok = on.len() == 3 || on.len() == 6 || on.len() == 8 || on.len() == 10 || on.len() == 11 || on.len() == 12 || on.len() == 13 || on.len() == FX_COUNT;
        let knobs_ok = vals.len() == PRESET_PARAMS.len() || vals.len() == THIRTEEN_PEDAL_KNOBS || vals.len() == TWELVE_PEDAL_KNOBS || vals.len() == ELEVEN_PEDAL_KNOBS || vals.len() == TEN_PEDAL_KNOBS || vals.len() == EIGHT_PEDAL_KNOBS || vals.len() == SIX_PEDAL_KNOBS || vals.len() == LEGACY_KNOBS;
        if name.is_empty() || !flags_ok || !knobs_ok || vals.iter().any(|v| !v.is_finite()) { return None; }
        let mut values = PRESET_PARAMS.map(|p| p.default_value());
        for (d, s) in values.iter_mut().zip(vals) { *d = s.clamp(0.0, 1.0); }
        let mut flags = [false; FX_COUNT];
        for (d, s) in flags.iter_mut().zip(on) { *d = s; }
        Some(Preset { name, category: USER_CATEGORY.into(), desc: "Saved by you.".into(), order, on: flags, values })
    }).collect()
}

// ---------------------------------------------------------------- factory presets, in real units

fn bisect(f: impl Fn(f64) -> f64, target: f64) -> f64 {
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..60 { let m = 0.5 * (lo + hi); if f(m) < target { lo = m } else { hi = m } }
    (0.5 * (lo + hi)).clamp(0.0, 1.0)
}

/// drive and level 0..10, EQ in dB (+-15), mid frequency in Hz.
#[derive(Clone, Copy)] struct Dist { drive: f64, level: f64, low: f64, mid: f64, mid_hz: f64, high: f64 }
/// delay in ms, depth and resonance in %, rate in Hz.
#[derive(Clone, Copy)] struct Flange { ms: f64, depth: f64, hz: f64, res: f64 }
/// rate in Hz, depth and resonance in %, 4 / 6 / 8 / 10 / 12 stages.
#[derive(Clone, Copy)] struct Phase { hz: f64, depth: f64, res: f64, stages: usize }
/// drive, tone and level 0..10.
#[derive(Clone, Copy)] struct Drive { drive: f64, tone: f64, level: f64 }
/// rate in Hz, depth, tone-opening and level in % (0..100).
#[derive(Clone, Copy)] struct Chor { hz: f64, depth: f64, tone: f64, level: f64 }
/// decay (RT60) in seconds, pre-delay in ms, tone 0..10, mix in %.
#[derive(Clone, Copy)] struct Verb { secs: f64, pre_ms: f64, tone: f64, mix: f64 }

/// MD-2: every knob 0..10 (TONE 5 = flat, BOTTOM 5 = a little weight).
#[derive(Clone, Copy)] struct Mega { dist: f64, boost: f64, tone: f64, bottom: f64, level: f64 }
/// ML-2: every knob 0..10 (LOW and HIGH 5 = flat).
#[derive(Clone, Copy)] struct Core { dist: f64, low: f64, high: f64, level: f64 }

/// TS10: INPUT, TONE and LEVEL 0..10 (5 = neutral); `setting` is 0..2 (see `ts10::SETTINGS`).
#[derive(Clone, Copy)] struct Screamer { setting: usize, input: f64, tone: f64, level: f64 }
/// AC-3: every knob 0..10 (BODY and TOP 5 = the mode as designed); `mode` is one of `ac3::MODE_*`.
#[derive(Clone, Copy)] struct Acoustic { mode: usize, body: f64, top: f64, reverb: f64, level: f64 }
/// JB-2: BD = Blues Driver side, AC = Angry Charlie side; every knob 0..10; `mode` is one of `jb2::MODE_*`.
#[derive(Clone, Copy)] struct Angry { mode: usize, bd: (f64, f64, f64), ac: (f64, f64, f64) }

fn d(drive: f64, level: f64, low: f64, mid: f64, mid_hz: f64, high: f64) -> Dist { Dist { drive, level, low, mid, mid_hz, high } }
fn f(ms: f64, depth: f64, hz: f64, res: f64) -> Flange { Flange { ms, depth, hz, res } }
fn ph(hz: f64, depth: f64, res: f64, stages: usize) -> Phase { Phase { hz, depth, res, stages } }
fn od(drive: f64, tone: f64, level: f64) -> Drive { Drive { drive, tone, level } }
fn ch(hz: f64, depth: f64, tone: f64, level: f64) -> Chor { Chor { hz, depth, tone, level } }
fn rv(secs: f64, pre_ms: f64, tone: f64, mix: f64) -> Verb { Verb { secs, pre_ms, tone, mix } }

/// A preset built on the original three pedals (the new ones off): `order` is the old 3-pedal order.
fn make(name: &str, category: &str, desc: &str, order: [usize; 3], dist: Option<Dist>, fl: Option<Flange>, pha: Option<Phase>) -> Preset {
    make6(name, category, desc, legacy_chain(order), dist, fl, pha, None, None, None)
}

#[allow(clippy::too_many_arguments)]
fn make6(name: &str, category: &str, desc: &str, order: Chain, dist: Option<Dist>, fl: Option<Flange>, pha: Option<Phase>,
         drv: Option<Drive>, cho: Option<Chor>, ver: Option<Verb>) -> Preset {
    let defaults = |p: P| p.default_value();
    let mut v = PRESET_PARAMS.map(defaults);
    let mut set = |p: P, x: f64| { let i = PRESET_PARAMS.iter().position(|q| *q == p).unwrap(); v[i] = x.clamp(0.0, 1.0); };
    if let Some(x) = dist {
        set(P::Dist, x.drive / 10.0); set(P::Level, x.level / 10.0);
        set(P::Low, 0.5 + x.low / 30.0); set(P::Mid, 0.5 + x.mid / 30.0); set(P::High, 0.5 + x.high / 30.0);
        set(P::MidFreq, (x.mid_hz / 200.0).ln() / 25f64.ln());
    }
    if let Some(x) = fl {
        set(P::FlManual, bisect(flanger::manual_to_ms, x.ms)); set(P::FlDepth, x.depth / 100.0);
        set(P::FlRate, bisect(flanger::rate_to_hz, x.hz)); set(P::FlRes, x.res / 100.0);
    }
    if let Some(x) = pha {
        set(P::PhRate, bisect(phaser::rate_to_hz, x.hz)); set(P::PhDepth, x.depth / 100.0); set(P::PhRes, x.res / 100.0);
        let i = (0..=4).find(|i| phaser::stage_count(*i as f64 / 4.0) == x.stages).expect("stage count must be one of the phaser's");
        set(P::PhStage, i as f64 / 4.0);
    }
    if let Some(x) = drv { set(P::OdDrive, x.drive / 10.0); set(P::OdTone, x.tone / 10.0); set(P::OdLevel, x.level / 10.0); }
    if let Some(x) = cho {
        set(P::ChRate, bisect(chorus::rate_to_hz, x.hz)); set(P::ChDepth, x.depth / 100.0);
        set(P::ChTone, x.tone / 100.0); set(P::ChLevel, x.level / 100.0);
    }
    if let Some(x) = ver {
        set(P::RvDecay, bisect(reverb::decay_s, x.secs)); set(P::RvPre, x.pre_ms / reverb::tuning::PRE_MS);
        set(P::RvTone, x.tone / 10.0); set(P::RvMix, x.mix / 100.0);
    }
    let mut on = [false; FX_COUNT];
    for (id, flag) in [(0, dist.is_some()), (1, fl.is_some()), (2, pha.is_some()), (3, drv.is_some()), (4, cho.is_some()), (5, ver.is_some())] { on[id] = flag; }
    Preset { name: name.into(), category: category.into(), desc: desc.into(), order, on, values: v }
}

fn put(p: &mut Preset, param: P, x: f64) { let i = PRESET_PARAMS.iter().position(|q| *q == param).unwrap(); p.values[i] = (x / 10.0).clamp(0.0, 1.0); }
/// Add an MD-2 to a preset (and switch it on).
fn mega(mut p: Preset, x: Mega) -> Preset {
    put(&mut p, P::MdDist, x.dist); put(&mut p, P::MdBoost, x.boost); put(&mut p, P::MdTone, x.tone);
    put(&mut p, P::MdBottom, x.bottom); put(&mut p, P::MdLevel, x.level);
    p.on[FX_MD2] = true;
    p
}
/// Add an ML-2 to a preset (and switch it on).
fn core(mut p: Preset, x: Core) -> Preset {
    put(&mut p, P::MlDist, x.dist); put(&mut p, P::MlLow, x.low); put(&mut p, P::MlHigh, x.high); put(&mut p, P::MlLevel, x.level);
    p.on[FX_ML2] = true;
    p
}

/// Add a JB-2 to a preset (and switch it on). `bd` and `ac` are (drive, tone, level).
fn angry(mut p: Preset, x: Angry) -> Preset {
    put(&mut p, P::JbBdDrive, x.bd.0); put(&mut p, P::JbBdTone, x.bd.1); put(&mut p, P::JbBdLevel, x.bd.2);
    put(&mut p, P::JbAcDrive, x.ac.0); put(&mut p, P::JbAcTone, x.ac.1); put(&mut p, P::JbAcLevel, x.ac.2);
    let i = PRESET_PARAMS.iter().position(|q| *q == P::JbMode).unwrap();
    p.values[i] = crate::jb2::mode_value(x.mode);
    p.on[FX_JB2] = true;
    p
}

/// Add an AC-3 to a preset (and switch it on).
fn acoustic(mut p: Preset, x: Acoustic) -> Preset {
    put(&mut p, P::Ac3Body, x.body); put(&mut p, P::Ac3Top, x.top); put(&mut p, P::Ac3Reverb, x.reverb); put(&mut p, P::Ac3Level, x.level);
    let i = PRESET_PARAMS.iter().position(|q| *q == P::Ac3Mode).unwrap();
    p.values[i] = crate::ac3::mode_value(x.mode);
    p.on[FX_AC3] = true;
    p
}

/// Add a TS10 to a preset (and switch it on).
fn screamer(mut p: Preset, x: Screamer) -> Preset {
    put(&mut p, P::TsInput, x.input); put(&mut p, P::TsTone, x.tone); put(&mut p, P::TsLevel, x.level);
    let i = PRESET_PARAMS.iter().position(|q| *q == P::TsSetting).unwrap();
    p.values[i] = crate::ts10::setting_value(x.setting);
    p.on[FX_TS10] = true;
    p
}

pub fn factory() -> Vec<Preset> {
    const DFP: [usize; 3] = [0, 1, 2];     // the original three pedals' order: dist, flanger, phaser
    const DEF: Chain = DEFAULT_CHAIN;
    const C1: &str = "Clean & ambient";
    const C2: &str = "Rock";
    const C3: &str = "Metal";
    const C4: &str = "Song-inspired";
    const C5: &str = "Acoustic";
    const SONG: &str = " Inspired by the general sound, not a copy of the original rig; adjust by ear.";
    let s = |t: &str| format!("{t}{SONG}");
    let mut list = vec![
        make("Clean", C1, "Everything off: your guitar straight through. A neutral starting point.", DFP, None, None, None),
        make("Funk Phase", C1, "Gentle 4-stage phase, slow and shallow. Funk, ballads, clean arpeggios.", DFP, None, None, Some(ph(0.6, 55.0, 15.0, 4))),
        make("Dreamy Swirl", C1, "Deep 12-stage phaser plus a slow soft flanger. Ambient washes.", DFP, None, Some(f(6.0, 40.0, 0.15, 20.0)), Some(ph(0.2, 90.0, 40.0, 12))),
        make("Chorus-like Shimmer", C1, "Short delay, light depth, no resonance: a chorus-style doubling from the flanger.", DFP, None, Some(f(7.0, 35.0, 0.35, 0.0)), None),
        make("Jet Plane", C1, "Slow, resonant, deep flanger sweep. Pass the jet overhead.", DFP, None, Some(f(2.5, 90.0, 0.12, 75.0)), None),

        make("Blues-Rock Drive", C2, "Light grit with a warm mid push. Backs off nicely with the guitar's volume knob.", DFP, Some(d(2.2, 4.8, -2.0, 4.0, 800.0, 0.0)), None, None),
        make("Classic Rock Crunch", C2, "Medium gain, mids forward. Riffs and power chords.", DFP, Some(d(3.2, 4.5, 0.0, 3.0, 900.0, 1.0)), None, None),
        make("Hard Rock Rhythm", C2, "More gain and bite, still open and chordal.", DFP, Some(d(5.0, 4.6, 1.0, 2.0, 1100.0, 2.0)), None, None),
        make("Punk Buzzsaw", C2, "Thin, trebly, aggressive. Fast downstrokes.", DFP, Some(d(5.5, 4.6, -2.0, 2.0, 1500.0, 4.0)), None, None),
        make("Grunge Wall", C2, "Thick, fuzzy low mids and a rolled-off top.", DFP, Some(d(6.5, 4.2, 3.0, 2.0, 800.0, -2.0)), None, None),

        make("Heavy Metal Rhythm", C3, "High gain with firm lows and extra treble for definition.", DFP, Some(d(7.0, 4.4, 4.0, -2.0, 600.0, 3.0)), None, None),
        make("Thrash Chug", C3, "Tight, fast-palm-mute friendly: restrained lows, bright and punchy.", DFP, Some(d(6.5, 4.3, 2.0, 1.0, 700.0, 4.0)), None, None),
        make("Modern Djent", C3, "Very high gain, tight low end, upper mids forward for clarity.", DFP, Some(d(8.0, 4.0, 1.0, 4.0, 1200.0, 2.0)), None, None),
        make("Doom Sludge", C3, "Huge lows, dark top, maximum weight.", DFP, Some(d(8.5, 4.1, 6.0, 0.0, 400.0, -3.0)), None, None),
        make("Metal Lead", C3, "Sustaining solo tone: mids boosted for the singing push.", DFP, Some(d(7.5, 4.1, 1.0, 6.0, 1600.0, 2.0)), None, None),
        make("Singing Lead + Flange", C3, "The lead tone with a slow, moderate flanger on top.", DFP, Some(d(7.0, 4.8, 1.0, 5.0, 1400.0, 2.0)), Some(f(4.0, 50.0, 0.15, 30.0)), None),
        make("Swirling Gain", C3, "Phaser BEFORE the distortion: the sweep modulates how hard the distortion is driven. Order matters here.", [2, 0, 1], Some(d(6.0, 4.3, 2.0, 2.0, 900.0, 1.0)), None, Some(ph(0.25, 85.0, 45.0, 8))),

        make("Eruption-style", C4, &s("Phased, singing crunch."), DFP, Some(d(4.5, 4.4, 0.0, 3.0, 1000.0, 2.0)), None, Some(ph(0.4, 65.0, 35.0, 4))),
        make("Unchained-style", C4, &s("Crunch with a strong flanger."), DFP, Some(d(5.0, 4.6, 1.0, 3.0, 1000.0, 2.0)), Some(f(3.0, 75.0, 0.3, 50.0)), None),
        make("Teen Spirit-style", C4, &s("Grunge wall with a light chorus-like shimmer."), DFP, Some(d(6.0, 4.3, 2.0, 2.0, 900.0, -1.0)), Some(f(8.0, 30.0, 0.4, 10.0)), None),
        make("Enter Sandman-style", C4, &s("Heavy, tight crunch riff tone."), DFP, Some(d(6.0, 4.4, 3.0, 0.0, 700.0, 2.0)), None, None),
        make("Master of Puppets-style", C4, &s("Scooped, tight thrash rhythm."), DFP, Some(d(7.0, 4.4, 3.0, -1.0, 650.0, 4.0)), None, None),
        make("Walk-style", C4, &s("Groove metal: big lows, aggressive upper mids."), DFP, Some(d(7.0, 4.1, 3.0, 3.0, 800.0, 3.0)), None, None),

        // ---- presets using the overdrive, chorus and reverb (default order: overdrive, dist, chorus, flanger, phaser, reverb)
        make6("Lush Chorus", C1, "Slow, wide chorus on a clean sound. Arpeggios, ballads, 80s clean.", DEF, None, None, None, None, Some(ch(0.8, 55.0, 60.0, 55.0)), None),
        make6("Small Room", C1, "Short, subtle reverb: puts the guitar in a room instead of a vacuum.", DEF, None, None, None, None, None, Some(rv(0.6, 5.0, 6.0, 22.0))),
        make6("Big Hall", C1, "Long, smooth hall tail with a little pre-delay so picking stays clear.", DEF, None, None, None, None, None, Some(rv(3.5, 25.0, 5.0, 35.0))),
        make6("Ambient Pad", C1, "Chorus into a slow 12-stage phaser into a long reverb. Let notes ring.", DEF, None, None, Some(ph(0.15, 80.0, 30.0, 12)), None, Some(ch(0.4, 60.0, 50.0, 50.0)), Some(rv(5.0, 40.0, 4.5, 45.0))),
        make6("Shoegaze Wash", C1, "Overdriven, chorused and drowned in a long reverb.", DEF, None, None, None, Some(od(6.0, 4.5, 5.8)), Some(ch(0.5, 70.0, 55.0, 60.0)), Some(rv(4.5, 30.0, 4.5, 45.0))),
        make6("Surf Splash", C1, "Bright, clean tone with a splashy plate-style reverb. Try the Jet Plane flanger in front of it.", DEF, None, None, None, None, None, Some(rv(1.6, 0.0, 8.0, 45.0))),

        make6("Tube-style Overdrive", C2, "Warm, dynamic overdrive with asymmetric clipping. Cleans up with the volume knob.", DEF, None, None, None, Some(od(5.0, 5.0, 5.6)), None, None),
        make6("Edge of Breakup", C2, "Barely overdriven: chords stay clean, hard picking bites.", DEF, None, None, None, Some(od(2.5, 6.0, 6.2)), None, None),
        make6("Boosted Crunch", C2, "Overdrive pushing the distortion into a tighter, more saturated crunch (overdrive first in the chain).", DEF, Some(d(4.0, 5.0, 0.0, 2.0, 900.0, 1.0)), None, None, Some(od(3.0, 6.0, 5.0)), None, None),
        make6("Stadium Lead", C2, "Overdriven lead with light chorus and a medium hall.", DEF, None, None, None, Some(od(6.5, 5.5, 5.0)), Some(ch(0.7, 35.0, 65.0, 30.0)), Some(rv(2.2, 20.0, 5.5, 22.0))),

        // ---- the MD-2 and ML-2 style pedals
        mega(make6("Mega Chug", C3, "MD-2 style: tight, bottom-heavy rhythm for palm mutes and low riffs.", DEF, None, None, None, None, None, None),
             Mega { dist: 6.0, boost: 3.0, tone: 5.0, bottom: 7.0, level: 4.2 }),
        mega(make6("Mega Lead", C3, "MD-2 with the gain boost up: huge sustain for solos.", DEF, None, None, None, None, None, None),
             Mega { dist: 7.0, boost: 7.0, tone: 6.5, bottom: 4.0, level: 4.7 }),
        mega(make6("Drop-Tuned Doom", C3, "MD-2 with the bottom all the way up and a dark tone: 7-string / drop-tuned weight.", DEF, None, None, None, None, None, None),
             Mega { dist: 7.0, boost: 2.0, tone: 3.5, bottom: 9.0, level: 3.6 }),
        core(make6("Metal Core Rhythm", C3, "ML-2 style: extreme gain with a sharp edge. Fast, tight riffing.", DEF, None, None, None, None, None, None),
             Core { dist: 6.0, low: 6.0, high: 5.0, level: 4.7 }),
        core(make6("Metal Core Scream", C3, "ML-2 with a lot of dist and the highs up: screaming, metallic lead.", DEF, None, None, None, None, None, None),
             Core { dist: 8.5, low: 4.0, high: 7.5, level: 4.8 }),
        core(make6("Tight Stack", C3, "An overdrive in front of the ML-2 tightens the low end before the extreme gain (overdrive, then ML-2).", DEF, None, None, None, Some(od(2.0, 6.0, 5.0)), None, None),
             Core { dist: 6.5, low: 5.0, high: 5.5, level: 4.8 }),

        // ---- the JB-2 style angry driver (two overdrives: Blues Driver side, Angry Charlie side)
        angry(make6("Blues Drive", C2, "JB-2, Blues Driver side alone: dynamic, touch-sensitive overdrive that cleans up with the volume knob.", DEF, None, None, None, None, None, None),
              Angry { mode: crate::jb2::MODE_BD, bd: (4.5, 5.5, 6.6), ac: (5.0, 5.0, 5.0) }),
        angry(make6("Charlie Crunch", C2, "JB-2, Angry Charlie side alone: tight, mid-forward crunch up to light distortion.", DEF, None, None, None, None, None, None),
              Angry { mode: crate::jb2::MODE_AC, bd: (4.0, 5.0, 5.0), ac: (5.0, 5.5, 4.9) }),
        angry(make6("Booster Stack", C2, "JB-2 in series: the Blues Driver side, level up, pushes the Angry Charlie side into singing sustain.", DEF, None, None, None, None, None, None),
              Angry { mode: crate::jb2::MODE_BD_AC, bd: (2.0, 5.5, 6.5), ac: (5.5, 5.5, 4.5) }),
        angry(make6("Parallel Grit", C2, "JB-2 with both sides side by side: the pick attack of one and the body of the other.", DEF, None, None, None, None, None, None),
              Angry { mode: crate::jb2::MODE_PARALLEL, bd: (4.5, 5.5, 5.2), ac: (4.5, 5.0, 4.7) }),

        // ---- the AC-3 style acoustic simulator
        acoustic(make6("Strummed Dreadnought", C5, "AC-3 standard mode: a bright, balanced steel-string strum with a touch of room.", DEF, None, None, None, None, None, None),
                 Acoustic { mode: crate::ac3::MODE_STANDARD, body: 5.0, top: 5.0, reverb: 2.0, level: 4.7 }),
        acoustic(make6("Big Jumbo", C5, "AC-3 jumbo mode with the body up: a big, boomy bass-rich acoustic for open chords.", DEF, None, None, None, None, None, None),
                 Acoustic { mode: crate::ac3::MODE_JUMBO, body: 6.5, top: 4.5, reverb: 2.5, level: 4.0 }),
        acoustic(make6("Sparkling Enhanced", C5, "AC-3 enhanced mode: extra air and sparkle for fingerpicking and arpeggios.", DEF, None, None, None, None, None, None),
                 Acoustic { mode: crate::ac3::MODE_ENHANCED, body: 4.5, top: 6.0, reverb: 3.5, level: 4.9 }),
        acoustic(make6("Piezo Pickup", C5, "AC-3 piezo mode: the thin, quacky direct-pickup sound that cuts through a band mix.", DEF, None, None, None, None, None, None),
                 Acoustic { mode: crate::ac3::MODE_PIEZO, body: 5.0, top: 5.0, reverb: 1.0, level: 4.4 }),
        acoustic(make6("Acoustic Ballad", C5, "AC-3 jumbo mode, wide chorus and a medium hall: a lush solo-acoustic ballad sound.", DEF, None, None, None, None, Some(ch(0.5, 40.0, 60.0, 35.0)), Some(rv(2.0, 20.0, 5.0, 20.0))),
                 Acoustic { mode: crate::ac3::MODE_JUMBO, body: 5.5, top: 5.0, reverb: 0.0, level: 4.7 }),
        // the four example settings of Boss's AC-3 manual (page 18); MODE, BODY, TOP and REVERB read off the pictures of the knobs
        // (about +/-0.3 on a 0-10 scale); LEVEL is balanced by my own calibration, the manual's LEVEL only balances on against off
        acoustic(make6("Finger Picking", C5, "Boss manual example (single coil, neck pickup): standard mode, everything at noon, a medium reverb.", DEF, None, None, None, None, None, None),
                 Acoustic { mode: crate::ac3::MODE_STANDARD, body: 5.0, top: 5.0, reverb: 5.0, level: 4.95 }),
        acoustic(make6("Solo Phrases", C5, "Boss manual example (single coil, neck pickup): enhance mode, body and top up, a generous reverb.", DEF, None, None, None, None, None, None),
                 Acoustic { mode: crate::ac3::MODE_ENHANCED, body: 6.6, top: 6.6, reverb: 6.8, level: 4.8 }),
        acoustic(make6("Chord Rhythm", C5, "Boss manual example (single coil, neck pickup): jumbo mode, everything at noon, almost no reverb.", DEF, None, None, None, None, None, None),
                 Acoustic { mode: crate::ac3::MODE_JUMBO, body: 5.0, top: 5.0, reverb: 0.3, level: 4.4 }),
        acoustic(make6("Humbucker Special", C5, "Boss manual example (humbucker, neck pickup): enhance mode, less body and a lot more top to open up a dark pickup.", DEF, None, None, None, None, None, None),
                 Acoustic { mode: crate::ac3::MODE_ENHANCED, body: 3.5, top: 8.3, reverb: 5.0, level: 5.1 }),

        // ---- the TS10 tube screamer (needs its model files; without them these presets are just their other pedals)
        screamer(make6("Screamer Blues", C2, "TS10 at its D10 capture with a touch of reverb: a warm, singing blues-rock drive that cleans up with the volume knob.", DEF, None, None, None, None, None, Some(rv(1.4, 10.0, 5.0, 12.0))),
                 Screamer { setting: 1, input: 5.0, tone: 5.0, level: 5.0 }),
        screamer(make6("Screamer Edge", C2, "TS10 (D10 capture) fed 6 dB softer, in a small room: it only just starts to clip when you dig in.", DEF, None, None, None, None, None, Some(rv(0.8, 5.0, 5.0, 8.0))),
                 Screamer { setting: 1, input: 3.0, tone: 5.5, level: 6.0 }),
        screamer(make6("Screamer Lead", C2, "TS10 at noon, hit 3 dB harder, with a hall behind it: a creamy mid-pushed lead.", DEF, None, None, None, None, None, Some(rv(2.0, 20.0, 5.0, 20.0))),
                 Screamer { setting: 0, input: 6.2, tone: 5.5, level: 5.0 }),
        screamer(make6("Tight Metal Boost", C3, "The classic trick: the TS10 as a low-gain, high-level boost (D9 L3 capture) in front of the MT-2 to tighten the low end.", DEF, Some(d(6.5, 4.2, 1.0, 1.0, 900.0, 2.0)), None, None, None, None, None),
                 Screamer { setting: 2, input: 5.0, tone: 5.0, level: 5.0 }),

        make6("Lead with Hall", C3, "The metal lead tone with a medium hall behind it.", DEF, Some(d(7.5, 4.1, 1.0, 6.0, 1600.0, 2.0)), None, None, None, None, Some(rv(1.8, 15.0, 5.0, 16.0))),
    ];
    let rank = |c: &str| [C1, C2, C3, C4, C5].iter().position(|x| *x == c).unwrap_or(9);
    list.sort_by_key(|p| rank(&p.category));   // stable: keeps the order inside each group
    list
}
