//! The general NAM engine: what `nam.rs` falls back to when a file is not one of the small single-array WaveNets its fast path is written for.
//! Amp and cabinet captures are usually the standard WaveNet (two layer arrays, 16 and 8 channels, optionally gated) or an LSTM.
//!
//! Format facts (from the open-source NeuralAmpModelerCore, MIT, (c) Steven Atkinson):
//! * WaveNet: one flat weight vector, consumed per layer array as rechannel 1x1 (no bias) -> per layer {dilated conv (out, in, tap order) + bias,
//!   input mixin 1x1 (no bias), layer 1x1 + bias} -> head conv (+ bias if `head_bias`/`bias`); the very last weight is `head_scale`.
//!   Per layer: z = conv(h) + mixin(x); a = act(z), or for a gated layer a = act(z[..n]) * sigmoid(z[n..]); head += a; h += layer1x1(a).
//!   The next layer array gets this array's `h` as input and this array's head output as its head accumulator; the answer is head_scale * the
//!   last head output.
//! * LSTM: per layer W (4H x (in+H), row-major, gates i f g o), b (4H), initial h (H), initial c (H); then the head weights (H) and bias.
//!
//! Anything this engine does not know (FiLM, grouped convolutions, a head 1x1, a post-stack head, several input channels, ConvNet...) is refused
//! with a message, never run wrongly. The weight count is checked exactly, which also catches a misread layout.
//! Everything is allocated when the model is built: `tick` allocates nothing.
use crate::nam::Act;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Gate { None, Gated, Blended }

#[derive(Clone)]
struct GLayer {
    k: usize, d: usize, ch: usize, bn: usize, cout: usize,
    w: Vec<f32>,                // [tap][in][out], out = cout
    b: Vec<f32>,                // cout
    mix: Vec<f32>,              // cout (the condition is the input sample)
    l1: Option<(Vec<f32>, Vec<f32>)>,   // [in = bn][out = ch], bias ch
    act: Act, sec: Act, gate: Gate,
    ring: Vec<f32>, mask: usize, pos: usize,
}

#[derive(Clone)]
struct GArray {
    in_size: usize, ch: usize, bn: usize, hs: usize,
    re: Vec<f32>,               // [in][ch]
    layers: Vec<GLayer>,
    hk: usize, hw: Vec<f32>,    // [tap][in = bn][out = hs]
    hb: Vec<f32>,               // hs
    hist: Vec<f32>, hmask: usize, hpos: usize,
}

#[derive(Clone)]
pub struct WaveGen {
    arrays: Vec<GArray>, scale: f32,
    cur: Vec<f32>, h: Vec<f32>, acc: Vec<f32>, hout: Vec<f32>, z: Vec<f32>, a: Vec<f32>,
}

#[derive(Clone)]
struct LLayer { inp: usize, w: Vec<f32>, b: Vec<f32>, xh: Vec<f32>, c: Vec<f32>, h0: Vec<f32>, c0: Vec<f32> }

#[derive(Clone)]
pub struct LstmGen { hid: usize, layers: Vec<LLayer>, head_w: Vec<f32>, head_b: f32, g: Vec<f32> }

#[derive(Clone)]
pub enum Gen { Wave(WaveGen), Lstm(LstmGen) }

struct Weights<'a> { it: std::slice::Iter<'a, f32> }
impl<'a> Weights<'a> {
    fn next(&mut self) -> Result<f32, String> { self.it.next().copied().ok_or_else(|| "the weights ran out (file does not match its config)".to_string()) }
    fn vec(&mut self, n: usize) -> Result<Vec<f32>, String> { (0..n).map(|_| self.next()).collect() }
    fn done(&mut self) -> Result<(), String> { if self.it.next().is_some() { Err("more weights than the config needs".into()) } else { Ok(()) } }
}

fn usize_of(v: &Value, key: &str) -> Option<usize> { v.get(key).and_then(|x| x.as_u64()).map(|x| x as usize) }

/// A FiLM / grouped / other feature object that is switched on.
fn feature_on(l: &Value, key: &str) -> bool {
    l.get(key).map_or(false, |o| !o.is_null() && o != &Value::Bool(false) && o.get("active").and_then(|a| a.as_bool()).unwrap_or(true))
}

/// (model, receptive field in samples)
pub fn build_wave(model: &Value) -> Result<(Gen, usize), String> {
    let cfg = model.get("config").ok_or("no config")?;
    let arrays_json = cfg.get("layers").and_then(|l| l.as_array()).filter(|l| !l.is_empty()).ok_or("config has no layers")?;
    if !cfg.get("head").map_or(true, |h| h.is_null()) { return Err("a post-stack head is not supported".into()); }
    if !cfg.get("condition_dsp").map_or(true, |h| h.is_null()) { return Err("a condition model (condition_dsp) is not supported".into()); }
    if usize_of(cfg, "in_channels").unwrap_or(1) != 1 { return Err("only mono input is supported".into()); }
    let weights: Vec<f32> = model.get("weights").and_then(|w| w.as_array()).ok_or("no weights")?.iter()
        .map(|v| v.as_f64().map(|f| f as f32).ok_or_else(|| "a weight is not a number".to_string())).collect::<Result<_, _>>()?;
    let mut wt = Weights { it: weights.iter() };
    let mut arrays: Vec<GArray> = vec![];
    let mut rf = 1usize;
    for (ai, l) in arrays_json.iter().enumerate() {
        let ch = usize_of(l, "channels").ok_or("no channels")?;
        let bn = usize_of(l, "bottleneck").unwrap_or(ch);
        let in_size = usize_of(l, "input_size").ok_or("no input_size")?;
        if usize_of(l, "condition_size") != Some(1) { return Err("only a one-channel condition is supported".into()); }
        if ch == 0 || ch > 256 || bn == 0 || bn > 256 { return Err(format!("{ch} channels / bottleneck {bn} is out of range")); }
        match arrays.last() {
            None => if in_size != 1 { return Err("the first layer array must take the mono input".into()); },
            Some(p) => if in_size != p.ch || bn != p.hs { return Err(format!("layer array {ai} does not fit the one before it")); },
        }
        for key in ["groups_input", "groups_input_mixin"] { if usize_of(l, key).unwrap_or(1) != 1 { return Err(format!("{key} > 1 is not supported")); } }
        for key in ["conv_pre_film", "conv_post_film", "input_mixin_pre_film", "input_mixin_post_film", "activation_pre_film", "activation_post_film", "layer1x1_post_film", "head1x1_post_film", "head1x1"] {
            if feature_on(l, key) { return Err(format!("{key} is not supported")); }
        }
        let has_l1 = l.get("layer1x1").map_or(true, |o| o.get("active").and_then(|a| a.as_bool()).unwrap_or(true));
        if has_l1 && l.pointer("/layer1x1/groups").and_then(|g| g.as_u64()).unwrap_or(1) != 1 { return Err("grouped layer1x1 is not supported".into()); }
        if !has_l1 && bn != ch { return Err("layer1x1 inactive needs bottleneck = channels".into()); }
        let dil: Vec<usize> = l.get("dilations").and_then(|d| d.as_array()).ok_or("no dilations")?.iter().map(|v| v.as_u64().unwrap_or(0) as usize).collect();
        let ks: Vec<usize> = match (l.get("kernel_sizes").and_then(|k| k.as_array()), usize_of(l, "kernel_size")) {
            (Some(a), None) => a.iter().map(|v| v.as_u64().unwrap_or(0) as usize).collect(),
            (None, Some(k)) => vec![k; dil.len()],
            (Some(_), Some(_)) => return Err("both kernel_size and kernel_sizes".into()),
            _ => return Err("no kernel size".into()),
        };
        if ks.len() != dil.len() || dil.is_empty() || dil.iter().any(|&d| d == 0 || d > 65536) || ks.iter().any(|&k| k == 0 || k > 64) { return Err("bad dilations / kernel sizes".into()); }
        let gates: Vec<Gate> = {
            let one = |v: &Value| match v.as_str() { Some("none") => Ok(Gate::None), Some("gated") => Ok(Gate::Gated), Some("blended") => Ok(Gate::Blended), _ => Err(format!("unknown gating mode {v}")) };
            match (l.get("gating_mode"), l.get("gated").and_then(|g| g.as_bool())) {
                (Some(Value::Array(a)), _) => { if a.len() != dil.len() { return Err("gating_mode list length".into()); } a.iter().map(one).collect::<Result<_, _>>()? }
                (Some(v), _) if !v.is_null() => vec![one(v)?; dil.len()],
                (_, Some(true)) => vec![Gate::Gated; dil.len()],
                _ => vec![Gate::None; dil.len()],
            }
        };
        let acts: Vec<Act> = match l.get("activation") {
            Some(Value::Array(a)) => { if a.len() != dil.len() { return Err("activation list length".into()); } a.iter().map(Act::parse).collect::<Result<_, _>>()? }
            Some(v) => vec![Act::parse(v)?; dil.len()],
            None => return Err("no activation".into()),
        };
        let secs: Vec<Act> = match l.get("secondary_activation") {
            Some(Value::Array(a)) => { if a.len() != dil.len() { return Err("secondary_activation list length".into()); } a.iter().map(Act::parse).collect::<Result<_, _>>()? }
            Some(v) if !v.is_null() => vec![Act::parse(v)?; dil.len()],
            _ => vec![Act::Sigmoid; dil.len()],
        };
        // the head of this array: a "head" object (newer files) or head_size + head_bias (older ones)
        let (hk, hs, hbias) = match l.get("head").filter(|h| !h.is_null()) {
            Some(h) => {
                if usize_of(h, "head_dilation").unwrap_or(1) != 1 { return Err("head dilation is not supported".into()); }
                (usize_of(h, "kernel_size").ok_or("head kernel size")?, usize_of(h, "out_channels").ok_or("head out_channels")?, h.get("bias").and_then(|b| b.as_bool()).unwrap_or(true))
            }
            None => (1, usize_of(l, "head_size").ok_or("layer array without a head")?, l.get("head_bias").and_then(|b| b.as_bool()).unwrap_or(false)),
        };
        if hk == 0 || hk > 4096 || hs == 0 || hs > 256 { return Err("bad head".into()); }

        // weights
        let mut re = vec![0.0f32; in_size * ch];
        for o in 0..ch { for i in 0..in_size { re[i * ch + o] = wt.next()?; } }
        let mut layers = Vec::with_capacity(dil.len());
        for idx in 0..dil.len() {
            let (k, d, gate) = (ks[idx], dil[idx], gates[idx]);
            let cout = if gate == Gate::None { bn } else { 2 * bn };
            let mut w = vec![0.0f32; k * ch * cout];
            for o in 0..cout { for i in 0..ch { for t in 0..k { w[(t * ch + i) * cout + o] = wt.next()?; } } }
            let b = wt.vec(cout)?;
            let mix = wt.vec(cout)?;
            let l1 = if has_l1 {
                let mut m = vec![0.0f32; bn * ch];
                for c in 0..ch { for b in 0..bn { m[b * ch + c] = wt.next()?; } }
                Some((m, wt.vec(ch)?))
            } else { None };
            let size = ((k - 1) * d + 1).next_power_of_two();
            rf += d * (k - 1);
            layers.push(GLayer { k, d, ch, bn, cout, w, b, mix, l1, act: acts[idx], sec: secs[idx], gate, ring: vec![0.0; size * ch], mask: size - 1, pos: 0 });
        }
        let mut hw = vec![0.0f32; hk * bn * hs];
        for o in 0..hs { for i in 0..bn { for t in 0..hk { hw[(t * bn + i) * hs + o] = wt.next()?; } } }
        let hb = if hbias { wt.vec(hs)? } else { vec![0.0; hs] };
        rf += hk - 1;
        let hsize = hk.next_power_of_two();
        arrays.push(GArray { in_size, ch, bn, hs, re, layers, hk, hw, hb, hist: vec![0.0; hsize * bn], hmask: hsize - 1, hpos: 0 });
    }
    let scale = wt.next()?;
    wt.done()?;
    if arrays.last().map(|a| a.hs) != Some(1) { return Err("the last layer array must have a single output".into()); }
    let m = |f: fn(&GArray) -> usize| arrays.iter().map(f).max().unwrap_or(1);
    let (mch, mbn, mhs) = (m(|a| a.ch), m(|a| a.bn), m(|a| a.hs));
    let mcout = arrays.iter().flat_map(|a| a.layers.iter().map(|l| l.cout)).max().unwrap_or(1);
    let net = WaveGen { arrays, scale, cur: vec![0.0; mch.max(1)], h: vec![0.0; mch], acc: vec![0.0; mbn], hout: vec![0.0; mhs], z: vec![0.0; mcout], a: vec![0.0; mbn] };
    Ok((Gen::Wave(net), rf))
}

pub fn build_lstm(model: &Value) -> Result<(Gen, usize), String> {
    let cfg = model.get("config").ok_or("no config")?;
    let layers_n = usize_of(cfg, "num_layers").ok_or("no num_layers")?;
    let inp = usize_of(cfg, "input_size").ok_or("no input_size")?;
    let hid = usize_of(cfg, "hidden_size").ok_or("no hidden_size")?;
    if inp != 1 || usize_of(cfg, "in_channels").unwrap_or(1) != 1 || usize_of(cfg, "out_channels").unwrap_or(1) != 1 { return Err("only mono in and out are supported".into()); }
    if layers_n == 0 || layers_n > 8 || hid == 0 || hid > 512 { return Err("bad LSTM size".into()); }
    let weights: Vec<f32> = model.get("weights").and_then(|w| w.as_array()).ok_or("no weights")?.iter()
        .map(|v| v.as_f64().map(|f| f as f32).ok_or_else(|| "a weight is not a number".to_string())).collect::<Result<_, _>>()?;
    let mut wt = Weights { it: weights.iter() };
    let mut layers = vec![];
    for l in 0..layers_n {
        let i = if l == 0 { inp } else { hid };
        let w = wt.vec(4 * hid * (i + hid))?;
        let b = wt.vec(4 * hid)?;
        let h0 = wt.vec(hid)?;
        let c0 = wt.vec(hid)?;
        let mut xh = vec![0.0; i + hid];
        xh[i..].copy_from_slice(&h0);
        layers.push(LLayer { inp: i, w, b, xh, c: c0.clone(), h0, c0 });
    }
    let head_w = wt.vec(hid)?;
    let head_b = wt.next()?;
    wt.done()?;
    // an LSTM has no finite memory: the reference program runs half a second of silence through it before use
    Ok((Gen::Lstm(LstmGen { hid, layers, head_w, head_b, g: vec![0.0; 4 * hid] }), 24000))
}

impl GLayer {
    #[inline(always)]
    fn tick(&mut self, h: &mut [f32], x: f32, acc: &mut [f32], z: &mut [f32], a: &mut [f32]) {
        let (ch, bn, cout, k, d, mask) = (self.ch, self.bn, self.cout, self.k, self.d, self.mask);
        self.ring[(self.pos & mask) * ch..][..ch].copy_from_slice(&h[..ch]);
        let z = &mut z[..cout];
        z.copy_from_slice(&self.b);
        for t in 0..k {
            let xin = &self.ring[(self.pos.wrapping_sub(d * (k - 1 - t)) & mask) * ch..][..ch];
            let wt = &self.w[t * ch * cout..][..ch * cout];
            for i in 0..ch {
                let xi = xin[i];
                let row = &wt[i * cout..][..cout];
                for o in 0..cout { z[o] += row[o] * xi; }
            }
        }
        for o in 0..cout { z[o] += self.mix[o] * x; }
        match self.gate {
            Gate::None => for o in 0..bn { a[o] = self.act.apply(z[o]); },
            Gate::Gated => for o in 0..bn { a[o] = self.act.apply(z[o]) * self.sec.apply(z[bn + o]); },
            Gate::Blended => for o in 0..bn { let al = self.sec.apply(z[bn + o]); a[o] = al * self.act.apply(z[o]) + (1.0 - al) * z[o]; },
        }
        for o in 0..bn { acc[o] += a[o]; }
        if let Some((m, bias)) = &self.l1 {
            for c in 0..ch { h[c] += bias[c]; }
            for b in 0..bn { let ab = a[b]; let row = &m[b * ch..][..ch]; for c in 0..ch { h[c] += row[c] * ab; } }
        }
        self.pos = self.pos.wrapping_add(1);
    }
}

impl WaveGen {
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let WaveGen { arrays, scale, cur, h, acc, hout, z, a } = self;
        cur[0] = x;
        for (ai, arr) in arrays.iter_mut().enumerate() {
            let (ch, bn, hs) = (arr.ch, arr.bn, arr.hs);
            h[..ch].fill(0.0);
            for i in 0..arr.in_size { let ci = cur[i]; let row = &arr.re[i * ch..][..ch]; for o in 0..ch { h[o] += ci * row[o]; } }
            if ai == 0 { acc[..bn].fill(0.0); } else { acc[..bn].copy_from_slice(&hout[..bn]); }
            for l in arr.layers.iter_mut() { l.tick(h, x, acc, z, a); }
            arr.hist[(arr.hpos & arr.hmask) * bn..][..bn].copy_from_slice(&acc[..bn]);
            hout[..hs].copy_from_slice(&arr.hb);
            for t in 0..arr.hk {
                let past = &arr.hist[(arr.hpos.wrapping_sub(arr.hk - 1 - t) & arr.hmask) * bn..][..bn];
                let wt = &arr.hw[t * bn * hs..][..bn * hs];
                for i in 0..bn { let pi = past[i]; let row = &wt[i * hs..][..hs]; for o in 0..hs { hout[o] += row[o] * pi; } }
            }
            arr.hpos = arr.hpos.wrapping_add(1);
            cur[..ch].copy_from_slice(&h[..ch]);
        }
        hout[0] * *scale
    }
    fn restore(&mut self, s: &WaveGen) {
        for (a, b) in self.arrays.iter_mut().zip(&s.arrays) {
            for (l, m) in a.layers.iter_mut().zip(&b.layers) { l.ring.copy_from_slice(&m.ring); l.pos = m.pos; }
            a.hist.copy_from_slice(&b.hist); a.hpos = b.hpos;
        }
    }
    fn reset(&mut self) {
        for a in self.arrays.iter_mut() {
            for l in a.layers.iter_mut() { l.ring.fill(0.0); l.pos = 0; }
            a.hist.fill(0.0); a.hpos = 0;
        }
    }
    fn macs(&self) -> usize {
        self.arrays.iter().map(|a| a.in_size * a.ch + a.layers.iter().map(|l| l.k * l.ch * l.cout + l.cout + l.l1.as_ref().map_or(0, |_| l.bn * l.ch)).sum::<usize>() + a.hk * a.bn * a.hs).sum()
    }
}

impl LstmGen {
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let LstmGen { hid, layers, head_w, head_b, g } = self;
        let hid = *hid;
        let n = layers.len();
        layers[0].xh[0] = x;
        for li in 0..n {
            {
                let l = &mut layers[li];
                let cols = l.inp + hid;
                for r in 0..4 * hid {
                    let row = &l.w[r * cols..][..cols];
                    let mut sum = l.b[r];
                    for j in 0..cols { sum += row[j] * l.xh[j]; }
                    g[r] = sum;
                }
                for j in 0..hid {
                    let i = 1.0 / (1.0 + (-g[j]).exp());
                    let f = 1.0 / (1.0 + (-g[hid + j]).exp());
                    let gg = g[2 * hid + j].tanh();
                    let o = 1.0 / (1.0 + (-g[3 * hid + j]).exp());
                    l.c[j] = f * l.c[j] + i * gg;
                    l.xh[l.inp + j] = o * l.c[j].tanh();
                }
            }
            if li + 1 < n {
                let (a, b) = layers.split_at_mut(li + 1);
                b[0].xh[..hid].copy_from_slice(&a[li].xh[a[li].inp..]);
            }
        }
        let last = &layers[n - 1];
        let h = &last.xh[last.inp..];
        let mut y = *head_b;
        for j in 0..hid { y += head_w[j] * h[j]; }
        y
    }
    fn restore(&mut self, s: &LstmGen) {
        for (a, b) in self.layers.iter_mut().zip(&s.layers) { a.xh.copy_from_slice(&b.xh); a.c.copy_from_slice(&b.c); }
    }
    fn reset(&mut self) {
        let hid = self.hid;
        for l in self.layers.iter_mut() { l.xh.fill(0.0); let inp = l.inp; l.xh[inp..].copy_from_slice(&l.h0); l.c.copy_from_slice(&l.c0); let _ = hid; }
    }
    fn macs(&self) -> usize { self.layers.iter().map(|l| 4 * self.hid * (l.inp + self.hid)).sum::<usize>() + self.hid }
}

impl Gen {
    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 { match self { Gen::Wave(n) => n.tick(x), Gen::Lstm(n) => n.tick(x) } }
    pub fn restore(&mut self, src: &Gen) {
        match (self, src) { (Gen::Wave(a), Gen::Wave(b)) => a.restore(b), (Gen::Lstm(a), Gen::Lstm(b)) => a.restore(b), _ => {} }
    }
    pub fn reset(&mut self) { match self { Gen::Wave(n) => n.reset(), Gen::Lstm(n) => n.reset() } }
    pub fn macs(&self) -> usize { match self { Gen::Wave(n) => n.macs(), Gen::Lstm(n) => n.macs() } }
    /// "WaveNet 2 arrays, 16+8 channels" style description for the UI.
    pub fn describe(&self) -> String {
        match self {
            Gen::Wave(n) => format!("WaveNet, {} layer array{} ({} channels)", n.arrays.len(), if n.arrays.len() == 1 { "" } else { "s" }, n.arrays.iter().map(|a| a.ch.to_string()).collect::<Vec<_>>().join("+")),
            Gen::Lstm(n) => format!("LSTM, {} layers of {}", n.layers.len(), n.hid),
        }
    }
}
