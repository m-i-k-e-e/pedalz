//! Tuner tests: pitch accuracy (target: well inside +-1 cent) on synthetic guitar-like tones, note naming, and the live pipeline
//! (audio thread -> ring -> analysis thread -> result, plus the output mute).
use pedalz::params::{Params, P};
use pedalz::pedalboard::Pedalboard;
use pedalz::tuner::{detect, note_from_freq, ref_hz, Analyzer, WINDOW};
use std::f64::consts::PI;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A plucked-string-ish tone: decaying harmonic series; `weak_fundamental` makes the 2nd harmonic the loudest
/// (typical for a low E through a small pickup/speaker) which is what breaks naive pitch detectors.
fn string(f0: f64, fs: f64, n: usize, weak_fundamental: bool, noise: f64) -> Vec<f32> {
    let amps: Vec<f64> = (1..=8).map(|h| {
        let base = 1.0 / h as f64;
        if weak_fundamental && h == 1 { 0.3 } else if weak_fundamental && h == 2 { 1.2 } else { base }
    }).collect();
    let mut s = 0x2545_f491u32;
    (0..n).map(|i| {
        let t = i as f64 / fs;
        let tone: f64 = amps.iter().enumerate().map(|(k, a)| a * (2.0 * PI * f0 * (k + 1) as f64 * t + 0.7 * k as f64).sin()).sum();
        s ^= s << 13; s ^= s >> 17; s ^= s << 5;
        let nz = (s as f64 / u32::MAX as f64) * 2.0 - 1.0;
        (0.2 * tone / 2.0 + noise * nz) as f32
    }).collect()
}
fn cents(a: f64, b: f64) -> f64 { 1200.0 * (a / b).log2() }

const STRINGS: [(&str, f64); 6] = [("E2", 82.407), ("A2", 110.0), ("D3", 146.832), ("G3", 195.998), ("B3", 246.942), ("E4", 329.628)];

#[test]
fn accuracy_on_all_six_strings() {
    let mut worst: f64 = 0.0;
    for fs in [44100.0, 48000.0] {
        for (name, f0) in STRINGS {
            for weak in [false, true] {
                let x = string(f0, fs, WINDOW, weak, 0.0);
                let d = detect(&x, fs).unwrap_or_else(|| panic!("{name} @ {fs}: nothing detected"));
                let err = cents(d.hz, f0);
                worst = worst.max(err.abs());
                assert!(err.abs() < 1.0, "{name} @ {fs} (weak fundamental: {weak}): {:.2} Hz is {err:+.2} cents off", d.hz);
            }
        }
    }
    println!("worst error over strings/rates/timbres: {worst:.2} cents");
}

#[test]
fn detects_small_detunings_and_survives_noise() {
    for (name, f0) in STRINGS {
        for off in [-30.0, -7.0, 5.0, 25.0] {
            let f = f0 * 2f64.powf(off / 1200.0);
            let x = string(f, 48000.0, WINDOW, false, 0.01);      // ~ 20-30 dB SNR
            let d = detect(&x, 48000.0).unwrap_or_else(|| panic!("{name} {off:+}c: nothing detected"));
            let err = cents(d.hz, f);
            assert!(err.abs() < 3.0, "{name} detuned {off:+} cents with noise: error {err:+.2} cents");
        }
    }
}

#[test]
fn rejects_silence_and_noise() {
    assert!(detect(&vec![0.0f32; WINDOW], 48000.0).is_none(), "silence");
    assert!(detect(&vec![0.0005f32; WINDOW], 48000.0).is_none(), "DC offset only");
    let mut s = 0xdead_beefu32;
    let noise: Vec<f32> = (0..WINDOW).map(|_| { s ^= s << 13; s ^= s >> 17; s ^= s << 5; 0.2 * ((s as f32 / u32::MAX as f32) * 2.0 - 1.0) }).collect();
    assert!(detect(&noise, 48000.0).is_none(), "white noise must not look like a note");
    let quiet = string(110.0, 48000.0, WINDOW, false, 0.0).iter().map(|v| v * 0.005).collect::<Vec<_>>();
    assert!(detect(&quiet, 48000.0).is_none(), "below the level gate");
}

#[test]
fn note_names_and_cents() {
    let n = note_from_freq(440.0, 440.0);
    assert_eq!((n.name, n.octave), ("A", 4));
    assert!(n.cents.abs() < 1e-9);
    let n = note_from_freq(82.407, 440.0);
    assert_eq!((n.name, n.octave), ("E", 2));
    let n = note_from_freq(466.164, 440.0);
    assert_eq!((n.name, n.octave), ("A#", 4));
    let n = note_from_freq(261.626, 440.0);
    assert_eq!((n.name, n.octave), ("C", 4));
    // sharp is positive, flat is negative
    assert!(note_from_freq(440.0 * 2f64.powf(20.0 / 1200.0), 440.0).cents > 19.9);
    assert!(note_from_freq(440.0 * 2f64.powf(-20.0 / 1200.0), 440.0).cents < -19.9);
    // a different reference moves the target
    let n = note_from_freq(432.0, 432.0);
    assert_eq!((n.name, n.octave), ("A", 4));
    assert!(n.cents.abs() < 1e-9);
    assert!((note_from_freq(440.0, 432.0).cents - cents(440.0, 432.0)).abs() < 1e-6);
    // ref knob: centre = 440, whole-Hz steps
    assert_eq!(ref_hz(0.5), 440.0);
    assert_eq!((ref_hz(0.0), ref_hz(1.0)), (430.0, 450.0));
}

fn feed(board: &mut Pedalboard, x: &[f32]) -> Vec<f32> {
    let mut y = vec![0.0f32; x.len()];
    for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) { board.process(i, o); }
    y
}
fn rms(x: &[f32]) -> f64 { (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt() }

fn wait_for(params: &Params, ok: impl Fn(f64) -> bool) -> f64 {
    let t0 = Instant::now();
    loop {
        let hz = f64::from_bits(params.tuner_hz.load(Relaxed));
        if ok(hz) || t0.elapsed() > Duration::from_secs(3) { return hz; }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn live_pipeline_detects_and_mutes() {
    let fs = 48000.0;
    let params = Arc::new(Params::new());
    params.set(P::Bypass, 1.0);                    // distortion off so only the tuner's behaviour is observed
    params.set(P::TnBypass, 0.0);                  // tuner on, mute on (default)
    let mut board = Pedalboard::new(fs, params.clone());
    board.snap_parameters();
    let analyzer = Analyzer::spawn(board.tuner_ring(), params.clone(), fs);

    let tone = string(110.0 * 2f64.powf(12.0 / 1200.0), fs, 48000, false, 0.0);    // A2, 12 cents sharp
    let mut out = vec![];
    for _ in 0..3 { out.extend(feed(&mut board, &tone)); }            // 3 s of playing
    let hz = wait_for(&params, |h| h > 0.0);
    let err = cents(hz, 110.0 * 2f64.powf(12.0 / 1200.0));
    println!("live: detected {hz:.3} Hz ({err:+.2} cents from truth)");
    assert!(hz > 0.0 && err.abs() < 2.0, "live detection failed: {hz} Hz");

    // output is muted after the ~10 ms fade
    let tail = &out[out.len() - 48000..];
    assert!(rms(tail) < 1e-4, "tuner mute should silence the output, rms {}", rms(tail));

    // mute off -> signal passes again
    params.set(P::TnMute, 0.0);
    let y = feed(&mut board, &tone);
    assert!(rms(&y[24000..]) > 0.05, "with mute off the guitar must come through");

    // silence -> detection drops to 0
    for _ in 0..3 { feed(&mut board, &vec![0.0; 24000]); }
    let hz = wait_for(&params, |h| h == 0.0);
    assert_eq!(hz, 0.0, "should report nothing after the note stops");

    // tuner off -> result cleared, output not muted even with mute on
    params.set(P::TnMute, 1.0);
    params.set(P::TnBypass, 1.0);
    let y = feed(&mut board, &tone);
    feed(&mut board, &tone);
    assert!(rms(&feed(&mut board, &tone)) > 0.05 && rms(&y) > 0.0, "tuner off must not mute");
    drop(analyzer);                                // joins the thread (test would hang if it didn't stop)
}

#[test]
fn mute_fade_is_click_free() {
    let fs = 48000.0;
    let params = Arc::new(Params::new());
    params.set(P::Bypass, 1.0);
    let mut board = Pedalboard::new(fs, params.clone());
    board.snap_parameters();
    let tone = string(110.0, fs, 48000, false, 0.0);
    feed(&mut board, &tone);
    params.set(P::TnBypass, 0.0);
    let y = feed(&mut board, &tone);
    let step = |s: &[f32]| s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let (normal, during) = (step(&tone), step(&y[..4800]));
    println!("max sample step: normal {normal:.4}, during mute fade {during:.4}");
    assert!(during <= normal * 1.05, "mute fade clicked");
    assert!(rms(&y[4800..]) < 1e-3);
}

/// Closer to a real plucked string: overtones stretched by inharmonicity (partial h at h*f*sqrt(1+B*h^2)),
/// higher partials dying faster, an overall decay inside the analysis window, and pick noise.
fn pluck(f0: f64, fs: f64, n: usize, t0: f64, b: f64) -> Vec<f32> {
    let mut s = 0x1357_9bdfu32;
    (0..n).map(|i| {
        let t = i as f64 / fs + t0;
        let tone: f64 = (1..=10).map(|h| {
            let hf = h as f64;
            let fh = hf * f0 * (1.0 + b * hf * hf).sqrt();
            (1.0 / hf) * (-t * (2.0 + 1.5 * hf)).exp() * (2.0 * PI * fh * t + 1.3 * hf).sin()
        }).sum();
        s ^= s << 13; s ^= s >> 17; s ^= s << 5;
        let nz = (s as f64 / u32::MAX as f64) * 2.0 - 1.0;
        (0.5 * tone + 0.003 * nz * (-t * 20.0).exp() * 3.0 + 0.001 * nz) as f32
    }).collect()
}

#[test]
fn realistic_decaying_inharmonic_strings() {
    let mut worst: f64 = 0.0;
    for (name, f0) in STRINGS {
        for t0 in [0.05, 0.3, 0.8] {                   // early, middle and late in the note's decay
            let x = pluck(f0, 48000.0, WINDOW, t0, 2e-4);
            let d = detect(&x, 48000.0).unwrap_or_else(|| panic!("{name} at t={t0}s: nothing detected"));
            let err = cents(d.hz, f0);
            worst = worst.max(err.abs());
            assert!(err.abs() < 1.0, "{name} at t={t0}s: {err:+.2} cents off ({:.2} Hz)", d.hz);
        }
    }
    println!("realistic plucks: worst error {worst:.2} cents");
}
