//! Lock-free mailbox between the UI thread (writes knobs, reads meters) and the audio thread.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub enum P {
    // distortion pedal
    Dist, Level, Low, Mid, MidFreq, High, Trim, Bypass,
    // flanger pedal
    FlManual, FlDepth, FlRate, FlRes, FlBypass,
    // phaser pedal
    PhRate, PhDepth, PhRes, PhStage, PhBypass,
    // tuner (taps the clean input; optionally mutes the output)
    TnRef, TnMute, TnBypass,
    // overdrive pedal
    OdDrive, OdTone, OdLevel, OdBypass,
    // chorus pedal
    ChRate, ChDepth, ChTone, ChLevel, ChBypass,
    // reverb pedal
    RvDecay, RvPre, RvTone, RvMix, RvBypass,
    // looper (RC-5 style): playback level of the loop
    LpLevel,
    // RC-5 rhythm section: tempo, volume, pattern, stopped(1)/running(0), quantize the loop to whole bars
    RhTempo, RhLevel, RhPattern, RhBypass, RhQuant,
    // MD-2 style mega distortion
    MdLevel, MdTone, MdBottom, MdDist, MdBoost, MdBypass,
    // ML-2 style metal core
    MlLevel, MlLow, MlHigh, MlDist, MlBypass,
    // JB-2 style angry driver: two overdrives (Blues Driver side "Bd", Angry Charlie side "Ac"), MODE picks how they connect
    JbMode, JbBdDrive, JbBdTone, JbBdLevel, JbAcDrive, JbAcTone, JbAcLevel, JbBypass,
    // NS-2 style noise suppressor: threshold, decay, mode (0 reduction / 1 mute), loop (1 = detects the guitar before the effects)
    NsThresh, NsDecay, NsMode, NsLoop, NsBypass,
    // AC-3 style acoustic simulator: mode (0 standard, 1 jumbo, 2 enhanced, 3 piezo), body, top, reverb, level
    Ac3Mode, Ac3Body, Ac3Top, Ac3Reverb, Ac3Level, Ac3Bypass,
    // TS10 style tube screamer (neural capture of a real Ibanez TS10): setting (0..2 = which capture), input gain, tone tilt, level
    TsSetting, TsInput, TsTone, TsLevel, TsBypass,
    // OD-3: 1 = play the neural captures of the real pedal when their files are found (DRIVE picks the capture), 0 = always the built-in overdrive
    OdNeural,
    // AMP and CAB (neural models picked at run time, the last two stages): bypass, amp input gain, level, cab bypass, level; AUTO LEVEL (1 = every model is brought to the same loudness)
    AmpBypass, AmpInput, AmpLevel, CabBypass, CabLevel, RigNorm,
    // GE-7 style graphic equalizer: bypass, seven sliders (100 Hz .. 6.4 kHz, 0.5 = flat, +-15 dB), level (0.5 = 0 dB, +-15 dB)
    GeBypass, Ge100, Ge200, Ge400, Ge800, Ge1600, Ge3200, Ge6400, GeLevel,
    // Dynamic EQ: bypass, then per band (1 low, 2 mid, 3 high) frequency, threshold, gain; then attack and release of the detectors
    DqBypass, Dq1Freq, Dq1Thresh, Dq1Gain, Dq2Freq, Dq2Thresh, Dq2Gain, Dq3Freq, Dq3Thresh, Dq3Gain, DqAttack, DqRelease,
    // MT-2: 1 = play the neural captures of the real pedal when their files are found (0 = always the built-in distortion); which voicing (group of captures)
    MtNeural, MtVoicing,
    // JB-2: 1 = play the neural captures of the real pedal when their files are found (0 = always the built-in circuits)
    JbNeural,
    TsNeural,
    // AC-3: 1 = play the neural models of the real pedal when their files are found (0 = always the EQ voicing)
    Ac3Neural,
}

/// The fourteen reorderable effects. `chain_order()` is a permutation of these ids, first = nearest the guitar.
/// (The RC-5 looper is not in this list: it is always the last stage, right before the output.)
pub const FX_DIST: usize = 0;
pub const FX_FLANGER: usize = 1;
pub const FX_PHASER: usize = 2;
pub const FX_OVERDRIVE: usize = 3;
pub const FX_CHORUS: usize = 4;
pub const FX_REVERB: usize = 5;
pub const FX_MD2: usize = 6;
pub const FX_ML2: usize = 7;
pub const FX_JB2: usize = 8;
pub const FX_NS2: usize = 9;
pub const FX_AC3: usize = 10;
pub const FX_TS10: usize = 11;
pub const FX_GE7: usize = 12;
pub const FX_DYNEQ: usize = 13;
pub const FX_COUNT: usize = 14;
pub const FX_NAMES: [&str; FX_COUNT] = ["dist", "flanger", "phaser", "overdrive", "chorus", "reverb", "md2", "ml2", "jb2", "ns2", "ac3", "ts10", "ge7", "dyneq"];
pub type Chain = [usize; FX_COUNT];
pub const DEFAULT_CHAIN: Chain = [FX_GE7, FX_DYNEQ, FX_AC3, FX_OVERDRIVE, FX_TS10, FX_JB2, FX_DIST, FX_MD2, FX_ML2, FX_NS2, FX_CHORUS, FX_FLANGER, FX_PHASER, FX_REVERB];

pub fn is_permutation(o: Chain) -> bool { (0..FX_COUNT).all(|id| o.contains(&id)) }

/// A six-effect order (the board before the MD-2 and ML-2 existed) -> eight effects: the two new distortions go right
/// after the MT-2 distortion.
pub fn expand6(o: [usize; 6]) -> [usize; 8] {
    let mut v = Vec::with_capacity(8);
    for id in o { v.push(id); if id == FX_DIST { v.push(FX_MD2); v.push(FX_ML2); } }
    v.try_into().expect("8 effects")
}

/// An eight-effect order (before the JB-2 and NS-2 existed) -> ten effects: the JB-2 goes right after the OD-3
/// overdrive, the NS-2 right after the ML-2 (so it cleans up the distortion pedals before it).
pub fn expand8(o: [usize; 8]) -> [usize; 10] {
    let mut v = Vec::with_capacity(10);
    for id in o {
        v.push(id);
        if id == FX_OVERDRIVE { v.push(FX_JB2); }
        if id == FX_ML2 { v.push(FX_NS2); }
    }
    v.try_into().expect("10 effects")
}

/// A ten-effect order (before the AC-3 existed) -> eleven effects: the acoustic simulator goes first, nearest the guitar.
pub fn expand10(o: [usize; 10]) -> [usize; 11] {
    let mut v = vec![FX_AC3];
    v.extend(o);
    v.try_into().expect("11 effects")
}

/// An eleven-effect order (before the TS10 existed) -> twelve effects: the tube screamer goes right after the OD-3 overdrive.
pub fn expand11(o: [usize; 11]) -> [usize; 12] {
    let mut v = Vec::with_capacity(12);
    for id in o { v.push(id); if id == FX_OVERDRIVE { v.push(FX_TS10); } }
    v.try_into().expect("12 effects")
}

/// A twelve-effect order (before the GE-7 existed) -> thirteen effects: the equalizer goes first, nearest the guitar
/// (cutting the highs before a distortion is what tames finger noise; move it wherever you like).
pub fn expand12(o: [usize; 12]) -> [usize; 13] {
    let mut v = vec![FX_GE7];
    v.extend(o);
    v.try_into().expect("13 effects")
}

/// A thirteen-effect order (before the dynamic EQ existed) -> fourteen effects: the dynamic EQ goes right after the GE-7.
pub fn expand13(o: [usize; 13]) -> Chain {
    let mut v = Vec::with_capacity(14);
    for id in o { v.push(id); if id == FX_GE7 { v.push(FX_DYNEQ); } }
    v.try_into().expect("14 effects")
}

/// Order of the first three pedals (the original board: dist/flanger/phaser) -> full chain: overdrive up front,
/// chorus just before the first modulation pedal, reverb last. Used for old saved orders and presets.
pub fn legacy_chain(o: [usize; 3]) -> Chain {
    let mut v = vec![FX_OVERDRIVE];
    let mut chorus_done = false;
    for id in o {
        if !chorus_done && (id == FX_FLANGER || id == FX_PHASER) { v.push(FX_CHORUS); chorus_done = true; }
        v.push(id);
    }
    if !chorus_done { v.push(FX_CHORUS); }
    v.push(FX_REVERB);
    expand13(expand12(expand11(expand10(expand8(expand6(v.try_into().expect("6 effects")))))))
}

/// "overdrive,dist,..." -> order. Accepts all fourteen names, the thirteen names of the previous version (the dynamic EQ goes after the GE-7), the twelve names of the previous version (the GE-7 goes first), the eleven names of the previous version (the TS10 goes after the overdrive), the ten names of the previous version (the AC-3 goes first), the eight names of the previous version (the JB-2 and NS-2 are
/// put next to the overdrive and the ML-2), the six names before that, or the old three-name form ("dist,phaser,flanger").
/// `None` unless each effect is named exactly once.
pub fn parse_chain(text: &str) -> Option<Chain> {
    let ids: Vec<usize> = text.split(',').map(|t| FX_NAMES.iter().position(|n| *n == t.trim())).collect::<Option<_>>()?;
    match ids.len() {
        FX_COUNT => { let o: Chain = ids.try_into().ok()?; is_permutation(o).then_some(o) }
        13 => {
            let o: [usize; 13] = ids.try_into().ok()?;
            (0..13).all(|id| o.contains(&id)).then(|| expand13(o))
        }
        12 => {
            let o: [usize; 12] = ids.try_into().ok()?;
            (0..12).all(|id| o.contains(&id)).then(|| expand13(expand12(o)))
        }
        11 => {
            let o: [usize; 11] = ids.try_into().ok()?;
            (0..11).all(|id| o.contains(&id)).then(|| expand13(expand12(expand11(o))))
        }
        10 => {
            let o: [usize; 10] = ids.try_into().ok()?;
            (0..10).all(|id| o.contains(&id)).then(|| expand13(expand12(expand11(expand10(o)))))
        }
        8 => {
            let o: [usize; 8] = ids.try_into().ok()?;
            (0..8).all(|id| o.contains(&id)).then(|| expand13(expand12(expand11(expand10(expand8(o))))))
        }
        6 => {
            let o: [usize; 6] = ids.try_into().ok()?;
            (0..6).all(|id| o.contains(&id)).then(|| expand13(expand12(expand11(expand10(expand8(expand6(o)))))))
        }
        3 => {
            let o: [usize; 3] = ids.try_into().ok()?;
            (0..3).all(|id| o.contains(&id)).then(|| legacy_chain(o))
        }
        _ => None,
    }
}
pub fn format_chain(o: Chain) -> String { o.iter().map(|i| FX_NAMES[*i]).collect::<Vec<_>>().join(",") }
/// Move the effect at slot `pos` one slot towards the output (`+1`) or the guitar (`-1`); out-of-range moves do nothing.
pub fn moved(o: Chain, pos: usize, dir: i32) -> Chain {
    let to = pos as i32 + dir;
    if pos >= FX_COUNT || !(0..FX_COUNT as i32).contains(&to) { return o; }
    let mut r = o;
    r.swap(pos, to as usize);
    r
}
fn pack_chain(o: Chain) -> u64 { o.iter().enumerate().fold(0u64, |a, (i, id)| a | (*id as u64) << (4 * i)) }
fn unpack_chain(v: u64) -> Chain { std::array::from_fn(|i| (v >> (4 * i) & 15) as usize) }

pub const COUNT: usize = 109;
pub const ALL: [P; COUNT] = [
    P::Dist, P::Level, P::Low, P::Mid, P::MidFreq, P::High, P::Trim, P::Bypass,
    P::FlManual, P::FlDepth, P::FlRate, P::FlRes, P::FlBypass,
    P::PhRate, P::PhDepth, P::PhRes, P::PhStage, P::PhBypass,
    P::TnRef, P::TnMute, P::TnBypass,
    P::OdDrive, P::OdTone, P::OdLevel, P::OdBypass,
    P::ChRate, P::ChDepth, P::ChTone, P::ChLevel, P::ChBypass,
    P::RvDecay, P::RvPre, P::RvTone, P::RvMix, P::RvBypass,
    P::LpLevel,
    P::RhTempo, P::RhLevel, P::RhPattern, P::RhBypass, P::RhQuant,
    P::MdLevel, P::MdTone, P::MdBottom, P::MdDist, P::MdBoost, P::MdBypass,
    P::MlLevel, P::MlLow, P::MlHigh, P::MlDist, P::MlBypass,
    P::JbMode, P::JbBdDrive, P::JbBdTone, P::JbBdLevel, P::JbAcDrive, P::JbAcTone, P::JbAcLevel, P::JbBypass,
    P::NsThresh, P::NsDecay, P::NsMode, P::NsLoop, P::NsBypass,
    P::Ac3Mode, P::Ac3Body, P::Ac3Top, P::Ac3Reverb, P::Ac3Level, P::Ac3Bypass,
    P::TsSetting, P::TsInput, P::TsTone, P::TsLevel, P::TsBypass,
    P::OdNeural,
    P::AmpBypass, P::AmpInput, P::AmpLevel, P::CabBypass, P::CabLevel, P::RigNorm,
    P::GeBypass, P::Ge100, P::Ge200, P::Ge400, P::Ge800, P::Ge1600, P::Ge3200, P::Ge6400, P::GeLevel,
    P::DqBypass, P::Dq1Freq, P::Dq1Thresh, P::Dq1Gain, P::Dq2Freq, P::Dq2Thresh, P::Dq2Gain, P::Dq3Freq, P::Dq3Thresh, P::Dq3Gain, P::DqAttack, P::DqRelease,
    P::MtNeural, P::MtVoicing, P::JbNeural, P::TsNeural, P::Ac3Neural,
];

impl P {
    pub fn key(self) -> &'static str {
        match self {
            P::Dist => "dist", P::Level => "level", P::Low => "low", P::Mid => "mid", P::MidFreq => "midFreq",
            P::High => "high", P::Trim => "trim", P::Bypass => "bypass",
            P::FlManual => "flManual", P::FlDepth => "flDepth", P::FlRate => "flRate", P::FlRes => "flRes", P::FlBypass => "flBypass",
            P::PhRate => "phRate", P::PhDepth => "phDepth", P::PhRes => "phRes", P::PhStage => "phStage", P::PhBypass => "phBypass",
            P::TnRef => "tnRef", P::TnMute => "tnMute", P::TnBypass => "tnBypass",
            P::OdDrive => "odDrive", P::OdTone => "odTone", P::OdLevel => "odLevel", P::OdBypass => "odBypass",
            P::ChRate => "chRate", P::ChDepth => "chDepth", P::ChTone => "chTone", P::ChLevel => "chLevel", P::ChBypass => "chBypass",
            P::RvDecay => "rvDecay", P::RvPre => "rvPre", P::RvTone => "rvTone", P::RvMix => "rvMix", P::RvBypass => "rvBypass",
            P::LpLevel => "lpLevel",
            P::RhTempo => "rhTempo", P::RhLevel => "rhLevel", P::RhPattern => "rhPattern", P::RhBypass => "rhBypass", P::RhQuant => "rhQuant",
            P::MdLevel => "mdLevel", P::MdTone => "mdTone", P::MdBottom => "mdBottom", P::MdDist => "mdDist", P::MdBoost => "mdBoost", P::MdBypass => "mdBypass",
            P::MlLevel => "mlLevel", P::MlLow => "mlLow", P::MlHigh => "mlHigh", P::MlDist => "mlDist", P::MlBypass => "mlBypass",
            P::JbMode => "jbMode", P::JbBdDrive => "jbBdDrive", P::JbBdTone => "jbBdTone", P::JbBdLevel => "jbBdLevel",
            P::JbAcDrive => "jbAcDrive", P::JbAcTone => "jbAcTone", P::JbAcLevel => "jbAcLevel", P::JbBypass => "jbBypass",
            P::NsThresh => "nsThresh", P::NsDecay => "nsDecay", P::NsMode => "nsMode", P::NsLoop => "nsLoop", P::NsBypass => "nsBypass",
            P::Ac3Mode => "ac3Mode", P::Ac3Body => "ac3Body", P::Ac3Top => "ac3Top", P::Ac3Reverb => "ac3Reverb", P::Ac3Level => "ac3Level", P::Ac3Bypass => "ac3Bypass",
            P::TsSetting => "tsSetting", P::TsInput => "tsInput", P::TsTone => "tsTone", P::TsLevel => "tsLevel", P::TsBypass => "tsBypass",
            P::OdNeural => "odNeural",
            P::AmpBypass => "ampBypass", P::AmpInput => "ampInput", P::AmpLevel => "ampLevel", P::CabBypass => "cabBypass", P::CabLevel => "cabLevel", P::RigNorm => "rigNorm",
            P::GeBypass => "geBypass", P::Ge100 => "ge100", P::Ge200 => "ge200", P::Ge400 => "ge400", P::Ge800 => "ge800",
            P::Ge1600 => "ge1600", P::Ge3200 => "ge3200", P::Ge6400 => "ge6400", P::GeLevel => "geLevel",
            P::DqBypass => "dqBypass", P::Dq1Freq => "dq1Freq", P::Dq1Thresh => "dq1Thresh", P::Dq1Gain => "dq1Gain",
            P::Dq2Freq => "dq2Freq", P::Dq2Thresh => "dq2Thresh", P::Dq2Gain => "dq2Gain",
            P::Dq3Freq => "dq3Freq", P::Dq3Thresh => "dq3Thresh", P::Dq3Gain => "dq3Gain", P::DqAttack => "dqAttack", P::DqRelease => "dqRelease",
            P::MtNeural => "mtNeural", P::MtVoicing => "mtVoicing", P::JbNeural => "jbNeural", P::TsNeural => "tsNeural", P::Ac3Neural => "ac3Neural",
        }
    }
    pub fn default_value(self) -> f64 {
        match self {
            P::Dist => 0.6, P::Trim => 0.4, P::Bypass => 0.0,
            // flanger starts switched OFF (bypass = 1) so the app sounds as before until you stomp it on
            P::FlManual => 0.5, P::FlDepth => 0.7, P::FlRate => 0.4, P::FlRes => 0.4, P::FlBypass => 1.0,
            P::PhRate => 0.35, P::PhDepth => 0.8, P::PhRes => 0.35, P::PhStage => 0.5, P::PhBypass => 1.0,
            // tuner: A4 = 440 Hz, mute while tuning, starts OFF
            P::TnRef => 0.5, P::TnMute => 1.0, P::TnBypass => 1.0,
            // new pedals also start OFF
            P::OdDrive => 0.4, P::OdTone => 0.5, P::OdLevel => 0.5, P::OdBypass => 1.0,
            P::ChRate => 0.3, P::ChDepth => 0.5, P::ChTone => 0.6, P::ChLevel => 0.5, P::ChBypass => 1.0,
            P::RvDecay => 0.45, P::RvPre => 0.15, P::RvTone => 0.55, P::RvMix => 0.3, P::RvBypass => 1.0,
            P::LpLevel => 0.8,
            // rhythm: 120 BPM, "Rock Basic", stopped, loops are quantized to bars
            P::RhTempo => crate::rhythm::tempo_of(120.0), P::RhLevel => 0.5, P::RhPattern => crate::rhythm::pattern_value(1),
            P::RhBypass => 1.0, P::RhQuant => 1.0,
            // MD-2 and ML-2 start OFF too
            P::MdLevel => 0.5, P::MdTone => 0.5, P::MdBottom => 0.5, P::MdDist => 0.5, P::MdBoost => 0.3, P::MdBypass => 1.0,
            P::MlLevel => 0.5, P::MlLow => 0.5, P::MlHigh => 0.5, P::MlDist => 0.6, P::MlBypass => 1.0,
            // JB-2: starts on the Blues Driver side alone; NS-2: reduction mode, detecting the guitar (the "loop" way of using it)
            P::JbMode => 0.0, P::JbBdDrive => 0.4, P::JbBdTone => 0.5, P::JbBdLevel => 0.5, P::JbAcDrive => 0.5, P::JbAcTone => 0.5, P::JbAcLevel => 0.5, P::JbBypass => 1.0,
            P::NsThresh => 0.35, P::NsDecay => 0.4, P::NsMode => 0.0, P::NsLoop => 1.0, P::NsBypass => 1.0,
            // AC-3: standard mode, a little reverb
            P::Ac3Mode => 0.0, P::Ac3Body => 0.5, P::Ac3Top => 0.5, P::Ac3Reverb => 0.2, P::Ac3Level => 0.5, P::Ac3Bypass => 1.0,
            // TS10: the all-12-o'clock capture, input 0 dB, tone neutral
            P::TsSetting => 0.0, P::TsInput => 0.5, P::TsTone => 0.5, P::TsLevel => 0.5, P::TsBypass => 1.0,
            // OD-3: use the captures if they are there
            P::OdNeural => 1.0,
            // AMP / CAB start OFF, input 0 dB, level as the model comes, AUTO LEVEL on
            P::AmpBypass => 1.0, P::CabBypass => 1.0, P::RigNorm => 1.0,
            // GE-7: off, every slider flat (0.5 = 0 dB)
            P::GeBypass => 1.0,
            // Dynamic EQ: off. Band 1 at 250 Hz and band 2 at 1.2 kHz flat; band 3 at 5 kHz set to cut 9 dB when its band passes -36 dB (the squeak setting); attack 2 ms, release 100 ms
            P::DqBypass => 1.0,
            P::Dq1Freq => crate::dyneq::freq_value(0, 250.0), P::Dq1Thresh => crate::dyneq::thresh_value(-30.0), P::Dq1Gain => crate::dyneq::gain_value(0.0),
            P::Dq2Freq => crate::dyneq::freq_value(1, 1200.0), P::Dq2Thresh => crate::dyneq::thresh_value(-30.0), P::Dq2Gain => crate::dyneq::gain_value(0.0),
            P::Dq3Freq => crate::dyneq::freq_value(2, 5000.0), P::Dq3Thresh => crate::dyneq::thresh_value(-36.0), P::Dq3Gain => crate::dyneq::gain_value(-9.0),
            P::DqAttack => crate::dyneq::attack_value(2.0), P::DqRelease => crate::dyneq::release_value(100.0),
            // MT-2: use the captures if they are there, starting with the all-noon voicing
            P::MtNeural => 1.0, P::MtVoicing => 0.0, P::JbNeural => 1.0, P::TsNeural => 1.0, P::Ac3Neural => 1.0,
            _ => 0.5,
        }
    }
    /// On/off switches are not remembered between sessions; knobs are.
    pub fn is_switch(self) -> bool { matches!(self, P::Bypass | P::FlBypass | P::PhBypass | P::TnBypass | P::OdBypass | P::ChBypass | P::RvBypass | P::RhBypass | P::MdBypass | P::MlBypass | P::JbBypass | P::NsBypass | P::Ac3Bypass | P::TsBypass | P::AmpBypass | P::CabBypass | P::GeBypass | P::DqBypass) }
}

pub struct Params {
    vals: [AtomicU64; COUNT],
    /// Peak meters: the audio thread raises them, the UI swaps them back to zero.
    pub peak_in: AtomicU64,
    pub peak_out: AtomicU64,
    /// Tuner result (written by the analysis thread): detected frequency in Hz, 0 = nothing detected.
    pub tuner_hz: AtomicU64,
    pub tuner_clarity: AtomicU64,
    /// Gain reduction of the NS-2 in dB (positive): the audio thread raises it, the UI takes it (for the REDUCTION lamp).
    pub ns_reduction: AtomicU64,
    /// Dynamic EQ, per band, for the screen: the biggest gain change in dB (absolute value) and the loudest detector level (dB + `dyneq::LEVEL_OFFSET`) since the UI last took them.
    pub dq_gain: [AtomicU64; 3],
    pub dq_level: [AtomicU64; 3],
    /// Order of the effects (packed permutation, 4 bits each); see `chain_order`.
    chain: AtomicU64,
    /// Commands to, and status from, the RC-5 looper.
    pub looper: crate::looper::Link,
    /// The AMP and the CAB: neural models loaded at run time (see rig.rs).
    pub amp: Arc<crate::rig::ModelSlot>,
    pub cab: Arc<crate::rig::ModelSlot>,
}

impl Params {
    pub fn new() -> Self {
        Params {
            vals: std::array::from_fn(|i| AtomicU64::new(ALL[i].default_value().to_bits())),
            peak_in: AtomicU64::new(0),
            peak_out: AtomicU64::new(0),
            tuner_hz: AtomicU64::new(0),
            tuner_clarity: AtomicU64::new(0),
            ns_reduction: AtomicU64::new(0),
            dq_gain: std::array::from_fn(|_| AtomicU64::new(0)),
            dq_level: std::array::from_fn(|_| AtomicU64::new(0)),
            chain: AtomicU64::new(pack_chain(DEFAULT_CHAIN)),
            looper: crate::looper::Link::new(),
            amp: Arc::new(crate::rig::ModelSlot::new()),
            cab: Arc::new(crate::rig::ModelSlot::new()),
        }
    }
    #[inline] pub fn get(&self, p: P) -> f64 { f64::from_bits(self.vals[p as usize].load(Relaxed)) }
    #[inline] pub fn set(&self, p: P, v: f64) { self.vals[p as usize].store(v.to_bits(), Relaxed) }
    /// Current effect order (always a valid permutation).
    pub fn chain_order(&self) -> Chain {
        let o = unpack_chain(self.chain.load(Relaxed));
        if is_permutation(o) { o } else { DEFAULT_CHAIN }
    }
    /// Ignored unless `o` is a permutation of the effect ids.
    pub fn set_chain_order(&self, o: Chain) { if is_permutation(o) { self.chain.store(pack_chain(o), Relaxed) } }
    pub fn raise(slot: &AtomicU64, v: f64) {
        if v > f64::from_bits(slot.load(Relaxed)) { slot.store(v.to_bits(), Relaxed) }
    }
    pub fn take(slot: &AtomicU64) -> f64 { f64::from_bits(slot.swap(0, Relaxed)) }
}

impl Default for Params { fn default() -> Self { Self::new() } }
