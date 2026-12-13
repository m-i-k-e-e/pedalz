//! Developer tool (not part of the app): tunes the built-in AC-3 voicings (`ac3::Tuning`) against the four neural captures of a real AC-3 (one per mode).
//! It renders a guitar recording through every capture (the target: the capture's output with the pedal's output trim `nam_db` of that mode) and through the EQ voicing
//! with BODY and TOP at 5 (the captures were made with them at 12 o'clock), REVERB 0 and LEVEL 5, compares them (long-term level, and the level of 1/3-octave bands frame
//! by frame, in dB) and searches the numbers of one mode at a time with a separable CMA-ES (the compressor is part of the voicing, so the levels at three input levels count).
//! The capture files are only read here; only fitted numbers are kept.
//!
//!   ac3fit baseline [--tuning FILE]                   loss of a tuning on the four captures (default: the original voicings, `Tuning::legacy()`)
//!   ac3fit fit --mode I --out FILE [--init FILE] [--gens N]     fit the 18 numbers of mode I (0 STANDARD, 1 JUMBO, 2 ENHANCED, 3 PIEZO); FILE holds all four modes
//!   ac3fit spec I [--tuning FILE]                     band-by-band spectrum of capture I (target, model, difference)
//!   ac3fit dump I DIR [--tuning FILE]                 write target.wav and model.wav of capture I on the first excitation
//! Inputs: IN.wav and TEST.wav (48 kHz mono float) are looked for in $MT2FIT_DIR.
use pedalz::nam::{Bank, Quality, FILE_NAMES};
use pedalz::params::{Params, P};
use pedalz::ac3::{self, Ac3, Tuning};
use std::sync::atomic::{AtomicUsize, Ordering};
use pedalz::wavio::{encode_wav_f32, parse_wav, Wav};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

const FS: f64 = 48000.0;
const SKIP: usize = 24000;
/// Which mode `evaluate` scores (99 = all four).
static SEL: AtomicUsize = AtomicUsize::new(99);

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

struct Cap { label: String, knobs: [f64; 3] }   // mode index, body, top (the last two at 0.5)

struct Setup { ctx: Ctx, excs: Vec<Vec<f32>>, exc_names: Vec<String>, caps: Vec<Cap>, targets: Vec<Vec<Target>> }

fn load_wav(p: &PathBuf) -> Vec<f32> { let w = parse_wav(&std::fs::read(p).expect("wav")).expect("parse"); assert_eq!(w.rate, 48000); w.channels[0].clone() }

const FIT_EXCS: [usize; 3] = [0, 1, 2];

fn setup() -> Setup {
    let dir = PathBuf::from(std::env::var("MT2FIT_DIR").expect("MT2FIT_DIR"));
    let (inp, test) = (load_wav(&dir.join("in.wav")), load_wav(&dir.join("test.wav")));
    let seg = |x: &[f32], a: f64, b: f64, gain_db: f64| -> Vec<f32> { let g = 10f32.powf(gain_db as f32 / 20.0); x[(a * FS) as usize..((b * FS) as usize).min(x.len())].iter().map(|v| v * g).collect() };
    // 0, 1 and 2 are used for the fit; the rest only to check it
    let excs = vec![seg(&inp, 0.0, 6.0, 0.0), seg(&inp, 8.5, 13.0, -12.0), seg(&inp, 0.0, 6.0, -24.0), seg(&test, 0.0, 10.0, 0.0), seg(&test, 0.0, 6.0, -12.0), seg(&inp, 13.0, 16.5, 0.0)];
    let exc_names = ["in 0-6 s", "in 8.5-13 s -12 dB", "in 0-6 s -24 dB", "test 0-10 s", "test 0-6 s -12 dB", "in 13-16.5 s"].map(String::from).to_vec();
    let models = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("models");
    let bank = Bank::load_files(&models, &FILE_NAMES, Quality::Full);
    assert_eq!(bank.count(), 4, "the four AC-3 captures must be in ./models: {:?}", bank.notes);
    let ctx = Ctx::new();
    let caps: Vec<Cap> = (0..4).map(|m| Cap { label: ac3::MODES[m].to_string(), knobs: [m as f64, 0.5, 0.5] }).collect();
    let mut targets = vec![];
    for c in 0..caps.len() {
        let makeup = 10f32.powf(ac3::VOICES[c].nam_db as f32 / 20.0);      // LEVEL 5 and the pedal's input gain (0 dB) leave only the mode's trim
        let mut row = vec![];
        for e in 0..excs.len() {
            let mut m = bank.get(c).expect("model").clone();
            let mut y = excs[e].clone();
            for ch in y.chunks_mut(128) { m.process_in_place(ch); }
            for v in y.iter_mut() { *v *= makeup; }
            let bands = band_power(&y, &ctx.edges, &ctx.window);
            let frame_e: Vec<f32> = bands.iter().map(|b| b.iter().sum()).collect();
            let top = frame_e.iter().cloned().fold(0.0, f32::max);
            let weight = frame_e.iter().map(|&e| if e > top * 1e-4 { 1.0 } else { 0.0 }).collect();
            row.push(Target { rms_db: db(rms(&y)), bands, weight, sig: y });
        }
        targets.push(row);
    }
    Setup { ctx, excs, exc_names, caps, targets }
}

fn render(t: &Tuning, k: &[f64; 3], x: &[f32]) -> Vec<f32> {
    let p = Arc::new(Params::new());
    p.set(P::Ac3Bypass, 0.0); p.set(P::Ac3Neural, 0.0); p.set(P::Ac3Mode, ac3::mode_value(k[0] as usize)); p.set(P::Ac3Body, k[1]); p.set(P::Ac3Top, k[2]); p.set(P::Ac3Reverb, 0.0); p.set(P::Ac3Level, 0.5);
    let mut z = Ac3::with_tuning(FS, p, None, *t);
    let mut out = x.to_vec();
    for ch in out.chunks_mut(128) { z.process_in_place(ch); }
    out
}

// ---- the numbers that are searched -----------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Dim { name: String, lo: f64, hi: f64, log: bool, scale: f64 }
const PER: usize = 21;
const NAMES: [&str; PER] = ["hp_hz", "box_hz", "box_db", "scoop_hz", "scoop_db", "scoop_q", "body_hz", "body_q", "body_db", "top_hz", "top_q", "top_db", "air_hz", "air_db", "lp_hz", "comp", "att_ms", "makeup_db", "exc_hz", "exc_drive", "exc_db"];
const BOUNDS: [(f64, f64, bool); PER] = [(30.0, 400.0, true), (100.0, 600.0, true), (-12.0, 6.0, false), (200.0, 2500.0, true), (-12.0, 4.0, false), (0.3, 3.0, true), (60.0, 300.0, true), (0.5, 4.0, true), (1.0, 14.0, false),
    (800.0, 8000.0, true), (0.5, 4.0, true), (1.0, 14.0, false), (2000.0, 14000.0, true), (-10.0, 18.0, false), (4000.0, 22000.0, true), (0.0, 1.0, false), (0.5, 40.0, true), (-12.0, 12.0, false), (2000.0, 12000.0, true), (0.5, 60.0, true), (-60.0, 6.0, false)];
fn dims() -> Vec<Dim> {
    (0..4).flat_map(|m| (0..PER).map(move |i| Dim { name: format!("m{m}_{}", NAMES[i]), lo: BOUNDS[i].0, hi: BOUNDS[i].1, log: BOUNDS[i].2, scale: 6.0 })).collect()
}
fn to_vec(t: &Tuning) -> Vec<f64> {
    t.voices.iter().flat_map(|v| [v.hp_hz, v.box_hz, v.box_db, v.scoop_hz, v.scoop_db, v.scoop_q, v.body_hz, v.body_q, v.body_db, v.top_hz, v.top_q, v.top_db, v.air_hz, v.air_db, v.lp_hz, v.comp, v.att_ms, v.makeup_db, v.exc_hz, v.exc_drive, v.exc_db.max(-60.0)]).collect()
}
fn from_vec(base: &Tuning, v: &[f64]) -> Tuning {
    let mut t = *base;
    for m in 0..4 {
        let x = &v[m * PER..(m + 1) * PER];
        let o = &mut t.voices[m];
        o.hp_hz = x[0]; o.box_hz = x[1]; o.box_db = x[2]; o.scoop_hz = x[3]; o.scoop_db = x[4]; o.scoop_q = x[5]; o.body_hz = x[6]; o.body_q = x[7]; o.body_db = x[8];
        o.top_hz = x[9]; o.top_q = x[10]; o.top_db = x[11]; o.air_hz = x[12]; o.air_db = x[13]; o.lp_hz = x[14]; o.comp = x[15]; o.att_ms = x[16]; o.makeup_db = x[17]; o.exc_hz = x[18]; o.exc_drive = x[19]; o.exc_db = x[20];
    }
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
    for (i, d) in dims().iter().enumerate() { if let Some(x) = map.get(d.name.as_str()) { v[i] = *x; } }
    from_vec(&Tuning::legacy(), &v)
}
fn clamp_dims(v: &mut [f64]) { for (x, d) in v.iter_mut().zip(dims()) { *x = x.clamp(d.lo, d.hi); } }
/// Search coordinates: ln for log dims, value / scale otherwise, so one unit is a comparable change everywhere.
fn encode(v: &[f64]) -> Vec<f64> { v.iter().zip(dims()).map(|(x, d)| if d.log { x.ln() } else { x / d.scale }).collect() }
fn decode(u: &[f64]) -> Vec<f64> { let mut v: Vec<f64> = u.iter().zip(dims()).map(|(x, d)| if d.log { x.exp() } else { x * d.scale }).collect(); clamp_dims(&mut v); v }

// ---- evaluation ------------------------------------------------------------------------------------------------------------------------

fn evaluate(s: &Setup, t: &Tuning, excs: &[usize]) -> f64 {
    let mut sum = 0.0; let mut n = 0.0;
    let sel = SEL.load(Ordering::Relaxed);
    for c in (0..s.caps.len()).filter(|&c| sel == 99 || c == sel) { for &e in excs {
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
    println!("{:22} {}", "capture", s.exc_names.iter().map(|n| format!("{:>22}", n)).collect::<Vec<_>>().join(""));
    let mut tot = vec![(0.0, 0.0); s.excs.len()];
    let rows = par_map(s.caps.len(), |c| s.excs.iter().enumerate().map(|(e, x)| { let y = render(t, &s.caps[c].knobs, x); (score(&s.ctx, &y, &s.targets[c][e]), db(rms(&y)) - s.targets[c][e].rms_db) }).collect::<Vec<_>>());
    for (c, row) in rows.iter().enumerate() {
        println!("{:22} {}", s.caps[c].label, row.iter().map(|(r, l)| format!("{:>14.2} dB {:>+5.1}", r.spec, l)).collect::<Vec<_>>().join(""));
        for (e, (r, _)) in row.iter().enumerate() { tot[e].0 += r.spec; tot[e].1 += r.level; }
    }
    let n = s.caps.len() as f64;
    println!("{:22} {}", "mean (|level| dB)", tot.iter().map(|t| format!("{:>14.2} dB {:>5.1}", t.0 / n, t.1 / n)).collect::<Vec<_>>().join(""));
    println!("fit objective (mean spec+level over the fit captures and excitations): {:.3}", evaluate(s, t, &FIT_EXCS));
}

// ---- separable CMA-ES --------------------------------------------------------------------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 11) as f64 / (1u64 << 53) as f64 }
    fn normal(&mut self) -> f64 { let (a, b) = (self.next().max(1e-12), self.next()); (-2.0 * a.ln()).sqrt() * (2.0 * std::f64::consts::PI * b).cos() }
}

fn fit(s: &Setup, init: Tuning, out: &str, gens: usize, free: Vec<usize>) {
    let excs = FIT_EXCS;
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
    println!("fitting {} captures on {} excitations, {} parameters, lambda {}", s.caps.len(), excs.len(), n, lambda);
    for g in 0..gens {
        let mut cand: Vec<(Vec<f64>, Vec<f64>)> = vec![];       // (z, x)
        for _ in 0..lambda {
            let z: Vec<f64> = (0..n).map(|_| rng.normal()).collect();
            let x: Vec<f64> = (0..n).map(|i| m[i] + sigma * cdiag[i].sqrt() * z[i]).collect();
            cand.push((z, x));
        }
        let xs: Vec<Vec<f64>> = cand.iter().map(|c| { let e = encode(&decode(&expand(&c.1))); free.iter().map(|&i| e[i]).collect() }).collect();      // clamped to the bounds
        let f = par_map(lambda, |i| evaluate(s, &from_vec(&init, &decode(&expand(&xs[i]))), &excs));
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
    println!("capture {} (drive {:.2} tone {:.2} level {:.2})", s.caps[c].label, k[0], k[1], k[2]);
    for e in 0..2 {
        let y = render(t, k, &s.excs[e]);
        let lvl = db(rms(&y)) - s.targets[c][e].rms_db;
        let g = 10f32.powf(-lvl as f32 / 20.0);
        let ys: Vec<f32> = y.iter().map(|v| v * g).collect();
        let mb = band_power(&ys, &s.ctx.edges, &s.ctx.window);
        let tb = &s.targets[c][e].bands;
        println!("excitation {} : level {:+.1} dB (model - capture)", s.exc_names[e], lvl);
        for b in 0..s.ctx.edges.len() - 1 {
            let (mut a, mut t_) = (0.0f64, 0.0f64); let mut cnt = 0.0f64;
            for (f, (x, y)) in mb.iter().zip(tb).enumerate() { if s.targets[c][e].weight[f] > 0.0 { a += x[b] as f64; t_ += y[b] as f64; cnt += 1.0; } }
            let (ta, tt) = (10.0 * (a / cnt.max(1.0) + 1e-20).log10(), 10.0 * (t_ / cnt.max(1.0) + 1e-20).log10());
            println!("{:7.0} Hz  capture {:6.1}  model {:6.1}  diff {:+5.1}", (s.ctx.edges[b] * s.ctx.edges[b + 1]).sqrt(), tt, ta, ta - tt);
        }
        println!();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("");
    let t = get("--tuning").map(|f| load(&f)).unwrap_or_else(Tuning::legacy);
    let s = setup();
    if let Some(m) = get("--mode") { SEL.store(m.parse().unwrap(), Ordering::Relaxed); }
    match cmd {
        "baseline" => report(&s, &t),
        "fit" => {
            let out = get("--out").expect("--out FILE");
            let init = get("--init").map(|f| load(&f)).unwrap_or_else(Tuning::legacy);
            let mode: usize = get("--mode").expect("--mode I").parse().unwrap();
            fit(&s, init, &out, get("--gens").and_then(|g| g.parse().ok()).unwrap_or(100), (mode * PER..(mode + 1) * PER).collect());
            report(&s, &load(&out));
        }
        "spec" => spec(&s, &t, args[2].parse().unwrap()),
        "dump" => {
            let c: usize = args[2].parse().unwrap(); let dir = PathBuf::from(&args[3]);
            std::fs::create_dir_all(&dir).unwrap();
            let y = render(&t, &s.caps[c].knobs, &s.excs[0]);
            std::fs::write(dir.join("target.wav"), encode_wav_f32(&Wav { rate: 48000, channels: vec![s.targets[c][0].sig.clone()] })).unwrap();
            std::fs::write(dir.join("model.wav"), encode_wav_f32(&Wav { rate: 48000, channels: vec![y] })).unwrap();
        }
        _ => eprintln!("usage: ac3fit baseline|fit|spec|dump (see the top of examples/ac3fit.rs)"),
    }
}
