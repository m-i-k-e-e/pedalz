//! MD-2 style mega distortion and ML-2 style metal core: bypass, bounds, the controls do what they say, anti-aliasing, cost.
use pedalz::fxutil::Biquad;
use pedalz::md2::{self, Md2};
use pedalz::ml2::{self, Ml2};
use pedalz::params::{Params, P};
use std::f64::consts::PI;
use std::sync::Arc;

const FS: f64 = 48000.0;

fn tone(f: f64, a: f64, n: usize) -> Vec<f32> { (0..n).map(|i| (a * (2.0 * PI * f * i as f64 / FS).sin()) as f32).collect() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }
fn db(x: f64) -> f64 { 20.0 * (x + 1e-12).log10() }
/// Level of one frequency in the signal (single-bin DFT over whole cycles), as an amplitude.
fn bin(s: &[f32], f: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in s.iter().enumerate() { let w = 2.0 * PI * f * i as f64 / FS; re += *v as f64 * w.cos(); im += *v as f64 * w.sin(); }
    2.0 * (re * re + im * im).sqrt() / s.len() as f64
}
/// Total harmonic distortion of a pure tone, harmonics 2..=10 relative to the fundamental.
fn thd(s: &[f32], f: f64) -> f64 {
    let fund = bin(s, f);
    ((2..=10).map(|h| bin(s, f * h as f64).powi(2)).sum::<f64>()).sqrt() / fund
}

trait Fx { fn run(&mut self, b: &mut [f32]); fn snap(&mut self); }
impl Fx for Md2 { fn run(&mut self, b: &mut [f32]) { self.process_in_place(b) } fn snap(&mut self) { self.snap_parameters() } }
impl Fx for Ml2 { fn run(&mut self, b: &mut [f32]) { self.process_in_place(b) } fn snap(&mut self) { self.snap_parameters() } }

fn run(fx: &mut dyn Fx, x: &[f32]) -> Vec<f32> {
    let mut y = x.to_vec();
    for c in y.chunks_mut(128) { fx.run(c); }
    y
}
fn md(set: impl Fn(&Params)) -> (Arc<Params>, Md2) {
    let p = Arc::new(Params::new()); p.set(P::MdBypass, 0.0); set(&p);
    let mut m = Md2::new(FS, p.clone()); m.snap(); (p, m)
}
fn ml(set: impl Fn(&Params)) -> (Arc<Params>, Ml2) {
    let p = Arc::new(Params::new()); p.set(P::MlBypass, 0.0); set(&p);
    let mut m = Ml2::new(FS, p.clone()); m.snap(); (p, m)
}

#[test]
fn bypassed_is_bit_exact_and_silence_stays_silent() {
    let x = tone(220.0, 0.4, 24000);
    let p = Arc::new(Params::new());
    let mut m = Md2::new(FS, p.clone()); m.snap();
    assert_eq!(run(&mut m, &x), x, "MD-2 bypass must be transparent");
    let mut l = Ml2::new(FS, p.clone()); l.snap();
    assert_eq!(run(&mut l, &x), x, "ML-2 bypass must be transparent");
    let z = vec![0.0f32; 48000];
    let (_, mut m) = md(|p| { p.set(P::MdDist, 1.0); p.set(P::MdBoost, 1.0); });
    assert!(run(&mut m, &z).iter().all(|v| *v == 0.0));
    let (_, mut l) = ml(|p| p.set(P::MlDist, 1.0));
    assert!(run(&mut l, &z).iter().all(|v| *v == 0.0));
}

#[test]
fn stays_bounded_and_finite_at_extreme_settings() {
    let loud: Vec<f32> = tone(110.0, 1.0, 48000).iter().zip(tone(3300.0, 0.5, 48000)).map(|(a, b)| (a + b).clamp(-1.0, 1.0)).collect();
    for (d, b, lv) in [(1.0, 1.0, 1.0), (0.0, 0.0, 0.0), (1.0, 0.0, 1.0)] {
        let (_, mut m) = md(|p| { p.set(P::MdDist, d); p.set(P::MdBoost, b); p.set(P::MdLevel, lv); p.set(P::MdBottom, 1.0); p.set(P::MdTone, 1.0); });
        let y = run(&mut m, &loud);
        assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.6), "MD-2 {d} {b} {lv}");
        let (_, mut l) = ml(|p| { p.set(P::MlDist, d); p.set(P::MlLevel, lv); p.set(P::MlLow, 1.0); p.set(P::MlHigh, 1.0); });
        let y = run(&mut l, &loud);
        assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.6), "ML-2 {d} {lv}");
    }
}

#[test]
fn dist_adds_distortion_and_gain_boost_adds_more() {
    let x = tone(220.0, 0.15, 48000);
    let mut last = 0.0;
    for d in [0.0, 0.3, 0.6, 1.0] {
        let (_, mut m) = md(|p| { p.set(P::MdDist, d); p.set(P::MdBoost, 0.0); });
        let t = thd(&run(&mut m, &x)[24000..], 220.0);
        println!("MD-2 dist {d}: THD {:.1} %", t * 100.0);
        assert!(t >= last - 0.01, "distortion must not decrease with DIST");
        last = t;
    }
    assert!(last > 0.2, "full DIST should be heavily distorted ({last})");
    // the gain boost pushes a lightly driven stage into much heavier clipping
    let soft = tone(220.0, 0.02, 48000);
    let thd_boost = |b: f64| { let (_, mut m) = md(|p| { p.set(P::MdDist, 0.3); p.set(P::MdBoost, b); }); thd(&run(&mut m, &soft)[24000..], 220.0) };
    let (t0, t1) = (thd_boost(0.0), thd_boost(1.0));
    println!("MD-2 gain boost on a quiet note: THD {:.1} % -> {:.1} %", t0 * 100.0, t1 * 100.0);
    assert!(t1 > t0 * 1.5 + 0.02, "gain boost must add distortion ({t0} -> {t1})");
    // ML-2: more DIST, more distortion, and it is already extreme at the default
    let mut last = 0.0;
    for d in [0.0, 0.5, 1.0] {
        let (_, mut l) = ml(|p| p.set(P::MlDist, d));
        let t = thd(&run(&mut l, &x)[24000..], 220.0);
        println!("ML-2 dist {d}: THD {:.1} %", t * 100.0);
        assert!(t >= last - 0.01); last = t;
    }
    assert!(last > 0.3, "the metal core at full DIST should be extremely distorted ({last})");
}

#[test]
fn the_output_is_heavily_compressed_like_a_real_high_gain_pedal() {
    // 20x more input gives far less than 20x more output
    for dist in [0.6, 1.0] {
        let (_, mut l) = ml(|p| p.set(P::MlDist, dist));
        let quiet = rms(&run(&mut l, &tone(220.0, 0.01, 48000))[24000..]);
        let (_, mut l) = ml(|p| p.set(P::MlDist, dist));
        let loud = rms(&run(&mut l, &tone(220.0, 0.2, 48000))[24000..]);
        println!("ML-2 dist {dist}: 20x input -> {:.1}x output", loud / quiet);
        assert!(loud / quiet < 8.0, "ML-2 should compress heavily");
    }
}

#[test]
fn md2_bottom_and_tone_shape_the_sound() {
    // BOTTOM: more low end
    let bass = tone(90.0, 0.1, 48000);
    let low_at = |b: f64| { let (_, mut m) = md(|p| { p.set(P::MdBottom, b); p.set(P::MdDist, 0.5); }); bin(&run(&mut m, &bass)[24000..], 90.0) };
    let (lo, hi) = (low_at(0.0), low_at(1.0));
    println!("MD-2 BOTTOM 0 -> 10 at 90 Hz: {:+.1} dB", db(hi / lo));
    assert!(db(hi / lo) > 8.0, "BOTTOM must add low end");
    // TONE: more highs and less lows when turned up (a tilt)
    let shelf = |tone: f64| { let mut hi = Biquad::identity(); let mut lo = Biquad::identity();
        hi.high_shelf(FS, 1200.0, md2::tone_db(tone)); lo.low_shelf(FS, 400.0, -md2::tone_db(tone) * 0.5);
        (hi.gain_at(FS, 4000.0) * lo.gain_at(FS, 4000.0), hi.gain_at(FS, 80.0) * lo.gain_at(FS, 80.0)) };
    let (h_up, l_up) = shelf(1.0); let (h_dn, l_dn) = shelf(0.0);
    assert!(h_up > 2.0 && h_dn < 0.5 && l_up < 1.0 && l_dn > 1.0, "tilt: {h_up} {l_up} {h_dn} {l_dn}");
    // and on real audio: the upper harmonics of a distorted note grow with TONE
    let x = tone(196.0, 0.15, 48000);
    let upper = |t: f64| { let (_, mut m) = md(|p| { p.set(P::MdTone, t); p.set(P::MdDist, 0.7); }); let y = run(&mut m, &x); (8..=20).map(|h| bin(&y[24000..], 196.0 * h as f64).powi(2)).sum::<f64>().sqrt() };
    let (u0, u1) = (upper(0.0), upper(1.0));
    println!("MD-2 TONE 0 -> 10: upper harmonics {:+.1} dB", db(u1 / u0));
    assert!(db(u1 / u0) > 6.0);
    // the two stages have a flat default: tone 5 = 0 dB, bottom 5 = a little weight
    assert!(md2::tone_db(0.5).abs() < 1e-9);
}

#[test]
fn ml2_low_and_high_do_what_boss_says() {
    let x = tone(98.0, 0.1, 48000);
    let band = |low: f64, high: f64, f: f64| {
        let (_, mut l) = ml(|p| { p.set(P::MlLow, low); p.set(P::MlHigh, high); p.set(P::MlDist, 0.6); });
        let y = run(&mut l, &if f < 200.0 { x.clone() } else { tone(f, 0.1, 48000) });
        bin(&y[24000..], f)
    };
    // LOW: heavy low-frequency sound (7-string / drop tuning)
    let (l0, l1) = (band(0.0, 0.5, 98.0), band(1.0, 0.5, 98.0));
    println!("ML-2 LOW 0 -> 10 at 98 Hz: {:+.1} dB", db(l1 / l0));
    assert!(db(l1 / l0) > 8.0, "LOW must add weight");
    // HIGH: screaming, metallic top
    let (h0, h1) = (band(0.5, 0.0, 3000.0), band(0.5, 1.0, 3000.0));
    println!("ML-2 HIGH 0 -> 10 at 3 kHz: {:+.1} dB", db(h1 / h0));
    assert!(db(h1 / h0) > 8.0, "HIGH must add bite");
    assert!(ml2::eq_db(0.5).abs() < 1e-9 && (ml2::eq_db(1.0) - 12.0).abs() < 1e-9);
}

#[test]
fn no_dc_offset_and_alias_products_are_low() {
    let render = |name: &str, x: &[f32]| if name == "md2" { let (_, mut m) = md(|p| p.set(P::MdDist, 1.0)); run(&mut m, x) } else { let (_, mut l) = ml(|p| p.set(P::MlDist, 1.0)); run(&mut l, x) };
    for name in ["md2", "ml2"] {
        let y = render(name, &tone(1000.0, 0.3, 96000));
        let tail = &y[48000..];
        let dc = tail.iter().map(|v| *v as f64).sum::<f64>() / tail.len() as f64;
        assert!(dc.abs() < 0.01, "{name}: DC {dc}");
    }
    // A hard-clipped 7.3 kHz tone has a 5th harmonic at 36.5 kHz, which is above the 24 kHz Nyquist limit. Without
    // oversampling it would fold back to 11.5 kHz, in the middle of the audio band. Measure what lands there.
    let f = 7300.0;
    let x = tone(f, 0.3, 96000);
    for name in ["md2", "ml2"] {
        let y = render(name, &x);
        let tail = &y[48000..];
        let (fund, alias) = (bin(tail, f), bin(tail, 48000.0 - 5.0 * f));
        println!("{name}: 7.3 kHz at full gain, the 5th harmonic's alias at 11.5 kHz is {:.1} dB below the fundamental", db(fund / alias));
        assert!(db(fund / alias) > 35.0, "{name}: alias only {:.1} dB down", db(fund / alias));
    }
}

#[test]
fn oversampling_latency_is_small_and_cpu_is_low() {
    let (_, m) = md(|_| {});
    let (_, l) = ml(|_| {});
    println!("latency: MD-2 {:.2} ms, ML-2 {:.2} ms", m.latency_samples() / FS * 1000.0 * 2.0 / 2.0, l.latency_samples() / FS * 1000.0);
    // 64 taps at 2x: (63/2)/2 + ... both filters: about 0.66 ms. Must stay under 0.7 ms.
    assert!(m.latency_samples() / FS * 1000.0 < 0.7 && l.latency_samples() / FS * 1000.0 < 0.7);
    let x = tone(196.0, 0.2, 48000);
    let (_, mut m) = md(|p| p.set(P::MdDist, 1.0));
    let t = std::time::Instant::now();
    run(&mut m, &x);
    let md_x = 1.0 / t.elapsed().as_secs_f64();
    let (_, mut l) = ml(|p| p.set(P::MlDist, 1.0));
    let t = std::time::Instant::now();
    run(&mut l, &x);
    let ml_x = 1.0 / t.elapsed().as_secs_f64();
    println!("MD-2 {md_x:.0}x realtime ({:.1} % of a core), ML-2 {ml_x:.0}x realtime ({:.1} %)", 100.0 / md_x, 100.0 / ml_x);
    assert!(md_x > 30.0 && ml_x > 30.0);
}

#[test]
fn filters_have_the_gains_they_claim() {
    let mut b = Biquad::identity();
    b.low_shelf(FS, 100.0, 12.0);
    assert!((db(b.gain_at(FS, 20.0)) - 12.0).abs() < 0.8 && db(b.gain_at(FS, 5000.0)).abs() < 0.3);
    assert!((db(b.gain_at(FS, 100.0)) - 6.0).abs() < 0.6, "shelf midpoint is half the gain");
    b.high_shelf(FS, 3000.0, -9.0);
    assert!(db(b.gain_at(FS, 15000.0)) < -8.0);
    let mut p = Biquad::identity();
    p.peaking(FS, 650.0, -3.0, 0.9);
    assert!((db(p.gain_at(FS, 650.0)) + 3.0).abs() < 0.05 && db(p.gain_at(FS, 8000.0)).abs() < 0.3);
    let mut h = Biquad::identity();
    h.high_pass(FS, 95.0, 0.7);
    assert!((db(h.gain_at(FS, 95.0)) + 3.0).abs() < 0.3 && db(h.gain_at(FS, 20.0)) < -25.0 && db(h.gain_at(FS, 2000.0)).abs() < 0.1);
}
