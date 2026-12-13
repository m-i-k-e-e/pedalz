//! Offline processing (`--process`): WAV reading/writing and rendering through the board.
use pedalz::params::{Params, P};
use pedalz::pedalboard::Pedalboard;
use pedalz::wavio::{apply_assignment, clean_board, encode_wav_f32, parse_wav, process, Wav};
use std::f64::consts::PI;
use std::sync::Arc;

fn tone(n: usize) -> Vec<f32> { (0..n).map(|i| (0.3 * (2.0 * PI * 196.0 * i as f64 / 48000.0).sin()) as f32).collect() }

fn pcm_wav(bits: u16, ch: u16, samples: &[i32]) -> Vec<u8> {
    let bytes = (bits / 8) as usize;
    let mut data: Vec<u8> = vec![];
    for s in samples { data.extend(&s.to_le_bytes()[..bytes]); }
    let mut b = b"RIFF".to_vec(); b.extend((36 + data.len() as u32).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes()); b.extend(ch.to_le_bytes()); b.extend(44100u32.to_le_bytes()); b.extend((44100 * ch as u32 * bytes as u32).to_le_bytes());
    b.extend((ch * bytes as u16).to_le_bytes()); b.extend(bits.to_le_bytes()); b.extend(b"data"); b.extend((data.len() as u32).to_le_bytes()); b.extend(data);
    b
}

#[test]
fn float_wav_roundtrip_is_exact() {
    let w = Wav { rate: 48000, channels: vec![tone(1000), tone(1000).iter().map(|v| -v).collect()] };
    let back = parse_wav(&encode_wav_f32(&w)).unwrap();
    assert_eq!((back.rate, back.channels.len()), (48000, 2));
    assert_eq!(back.channels, w.channels);
}

#[test]
fn pcm_formats_are_read_with_the_right_scale() {
    let w = parse_wav(&pcm_wav(16, 1, &[0, 16384, -32768, 32767])).unwrap();
    assert_eq!(w.rate, 44100);
    assert_eq!(w.channels[0][..3], [0.0, 0.5, -1.0]);
    assert!((w.channels[0][3] - 0.99997).abs() < 1e-4);
    let w = parse_wav(&pcm_wav(24, 2, &[4194304, -4194304, 0, 8388607])).unwrap();      // two frames, stereo
    assert_eq!(w.channels.len(), 2);
    assert_eq!((w.channels[0][0], w.channels[1][0], w.channels[0][1]), (0.5, -0.5, 0.0));
    let w = parse_wav(&pcm_wav(32, 1, &[1 << 30])).unwrap();
    assert_eq!(w.channels[0][0], 0.5);
}

#[test]
fn bad_files_are_refused_not_crashed_on() {
    assert!(parse_wav(b"").is_err());
    assert!(parse_wav(b"ID3\x03\0\0\0\0\0\0 this is an mp3").is_err());
    let mut broken = pcm_wav(16, 1, &[1, 2, 3]);
    broken.truncate(30);
    assert!(parse_wav(&broken).is_err());
    let mut weird = pcm_wav(16, 1, &[1, 2, 3]);
    weird[34] = 12;                                                                      // 12 bits: unsupported
    assert!(parse_wav(&weird).is_err());
    // a data chunk that claims more than the file holds is read as far as it goes
    let mut cut = pcm_wav(16, 1, &[100, 200, 300, 400]);
    cut.truncate(cut.len() - 2);
    assert_eq!(parse_wav(&cut).unwrap().channels[0].len(), 3);
}

#[test]
fn assignments_set_knobs_and_reject_nonsense() {
    let p = Params::new();
    apply_assignment(&p, "ac3Bypass=0").unwrap();
    apply_assignment(&p, " AC3BODY = 0.34 ").unwrap();
    apply_assignment(&p, "ac3Level=7").unwrap();                                         // clamped to 1
    assert_eq!((p.get(P::Ac3Bypass), p.get(P::Ac3Body), p.get(P::Ac3Level)), (0.0, 0.34, 1.0));
    for bad in ["nothing", "ac3Nope=1", "ac3Body=abc", "gate=0.3"] { assert!(apply_assignment(&p, bad).is_err(), "{bad}"); }
}

#[test]
fn processing_matches_the_live_board_and_keeps_the_tail() {
    let params = Arc::new(Params::new());
    for a in ["ac3Bypass=0", "ac3Mode=0.3333", "ac3Reverb=0.5"] { apply_assignment(&params, a).unwrap(); }
    let w = Wav { rate: 48000, channels: vec![tone(24000), tone(24000)] };
    let out = process(&w, &params, 1.0);
    assert_eq!(out.channels.len(), 2);
    assert_eq!(out.channels[0].len(), 24000 + 48000);
    assert_eq!(out.channels[0], out.channels[1], "identical channels give identical output");
    // same result as driving a board by hand
    let mut board = Pedalboard::new(48000.0, params.clone());
    board.snap_parameters();
    let mut want = vec![0.0f32; 24000];
    for (i, o) in w.channels[0].chunks(128).zip(want.chunks_mut(128)) { board.process(i, o); }
    assert_eq!(&out.channels[0][..24000], &want[..]);
    assert_ne!(&out.channels[0][..24000], &w.channels[0][..], "the AC-3 must have changed the sound");
    // the reverb tail is in the extra second, and dies away
    let rms = |s: &[f32]| (s.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt();
    assert!(rms(&out.channels[0][24000 + 2000..24000 + 12000]) > 1e-4);
    assert!(rms(&out.channels[0][66000..]) < rms(&out.channels[0][24000 + 2000..24000 + 12000]));
    // with nothing switched on the file comes back unchanged
    let p = Arc::new(Params::new());
    assert_ne!(process(&w, &p, 0.0).channels, w.channels, "the MT-2 starts on in the app");
    clean_board(&p);
    assert_eq!(process(&w, &p, 0.0).channels, w.channels, "clean_board switches everything off");
}

#[test]
fn old_mt2pedal_settings_are_copied_once_and_never_removed() {
    let base = std::env::temp_dir().join(format!("pedalz-migrate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let old = base.join("mt2pedal");
    std::fs::create_dir_all(old.join("models")).unwrap();
    std::fs::write(old.join("settings.conf"), "dist=0.7\npreset=Clean\n").unwrap();
    std::fs::write(old.join("presets.conf"), "mine|dist|1|0.5\n").unwrap();
    pedalz::settings::migrate_legacy(&base);
    let new = base.join("pedalz");
    assert_eq!(std::fs::read_to_string(new.join("settings.conf")).unwrap(), "dist=0.7\npreset=Clean\n");
    assert_eq!(std::fs::read_to_string(new.join("presets.conf")).unwrap(), "mine|dist|1|0.5\n");
    assert!(old.join("settings.conf").exists() && old.join("presets.conf").exists(), "the old folder must be left alone");
    assert!(!new.join("models").exists(), "models are not copied");
    // once the new folder exists, later runs never overwrite it
    std::fs::write(new.join("settings.conf"), "dist=0.1\n").unwrap();
    std::fs::write(old.join("settings.conf"), "dist=0.9\n").unwrap();
    pedalz::settings::migrate_legacy(&base);
    assert_eq!(std::fs::read_to_string(new.join("settings.conf")).unwrap(), "dist=0.1\n");
    // nothing to migrate: no folder is invented
    let empty = base.join("empty"); std::fs::create_dir_all(&empty).unwrap();
    pedalz::settings::migrate_legacy(&empty);
    assert!(!empty.join("pedalz").exists());
    let _ = std::fs::remove_dir_all(&base);
}
