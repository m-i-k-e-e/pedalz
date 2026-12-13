//! Developer tool (not part of the app): tunes the built-in MT-2 circuit model (`dsp::Tuning`) against the neural captures of a real MT-2.
//! It renders a guitar recording through every capture (the target) and through the circuit model with the matching knob settings, compares them
//! (long-term level, and the level of 1/3-octave bands frame by frame, in dB) and searches the model's numbers with a separable CMA-ES.
//! The capture files are only read here; nothing derived from their audio is stored except the fitted numbers.
//!
//!   mt2fit baseline [--tuning FILE]        loss of a tuning on every usable capture (default: the legacy tuning)
//!   mt2fit fit --out FILE [--init FILE] [--gens N] [--set all|fit]   search; writes the best tuning to FILE after every generation
//!   mt2fit spec I [--tuning FILE]          band-by-band spectrum of capture I (target, model, difference)
//!   mt2fit dump I DIR [--tuning FILE]      write target.wav and model.wav of capture I on the first excitation
//! Inputs: IN.wav and TEST.wav (48 kHz mono float) are looked for in $MT2FIT_DIR.
use pedalz::dsp::{MetalZone, Tuning};
use pedalz::mt2neural::MtBank;
use pedalz::params::{Params, P};
use pedalz::wavio::{encode_wav_f32, parse_wav, Wav};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
const SKIP: usize = 24000;

// ---- FFT and band analysis -------------------------------------------------------------------------------------------------------------

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n { let mut bit = n >> 1; while j & bit != 0 { j ^= bit; bit >>= 1; } j |= bit; if i < j { re.swap(i, j); im.swap(i, j); } }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        let (wr, wi) = (ang.cos() as f32, ang.sin() as f32);
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr; im[b] = im[a] - ti; re[a] += tr; im[a] += ti;
                let n_cr = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = n_cr;
            }
        }
        len <<= 1;
    }
}

const NFFT: usize = 4096;
const HOP: usize = 1024;
fn band_edges() -> Vec<f64> { let mut e = vec![]; let mut f = 80.0; while f < 16500.0 { e.push(f); f *= 2f64.powf(1.0 / 3.0); } e }

/// Power per 1/3-octave band, per frame.
fn band_power(sig: &[f32], edges: &[f64], window: &[f32]) -> Vec<Vec<f32>> {
    let mut out = vec![];
    let (mut re, mut im) = (vec![0f32; NFFT], vec![0f32; NFFT]);
    let mut pos = SKIP;
    while pos + NFFT <= sig.len() {
        for i in 0..NFFT { re[i] = sig[pos + i] * window[i]; im[i] = 0.0; }
        fft(&mut re, &mut im);
        let mut b = vec![0f32; edges.len() - 1];
        for k in 1..NFFT / 2 {
            let f = k as f64 * FS / NFFT as f64;
            if f < edges[0] || f >= edges[edges.len() - 1] { continue; }
            let band = edges.partition_point(|&e| e <= f) - 1;
            b[band] += re[k] * re[k] + im[k] * im[k];
        }
        out.push(b);
        pos += HOP;
    }
    out
}

fn rms(s: &[f32]) -> f64 { (s[SKIP..].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (s.len() - SKIP) as f64).sqrt() }
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }

struct Ctx { edges: Vec<f64>, window: Vec<f32> }
impl Ctx {
    fn new() -> Ctx {
        let window = (0..NFFT).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / NFFT as f64).cos()) as f32).collect();
        Ctx { edges: band_edges(), window }
    }
}

/// Target analysis kept per (capture, excitation).
struct Target { rms_db: f64, bands: Vec<Vec<f32>>, weight: Vec<f32>, sig: Vec<f32> }

struct Score { spec: f64, level: f64 }
impl Score { fn total(&self) -> f64 { self.spec + self.level } }

/// Spectral distance (dB, mean over bands and weighted frames) between the model and the target after matching their overall level, plus the level difference in dB.
fn score(ctx: &Ctx, model: &[f32], t: &Target) -> Score {
    let r = rms(model);
    let level = db(r) - t.rms_db;
    let g = (10f64.powf(-level / 20.0)) as f32;
    let scaled: Vec<f32> = model.iter().map(|v| v * g).collect();
    let mb = band_power(&scaled, &ctx.edges, &ctx.window);
    let (mut sum, mut wsum) = (0.0f64, 0.0f64);
    for (f, (a, b)) in mb.iter().zip(&t.bands).enumerate() {
        let w = t.weight[f] as f64;
        if w == 0.0 { continue; }
        let top_a = a.iter().cloned().fold(0.0, f32::max).max(1e-20);
        let top_b = b.iter().cloned().fold(0.0, f32::max).max(1e-20);
        let floor = top_a.max(top_b) * 1e-7;
        let mut d = 0.0;
        for k in 0..a.len() { d += (10.0 * ((a[k].max(floor)) as f64 / (b[k].max(floor)) as f64).log10()).abs(); }
        sum += w * d / a.len() as f64; wsum += w;
    }
    Score { spec: if wsum > 0.0 { sum / wsum } else { 0.0 }, level: level.abs() }
}

// ---- the setup: excitations, captures, targets -------------------------------------------------------------------------------------------

struct Cap { idx: usize, label: String, knobs: [f64; 5], fit: bool }   // knobs: low, high, mid, mid freq, dist (0..1)

fn knobs_of(c: &pedalz::mt2neural::Capture) -> Option<[f64; 5]> {
    let (mut l, mut h, mut m, mut mf) = (None, None, None, None);
    for tok in c.voicing.split_whitespace() {
        if let Some(v) = tok.strip_prefix("MF") { mf = v.parse::<f64>().ok(); }
        else if let Some(v) = tok.strip_prefix('L') { l = v.parse::<f64>().ok(); }
        else if let Some(v) = tok.strip_prefix('H') { h = v.parse::<f64>().ok(); }
        else if let Some(v) = tok.strip_prefix('M') { m = v.parse::<f64>().ok(); }
    }
    let d = c.dist?;
    let k = [l?, h?, m?, mf?, d];
    if k.iter().any(|v| *v > 10.0 || *v < 0.0) { return None; }       // "H12" and "DIST12.2" are beyond the 0 to 10 scale: left out
    Some(k.map(|v| v / 10.0))
}

struct Setup { ctx: Ctx, bank: Arc<MtBank>, excs: Vec<Vec<f32>>, exc_names: Vec<String>, caps: Vec<Cap>, targets: Vec<Vec<Target>> }

fn load_wav(p: &PathBuf) -> Vec<f32> { let w = parse_wav(&std::fs::read(p).expect("wav")).expect("parse"); assert_eq!(w.rate, 48000); w.channels[0].clone() }

fn setup(hold: Option<&str>) -> Setup {
    let dir = PathBuf::from(std::env::var("MT2FIT_DIR").expect("MT2FIT_DIR"));
    let (inp, test) = (load_wav(&dir.join("in.wav")), load_wav(&dir.join("test.wav")));
    let seg = |x: &[f32], a: f64, b: f64, gain_db: f64| -> Vec<f32> { let g = 10f32.powf(gain_db as f32 / 20.0); x[(a * FS) as usize..((b * FS) as usize).min(x.len())].iter().map(|v| v * g).collect() };
    // 0 and 1 are used for the fit; the rest only to check it
    let excs = vec![seg(&inp, 0.0, 8.5, 0.0), seg(&inp, 8.5, 13.0, -12.0), seg(&test, 0.0, 10.0, 0.0), seg(&test, 0.0, 6.0, -12.0), seg(&inp, 13.0, 16.5, 0.0)];
    let exc_names = ["in 0-8.5 s", "in 8.5-13 s -12 dB", "test 0-10 s", "test 0-6 s -12 dB", "in 13-16.5 s"].map(String::from).to_vec();
    let bank = Arc::new(MtBank::from_dir(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models")).expect("MT-2 captures in ./models"));
    let ctx = Ctx::new();
    let mut caps = vec![];
    for (i, c) in bank.caps.iter().enumerate() {
        if c.label.contains("_1") { continue; }
        if let Some(k) = knobs_of(c) {
            let fit = match hold { Some(h) => !c.voicing.starts_with(h), None => c.voicing == "L5 H5 M5 MF5" || c.voicing == "L6 H4 M6 MF5" };
            caps.push(Cap { idx: i, label: c.label.clone(), knobs: k, fit });
        }
    }
    // targets: the capture's output on every excitation (computed in parallel)
    let jobs: Vec<(usize, usize)> = (0..caps.len()).flat_map(|c| (0..excs.len()).map(move |e| (c, e))).collect();
    let results: Vec<(usize, usize, Target)> = std::thread::scope(|s| {
        let n = std::thread::available_parallelism().map_or(4, |n| n.get());
        let handles: Vec<_> = (0..n).map(|w| {
            let (jobs, caps, bank, excs, ctx) = (&jobs, &caps, &bank, &excs, &ctx);
            s.spawn(move || {
                let mut out = vec![];
                for (j, &(c, e)) in jobs.iter().enumerate() {
                    if j % n != w { continue; }
                    let mut m = bank.bank.models[caps[c].idx].as_ref().unwrap().clone();
                    let mut y = excs[e].clone();
                    for ch in y.chunks_mut(128) { m.process_in_place(ch); }
                    let bands = band_power(&y, &ctx.edges, &ctx.window);
                    let frame_e: Vec<f32> = bands.iter().map(|b| b.iter().sum()).collect();
                    let top = frame_e.iter().cloned().fold(0.0, f32::max);
                    let weight = frame_e.iter().map(|&e| if e > top * 1e-4 { 1.0 } else { 0.0 }).collect();
                    out.push((c, e, Target { rms_db: db(rms(&y)), bands, weight, sig: y }));
                }
                out
            })
        }).collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let mut targets: Vec<Vec<Option<Target>>> = (0..caps.len()).map(|_| (0..excs.len()).map(|_| None).collect()).collect();
    for (c, e, t) in results { targets[c][e] = Some(t); }
    let targets = targets.into_iter().map(|v| v.into_iter().map(|t| t.unwrap()).collect()).collect();
    Setup { ctx, bank, excs, exc_names, caps, targets }
}

fn render(t: &Tuning, k: &[f64; 5], x: &[f32]) -> Vec<f32> {
    let p = Arc::new(Params::new());
    p.set(P::Bypass, 0.0); p.set(P::Low, k[0]); p.set(P::High, k[1]); p.set(P::Mid, k[2]); p.set(P::MidFreq, k[3]); p.set(P::Dist, k[4]); p.set(P::Level, 0.5); p.set(P::Trim, 0.4);
    let mut z = MetalZone::with_tuning(FS, p, None, *t);
    z.snap_parameters();
    let mut out = vec![0f32; x.len()];
    for (i, o) in x.chunks(128).zip(out.chunks_mut(128)) { z.process(i, o); }
    out
}

// ---- the numbers that are searched -----------------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Dim { name: &'static str, lo: f64, hi: f64, log: bool, scale: f64 }
fn dims() -> Vec<Dim> {
    let d = |name, lo, hi, log| Dim { name, lo, hi, log, scale: 6.0 };
    let mut v = vec![d("a_db0", -6.0, 24.0, false), d("a_db1", 10.0, 50.0, false), d("a_hp_hz", 40.0, 2000.0, true), d("a_max_bw_hz", 300.0, 20000.0, true), d("coupling_hz", 3.0, 400.0, true),
         d("b_db0", -6.0, 24.0, false), d("b_db1", 6.0, 70.0, false), d("b_hp_hz", 100.0, 3000.0, true), d("b_max_bw_hz", 300.0, 20000.0, true), d("post_lp_hz", 1500.0, 18000.0, true),
         d("scoop_hz", 300.0, 1500.0, true), d("scoop_db", -18.0, 3.0, false), d("scoop_q", 0.3, 3.0, true),
         d("low_hz", 40.0, 400.0, true), d("low_range_db", 6.0, 24.0, false),
         d("mid_min_hz", 80.0, 800.0, true), d("mid_max_hz", 1500.0, 9000.0, true), d("mid_range_db", 6.0, 24.0, false), d("mid_q", 0.3, 4.0, true),
         d("high_hz", 2000.0, 14000.0, true), d("high_range_db", 6.0, 24.0, false), d("level_base", 0.02, 4.0, true), d("in_db", -24.0, 24.0, false)];
    // extensions (frozen at the original behaviour unless --ext is given)
    v.push(d("clip_a_n", 1.2, 8.0, true)); v.push(d("clip_b_n", 1.2, 8.0, true));
    v.push(Dim { name: "asym_a", lo: 0.5, hi: 1.5, log: false, scale: 0.25 }); v.push(Dim { name: "asym_b", lo: 0.5, hi: 1.5, log: false, scale: 0.25 });
    v.push(d("dist_curve", 0.4, 2.5, true));
    for i in 0..3 {
        let names: [&'static str; 3] = [["res0_hz", "res0_db", "res0_q"], ["res1_hz", "res1_db", "res1_q"], ["res2_hz", "res2_db", "res2_q"]][i];
        v.push(d(names[0], 100.0, 12000.0, true)); v.push(d(names[1], -15.0, 15.0, false)); v.push(d(names[2], 0.3, 5.0, true));
    }
    v
}
const N_BASE: usize = 23;
fn to_vec(t: &Tuning) -> Vec<f64> {
    let mut v = vec![t.a_db.0, t.a_db.1, t.a_hp_hz, t.a_max_bw_hz, t.coupling_hz, t.b_db.0, t.b_db.1, t.b_hp_hz, t.b_max_bw_hz, t.post_lp_hz, t.scoop_hz, t.scoop_db, t.scoop_q,
         t.low_hz, t.low_range_db, t.mid_min_hz, t.mid_max_hz, t.mid_range_db, t.mid_q, t.high_hz, t.high_range_db, t.level_base, t.in_db];
    v.extend([t.clip_a_n, t.clip_b_n, t.asym_a, t.asym_b, t.dist_curve]);
    for r in t.res { v.extend([r.0, r.1, r.2]); }
    v
}
fn from_vec(base: &Tuning, v: &[f64]) -> Tuning {
    let mut t = *base;
    t.a_db = (v[0], v[1]); t.a_hp_hz = v[2]; t.a_max_bw_hz = v[3]; t.coupling_hz = v[4]; t.b_db = (v[5], v[6]); t.b_hp_hz = v[7]; t.b_max_bw_hz = v[8]; t.post_lp_hz = v[9];
    t.scoop_hz = v[10]; t.scoop_db = v[11]; t.scoop_q = v[12]; t.low_hz = v[13]; t.low_range_db = v[14]; t.mid_min_hz = v[15]; t.mid_max_hz = v[16]; t.mid_range_db = v[17]; t.mid_q = v[18];
    t.high_hz = v[19]; t.high_range_db = v[20]; t.level_base = v[21]; t.in_db = v[22];
    t.clip_a_n = v[23]; t.clip_b_n = v[24]; t.asym_a = v[25]; t.asym_b = v[26]; t.dist_curve = v[27];
    for i in 0..3 { t.res[i] = (v[28 + 3 * i], v[29 + 3 * i], v[30 + 3 * i]); }
    t
}
fn save(t: &Tuning, path: &str) {
    let names = dims(); let v = to_vec(t);
    let s: String = names.iter().zip(&v).map(|(d, x)| format!("{}={:.6}\n", d.name, x)).collect();
    std::fs::write(path, s).unwrap();
}
fn load(path: &str) -> Tuning {
    let text = std::fs::read_to_string(path).unwrap();
    let map: HashMap<&str, f64> = text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k, v.trim().parse().unwrap())).collect();
    let mut v = to_vec(&Tuning::legacy());
    for (i, d) in dims().iter().enumerate() { if let Some(x) = map.get(d.name) { v[i] = *x; } }
    from_vec(&Tuning::legacy(), &v)
}
/// A res filter at 0 dB is "not there": the search treats |dB| < 0.15 as exactly 0 so that unused filters cost nothing.
fn clean(v: &mut [f64]) { for i in 0..3 { if v[29 + 3 * i].abs() < 0.15 { v[29 + 3 * i] = 0.0; } } }
fn clamp_dims(v: &mut [f64]) { for (x, d) in v.iter_mut().zip(dims()) { *x = x.clamp(d.lo, d.hi); } clean(v); }
/// Search coordinates: ln for log dims, value / scale otherwise, so one unit is a comparable change everywhere.
fn encode(v: &[f64]) -> Vec<f64> { v.iter().zip(dims()).map(|(x, d)| if d.log { x.ln() } else { x / d.scale }).collect() }
fn decode(u: &[f64]) -> Vec<f64> { let mut v: Vec<f64> = u.iter().zip(dims()).map(|(x, d)| if d.log { x.exp() } else { x * d.scale }).collect(); clamp_dims(&mut v); v }

// ---- evaluation ------------------------------------------------------------------------------------------------------------------------

fn evaluate(s: &Setup, t: &Tuning, caps: &[usize], excs: &[usize]) -> f64 {
    let mut sum = 0.0; let mut n = 0.0;
    for &c in caps { for &e in excs {
        let y = render(t, &s.caps[c].knobs, &s.excs[e]);
        sum += score(&s.ctx, &y, &s.targets[c][e]).total(); n += 1.0;
    } }
    sum / n
}

fn par_map<T: Send, F: Fn(usize) -> T + Sync>(n: usize, f: F) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut out: Vec<Option<T>> = (0..n).map(|_| None).collect();
    std::thread::scope(|sc| {
        let handles: Vec<_> = (0..threads).map(|w| { let f = &f; sc.spawn(move || (0..n).filter(|i| i % threads == w).map(|i| (i, f(i))).collect::<Vec<_>>()) }).collect();
        for h in handles { for (i, r) in h.join().unwrap() { out[i] = Some(r); } }
    });
    out.into_iter().map(|o| o.unwrap()).collect()
}

fn report(s: &Setup, t: &Tuning) {
    println!("{:34} {}", "capture (fit = *)", s.exc_names.iter().map(|n| format!("{:>22}", n)).collect::<Vec<_>>().join(""));
    let mut tot = vec![(0.0, 0.0, 0.0, 0.0); s.excs.len()];     // (sum spec, sum level, n) for fit set and for the held-out set separately, per excitation
    let rows = par_map(s.caps.len(), |c| s.excs.iter().enumerate().map(|(e, x)| score(&s.ctx, &render(t, &s.caps[c].knobs, x), &s.targets[c][e])).collect::<Vec<_>>());
    for (c, row) in rows.iter().enumerate() {
        println!("{:34} {}", format!("{}{}", if s.caps[c].fit { "* " } else { "  " }, s.caps[c].label),
                 row.iter().map(|r| format!("{:>14.2} dB {:>+5.1}", r.spec, 0.0 + level_signed(s, t, c, 0).min(0.0) * 0.0 + r.level)).collect::<Vec<_>>().join(""));
        for (e, r) in row.iter().enumerate() { let k = if s.caps[c].fit { 0 } else { 2 }; if k == 0 { tot[e].0 += r.spec; tot[e].1 += r.level; } else { tot[e].2 += r.spec; tot[e].3 += r.level; } }
    }
    let nf = s.caps.iter().filter(|c| c.fit).count() as f64; let nv = s.caps.len() as f64 - nf;
    println!("mean over the fit captures:      {}", tot.iter().map(|t| format!("{:>14.2} dB {:>5.1}", t.0 / nf, t.1 / nf)).collect::<Vec<_>>().join(""));
    println!("mean over the held-out captures: {}", tot.iter().map(|t| format!("{:>14.2} dB {:>5.1}", t.2 / nv, t.3 / nv)).collect::<Vec<_>>().join(""));
}
fn level_signed(s: &Setup, t: &Tuning, c: usize, e: usize) -> f64 { db(rms(&render(t, &s.caps[c].knobs, &s.excs[e]))) - s.targets[c][e].rms_db }

// ---- separable CMA-ES --------------------------------------------------------------------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 11) as f64 / (1u64 << 53) as f64 }
    fn normal(&mut self) -> f64 { let (a, b) = (self.next().max(1e-12), self.next()); (-2.0 * a.ln()).sqrt() * (2.0 * std::f64::consts::PI * b).cos() }
}

fn fit(s: &Setup, init: Tuning, out: &str, gens: usize, set_all: bool, free: Vec<usize>) {
    let caps: Vec<usize> = (0..s.caps.len()).filter(|&c| set_all || s.caps[c].fit).collect();
    println!("fit captures: {}", caps.iter().map(|&c| s.caps[c].label.as_str()).collect::<Vec<_>>().join(" | "));
    let excs = [0usize, 1];
    let n = free.len();
    let lambda = 16usize; let mu = lambda / 2;
    let w: Vec<f64> = (0..mu).map(|i| (mu as f64 + 0.5).ln() - ((i + 1) as f64).ln()).collect();
    let ws: f64 = w.iter().sum(); let w: Vec<f64> = w.iter().map(|x| x / ws).collect();
    let mueff = 1.0 / w.iter().map(|x| x * x).sum::<f64>();
    let nf = n as f64;
    let cs = (mueff + 2.0) / (nf + mueff + 5.0);
    let ds = 1.0 + 2.0 * (((mueff - 1.0) / (nf + 1.0)).sqrt() - 1.0).max(0.0) + cs;
    let cc = (4.0 + mueff / nf) / (nf + 4.0 + 2.0 * mueff / nf);
    let scale = (nf + 2.0) / 3.0;
    let c1 = scale * 2.0 / ((nf + 1.3).powi(2) + mueff);
    let cmu = (scale * 2.0 * (mueff - 2.0 + 1.0 / mueff) / ((nf + 2.0).powi(2) + mueff)).min(1.0 - c1);
    let chi = nf.sqrt() * (1.0 - 1.0 / (4.0 * nf) + 1.0 / (21.0 * nf * nf));
    let full0 = encode(&to_vec(&init));
    let expand = |u: &[f64]| -> Vec<f64> { let mut f = full0.clone(); for (k, &i) in free.iter().enumerate() { f[i] = u[k]; } f };
    let mut m: Vec<f64> = free.iter().map(|&i| full0[i]).collect();
    let (mut sigma, mut cdiag, mut ps, mut pc) = (0.25f64, vec![1.0f64; n], vec![0.0f64; n], vec![0.0f64; n]);
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let mut best = (f64::MAX, m.clone());
    println!("fitting {} captures on {} excitations, {} parameters, lambda {}", caps.len(), excs.len(), n, lambda);
    for g in 0..gens {
        let mut cand: Vec<(Vec<f64>, Vec<f64>)> = vec![];       // (z, x)
        for _ in 0..lambda {
            let z: Vec<f64> = (0..n).map(|_| rng.normal()).collect();
            let x: Vec<f64> = (0..n).map(|i| m[i] + sigma * cdiag[i].sqrt() * z[i]).collect();
            cand.push((z, x));
        }
        let xs: Vec<Vec<f64>> = cand.iter().map(|c| { let e = encode(&decode(&expand(&c.1))); free.iter().map(|&i| e[i]).collect() }).collect();      // clamped to the bounds
        let f = par_map(lambda, |i| evaluate(s, &from_vec(&init, &decode(&expand(&xs[i]))), &caps, &excs));
        let mut order: Vec<usize> = (0..lambda).collect();
        order.sort_by(|&a, &b| f[a].partial_cmp(&f[b]).unwrap());
        if f[order[0]] < best.0 { best = (f[order[0]], xs[order[0]].clone()); save(&from_vec(&init, &decode(&expand(&best.1))), out); }
        let old = m.clone();
        for i in 0..n { m[i] = (0..mu).map(|k| w[k] * xs[order[k]][i]).sum(); }
        let y: Vec<Vec<f64>> = (0..mu).map(|k| (0..n).map(|i| (xs[order[k]][i] - old[i]) / sigma).collect()).collect();
        let step: Vec<f64> = (0..n).map(|i| (m[i] - old[i]) / sigma).collect();
        for i in 0..n { ps[i] = (1.0 - cs) * ps[i] + (cs * (2.0 - cs) * mueff).sqrt() * step[i] / cdiag[i].sqrt(); }
        let pn = ps.iter().map(|x| x * x).sum::<f64>().sqrt();
        let hsig = if pn / (1.0 - (1.0 - cs).powi(2 * (g as i32 + 1))).sqrt() / chi < 1.4 + 2.0 / (nf + 1.0) { 1.0 } else { 0.0 };
        for i in 0..n {
            pc[i] = (1.0 - cc) * pc[i] + hsig * (cc * (2.0 - cc) * mueff).sqrt() * step[i];
            let rank_mu: f64 = (0..mu).map(|k| w[k] * y[k][i] * y[k][i]).sum();
            cdiag[i] = ((1.0 - c1 - cmu) * cdiag[i] + c1 * pc[i] * pc[i] + cmu * rank_mu).clamp(1e-4, 1e4);
        }
        sigma = (sigma * ((cs / ds) * (pn / chi - 1.0)).exp()).clamp(1e-3, 2.0);
        if g % 5 == 0 || g + 1 == gens { println!("gen {g:4}  best {:.3}  this gen best {:.3}  median {:.3}  sigma {:.3}", best.0, f[order[0]], f[order[lambda / 2]], sigma); }
    }
    let t = from_vec(&init, &decode(&expand(&best.1)));
    save(&t, out);
    println!("best {:.3}; written to {out}", best.0);
}

fn spec(s: &Setup, t: &Tuning, c: usize) {
    let k = &s.caps[c].knobs;
    println!("capture {} (low {:.2} high {:.2} mid {:.2} mf {:.2} dist {:.2})", s.caps[c].label, k[0], k[1], k[2], k[3], k[4]);
    for e in 0..s.excs.len() {
        let y = render(t, k, &s.excs[e]);
        let lvl = db(rms(&y)) - s.targets[c][e].rms_db;
        let g = 10f32.powf(-lvl as f32 / 20.0);
        let ys: Vec<f32> = y.iter().map(|v| v * g).collect();
        let mb = band_power(&ys, &s.ctx.edges, &s.ctx.window);
        let tb = &s.targets[c][e].bands;
        let nb = s.ctx.edges.len() - 1;
        println!("excitation {} : level {:+.1} dB (model - capture)", s.exc_names[e], lvl);
        let mut line = String::new();
        for b in 0..nb {
            let (mut a, mut t_) = (0.0f64, 0.0f64); let mut cnt = 0.0f64;
            for (f, (x, y)) in mb.iter().zip(tb).enumerate() { if s.targets[c][e].weight[f] > 0.0 { a += x[b] as f64; t_ += y[b] as f64; cnt += 1.0; } }
            let (ta, tt) = (10.0 * (a / cnt.max(1.0) + 1e-20).log10(), 10.0 * (t_ / cnt.max(1.0) + 1e-20).log10());
            line += &format!("{:7.0} Hz  capture {:6.1}  model {:6.1}  diff {:+5.1}\n", (s.ctx.edges[b] * s.ctx.edges[b + 1]).sqrt(), tt, ta, ta - tt);
        }
        print!("{line}");
        if e == 0 { println!(); }
        if e >= 1 { break; }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("");
    let t = get("--tuning").map(|f| load(&f)).unwrap_or_else(Tuning::legacy);
    let hold = get("--hold");
    let s = setup(hold.as_deref());
    match cmd {
        "baseline" => report(&s, &t),
        "fit" => {
            let out = get("--out").expect("--out FILE");
            let init = get("--init").map(|f| load(&f)).unwrap_or_else(Tuning::legacy);
            let ext = args.iter().any(|a| a == "--ext");
            let free: Vec<usize> = (0..dims().len()).filter(|&i| i < N_BASE || ext).collect();
            fit(&s, init, &out, get("--gens").and_then(|g| g.parse().ok()).unwrap_or(100), get("--set").as_deref() == Some("all"), free);
        }
        "spec" => spec(&s, &t, args[2].parse().unwrap()),
        "dump" => {
            let c: usize = args[2].parse().unwrap(); let dir = PathBuf::from(&args[3]);
            std::fs::create_dir_all(&dir).unwrap();
            let y = render(&t, &s.caps[c].knobs, &s.excs[0]);
            std::fs::write(dir.join("target.wav"), encode_wav_f32(&Wav { rate: 48000, channels: vec![s.targets[c][0].sig.clone()] })).unwrap();
            std::fs::write(dir.join("model.wav"), encode_wav_f32(&Wav { rate: 48000, channels: vec![y] })).unwrap();
        }
        _ => eprintln!("usage: mt2fit baseline|fit|spec|dump (see the top of examples/mt2fit.rs)"),
    }
}
