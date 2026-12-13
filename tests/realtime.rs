//! Real-time priority helper: the hand-written D-Bus messages must be well-formed (the live request to RTKit
//! cannot run inside the build container, it is checked against the real system with `pedalz --probe`).
use pedalz::realtime::{hello_message, make_realtime_message, parse_message, policy_of};

#[test]
fn hello_is_the_canonical_128_byte_message() {
    // The famous first message every D-Bus client sends: 'l' 1 0 1, body 0, serial, fields length 110, total 128 bytes.
    let m = hello_message(1);
    assert_eq!(&m[..16], &[b'l', 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 110, 0, 0, 0]);
    assert_eq!(m.len(), 128);
}

#[test]
fn make_thread_realtime_message_is_consistent() {
    let m = make_realtime_message(2, 0x1122_3344_5566, 20);
    assert_eq!(&m[..4], &[b'l', 1, 0, 1]);
    let body_len = u32::from_le_bytes(m[4..8].try_into().unwrap()) as usize;
    let flen = u32::from_le_bytes(m[12..16].try_into().unwrap()) as usize;
    assert_eq!(body_len, 12, "u64 + u32");
    let body_at = (16 + flen).div_ceil(8) * 8;
    assert_eq!(m.len(), body_at + body_len, "no stray bytes");
    assert_eq!(body_at % 8, 0);
    assert_eq!(u64::from_le_bytes(m[body_at..body_at + 8].try_into().unwrap()), 0x1122_3344_5566);
    assert_eq!(u32::from_le_bytes(m[body_at + 8..body_at + 12].try_into().unwrap()), 20);
    for s in ["/org/freedesktop/RealtimeKit1", "org.freedesktop.RealtimeKit1", "MakeThreadRealtime"] {
        let at = m.windows(s.len()).position(|w| w == s.as_bytes()).unwrap_or_else(|| panic!("{s} missing"));
        assert_eq!(m[at + s.len()], 0, "{s} must be NUL-terminated");
        assert_eq!(u32::from_le_bytes(m[at - 4..at].try_into().unwrap()) as usize, s.len(), "{s} length prefix");
    }
    // the signature field says "tu"
    assert!(m.windows(4).any(|w| w == [2, b't', b'u', 0]), "signature field");
    // and our own parser reads it back
    let r = parse_message(&m).expect("parses");
    assert_eq!(r.kind, 1);
}

#[test]
fn parses_a_method_return_and_an_error() {
    // METHOD_RETURN with REPLY_SERIAL=2 (field code 5, type u) and no body
    let mut ret = vec![b'l', 2, 0, 1, 0, 0, 0, 0, 7, 0, 0, 0];
    let fields: Vec<u8> = vec![5, 1, b'u', 0, 2, 0, 0, 0];
    ret.extend_from_slice(&(fields.len() as u32).to_le_bytes());
    ret.extend_from_slice(&fields);
    let r = parse_message(&ret).unwrap();
    assert_eq!((r.kind, r.reply_serial, r.error), (2, Some(2), None));
    // ERROR with ERROR_NAME + REPLY_SERIAL and a string body
    let mut f = vec![];
    f.extend_from_slice(&[4, 1, b's', 0]);
    let name = "org.freedesktop.DBus.Error.AccessDenied";
    f.extend_from_slice(&(name.len() as u32).to_le_bytes()); f.extend_from_slice(name.as_bytes()); f.push(0);
    while f.len() % 8 != 0 { f.push(0); }
    f.extend_from_slice(&[5, 1, b'u', 0, 2, 0, 0, 0]);
    let text = "Operation not permitted";
    let mut body = vec![]; body.extend_from_slice(&(text.len() as u32).to_le_bytes()); body.extend_from_slice(text.as_bytes()); body.push(0);
    let mut e = vec![b'l', 3, 0, 1]; e.extend_from_slice(&(body.len() as u32).to_le_bytes()); e.extend_from_slice(&9u32.to_le_bytes());
    e.extend_from_slice(&(f.len() as u32).to_le_bytes()); e.extend_from_slice(&f);
    while e.len() % 8 != 0 { e.push(0); }
    e.extend_from_slice(&body);
    let r = parse_message(&e).unwrap();
    assert_eq!((r.kind, r.reply_serial), (3, Some(2)));
    assert_eq!(r.error.as_deref(), Some(name));
    assert_eq!(r.text.as_deref(), Some(text));
    assert!(parse_message(b"garbage").is_none());
}

#[test]
fn reports_the_scheduling_policy_of_a_thread() {
    let (name, prio) = policy_of(unsafe { pedalz::realtime::gettid() });
    assert_eq!(name, "SCHED_OTHER");
    assert_eq!(prio, 0);
}
