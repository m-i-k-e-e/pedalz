//! The Rust port must reproduce the JavaScript DSP (the version that was voiced by ear),
//! sample for sample, on vectors rendered by `test/gen-reference.js`.
use pedalz::dsp::{MetalZone, Tuning};
use pedalz::params::{Params, ALL, P};
use std::sync::Arc;

fn floats(v: &serde_like::Value) -> Vec<f32> { v.as_array().iter().map(|x| *x as f32).collect() }

/// Minimal JSON reader just for the reference file (keeps the crate dependency-free).
mod serde_like {
    use std::collections::BTreeMap;
    #[derive(Debug, Clone)]
    pub enum Value { Num(f64), Arr(Vec<f64>), Obj(BTreeMap<String, Value>) }
    impl Value {
        pub fn as_array(&self) -> &Vec<f64> { match self { Value::Arr(a) => a, _ => panic!("not array") } }
        pub fn as_obj(&self) -> &BTreeMap<String, Value> { match self { Value::Obj(o) => o, _ => panic!("not object") } }
        pub fn as_num(&self) -> f64 { match self { Value::Num(n) => *n, _ => panic!("not number") } }
    }
    pub fn parse(s: &str) -> Value { let b = s.as_bytes(); let mut i = 0; value(b, &mut i) }
    fn ws(b: &[u8], i: &mut usize) { while *i < b.len() && (b[*i] as char).is_whitespace() { *i += 1 } }
    fn value(b: &[u8], i: &mut usize) -> Value {
        ws(b, i);
        match b[*i] {
            b'{' => {
                *i += 1; let mut m = BTreeMap::new();
                loop {
                    ws(b, i); if b[*i] == b'}' { *i += 1; break }
                    if b[*i] == b',' { *i += 1; continue }
                    let k = string(b, i); ws(b, i); *i += 1; // ':'
                    m.insert(k, value(b, i));
                }
                Value::Obj(m)
            }
            b'[' => {
                *i += 1; let mut a = vec![];
                loop {
                    ws(b, i); if b[*i] == b']' { *i += 1; break }
                    if b[*i] == b',' { *i += 1; continue }
                    a.push(value(b, i).as_num());
                }
                Value::Arr(a)
            }
            _ => { let s = *i; while *i < b.len() && !b",]} \n".contains(&b[*i]) { *i += 1 } Value::Num(std::str::from_utf8(&b[s..*i]).unwrap().parse().unwrap()) }
        }
    }
    fn string(b: &[u8], i: &mut usize) -> String { *i += 1; let s = *i; while b[*i] != b'"' { *i += 1 } let r = std::str::from_utf8(&b[s..*i]).unwrap().to_string(); *i += 1; r }
}

fn render(fx: &mut MetalZone, input: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0f32; input.len()];
    for (i, o) in input.chunks(128).zip(out.chunks_mut(128)) { fx.process(i, o); }
    out
}

#[test]
fn matches_javascript_reference() {
    let json = serde_like::parse(include_str!("reference.json"));
    let root = json.as_obj();
    let rate = root["sampleRate"].as_num();
    let input = floats(&root["input"]);
    let cases = root["cases"].as_obj();
    assert_eq!(cases.len(), 4);
    for (name, c) in cases {
        let c = c.as_obj();
        let params = Arc::new(Params::new());
        for p in ALL { if let Some(v) = c["params"].as_obj().get(p.key()) { params.set(p, v.as_num()); } }
        let mut fx = MetalZone::with_tuning(rate, params, None, Tuning::legacy());
        fx.snap_parameters();
        let y = render(&mut fx, &input);
        let want = floats(&c["output"]);
        let (mut max_err, mut peak) = (0f32, 0f32);
        for (a, b) in y.iter().zip(&want) { max_err = max_err.max((a - b).abs()); peak = peak.max(b.abs()); }
        println!("case {name}: max |rust - js| = {max_err:e} (reference peak {peak})");
        assert!(peak > 0.01, "reference for {name} is silent — test would be vacuous");
        assert!(max_err < 1e-4, "case {name}: max error {max_err}");
    }
}

#[test]
fn stable_and_bounded_across_range() {
    for d in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let params = Arc::new(Params::new());
        for p in ALL { params.set(p, if p == P::Dist { d } else if p == P::Bypass { 0.0 } else { 1.0 }); }
        let mut fx = MetalZone::new(44100.0, params);
        fx.snap_parameters();
        let mut peak = 0f32;
        for blk in 0..200 {
            let inp: Vec<f32> = (0..128).map(|i| 0.9 * (2.0 * std::f32::consts::PI * 110.0 * (blk * 128 + i) as f32 / 44100.0).sin()).collect();
            let mut out = vec![0f32; 128];
            fx.process(&inp, &mut out);
            for v in &out { assert!(v.is_finite()); peak = peak.max(v.abs()); }
        }
        assert!(peak <= 1.0001, "dist={d}: peak {peak}");
    }
}

#[test]
fn realtime_budget() {
    let params = Arc::new(Params::new());
    let mut fx = MetalZone::new(48000.0, params);
    let inp: Vec<f32> = (0..128).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
    let mut out = vec![0f32; 128];
    let t0 = std::time::Instant::now();
    for _ in 0..(48000 / 128 * 10) { fx.process(&inp, &mut out); }
    let secs = t0.elapsed().as_secs_f64();
    println!("speed: {:.0}x realtime ({:.2}% of one core)", 10.0 / secs, 100.0 * secs / 10.0);
    assert!(secs < 5.0);
}
