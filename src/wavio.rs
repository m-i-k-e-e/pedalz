//! Offline processing: read a WAV file, run it through the whole pedalboard with chosen settings, write a WAV file.
//! (Used by `--process`; no audio device is touched.) Reads 8/16/24/32-bit PCM and 32/64-bit float WAV, any number of
//! channels; writes 32-bit float WAV. Each channel gets its own pedalboard, so a stereo file stays stereo.
use crate::params::{Params, ALL};
use crate::pedalboard::Pedalboard;
use std::sync::Arc;

pub struct Wav { pub rate: u32, pub channels: Vec<Vec<f32>> }

fn le16(b: &[u8]) -> u16 { u16::from_le_bytes([b[0], b[1]]) }
fn le32(b: &[u8]) -> u32 { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }

pub fn parse_wav(bytes: &[u8]) -> Result<Wav, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" { return Err("not a WAV file (convert it first, e.g. ffmpeg -i in.mp3 out.wav)".into()); }
    let (mut pos, mut fmt, mut data) = (12usize, None, None);
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = le32(&bytes[pos + 4..]) as usize;
        let body = pos + 8;
        let end = (body + size).min(bytes.len());
        if id == b"fmt " && end - body >= 16 { fmt = Some(&bytes[body..end]); }
        if id == b"data" { data = Some(&bytes[body..end]); }
        pos = body + size + (size & 1);
    }
    let (fmt, data) = (fmt.ok_or("no fmt chunk")?, data.ok_or("no data chunk")?);
    let (mut tag, ch, rate, bits) = (le16(fmt), le16(&fmt[2..]) as usize, le32(&fmt[4..]), le16(&fmt[14..]) as usize);
    if tag == 0xFFFE && fmt.len() >= 26 { tag = le16(&fmt[24..]); }       // WAVE_FORMAT_EXTENSIBLE: the real tag is in the sub-format
    if ch == 0 || rate == 0 { return Err("bad fmt chunk".into()); }
    let bytes_per = bits / 8;
    let frame = ch * bytes_per;
    if bytes_per == 0 || frame == 0 { return Err("bad sample size".into()); }
    let frames = data.len() / frame;
    let mut channels = vec![Vec::with_capacity(frames); ch];
    for f in 0..frames {
        for (c, out) in channels.iter_mut().enumerate() {
            let s = &data[f * frame + c * bytes_per..];
            let v = match (tag, bits) {
                (1, 8) => (s[0] as f32 - 128.0) / 128.0,
                (1, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
                (1, 24) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8388608.0,
                (1, 32) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2147483648.0,
                (3, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                (3, 64) => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]) as f32,
                _ => return Err(format!("unsupported WAV format (tag {tag}, {bits} bits)")),
            };
            out.push(v);
        }
    }
    Ok(Wav { rate, channels })
}

pub fn encode_wav_f32(w: &Wav) -> Vec<u8> {
    let ch = w.channels.len().max(1);
    let frames = w.channels.first().map_or(0, |c| c.len());
    let data_len = frames * ch * 4;
    let mut b = Vec::with_capacity(44 + data_len);
    b.extend(b"RIFF"); b.extend(((36 + data_len) as u32).to_le_bytes()); b.extend(b"WAVE");
    b.extend(b"fmt "); b.extend(16u32.to_le_bytes()); b.extend(3u16.to_le_bytes()); b.extend((ch as u16).to_le_bytes());
    b.extend(w.rate.to_le_bytes()); b.extend((w.rate * ch as u32 * 4).to_le_bytes()); b.extend(((ch * 4) as u16).to_le_bytes()); b.extend(32u16.to_le_bytes());
    b.extend(b"data"); b.extend((data_len as u32).to_le_bytes());
    for f in 0..frames { for c in &w.channels { b.extend(c[f].to_le_bytes()); } }
    b
}

/// Every pedal off (the MT-2 is the only one that starts on in the app), tuner off, rhythm stopped: the starting point of `--process`,
/// so that only what you ask for is heard. Knobs keep their default positions.
pub fn clean_board(params: &Params) {
    for p in ALL { if p.is_switch() { params.set(p, 1.0); } }
}

/// "ac3Bypass=0" -> set that knob. Keys are the ones in `params::P::key` (they are also the names in settings.conf).
pub fn apply_assignment(params: &Params, text: &str) -> Result<(), String> {
    let (k, v) = text.split_once('=').ok_or_else(|| format!("expected key=value, got {text:?}"))?;
    let p = ALL.iter().find(|p| p.key().eq_ignore_ascii_case(k.trim())).ok_or_else(|| format!("unknown parameter {:?}", k.trim()))?;
    let v: f64 = v.trim().parse().map_err(|_| format!("{:?} is not a number", v.trim()))?;
    params.set(*p, v.clamp(0.0, 1.0));
    Ok(())
}

/// Run every channel through the pedalboard in 128-sample blocks (like the audio callback), then `tail_secs` of silence so reverb
/// and delay tails are kept.
pub fn process(w: &Wav, params: &Arc<Params>, tail_secs: f64) -> Wav {
    let tail = (tail_secs.max(0.0) * w.rate as f64) as usize;
    let channels = w.channels.iter().map(|c| {
        let mut board = Pedalboard::new(w.rate as f64, params.clone());
        board.snap_parameters();
        let mut input = c.clone();
        input.extend(std::iter::repeat(0.0).take(tail));
        let mut out = vec![0.0f32; input.len()];
        for (i, o) in input.chunks(128).zip(out.chunks_mut(128)) { board.process(i, o); }
        out
    }).collect();
    Wav { rate: w.rate, channels }
}
