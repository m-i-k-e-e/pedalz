//! Real-time scheduling for the audio thread.
//!
//! A normal-priority audio thread can be delayed by any other process, which is what causes crackles at small buffer
//! sizes. Linux lets a thread run as SCHED_FIFO, but only with permission. We try, in this order:
//!   1. already real-time (JACK / PipeWire clients often are): nothing to do;
//!   2. `sched_setscheduler` directly (works when RLIMIT_RTPRIO allows it, e.g. members of the `audio` group);
//!   3. **RTKit**, the system service meant for exactly this (org.freedesktop.RealtimeKit1 on the system D-Bus), which is
//!      what PipeWire and PulseAudio use for desktop users. It also requires RLIMIT_RTTIME to be set, so a runaway
//!      real-time thread gets killed instead of freezing the machine.
//! The D-Bus conversation is a few hand-written messages over the system bus socket, so there is no new dependency.
use std::ffi::c_int;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

const SCHED_FIFO: c_int = 1;
const SCHED_RR: c_int = 2;
const SCHED_RESET_ON_FORK: c_int = 0x4000_0000;
const RLIMIT_RTTIME: c_int = 15;

#[repr(C)] struct SchedParam { priority: c_int }
#[repr(C)] struct Rlimit { cur: u64, max: u64 }
extern "C" {
    fn sched_setscheduler(pid: c_int, policy: c_int, param: *const SchedParam) -> c_int;
    fn sched_getscheduler(pid: c_int) -> c_int;
    fn sched_getparam(pid: c_int, param: *mut SchedParam) -> c_int;
    fn setrlimit(resource: c_int, rlim: *const Rlimit) -> c_int;
    fn getuid() -> u32;
    pub fn gettid() -> c_int;
}

/// (policy name, priority) of a thread as the kernel reports it.
pub fn policy_of(tid: i32) -> (&'static str, i32) {
    let mut p = SchedParam { priority: 0 };
    let pol = unsafe { sched_getscheduler(tid) } & !SCHED_RESET_ON_FORK;
    unsafe { sched_getparam(tid, &mut p) };
    (match pol { 0 => "SCHED_OTHER", 1 => "SCHED_FIFO", 2 => "SCHED_RR", 3 => "SCHED_BATCH", 5 => "SCHED_IDLE", 6 => "SCHED_DEADLINE", _ => "unknown" }, p.priority)
}
fn is_realtime(tid: i32) -> bool { let pol = unsafe { sched_getscheduler(tid) } & !SCHED_RESET_ON_FORK; pol == SCHED_FIFO || pol == SCHED_RR }

/// Try to make thread `tid` of this process real-time. Ok = what happened, Err = why it stayed at normal priority.
pub fn request(tid: i32) -> Result<String, String> {
    if is_realtime(tid) {
        let (n, p) = policy_of(tid);
        return Ok(format!("already real-time ({n} {p})"));
    }
    // 2. directly
    let prio = 70;
    let rc = unsafe { sched_setscheduler(tid, SCHED_FIFO | SCHED_RESET_ON_FORK, &SchedParam { priority: prio }) };
    if rc == 0 && is_realtime(tid) { return Ok(format!("real-time priority {prio} (SCHED_FIFO)")); }
    // 3. RTKit
    let lim = Rlimit { cur: 200_000, max: 200_000 };       // microseconds of CPU without sleeping, then the kernel kills us
    if unsafe { setrlimit(RLIMIT_RTTIME, &lim) } != 0 { return Err("could not set RLIMIT_RTTIME (needed by RTKit)".into()); }
    let mut last = String::new();
    for prio in [20u32, 10, 5] {
        match rtkit_make_realtime(tid as u64, prio) {
            Ok(()) => {
                return if is_realtime(tid) { Ok(format!("real-time priority {prio} (granted by RTKit)")) }
                       else { Err("RTKit said yes but the thread is still not real-time".into()) };
            }
            Err(e) if e.contains("AccessDenied") || e.contains("priority") => { last = e; continue; }   // priority above its limit: try lower
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

// ---- minimal D-Bus (little endian, system bus, EXTERNAL auth) -------------------------------------------------------

fn pad(b: &mut Vec<u8>, a: usize) { while b.len() % a != 0 { b.push(0); } }
fn put_u32(b: &mut Vec<u8>, v: u32) { pad(b, 4); b.extend_from_slice(&v.to_le_bytes()); }
fn put_u64(b: &mut Vec<u8>, v: u64) { pad(b, 8); b.extend_from_slice(&v.to_le_bytes()); }
fn put_str(b: &mut Vec<u8>, s: &str) { put_u32(b, s.len() as u32); b.extend_from_slice(s.as_bytes()); b.push(0); }
fn put_sig(b: &mut Vec<u8>, s: &str) { b.push(s.len() as u8); b.extend_from_slice(s.as_bytes()); b.push(0); }
/// One header field: STRUCT(BYTE code, VARIANT(value)).
fn field(b: &mut Vec<u8>, code: u8, sig: &str, value: &str) {
    pad(b, 8);
    b.push(code);
    put_sig(b, sig);
    if sig == "g" { put_sig(b, value) } else { put_str(b, value) }
}

/// A METHOD_CALL message. `body` is already marshalled (starting at an 8-aligned offset), `body_sig` its signature.
fn method_call(serial: u32, dest: &str, path: &str, iface: &str, member: &str, body_sig: &str, body: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    // same field order as libdbus, so the Hello message is byte-identical to the canonical one
    field(&mut f, 1, "o", path);
    field(&mut f, 6, "s", dest);
    field(&mut f, 2, "s", iface);
    field(&mut f, 3, "s", member);
    if !body_sig.is_empty() { field(&mut f, 8, "g", body_sig); }
    let mut m = vec![b'l', 1, 0, 1];
    m.extend_from_slice(&(body.len() as u32).to_le_bytes());
    m.extend_from_slice(&serial.to_le_bytes());
    m.extend_from_slice(&(f.len() as u32).to_le_bytes());
    m.extend_from_slice(&f);
    pad(&mut m, 8);
    m.extend_from_slice(body);
    m
}

pub fn hello_message(serial: u32) -> Vec<u8> {
    method_call(serial, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "Hello", "", &[])
}
pub fn make_realtime_message(serial: u32, tid: u64, prio: u32) -> Vec<u8> {
    let mut body = Vec::new();
    put_u64(&mut body, tid);
    put_u32(&mut body, prio);
    method_call(serial, "org.freedesktop.RealtimeKit1", "/org/freedesktop/RealtimeKit1", "org.freedesktop.RealtimeKit1", "MakeThreadRealtime", "tu", &body)
}

/// A message read from the bus: type, reply serial (if any), error name (if any), first string of the body (if any).
#[derive(Debug, Default, PartialEq)]
pub struct Reply { pub kind: u8, pub reply_serial: Option<u32>, pub error: Option<String>, pub text: Option<String> }

fn rd_u32(b: &[u8], at: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?)) }
fn rd_str(b: &[u8], at: usize) -> Option<(String, usize)> {
    let n = rd_u32(b, at)? as usize;
    Some((String::from_utf8_lossy(b.get(at + 4..at + 4 + n)?).into_owned(), at + 4 + n + 1))
}

/// Parse one complete message (header + fields + body).
pub fn parse_message(m: &[u8]) -> Option<Reply> {
    if m.len() < 16 || m[0] != b'l' { return None }
    let (kind, body_len, flen) = (m[1], rd_u32(m, 4)? as usize, rd_u32(m, 12)? as usize);
    let fields = m.get(16..16 + flen)?;
    let body_at = (16 + flen).div_ceil(8) * 8;
    let mut r = Reply { kind, ..Default::default() };
    let mut p = 0;
    while p < fields.len() {
        p = p.div_ceil(8) * 8;
        if p >= fields.len() { break }
        let code = fields[p];
        let sl = *fields.get(p + 1)? as usize;
        let sig = std::str::from_utf8(fields.get(p + 2..p + 2 + sl)?).ok()?;
        p += 2 + sl + 1;
        match sig {
            "u" => { p = p.div_ceil(4) * 4; let v = rd_u32(fields, p)?; p += 4; if code == 5 { r.reply_serial = Some(v); } }
            "s" | "o" => { p = p.div_ceil(4) * 4; let (s, np) = rd_str(fields, p)?; p = np; if code == 4 { r.error = Some(s); } }
            "g" => { let n = *fields.get(p)? as usize; p += n + 2; }
            _ => return None,
        }
    }
    if body_len > 0 && m.get(body_at).is_some() { r.text = rd_str(m, body_at.div_ceil(4) * 4).map(|x| x.0); }
    Some(r)
}

fn read_message(s: &mut UnixStream) -> Result<Vec<u8>, String> {
    let mut head = [0u8; 16];
    s.read_exact(&mut head).map_err(|e| format!("D-Bus read failed: {e}"))?;
    let (body_len, flen) = (u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize, u32::from_le_bytes(head[12..16].try_into().unwrap()) as usize);
    if body_len > 1 << 20 || flen > 1 << 20 { return Err("D-Bus: absurd message size".into()) }
    let rest = (flen.div_ceil(8) * 8 - flen) + flen + body_len;
    let mut m = head.to_vec();
    let start = m.len();
    m.resize(start + rest, 0);
    // fields come first, then padding, then the body: read it all
    s.read_exact(&mut m[start..]).map_err(|e| format!("D-Bus read failed: {e}"))?;
    // normalise: the parser expects fields at 16.. and the body at the next multiple of 8, which is exactly this layout
    Ok(m)
}

fn bus_path() -> String {
    if let Ok(a) = std::env::var("DBUS_SYSTEM_BUS_ADDRESS") {
        if let Some(p) = a.strip_prefix("unix:path=") { return p.split(',').next().unwrap_or(p).to_string(); }
    }
    "/run/dbus/system_bus_socket".into()
}

fn call_and_wait(s: &mut UnixStream, serial: u32, msg: &[u8]) -> Result<Reply, String> {
    s.write_all(msg).map_err(|e| format!("D-Bus write failed: {e}"))?;
    for _ in 0..16 {                                  // skip signals (NameAcquired...) until our reply arrives
        let raw = read_message(s)?;
        let r = parse_message(&raw).ok_or("D-Bus: unreadable reply")?;
        if r.reply_serial == Some(serial) && (r.kind == 2 || r.kind == 3) { return Ok(r); }
    }
    Err("D-Bus: no reply".into())
}

fn rtkit_make_realtime(tid: u64, prio: u32) -> Result<(), String> {
    let path = bus_path();
    let mut s = UnixStream::connect(&path).map_err(|e| format!("no system D-Bus ({path}): {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok();
    s.set_write_timeout(Some(Duration::from_secs(2))).ok();
    let uid = unsafe { getuid() }.to_string();
    let hex: String = uid.bytes().map(|c| format!("{c:02x}")).collect();
    s.write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes()).map_err(|e| format!("D-Bus auth: {e}"))?;
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while !line.ends_with(b"\r\n") {
        s.read_exact(&mut byte).map_err(|e| format!("D-Bus auth: {e}"))?;
        line.push(byte[0]);
        if line.len() > 256 { return Err("D-Bus auth: reply too long".into()) }
    }
    if !line.starts_with(b"OK") { return Err(format!("D-Bus auth refused: {}", String::from_utf8_lossy(&line).trim())); }
    s.write_all(b"BEGIN\r\n").map_err(|e| format!("D-Bus: {e}"))?;
    let hello = call_and_wait(&mut s, 1, &hello_message(1))?;
    if hello.kind != 2 { return Err(format!("D-Bus Hello failed: {:?}", hello.error)); }
    let r = call_and_wait(&mut s, 2, &make_realtime_message(2, tid, prio))?;
    match r.kind {
        2 => Ok(()),
        _ => Err(format!("RTKit refused ({}{})", r.error.unwrap_or_default(), r.text.map(|t| format!(": {t}")).unwrap_or_default())),
    }
}
