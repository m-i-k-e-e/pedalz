//! Neural Amp Modeler (".nam") inference. This file holds the fast engine for the small pedal captures (AC-3, TS10, OD-3): a WaveNet with one layer
//! array of 3 or 8 channels, no gating, no FiLM, a plain 1x1 residual projection, and a causal convolution head (what the TONE3000 pedal files use).
//! Any other WaveNet (amps and cabinets: several layer arrays, gating...) and the LSTM are run by the general engine in `namgen.rs`; what neither knows
//! is refused with a message instead of being run wrongly.
//!
//! The file format and the layer maths follow the open-source NeuralAmpModelerCore (MIT, (c) Steven Atkinson): flat weight vector in the
//! order rechannel 1x1 -> per layer {dilated conv (out, in, tap), bias; input mixin 1x1 (no bias); layer 1x1 + bias} -> head conv + bias ->
//! head_scale. Per layer: z = act(conv(h) + mixin(x)); head += z; h = h + layer1x1(z). The output is head_scale * headconv(head).
//! Version-0.7.0 files from TONE3000 are a "SlimmableContainer" holding a small ("lite", 3 channels) and a bigger ("full", 8 channels)
//! WaveNet; `Quality` picks one.
//!
//! Processing is sample by sample with one ring buffer of history per layer, so there is no block size and **no latency** (the model
//! is causal), but a model needs about its receptive field (~130 ms) of input before its memory is complete.
//!
//! The model files are not part of this program (their licence forbids redistributing them); see the README for where they go.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Quality { Lite, Full }

#[derive(Clone, Copy, Debug)]
pub(crate) enum Act { Leaky(f32), Relu, Tanh, Sigmoid, Silu, HardTanh, Softsign }

impl Act {
    pub(crate) fn parse(v: &Value) -> Result<Act, String> {
        let (name, slope) = match v {
            Value::String(s) => (s.as_str(), None),
            Value::Object(o) => (o.get("type").and_then(|t| t.as_str()).ok_or("activation without a type")?, o.get("negative_slope").and_then(|x| x.as_f64())),
            _ => return Err("bad activation".into()),
        };
        Ok(match name {
            "LeakyReLU" => Act::Leaky(slope.unwrap_or(0.01) as f32),
            "ReLU" => Act::Relu,
            "Tanh" | "Fasttanh" => Act::Tanh,
            "Sigmoid" => Act::Sigmoid,
            "SiLU" => Act::Silu,
            "Hardtanh" => Act::HardTanh,
            "Softsign" => Act::Softsign,
            other => return Err(format!("unsupported activation {other:?}")),
        })
    }
    #[inline(always)]
    pub(crate) fn apply(self, x: f32) -> f32 {
        match self {
            Act::Leaky(s) => if x > 0.0 { x } else { s * x },
            Act::Relu => x.max(0.0),
            Act::Tanh => x.tanh(),
            Act::Sigmoid => 1.0 / (1.0 + (-x).exp()),
            Act::Silu => x / (1.0 + (-x).exp()),
            Act::HardTanh => x.clamp(-1.0, 1.0),
            Act::Softsign => x / (1.0 + x.abs()),
        }
    }
}

#[derive(Clone)]
struct Layer<const C: usize> {
    k: usize, d: usize,
    w: Vec<[[f32; C]; C]>,        // [tap][in][out]
    b: [f32; C],
    mix: [f32; C],                // input mixin (condition = the input sample)
    l1: [[f32; C]; C],            // [in][out]
    l1b: [f32; C],
    act: Act,
    ring: Vec<[f32; C]>, mask: usize, pos: usize,
}

#[derive(Clone)]
struct Wavenet<const C: usize> {
    re: [f32; C],
    layers: Vec<Layer<C>>,
    hw: Vec<[f32; C]>,            // head conv [tap][in]
    hb: f32,
    hist: Vec<[f32; C]>, hmask: usize, hpos: usize,
    scale: f32,
}

impl<const C: usize> Wavenet<C> {
    fn build(cfg: &Value, weights: &[f32]) -> Result<Self, String> {
        let layers_json = cfg.get("layers").and_then(|l| l.as_array()).ok_or("config has no layers")?;
        if layers_json.len() != 1 { return Err(format!("{} layer arrays (only 1 is supported)", layers_json.len())); }
        if !cfg.get("head").map_or(true, |h| h.is_null()) { return Err("a post-stack head is not supported".into()); }
        let l = &layers_json[0];
        let geti = |key: &str| l.get(key).and_then(|v| v.as_u64()).map(|v| v as usize);
        let channels = geti("channels").ok_or("no channels")?;
        let bottleneck = geti("bottleneck").unwrap_or(channels);
        if channels != C || bottleneck != C { return Err(format!("{channels} channels / bottleneck {bottleneck}, expected {C}")); }
        if geti("input_size") != Some(1) || geti("condition_size") != Some(1) { return Err("only mono input and condition are supported".into()); }
        for key in ["groups_input", "groups_input_mixin"] { if geti(key).unwrap_or(1) != 1 { return Err(format!("{key} > 1 is not supported")); } }
        let active = |key: &str| l.get(key).map_or(false, |o| o.get("active").and_then(|a| a.as_bool()).unwrap_or(true) && !o.is_null() && o != &Value::Bool(false));
        for key in ["head1x1", "conv_pre_film", "conv_post_film", "input_mixin_pre_film", "input_mixin_post_film", "activation_pre_film", "activation_post_film", "layer1x1_post_film", "head1x1_post_film"] {
            if active(key) { return Err(format!("{key} is not supported")); }
        }
        if let Some(l1) = l.get("layer1x1") { if l1.get("active").and_then(|a| a.as_bool()) == Some(false) { return Err("layer1x1 inactive is not supported".into()); }
                                              if l1.get("groups").and_then(|g| g.as_u64()).unwrap_or(1) != 1 { return Err("grouped layer1x1 is not supported".into()); } }
        let dil: Vec<usize> = l.get("dilations").and_then(|d| d.as_array()).ok_or("no dilations")?.iter().map(|v| v.as_u64().unwrap_or(0) as usize).collect();
        let ks: Vec<usize> = match (l.get("kernel_sizes").and_then(|k| k.as_array()), geti("kernel_size")) {
            (Some(a), _) => a.iter().map(|v| v.as_u64().unwrap_or(0) as usize).collect(),
            (None, Some(k)) => vec![k; dil.len()],
            _ => return Err("no kernel size".into()),
        };
        if ks.len() != dil.len() || dil.is_empty() || dil.iter().any(|&d| d == 0) || ks.iter().any(|&k| k == 0) { return Err("bad dilations / kernel sizes".into()); }
        if let Some(g) = l.get("gating_mode") {
            let all_none = match g { Value::String(s) => s == "none", Value::Array(a) => a.iter().all(|x| x.as_str() == Some("none")), Value::Null => true, _ => false };
            if !all_none { return Err("gated layers are not supported".into()); }
        }
        if l.get("gated").and_then(|g| g.as_bool()) == Some(true) { return Err("gated layers are not supported".into()); }
        let acts: Vec<Act> = match l.get("activation") {
            Some(Value::Array(a)) => { if a.len() != dil.len() { return Err("activation list length".into()); } a.iter().map(Act::parse).collect::<Result<_, _>>()? }
            Some(v) => vec![Act::parse(v)?; dil.len()],
            None => return Err("no activation".into()),
        };
        let head = l.get("head").filter(|h| !h.is_null()).ok_or("layer array without a head")?;
        let hk = head.get("kernel_size").and_then(|k| k.as_u64()).ok_or("head kernel size")? as usize;
        if head.get("out_channels").and_then(|k| k.as_u64()) != Some(1) { return Err("head must have one output channel".into()); }
        if head.get("bias").and_then(|b| b.as_bool()) != Some(true) { return Err("head without bias is not supported".into()); }
        if head.get("head_dilation").and_then(|d| d.as_u64()).unwrap_or(1) != 1 { return Err("head dilation is not supported".into()); }
        if hk == 0 || hk > 4096 { return Err("bad head kernel size".into()); }

        let mut it = weights.iter().copied();
        let mut next = || it.next().ok_or_else(|| "the weights ran out (file does not match its config)".to_string());
        let mut re = [0.0f32; C];
        for o in 0..C { re[o] = next()?; }
        let mut layers = Vec::with_capacity(dil.len());
        for (idx, (&k, &d)) in ks.iter().zip(&dil).enumerate() {
            let mut w = vec![[[0.0f32; C]; C]; k];
            for o in 0..C { for i in 0..C { for t in 0..k { w[t][i][o] = next()?; } } }
            let mut b = [0.0f32; C]; for o in 0..C { b[o] = next()?; }
            let mut mix = [0.0f32; C]; for o in 0..C { mix[o] = next()?; }
            let mut l1 = [[0.0f32; C]; C];
            for c in 0..C { for bb in 0..C { l1[bb][c] = next()?; } }
            let mut l1b = [0.0f32; C]; for c in 0..C { l1b[c] = next()?; }
            let size = ((k - 1) * d + 1).next_power_of_two();
            layers.push(Layer { k, d, w, b, mix, l1, l1b, act: acts[idx], ring: vec![[0.0; C]; size], mask: size - 1, pos: 0 });
        }
        let mut hw = vec![[0.0f32; C]; hk];
        for i in 0..C { for t in 0..hk { hw[t][i] = next()?; } }
        let hb = next()?;
        let scale = next()?;
        if it.next().is_some() { return Err("more weights than the config needs".into()); }
        let hsize = hk.next_power_of_two();
        Ok(Wavenet { re, layers, hw, hb, hist: vec![[0.0; C]; hsize], hmask: hsize - 1, hpos: 0, scale })
    }

    /// Copy the whole state (history only; the weights are the same) from another instance of the same network, without allocating.
    fn restore(&mut self, src: &Self) {
        for (l, s) in self.layers.iter_mut().zip(&src.layers) { l.ring.copy_from_slice(&s.ring); l.pos = s.pos; }
        self.hist.copy_from_slice(&src.hist);
        self.hpos = src.hpos;
    }

    fn reset(&mut self) {
        for l in &mut self.layers { for r in &mut l.ring { *r = [0.0; C]; } l.pos = 0; }
        for r in &mut self.hist { *r = [0.0; C]; }
        self.hpos = 0;
    }

    #[inline(always)]
    fn tick(&mut self, x: f32) -> f32 {
        let mut h = [0.0f32; C];
        for c in 0..C { h[c] = self.re[c] * x; }
        let mut acc = [0.0f32; C];
        for l in self.layers.iter_mut() {
            l.ring[l.pos & l.mask] = h;
            let mut z = l.b;
            for t in 0..l.k {
                let xin = &l.ring[l.pos.wrapping_sub(l.d * (l.k - 1 - t)) & l.mask];
                let wt = &l.w[t];
                for i in 0..C { let xi = xin[i]; for o in 0..C { z[o] += wt[i][o] * xi; } }
            }
            for o in 0..C { z[o] = l.act.apply(z[o] + l.mix[o] * x); acc[o] += z[o]; }
            let mut out = l.l1b;
            for b in 0..C { let zb = z[b]; for c in 0..C { out[c] += l.l1[b][c] * zb; } }
            for c in 0..C { h[c] += out[c]; }
            l.pos = l.pos.wrapping_add(1);
        }
        self.hist[self.hpos & self.hmask] = acc;
        let hk = self.hw.len();
        let mut y = self.hb;
        for t in 0..hk {
            let a = &self.hist[self.hpos.wrapping_sub(hk - 1 - t) & self.hmask];
            let w = &self.hw[t];
            for i in 0..C { y += w[i] * a[i]; }
        }
        self.hpos = self.hpos.wrapping_add(1);
        y * self.scale
    }
}

#[derive(Clone)]
enum Net { C3(Box<Wavenet<3>>), C8(Box<Wavenet<8>>), Gen(Box<crate::namgen::Gen>) }

/// One loaded model: a WaveNet plus the numbers from the file's metadata.
#[derive(Clone)]
pub struct NamModel { net: Net, pub name: String, pub sample_rate: f64, pub loudness: Option<f64>, pub quality: Quality, pub receptive_field: usize }

impl std::fmt::Debug for NamModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NamModel({:?}, {:?}, {} multiply-adds per sample)", self.name, self.quality, self.macs_per_sample())
    }
}

fn weights_of(model: &Value) -> Result<Vec<f32>, String> {
    model.get("weights").and_then(|w| w.as_array()).ok_or("no weights")?.iter().map(|v| v.as_f64().map(|f| f as f32).ok_or_else(|| "a weight is not a number".to_string())).collect()
}

fn build_net(model: &Value, force_general: bool) -> Result<(Net, usize), String> {
    match model.get("architecture").and_then(|a| a.as_str()) {
        Some("WaveNet") => {
            if !force_general {
                match build_fast(model) {
                    Ok(x) => return Ok(x),
                    Err(fast) => return crate::namgen::build_wave(model).map(|(g, rf)| (Net::Gen(Box::new(g)), rf)).map_err(|e| if e == fast { e } else { format!("{e} (the small-model engine said: {fast})") }),
                }
            }
            crate::namgen::build_wave(model).map(|(g, rf)| (Net::Gen(Box::new(g)), rf))
        }
        Some("LSTM") => crate::namgen::build_lstm(model).map(|(g, rf)| (Net::Gen(Box::new(g)), rf)),
        other => Err(format!("architecture {other:?} is not supported (WaveNet and LSTM are)")),
    }
}

/// The fast path: a WaveNet with one layer array of 3 or 8 channels (the TONE3000 pedal captures).
fn build_fast(model: &Value) -> Result<(Net, usize), String> {
    let cfg = model.get("config").ok_or("no config")?;
    let channels = cfg.pointer("/layers/0/channels").and_then(|c| c.as_u64()).ok_or("no channels")?;
    let weights = weights_of(model)?;
    let rf: usize = {
        let l = &cfg["layers"][0];
        let d = l["dilations"].as_array().map(|a| a.iter().map(|v| v.as_u64().unwrap_or(1) as usize).collect::<Vec<_>>()).unwrap_or_default();
        let k = l["kernel_sizes"].as_array().map(|a| a.iter().map(|v| v.as_u64().unwrap_or(1) as usize).collect::<Vec<_>>()).unwrap_or_default();
        d.iter().zip(&k).map(|(d, k)| d * (k - 1)).sum::<usize>() + l["head"]["kernel_size"].as_u64().unwrap_or(1) as usize
    };
    let net = match channels {
        3 => Net::C3(Box::new(Wavenet::<3>::build(cfg, &weights)?)),
        8 => Net::C8(Box::new(Wavenet::<8>::build(cfg, &weights)?)),
        n => return Err(format!("{n} channels is not supported (3 or 8)")),
    };
    Ok((net, rf))
}

impl NamModel {
    /// Parse the text of a .nam file. A SlimmableContainer is reduced to the small or the big submodel.
    pub fn from_json(text: &str, quality: Quality) -> Result<NamModel, String> { Self::from_json_with(text, quality, false) }

    /// `force_general` skips the fast small-model engine (the tests use it to check the general one against it).
    pub fn from_json_with(text: &str, quality: Quality, force_general: bool) -> Result<NamModel, String> {
        let root: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        let version = root.get("version").and_then(|v| v.as_str()).unwrap_or("");
        let mut parts = version.split('.').map(|p| p.parse::<u32>().ok());
        let (major, minor) = (parts.next().flatten(), parts.next().flatten());
        if major != Some(0) || minor.map_or(true, |m| !(5..=7).contains(&m)) { return Err(format!("file version {version:?} is not supported (0.5 to 0.7)")); }
        let sample_rate = root.get("sample_rate").and_then(|s| s.as_f64()).unwrap_or(48000.0);
        let name = root.pointer("/metadata/name").and_then(|n| n.as_str()).unwrap_or("").to_string();
        let mut loudness = root.pointer("/metadata/loudness").and_then(|l| l.as_f64());
        let arch = root.get("architecture").and_then(|a| a.as_str()).unwrap_or("");
        let (net, rf) = if arch == "SlimmableContainer" {
            let subs = root.pointer("/config/submodels").and_then(|s| s.as_array()).filter(|s| !s.is_empty()).ok_or("container without submodels")?;
            let sub = if quality == Quality::Lite { &subs[0] } else { &subs[subs.len() - 1] };
            let model = sub.get("model").ok_or("submodel without a model")?;
            if let Some(l) = model.pointer("/metadata/loudness").and_then(|l| l.as_f64()) { loudness = Some(l); }
            build_net(model, force_general)?
        } else { build_net(&root, force_general)? };
        let mut m = NamModel { net, name, sample_rate, loudness, quality, receptive_field: rf };
        m.reset();
        Ok(m)
    }

    /// Short description of the network ("WaveNet, 2 layer arrays (16+8 channels)") for the UI.
    pub fn describe(&self) -> String {
        match &self.net { Net::C3(_) => "WaveNet, 3 channels".into(), Net::C8(_) => "WaveNet, 8 channels".into(), Net::Gen(g) => g.describe() }
    }

    pub fn load(path: &Path, quality: Quality) -> Result<NamModel, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Self::from_json(&text, quality).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Forget the history, then run silence through so the model sits in the state it has when nothing is played
    /// (its bias terms make that state not exactly zero).
    pub fn reset(&mut self) {
        match &mut self.net { Net::C3(n) => n.reset(), Net::C8(n) => n.reset(), Net::Gen(n) => n.reset() }
        for _ in 0..self.receptive_field + 64 { self.tick(0.0); }
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        match &mut self.net { Net::C3(n) => n.tick(x), Net::C8(n) => n.tick(x), Net::Gen(n) => n.tick(x) }
    }

    /// Real-time safe: copy the history of `src` (a model loaded from the same file) into this one.
    pub fn restore_from(&mut self, src: &NamModel) {
        match (&mut self.net, &src.net) {
            (Net::C3(a), Net::C3(b)) => a.restore(b),
            (Net::C8(a), Net::C8(b)) => a.restore(b),
            (Net::Gen(a), Net::Gen(b)) => a.restore(b),
            _ => {}
        }
    }

    pub fn process_in_place(&mut self, buf: &mut [f32]) {
        match &mut self.net {
            Net::C3(n) => for s in buf.iter_mut() { *s = n.tick(*s); },
            Net::C8(n) => for s in buf.iter_mut() { *s = n.tick(*s); },
            Net::Gen(n) => for s in buf.iter_mut() { *s = n.tick(*s); },
        }
    }

    /// Multiply-adds per output sample (for the CPU estimate in TECHNICAL.md and tests).
    pub fn macs_per_sample(&self) -> usize {
        fn count<const C: usize>(n: &Wavenet<C>) -> usize { n.layers.iter().map(|l| l.k * C * C + C + C * C).sum::<usize>() + n.hw.len() * C + C }
        match &self.net { Net::C3(n) => count(n), Net::C8(n) => count(n), Net::Gen(n) => n.macs() }
    }
}

// ---- finding and caching the model files -------------------------------------------------------------------------------------------

pub const FILE_NAMES: [&str; 4] = ["BOSS-AC-3-StandardV2.nam", "BOSS-AC-3-Jumbo1V2.nam", "BOSS-AC-3-EnhanceV2.nam", "BOSS-AC-3-PiezoV2.nam"];
/// The three captures of the Ibanez TS10 Tube Screamer Classic (index = the pedal's SETTING): everything at 12 o'clock; DRIVE at 10 o'clock,
/// TONE and LEVEL at 12; DRIVE at 9, TONE at 12, LEVEL at 3.
pub const TS10_FILES: [&str; 3] = ["Ibanez TS10 All 12 o'Clock.nam", "Ibanez TS10 D10 T12 L12.nam", "Ibanez TS10 D9 T12 L3.nam"];

/// The ten captures of the Boss OD-3 (index = the DRIVE knob position 1..10 minus one; TONE and LEVEL of the real pedal were fixed when they were made).
pub const OD3_FILES: [&str; 10] = ["Boss OD-3 G1.nam", "Boss OD-3 G2.nam", "Boss OD-3 G3.nam", "Boss OD-3 G4.nam", "Boss OD-3 G5.nam",
                                   "Boss OD-3 G6.nam", "Boss OD-3 G7.nam", "Boss OD-3 G8.nam", "Boss OD-3 G9.nam", "Boss OD-3 G10.nam"];

/// The models of one pedal (index = its mode / setting), each present or not, plus what was found where.
#[derive(Clone)]
pub struct Bank { pub models: Vec<Option<NamModel>>, pub dir: PathBuf, pub notes: Vec<String> }

impl Bank {
    /// The four AC-3 models.
    pub fn load(dir: &Path, quality: Quality) -> Bank { Self::load_files(dir, &FILE_NAMES, quality) }
    pub fn load_files(dir: &Path, files: &[&str], quality: Quality) -> Bank {
        let mut notes = vec![];
        let models = files.iter().map(|f| {
            let p = dir.join(f);
            if !p.exists() { notes.push(format!("{f}: not found")); return None; }
            match NamModel::load(&p, quality) { Ok(m) => Some(m), Err(e) => { notes.push(e); None } }
        }).collect();
        Bank { models, dir: dir.to_path_buf(), notes }
    }
    /// Every `.nam` file of `dir` whose file name satisfies `pred`, loaded (sorted by name); files that do not load are left out and reported in `notes`.
    /// Returns the bank (`models[i]` is `names[i]`, all present) and the names; None when no file matched or none loaded.
    pub fn load_matching(dir: &Path, pred: impl Fn(&str) -> bool, quality: Quality) -> Option<(Bank, Vec<String>)> {
        let mut found: Vec<String> = std::fs::read_dir(dir).ok()?.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| pred(n)).collect();
        found.sort();
        if found.is_empty() { return None; }
        let refs: Vec<&str> = found.iter().map(|s| s.as_str()).collect();
        let loaded = Bank::load_files(dir, &refs, quality);
        let (mut models, mut names) = (vec![], vec![]);
        for (n, m) in found.into_iter().zip(loaded.models) { if m.is_some() { models.push(m); names.push(n); } }
        if names.is_empty() { return None; }
        Some((Bank { models, dir: dir.to_path_buf(), notes: loaded.notes }, names))
    }
    pub fn count(&self) -> usize { self.models.iter().flatten().count() }
    pub fn get(&self, i: usize) -> Option<&NamModel> { self.models.get(i).and_then(|m| m.as_ref()) }
}

/// Where the program looks for the files, in order: `--models DIR` (or the PEDALZ_MODELS variable; MT2PEDAL_MODELS from the program's former name still works), `models/` next to the program,
/// `models/` one level up (dist/pedalz -> ./models), `~/.config/pedalz/models`, `~/.config/mt2pedal/models` (the former name), `./models`.
pub fn search_dirs(explicit: Option<&Path>) -> Vec<PathBuf> {
    let mut v = vec![];
    if let Some(d) = explicit { v.push(d.to_path_buf()); }
    for var in ["PEDALZ_MODELS", "MT2PEDAL_MODELS"] {
        if let Ok(d) = std::env::var(var) { if !d.is_empty() { v.push(PathBuf::from(d)); } }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() { v.push(dir.join("models")); if let Some(up) = dir.parent() { v.push(up.join("models")); } }
    }
    let cfg = std::env::var("XDG_CONFIG_HOME").ok().filter(|s| !s.is_empty()).map(PathBuf::from).or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".config")));
    if let Some(c) = cfg { v.push(c.join("pedalz").join("models")); v.push(c.join("mt2pedal").join("models")); }
    v.push(PathBuf::from("models"));
    v
}

struct Global { enabled: bool, explicit: Option<PathBuf> }
static CONFIG: OnceLock<Global> = OnceLock::new();
static BANK: OnceLock<Option<Arc<Bank>>> = OnceLock::new();
static TS_BANK: OnceLock<Option<Arc<Bank>>> = OnceLock::new();
static OD_BANK: OnceLock<Option<Arc<Bank>>> = OnceLock::new();

/// Called once by the program before audio starts. Without it (tests, library use) no model is ever loaded and the AC-3 uses its EQ voicing.
pub fn configure(enabled: bool, explicit_dir: Option<PathBuf>) { let _ = CONFIG.set(Global { enabled, explicit: explicit_dir }); }

/// The folders to look in (see `search_dirs`), or None when `configure` was not called or models are switched off.
pub fn model_search_dirs() -> Option<Vec<PathBuf>> {
    let cfg = CONFIG.get()?;
    if !cfg.enabled { return None; }
    Some(search_dirs(cfg.explicit.as_deref()))
}

/// The models found by `configure`'s search, loaded once (cheap clones afterwards). None = disabled or nothing found.
pub fn global_bank() -> Option<Arc<Bank>> {
    let cfg = CONFIG.get()?;
    if !cfg.enabled { return None; }
    BANK.get_or_init(|| find_bank(cfg.explicit.as_deref(), &FILE_NAMES)).clone()
}

/// The three TS10 models, found the same way.
pub fn global_ts_bank() -> Option<Arc<Bank>> {
    let cfg = CONFIG.get()?;
    if !cfg.enabled { return None; }
    TS_BANK.get_or_init(|| find_bank(cfg.explicit.as_deref(), &TS10_FILES)).clone()
}

/// The ten OD-3 models, found the same way.
pub fn global_od_bank() -> Option<Arc<Bank>> {
    let cfg = CONFIG.get()?;
    if !cfg.enabled { return None; }
    OD_BANK.get_or_init(|| find_bank(cfg.explicit.as_deref(), &OD3_FILES)).clone()
}

fn find_bank(explicit: Option<&Path>, files: &[&str]) -> Option<Arc<Bank>> {
    for dir in search_dirs(explicit) {
        if !dir.is_dir() { continue; }
        let bank = Bank::load_files(&dir, files, Quality::Full);
        if bank.count() > 0 { return Some(Arc::new(bank)); }
    }
    None
}

/// One line for the UI / TECHNICAL.md: what is loaded.
pub fn status_line() -> String {
    match CONFIG.get() {
        None => "AC-3 models: not configured".into(),
        Some(c) if !c.enabled => "AC-3 models: switched off (--no-models), EQ voicing in use".into(),
        Some(_) => match global_bank() {
            Some(b) => format!("AC-3 models: {} of 4 loaded from {}", b.count(), b.dir.display()),
            None => "AC-3 models: none found, EQ voicing in use (see README)".into(),
        },
    }
}

/// Same for the TS10 pedal.
pub fn ts_status_line() -> String {
    match CONFIG.get() {
        None => "TS10 models: not configured".into(),
        Some(c) if !c.enabled => "TS10 models: switched off (--no-models), the built-in circuit is used".into(),
        Some(_) => match global_ts_bank() {
            Some(b) => format!("TS10 models: {} of 3 loaded from {}", b.count(), b.dir.display()),
            None => "TS10 models: none found, the built-in circuit is used (see the README)".into(),
        },
    }
}

/// Same for the OD-3 (what it says when its models are missing: the built-in overdrive is used).
pub fn od_status_line() -> String {
    match CONFIG.get() {
        None => "OD-3 models: not configured".into(),
        Some(c) if !c.enabled => "OD-3 models: switched off (--no-models), the built-in overdrive is used".into(),
        Some(_) => match global_od_bank() {
            Some(b) => format!("OD-3 models: {} of 10 loaded from {}", b.count(), b.dir.display()),
            None => "OD-3 models: none found, the built-in overdrive is used (see the README)".into(),
        },
    }
}

/// Plays one model of a bank at a time, chosen by index, and changes from one to another without a click: the new model is started on the live
/// signal in the background until its memory is full (receptive field + a little), then crossfaded in over 10 ms. If the model for the current or the wanted
/// index is missing the change is immediate (there is nothing to blend). Real-time safe (no allocation after `new`).
pub struct Switcher {
    bank: Option<Arc<Bank>>,
    models: Vec<Option<NamModel>>,
    mode: usize, cand: usize, warm: usize, xfade: f64,
}

const SWITCH_XFADE_STEP: f64 = 1.0 / 480.0;       // 10 ms at 48 kHz
const SWITCH_WARM_EXTRA: usize = 256;

impl Switcher {
    /// `bank` None (or a rate other than 48 kHz, which the models are made for) = no model at all.
    pub fn new(bank: Option<Arc<Bank>>, count: usize, sample_rate: f64, start: usize) -> Switcher {
        let bank = bank.filter(|_| (sample_rate - 48000.0).abs() < 1.0);
        let models = (0..count).map(|i| bank.as_ref().and_then(|b| b.get(i)).cloned()).collect();
        let mode = start.min(count.saturating_sub(1));
        Switcher { bank, models, mode, cand: mode, warm: 0, xfade: 0.0 }
    }
    /// Is there a model for the index being played?
    pub fn has_model(&self) -> bool { self.models.get(self.mode).map_or(false, |m| m.is_some()) }
    pub fn mode(&self) -> usize { self.mode }
    /// Is there a model for index `i`?
    pub fn has_model_for(&self, i: usize) -> bool { self.models.get(i).map_or(false, |m| m.is_some()) }
    /// Samples the model being played needs to have its memory full (0 when there is none).
    pub fn receptive_field(&self) -> usize { self.models.get(self.mode).and_then(|m| m.as_ref()).map_or(0, |m| m.receptive_field) }
    /// Back to the model for `mode` in its rest state (nothing being switched).
    pub fn restore(&mut self, mode: usize) {
        self.mode = mode.min(self.models.len().saturating_sub(1));
        if let (Some(b), Some(m)) = (&self.bank, self.models[self.mode].as_mut()) { if let Some(p) = b.get(self.mode) { m.restore_from(p); } }
        self.cand = self.mode; self.warm = 0; self.xfade = 0.0;
    }
    /// Call once per block with the index wanted now.
    pub fn request(&mut self, wanted: usize) {
        let wanted = wanted.min(self.models.len().saturating_sub(1));
        if self.mode != wanted {
            if self.models[self.mode].is_some() && self.models[wanted].is_some() {
                if self.cand != wanted {
                    self.cand = wanted; self.warm = 0; self.xfade = 0.0;
                    if let (Some(b), Some(m)) = (&self.bank, self.models[wanted].as_mut()) { if let Some(p) = b.get(wanted) { m.restore_from(p); } }
                }
            } else { self.restore(wanted); }          // nothing to blend: just change
        } else if self.cand != self.mode { self.cand = self.mode; self.warm = 0; self.xfade = 0.0; }   // the request went back: cancel
    }
    /// One sample through the current model (and the incoming one while changing). None when there is no model for the current index.
    #[inline]
    pub fn tick(&mut self, x: f32) -> Option<f64> {
        let mut y = self.models[self.mode].as_mut()?.tick(x) as f64;
        if self.cand != self.mode {
            let c = self.cand;
            let yn = self.models[c].as_mut().map_or(0.0, |n| n.tick(x) as f64);
            let need = self.models[c].as_ref().map_or(0, |n| n.receptive_field) + SWITCH_WARM_EXTRA;
            if self.warm < need { self.warm += 1; } else { self.xfade += SWITCH_XFADE_STEP; }
            y += (yn - y) * self.xfade.min(1.0);
            if self.xfade >= 1.0 { self.mode = c; self.xfade = 0.0; self.warm = 0; }
        }
        Some(y)
    }
}
