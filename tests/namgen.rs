//! The general NAM engine (src/namgen.rs): standard amp / cabinet captures (several layer arrays, gating, LSTM). No model files are needed:
//! small synthetic networks with random weights are run both by the engine and by a deliberately naive whole-signal reference written
//! straight from the format description (history as plain arrays, zero before t = 0), and the two must agree.
use pedalz::nam::{NamModel, Quality};
use serde_json::{json, Value};

struct Rng(u64);
impl Rng { fn next(&mut self) -> f64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((self.0 >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0 } }

#[derive(Clone)]
struct Arr { ch: usize, bn: usize, hs: usize, hk: usize, ks: Vec<usize>, ds: Vec<usize>, gate: &'static str, head_bias: bool, l1: bool }
#[derive(Clone)]
struct Net { arrays: Vec<Arr>, new_style: bool }

fn in_size(n: &Net, i: usize) -> usize { if i == 0 { 1 } else { n.arrays[i - 1].ch } }
fn cout(a: &Arr) -> usize { if a.gate == "none" { a.bn } else { 2 * a.bn } }

fn weight_count(n: &Net) -> usize {
    n.arrays.iter().enumerate().map(|(i, a)| {
        let co = cout(a);
        in_size(n, i) * a.ch + a.ks.iter().map(|k| co * a.ch * k + co + co + if a.l1 { a.bn * a.ch + a.ch } else { 0 }).sum::<usize>() + a.hs * a.bn * a.hk + if a.head_bias { a.hs } else { 0 }
    }).sum::<usize>() + 1
}

fn weights(n: &Net, seed: u64) -> Vec<f32> {
    let mut r = Rng(seed);
    let total = weight_count(n);
    (0..total).map(|i| if i == total - 1 { 0.31 } else { (r.next() * 0.35) as f32 }).collect()
}

fn model_json(n: &Net, w: &[f32]) -> Value {
    let layers: Vec<Value> = n.arrays.iter().enumerate().map(|(i, a)| {
        if n.new_style {
            json!({
                "input_size": in_size(n, i), "condition_size": 1, "channels": a.ch, "bottleneck": a.bn,
                "head": {"out_channels": a.hs, "kernel_size": a.hk, "bias": a.head_bias},
                "kernel_sizes": a.ks, "dilations": a.ds, "activation": "Tanh",
                "gating_mode": vec![a.gate; a.ks.len()],
                "layer1x1": {"active": a.l1, "groups": 1}, "head1x1": {"active": false, "out_channels": a.hs, "groups": 1},
                "groups_input": 1, "groups_input_mixin": 1
            })
        } else {
            json!({
                "input_size": in_size(n, i), "condition_size": 1, "head_size": a.hs, "channels": a.ch, "kernel_size": a.ks[0],
                "dilations": a.ds, "activation": "Tanh", "gated": a.gate == "gated", "head_bias": a.head_bias
            })
        }
    }).collect();
    json!({
        "version": if n.new_style { "0.7.0" } else { "0.5.4" }, "architecture": "WaveNet", "sample_rate": 48000,
        "metadata": {"name": "synthetic amp", "loudness": -21.5},
        "config": {"layers": layers, "head": null, "head_scale": 0.02},
        "weights": w
    })
}

fn sigmoid(x: f64) -> f64 { 1.0 / (1.0 + (-x).exp()) }

/// Whole-signal reference of the format description: `x` with zeros before it.
fn reference(n: &Net, w: &[f32], x: &[f64]) -> Vec<f64> {
    let t_n = x.len();
    let mut it = w.iter().map(|v| *v as f64);
    let mut next = || it.next().expect("weights");
    let mut layer_in: Vec<Vec<f64>> = x.iter().map(|v| vec![*v]).collect();
    let mut head_prev: Option<Vec<Vec<f64>>> = None;
    for (ai, a) in n.arrays.iter().enumerate() {
        let (ch, bn, co) = (a.ch, a.bn, cout(a));
        let ins = in_size(n, ai);
        let re: Vec<Vec<f64>> = (0..ch).map(|_| (0..ins).map(|_| next()).collect()).collect();
        let mut h: Vec<Vec<f64>> = (0..t_n).map(|t| (0..ch).map(|o| (0..ins).map(|i| re[o][i] * layer_in[t][i]).sum()).collect()).collect();
        let mut acc: Vec<Vec<f64>> = match &head_prev { Some(p) => p.clone(), None => vec![vec![0.0; bn]; t_n] };
        for (&k, &d) in a.ks.iter().zip(&a.ds) {
            let cw: Vec<Vec<Vec<f64>>> = (0..co).map(|_| (0..ch).map(|_| (0..k).map(|_| next()).collect()).collect()).collect();
            let cb: Vec<f64> = (0..co).map(|_| next()).collect();
            let mx: Vec<f64> = (0..co).map(|_| next()).collect();
            let (l1, l1b): (Vec<Vec<f64>>, Vec<f64>) = if a.l1 { ((0..ch).map(|_| (0..bn).map(|_| next()).collect()).collect(), (0..ch).map(|_| next()).collect()) } else { (vec![], vec![]) };
            let mut newh = h.clone();
            for t in 0..t_n {
                let z: Vec<f64> = (0..co).map(|o| {
                    let mut s = cb[o] + mx[o] * x[t];
                    for i in 0..ch { for tap in 0..k {
                        let back = d * (k - 1 - tap);
                        if t >= back { s += cw[o][i][tap] * h[t - back][i]; }
                    } }
                    s
                }).collect();
                let act: Vec<f64> = (0..bn).map(|j| match a.gate {
                    "gated" => z[j].tanh() * sigmoid(z[bn + j]),
                    "blended" => { let al = sigmoid(z[bn + j]); al * z[j].tanh() + (1.0 - al) * z[j] }
                    _ => z[j].tanh(),
                }).collect();
                for j in 0..bn { acc[t][j] += act[j]; }
                if a.l1 { for c in 0..ch { newh[t][c] = h[t][c] + l1b[c] + (0..bn).map(|b| l1[c][b] * act[b]).sum::<f64>(); } }
            }
            h = newh;
        }
        let hw: Vec<Vec<Vec<f64>>> = (0..a.hs).map(|_| (0..bn).map(|_| (0..a.hk).map(|_| next()).collect()).collect()).collect();
        let hb: Vec<f64> = if a.head_bias { (0..a.hs).map(|_| next()).collect() } else { vec![0.0; a.hs] };
        let hout: Vec<Vec<f64>> = (0..t_n).map(|t| (0..a.hs).map(|o| {
            let mut s = hb[o];
            for i in 0..bn { for tap in 0..a.hk { let back = a.hk - 1 - tap; if t >= back { s += hw[o][i][tap] * acc[t - back][i]; } } }
            s
        }).collect()).collect();
        layer_in = h; head_prev = Some(hout);
    }
    let scale = next();
    head_prev.unwrap().iter().map(|o| o[0] * scale).collect()
}

/// What the engine does with `x` after its own silence warm-up: the reference gets the same silence in front.
fn compare(n: &Net, seed: u64, force_general: bool) -> f64 {
    let w = weights(n, seed);
    let mut m = NamModel::from_json_with(&model_json(n, &w).to_string(), Quality::Full, force_general).expect("loads");
    let rf = m.receptive_field;
    let mut r = Rng(seed + 1);
    let x: Vec<f32> = (0..1500).map(|i| ((r.next() * 0.6) as f32) * if i < 700 { 1.0 } else { 0.1 }).collect();
    let silence = rf + 64;
    let mut full: Vec<f64> = vec![0.0; silence];
    full.extend(x.iter().map(|v| *v as f64));
    let want = reference(n, &w, &full);
    let mut got = x.clone();
    m.process_in_place(&mut got);
    got.iter().zip(&want[silence..]).map(|(a, b)| (*a as f64 - b).abs()).fold(0.0, f64::max)
}

fn standard(new_style: bool, gate: &'static str) -> Net {
    Net { new_style, arrays: vec![
        Arr { ch: 6, bn: 6, hs: 4, hk: 1, ks: vec![3; 5], ds: vec![1, 2, 4, 8, 16], gate, head_bias: false, l1: true },
        Arr { ch: 4, bn: 4, hs: 1, hk: 1, ks: vec![3; 4], ds: vec![1, 2, 4, 8], gate, head_bias: true, l1: true },
    ] }
}

#[test]
fn the_standard_two_array_wavenet_matches_the_reference_in_both_file_styles() {
    for (style, gate) in [(false, "none"), (true, "none")] {
        let e = compare(&standard(style, gate), 21, false);
        assert!(e < 2e-5, "new_style={style} gate={gate}: max difference {e}");
    }
}

#[test]
fn gated_and_blended_layers_match_the_reference() {
    for (style, gate) in [(false, "gated"), (true, "gated"), (true, "blended")] {
        let e = compare(&standard(style, gate), 22, false);
        assert!(e < 2e-5, "new_style={style} gate={gate}: max difference {e}");
    }
}

#[test]
fn a_bottleneck_a_head_kernel_and_no_layer_1x1_match_the_reference() {
    let n = Net { new_style: true, arrays: vec![
        Arr { ch: 5, bn: 3, hs: 3, hk: 4, ks: vec![3, 2, 3], ds: vec![1, 3, 9], gate: "gated", head_bias: true, l1: true },
        Arr { ch: 3, bn: 3, hs: 1, hk: 2, ks: vec![3, 3], ds: vec![1, 4], gate: "none", head_bias: true, l1: false },
    ] };
    let e = compare(&n, 23, false);
    assert!(e < 2e-5, "max difference {e}");
}

#[test]
fn the_general_engine_agrees_with_the_fast_one_on_a_small_single_array_model() {
    // 8 channels, one array, the newer head object: both engines can run it
    let n = Net { new_style: true, arrays: vec![Arr { ch: 8, bn: 8, hs: 1, hk: 4, ks: vec![3, 3, 3, 3], ds: vec![1, 2, 4, 8], gate: "none", head_bias: true, l1: true }] };
    let w = weights(&n, 24);
    let text = model_json(&n, &w).to_string();
    let mut fast = NamModel::from_json_with(&text, Quality::Full, false).unwrap();
    let mut general = NamModel::from_json_with(&text, Quality::Full, true).unwrap();
    assert!(fast.describe().contains("8 channels") && !fast.describe().contains("layer array"), "{}", fast.describe());
    assert!(general.describe().contains("1 layer array (8 channels)"), "{}", general.describe());
    let mut r = Rng(5);
    let x: Vec<f32> = (0..4000).map(|_| (r.next() * 0.7) as f32).collect();
    let (mut a, mut b) = (x.clone(), x.clone());
    fast.process_in_place(&mut a); general.process_in_place(&mut b);
    let d = a.iter().zip(&b).map(|(p, q)| (p - q).abs()).fold(0.0, f32::max);
    assert!(d < 1e-5, "fast and general engines differ by {d}");
}

#[test]
fn a_model_the_fast_engine_cannot_run_falls_back_to_the_general_one() {
    let n = standard(false, "none");
    let m = NamModel::from_json(&model_json(&n, &weights(&n, 25)).to_string(), Quality::Full).unwrap();
    assert!(m.describe().contains("2 layer arrays (6+4 channels)"), "{}", m.describe());
    assert_eq!(m.name, "synthetic amp");
    assert_eq!(m.loudness, Some(-21.5));
    assert!(m.receptive_field > 60, "receptive field {}", m.receptive_field);
}

// ---- LSTM ------------------------------------------------------------------------------------------------------------------------------

fn lstm_weights(layers: usize, hid: usize, seed: u64) -> Vec<f32> {
    let mut r = Rng(seed);
    let n: usize = (0..layers).map(|l| { let i = if l == 0 { 1 } else { hid }; 4 * hid * (i + hid) + 4 * hid + 2 * hid }).sum::<usize>() + hid + 1;
    (0..n).map(|_| (r.next() * 0.4) as f32).collect()
}
fn lstm_json(layers: usize, hid: usize, w: &[f32]) -> Value {
    json!({"version": "0.5.4", "architecture": "LSTM", "sample_rate": 48000, "metadata": {"loudness": -18.0},
           "config": {"num_layers": layers, "input_size": 1, "hidden_size": hid}, "weights": w})
}
fn lstm_reference(layers: usize, hid: usize, w: &[f32], x: &[f64]) -> Vec<f64> {
    let mut it = w.iter().map(|v| *v as f64);
    let mut next = || it.next().unwrap();
    struct L { w: Vec<Vec<f64>>, b: Vec<f64>, h: Vec<f64>, c: Vec<f64> }
    let mut ls: Vec<L> = (0..layers).map(|l| {
        let i = if l == 0 { 1 } else { hid };
        let w: Vec<Vec<f64>> = (0..4 * hid).map(|_| (0..i + hid).map(|_| next()).collect()).collect();
        let b: Vec<f64> = (0..4 * hid).map(|_| next()).collect();
        let h: Vec<f64> = (0..hid).map(|_| next()).collect();
        let c: Vec<f64> = (0..hid).map(|_| next()).collect();
        L { w, b, h, c }
    }).collect();
    let hw: Vec<f64> = (0..hid).map(|_| next()).collect();
    let hb = next();
    x.iter().map(|&xv| {
        let mut input = vec![xv];
        for l in ls.iter_mut() {
            let xh: Vec<f64> = input.iter().chain(l.h.iter()).copied().collect();
            let g: Vec<f64> = (0..4 * hid).map(|r| l.b[r] + l.w[r].iter().zip(&xh).map(|(a, b)| a * b).sum::<f64>()).collect();
            for j in 0..hid {
                let (i, f, gg, o) = (sigmoid(g[j]), sigmoid(g[hid + j]), g[2 * hid + j].tanh(), sigmoid(g[3 * hid + j]));
                l.c[j] = f * l.c[j] + i * gg;
                l.h[j] = o * l.c[j].tanh();
            }
            input = l.h.clone();
        }
        hb + hw.iter().zip(&input).map(|(a, b)| a * b).sum::<f64>()
    }).collect()
}

#[test]
fn an_lstm_matches_the_reference() {
    for (layers, hid) in [(1, 6), (2, 5)] {
        let w = lstm_weights(layers, hid, 31);
        let mut m = NamModel::from_json(&lstm_json(layers, hid, &w).to_string(), Quality::Full).unwrap();
        assert!(m.describe().starts_with("LSTM"), "{}", m.describe());
        let mut r = Rng(9);
        let x: Vec<f32> = (0..800).map(|_| (r.next() * 0.5) as f32).collect();
        let mut full = vec![0.0f64; m.receptive_field + 64];
        full.extend(x.iter().map(|v| *v as f64));
        let want = lstm_reference(layers, hid, &w, &full);
        let skip = m.receptive_field + 64;
        let mut got = x.clone();
        m.process_in_place(&mut got);
        let d = got.iter().zip(&want[skip..]).map(|(a, b)| (*a as f64 - b).abs()).fold(0.0, f64::max);
        assert!(d < 1e-4, "{layers} layers of {hid}: max difference {d}");
    }
}

// ---- refusals and state ----------------------------------------------------------------------------------------------------------------

#[test]
fn the_weight_count_is_checked_exactly_and_unknown_features_are_refused() {
    let n = standard(true, "none");
    let w = weights(&n, 41);
    let load = |j: &Value| NamModel::from_json(&j.to_string(), Quality::Full);
    assert!(load(&model_json(&n, &w)).is_ok());
    let mut short = w.clone(); short.pop();
    assert!(load(&model_json(&n, &short)).unwrap_err().contains("ran out"));
    let mut long = w.clone(); long.push(0.0);
    assert!(load(&model_json(&n, &long)).unwrap_err().contains("more weights"));
    let mut j = model_json(&n, &w); j["config"]["layers"][0]["conv_pre_film"] = json!({"active": true, "shift": true, "groups": 1});
    assert!(load(&j).unwrap_err().contains("conv_pre_film"));
    let mut j = model_json(&n, &w); j["config"]["layers"][0]["groups_input"] = json!(2);
    assert!(load(&j).unwrap_err().contains("groups_input"));
    let mut j = model_json(&n, &w); j["config"]["layers"][0]["head1x1"]["active"] = json!(true);
    assert!(load(&j).is_err());
    let mut j = model_json(&n, &w); j["config"]["head"] = json!({"channels": 1, "out_channels": 1, "kernel_sizes": [1], "activation": "Tanh"});
    assert!(load(&j).unwrap_err().contains("post-stack"));
    let mut j = model_json(&n, &w); j["architecture"] = json!("ConvNet");
    assert!(load(&j).unwrap_err().contains("not supported"));
    let mut j = model_json(&n, &w); j["config"]["layers"][1]["input_size"] = json!(3);
    assert!(load(&j).unwrap_err().contains("does not fit"));
}

#[test]
fn restoring_a_general_model_gives_the_state_of_a_fresh_one() {
    for text in [model_json(&standard(false, "gated"), &weights(&standard(false, "gated"), 51)).to_string(), lstm_json(2, 5, &lstm_weights(2, 5, 52)).to_string()] {
        let pristine = NamModel::from_json(&text, Quality::Full).unwrap();
        let mut used = pristine.clone();
        let mut r = Rng(2);
        let noise: Vec<f32> = (0..3000).map(|_| (r.next() * 0.5) as f32).collect();
        let mut a = noise.clone(); used.process_in_place(&mut a);
        used.restore_from(&pristine);
        let mut fresh = pristine.clone();
        let (mut b, mut c) = (noise.clone(), noise.clone());
        used.process_in_place(&mut b); fresh.process_in_place(&mut c);
        assert_eq!(b, c, "restore_from must give the state of a fresh copy");
        assert_eq!(a, c);
        let mut quiet = pristine.clone();
        let mut z = vec![0.0f32; 2000]; quiet.process_in_place(&mut z);
        assert!(z.iter().all(|v| (v - z[0]).abs() < 1e-5), "silence must give a steady output");
    }
}

#[test]
fn a_standard_sized_amp_runs_much_faster_than_real_time() {
    // 16 + 8 channels, ten layers each, dilations 1..512 twice: the size of a typical standard capture
    let ds: Vec<usize> = (0..10).map(|i| 1usize << i).collect();
    let n = Net { new_style: false, arrays: vec![
        Arr { ch: 16, bn: 16, hs: 8, hk: 1, ks: vec![3; 10], ds: ds.clone(), gate: "none", head_bias: false, l1: true },
        Arr { ch: 8, bn: 8, hs: 1, hk: 1, ks: vec![3; 10], ds, gate: "none", head_bias: true, l1: true },
    ] };
    let mut m = NamModel::from_json(&model_json(&n, &weights(&n, 61)).to_string(), Quality::Full).unwrap();
    let mut r = Rng(3);
    let mut x: Vec<f32> = (0..48000 * 3).map(|_| (r.next() * 0.3) as f32).collect();
    let t0 = std::time::Instant::now();
    for c in x.chunks_mut(128) { m.process_in_place(c); }
    let secs = t0.elapsed().as_secs_f64();
    println!("standard-size WaveNet ({} multiply-adds per sample, receptive field {}): {:.0}x realtime ({:.1} % of one core)", m.macs_per_sample(), m.receptive_field, 3.0 / secs, secs / 3.0 * 100.0);
    assert!(x.iter().all(|v| v.is_finite()));
    assert!(secs < 3.0 / 3.0, "must run at least 3x faster than realtime: took {secs:.2} s for 3 s");
}
