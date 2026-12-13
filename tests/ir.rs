//! Cabinet impulse responses (src/ir.rs, the CAB stage's WAV files). Synthetic impulse responses are written as WAV files in memory / in a temp folder,
//! no pack needs to be present.
use pedalz::ir::{Fir, MAX_TAPS};
use pedalz::params::{Params, P};
use pedalz::rig::{self, ModelSlot, Stage, StageParams};
use std::path::PathBuf;
use std::sync::Arc;

struct Rng(u64);
impl Rng { fn next(&mut self) -> f64 { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((self.0 >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0 } }

/// A 16-bit PCM WAV; `channels` interleaved from the given per-channel signals.
fn wav16(rate: u32, channels: &[Vec<f32>]) -> Vec<u8> {
    let (ch, frames) = (channels.len(), channels[0].len());
    let data_len = frames * ch * 2;
    let mut b = Vec::new();
    b.extend(b"RIFF"); b.extend(((36 + data_len) as u32).to_le_bytes()); b.extend(b"WAVE");
    b.extend(b"fmt "); b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend((ch as u16).to_le_bytes());
    b.extend(rate.to_le_bytes()); b.extend((rate * ch as u32 * 2).to_le_bytes()); b.extend(((ch * 2) as u16).to_le_bytes()); b.extend(16u16.to_le_bytes());
    b.extend(b"data"); b.extend((data_len as u32).to_le_bytes());
    for f in 0..frames { for c in channels { b.extend(((c[f].clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()); } }
    b
}
fn noise(n: usize, seed: u64, amp: f64) -> Vec<f32> { let mut r = Rng(seed); (0..n).map(|_| (r.next() * amp) as f32).collect() }
fn run(f: &mut Fir, x: &[f32]) -> Vec<f32> { x.iter().map(|v| f.tick(*v)).collect() }
fn rms(s: &[f32]) -> f64 { (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len().max(1) as f64).sqrt() }

#[test]
fn the_filter_is_the_convolution() {
    for n in [1usize, 5, 64, 1000, 2047] {
        let h = noise(n, 3 + n as u64, 0.2);
        let mut f = Fir::from_taps(&h, 48000, false);
        let x = noise(5000, 9, 0.5);
        let y = run(&mut f, &x);
        let mut worst = 0.0f64;
        for t in 0..x.len() {
            let want: f64 = (0..n.min(t + 1)).map(|k| h[k] as f64 * x[t - k] as f64).sum();
            worst = worst.max((y[t] as f64 - want).abs());
        }
        assert!(worst < 1e-5, "{n} taps: worst difference {worst}");
    }
}

#[test]
fn a_delayed_impulse_delays_and_a_scaled_one_is_levelled() {
    let mut h = vec![0.0f32; 300]; h[100] = 1.0;
    let mut f = Fir::from_taps(&h, 48000, false);
    let x = noise(1000, 4, 0.5);
    let y = run(&mut f, &x);
    assert!((0..100).all(|t| y[t] == 0.0) && (100..1000).all(|t| (y[t] - x[t - 100]).abs() < 1e-6));
    // AUTO LEVEL's gain: an IR recorded 12 dB low is brought back by 12 dB
    let quiet = Fir::from_taps(&{ let mut q = vec![0.0f32; 50]; q[3] = 0.25; q }, 48000, false);
    assert!((20.0 * (quiet.norm as f64).log10() - 12.04).abs() < 0.05, "norm {}", quiet.norm);
    assert!((Fir::from_taps(&h, 48000, false).norm - 1.0).abs() < 1e-4);
}

#[test]
fn wav_files_load_resample_and_cut() {
    // a click 10 ms in at 44.1 kHz comes out 480 samples in at 48 kHz (the gain follows the sum of the taps: 0.9 / (48000/44100))
    let mut h = vec![0.0f32; 2000]; h[441] = 0.9;
    let f = Fir::from_wav_bytes(&wav16(44100, &[h])).unwrap();
    assert!(f.resampled && f.describe().contains("resampled from 44.1 kHz"), "{}", f.describe());
    let mut f = f;
    let mut probe = vec![0.0f32; 700]; probe[0] = 1.0;
    let y = run(&mut f, &probe);
    let peak = y.iter().enumerate().fold((0, 0.0f32), |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m });
    assert!((peak.0 as i64 - 480).abs() <= 1 && (peak.1 - 0.9 * 44100.0 / 48000.0).abs() < 0.02, "peak {:?}", peak);
    // 96 kHz down: 5 ms in -> 240 samples
    let mut h = vec![0.0f32; 4000]; h[480] = 0.8;
    let mut f = Fir::from_wav_bytes(&wav16(96000, &[h])).unwrap();
    let y = run(&mut f, &probe);
    let peak = y.iter().enumerate().fold((0, 0.0f32), |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m });
    assert!((peak.0 as i64 - 240).abs() <= 1 && (peak.1 - 0.8).abs() < 0.03, "peak {:?}", peak);
    // the response keeps its gain: the same smooth filter, recorded at 44.1, 96 and 48 kHz (so its taps scale with the sample period), has the same DC gain
    let dc = |rate: u32| {
        let h: Vec<f32> = (0..(rate as usize / 10)).map(|k| (0.02 * 48000.0 / rate as f64 * (-(k as f64) * 48000.0 / rate as f64 / 30.0).exp()) as f32).collect();
        let mut f = Fir::from_wav_bytes(&wav16(rate, &[h])).unwrap();
        let y = run(&mut f, &vec![1.0f32; 4096]);
        y[4000] as f64
    };
    let (a, b, c) = (dc(48000), dc(44100), dc(96000));
    println!("DC gain of the same IR recorded at 48 / 44.1 / 96 kHz: {a:.4} / {b:.4} / {c:.4}");
    assert!((b / a - 1.0).abs() < 0.02 && (c / a - 1.0).abs() < 0.02);
    // a long file is cut to MAX_TAPS (with a fade at the cut), a stereo one uses its first channel
    let long = noise(20000, 5, 0.3);
    let f = Fir::from_wav_bytes(&wav16(48000, &[long.clone()])).unwrap();
    assert!(f.taps <= MAX_TAPS && f.taps > MAX_TAPS - 8, "{} taps", f.taps);
    let (a, b) = (noise(3000, 6, 0.3), noise(3000, 7, 0.3));
    let mut st = Fir::from_wav_bytes(&wav16(48000, &[a.clone(), b])).unwrap();
    let mut mono = Fir::from_wav_bytes(&wav16(48000, &[a])).unwrap();
    let x = noise(500, 8, 0.5);
    assert_eq!(run(&mut st, &x), run(&mut mono, &x), "stereo files play their first channel");
    // refusals
    assert!(Fir::from_wav_bytes(&wav16(48000, &[vec![0.0; 100]])).unwrap_err().contains("silent"));
    assert!(Fir::from_wav_bytes(b"not a wav at all").is_err());
}

#[test]
fn a_4096_tap_filter_is_cheap() {
    let mut f = Fir::from_taps(&noise(4096, 1, 0.1), 48000, false);
    let mut x = noise(48000 * 3, 2, 0.3);
    let t0 = std::time::Instant::now();
    for v in x.iter_mut() { *v = f.tick(*v); }
    let secs = t0.elapsed().as_secs_f64();
    println!("4096-tap impulse response: {:.0}x realtime ({:.1} % of one core)", 3.0 / secs, secs / 3.0 * 100.0);
    assert!(x.iter().all(|v| v.is_finite()));
    assert!(secs < 1.0, "must run at least 3x faster than realtime: {secs:.2} s for 3 s");
}

#[test]
fn the_cab_slot_plays_an_impulse_response_and_the_folders_list_it() {
    let dir = std::env::temp_dir().join(format!("pedalz-ir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cabs/Orange V30 pack/Close")).unwrap();
    std::fs::create_dir_all(dir.join("amps")).unwrap();
    let mut h = vec![0.0f32; 64]; h[0] = 0.5;
    let wav: PathBuf = dir.join("cabs/Orange V30 pack/Close/SM57 center.wav");
    std::fs::write(&wav, wav16(48000, &[h])).unwrap();
    std::fs::write(dir.join("amps/not an amp.wav"), "x").unwrap();
    let labels = |sub: &str| rig::scan(sub, Some(&dir)).into_iter().filter(|(_, p)| p.starts_with(&dir)).map(|(l, _)| l).collect::<Vec<_>>();
    assert_eq!(labels("cabs"), vec!["cabs/Orange V30 pack/Close/SM57 center"]);
    assert!(labels("amps").is_empty(), "the amp list has no WAV files");

    let slot = Arc::new(ModelSlot::new());
    slot.load_blocking(&wav).unwrap();
    let info = slot.info().loaded.unwrap();
    assert!(info.kind.starts_with("Impulse response") && info.loudness.is_none());
    let mut st = Stage::new(slot.clone(), 48000.0, true);
    let x = noise(20000, 11, 0.4);
    let p = |auto| StageParams { on: true, input_gain: 1.0, level: 1.0, auto_level: auto };
    let mut y = x.clone(); for c in y.chunks_mut(128) { st.process(c, p(false)); }
    assert!(rms(&y[10000..]) / rms(&x[10000..]) > 0.49 && rms(&y[10000..]) / rms(&x[10000..]) < 0.51, "AUTO LEVEL off: the IR as recorded (x0.5)");
    let mut y = x.clone(); for c in y.chunks_mut(128) { st.process(c, p(true)); }
    let r = rms(&y[10000..]) / rms(&x[10000..]);
    assert!(r > 0.99 && r < 1.01, "AUTO LEVEL on: 0 dB average gain, got x{r}");
    // inside the whole board
    let params = Arc::new(Params::new());
    pedalz::wavio::clean_board(&params);
    params.cab.load_blocking(&wav).unwrap();
    params.set(P::CabBypass, 0.0);
    params.set(P::RigNorm, 0.0);                  // (with AUTO LEVEL the x0.5 impulse response would be brought back to x1)
    let mut b = pedalz::pedalboard::Pedalboard::new(48000.0, params.clone());
    b.snap_parameters();
    let mut out = vec![0.0f32; x.len()];
    for (i, o) in x.chunks(128).zip(out.chunks_mut(128)) { b.process(i, o); }
    assert!(out != x, "the cabinet is in the chain");
}
