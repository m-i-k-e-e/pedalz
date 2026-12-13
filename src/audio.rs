//! Safe wrapper around the C shim (miniaudio): device listing + one full-duplex stream.
use crate::pedalboard::Pedalboard;
use crate::tuner::Analyzer;
use crate::params::Params;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[repr(C)] struct Raw { _private: [u8; 0] }
#[repr(C)] #[derive(Default, Clone, Copy)]
struct RawInfo { sample_rate: u32, period_frames: u32, periods: u32, device_rate: u32 }
type ProcessFn = extern "C" fn(*mut c_void, *const f32, *mut f32, u32);

extern "C" {
    fn mt_audio_create(backend: *const c_char) -> *mut Raw;
    fn mt_audio_destroy(a: *mut Raw);
    fn mt_audio_backend(a: *mut Raw) -> *const c_char;
    fn mt_audio_refresh(a: *mut Raw) -> c_int;
    fn mt_audio_count(a: *mut Raw, is_capture: c_int) -> c_int;
    fn mt_audio_name(a: *mut Raw, is_capture: c_int, idx: c_int) -> *const c_char;
    fn mt_audio_start(a: *mut Raw, cap: c_int, play: c_int, rate: u32, period: u32, f: ProcessFn,
                      user: *mut c_void, err: *mut c_char, errlen: usize) -> c_int;
    fn mt_audio_stop(a: *mut Raw);
    fn mt_audio_info(a: *mut Raw, out: *mut RawInfo);
}

/// Everything the audio callback touches. Boxed so its address is stable while the stream runs.
struct Engine {
    fx: Pedalboard,
    mute: bool,
    callbacks: Arc<AtomicU64>,
    frames: Arc<AtomicU64>,
    /// Thread id of the audio callback, noted on its first call (the real-time helper needs it).
    tid: Arc<AtomicI32>,
}

extern "C" fn trampoline(user: *mut c_void, inp: *const f32, out: *mut f32, frames: u32) {
    // SAFETY: `user` is the Box<Engine> owned by `Audio`, which outlives the stream
    // (the device is uninitialised, which joins the audio thread, before the Box is dropped).
    let e = unsafe { &mut *(user as *mut Engine) };
    if e.tid.load(Relaxed) == 0 { e.tid.store(unsafe { crate::realtime::gettid() }, Relaxed); }
    let n = frames as usize;
    let (i, o) = unsafe { (std::slice::from_raw_parts(inp, n), std::slice::from_raw_parts_mut(out, n)) };
    e.fx.process(i, o);
    if e.mute { o.fill(0.0) }
    e.callbacks.fetch_add(1, Relaxed);
    e.frames.fetch_add(frames as u64, Relaxed);
}

pub struct StreamInfo {
    pub sample_rate: u32,
    pub period_frames: u32,
    pub periods: u32,
    pub device_rate: u32,
}
impl StreamInfo {
    /// One-way buffering of the playback side, in ms (a floor for the real round trip).
    pub fn buffer_ms(&self) -> f64 {
        self.period_frames as f64 * self.periods as f64 / self.device_rate.max(1) as f64 * 1000.0
    }
}

pub struct Audio {
    raw: *mut Raw,
    engine: Option<Box<Engine>>,
    analyzer: Option<Analyzer>,
    pub callbacks: Arc<AtomicU64>,
    pub frames: Arc<AtomicU64>,
    /// Ask for real-time priority for the audio thread (on by default; `--no-realtime` turns it off).
    pub realtime: bool,
    rt_status: Arc<Mutex<String>>,
    rt_stop: Arc<AtomicBool>,
}

impl Audio {
    /// `backend`: None = automatic (PulseAudio/PipeWire first), or "pulse" | "alsa" | "jack" | "null".
    pub fn new(backend: Option<&str>) -> Result<Audio, String> {
        let cs = backend.map(|b| CString::new(b).unwrap());
        let raw = unsafe { mt_audio_create(cs.as_ref().map_or(std::ptr::null(), |c| c.as_ptr())) };
        if raw.is_null() {
            return Err("no usable audio backend (PulseAudio/PipeWire, ALSA or JACK) could be loaded".into());
        }
        Ok(Audio { raw, engine: None, analyzer: None, callbacks: Arc::new(AtomicU64::new(0)), frames: Arc::new(AtomicU64::new(0)),
                    realtime: true, rt_status: Arc::new(Mutex::new(String::new())), rt_stop: Arc::new(AtomicBool::new(false)) })
    }

    pub fn backend(&self) -> String {
        unsafe { CStr::from_ptr(mt_audio_backend(self.raw)) }.to_string_lossy().into_owned()
    }

    /// (capture devices, playback devices). Index in the list == index to pass to `start`.
    pub fn devices(&mut self) -> (Vec<String>, Vec<String>) {
        unsafe { mt_audio_refresh(self.raw) };
        let list = |cap: c_int| -> Vec<String> {
            (0..unsafe { mt_audio_count(self.raw, cap) })
                .map(|i| unsafe { CStr::from_ptr(mt_audio_name(self.raw, cap, i)) }.to_string_lossy().into_owned())
                .collect()
        };
        (list(1), list(0))
    }

    pub fn running(&self) -> bool { self.engine.is_some() }

    /// `cap`/`play`: device indices from `devices()`, or None for the system default.
    /// `mute`: process but output silence (used by `--probe`).
    pub fn start(&mut self, params: Arc<Params>, cap: Option<usize>, play: Option<usize>, rate: u32, period: u32, mute: bool)
        -> Result<StreamInfo, String> {
        self.stop();
        self.callbacks.store(0, Relaxed);
        self.frames.store(0, Relaxed);
        let tuner_params = params.clone();
        let mut engine = Box::new(Engine {
            fx: Pedalboard::new(rate as f64, params), mute,
            callbacks: self.callbacks.clone(), frames: self.frames.clone(), tid: Arc::new(AtomicI32::new(0)),
        });
        let tid = engine.tid.clone();
        let mut err = [0 as c_char; 256];
        let rc = unsafe {
            mt_audio_start(self.raw, cap.map_or(-1, |i| i as c_int), play.map_or(-1, |i| i as c_int), rate, period,
                           trampoline, &mut *engine as *mut Engine as *mut c_void, err.as_mut_ptr(), err.len())
        };
        if rc != 0 {
            let msg = unsafe { CStr::from_ptr(err.as_ptr()) }.to_string_lossy().into_owned();
            return Err(msg);
        }
        self.analyzer = Some(Analyzer::spawn(engine.fx.tuner_ring(), tuner_params, rate as f64));
        self.engine = Some(engine);
        self.spawn_realtime(tid);
        let mut info = RawInfo::default();
        unsafe { mt_audio_info(self.raw, &mut info) };
        Ok(StreamInfo { sample_rate: info.sample_rate, period_frames: info.period_frames, periods: info.periods, device_rate: info.device_rate })
    }

    /// What happened with the real-time request (empty until the audio thread has been seen).
    pub fn realtime_status(&self) -> String { self.rt_status.lock().map(|s| s.clone()).unwrap_or_default() }

    /// Helper thread: waits for the audio thread's first callback, then asks for real-time scheduling and reports the
    /// result as the kernel sees it. Not on the audio thread itself, because talking to D-Bus can block.
    fn spawn_realtime(&mut self, tid: Arc<AtomicI32>) {
        self.rt_stop.store(true, Relaxed);                       // retire a helper from an earlier start
        let stop = Arc::new(AtomicBool::new(false));
        self.rt_stop = stop.clone();
        let slot = self.rt_status.clone();
        if let Ok(mut s) = slot.lock() { s.clear(); }
        if !self.realtime { if let Ok(mut s) = slot.lock() { *s = "real-time priority off (--no-realtime)".into(); } return; }
        std::thread::spawn(move || {
            for _ in 0..250 {                                      // up to 5 s
                if stop.load(Relaxed) { return; }
                let t = tid.load(Relaxed);
                if t != 0 {
                    let msg = match crate::realtime::request(t) {
                        Ok(m) => m,
                        Err(e) => format!("normal priority ({e})"),
                    };
                    let (pol, pr) = crate::realtime::policy_of(t);
                    if !stop.load(Relaxed) { if let Ok(mut s) = slot.lock() { *s = format!("{msg} [kernel: {pol} {pr}]"); } }
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
    }

    pub fn stop(&mut self) {
        self.rt_stop.store(true, Relaxed);
        unsafe { mt_audio_stop(self.raw) };   // joins the audio thread
        self.analyzer = None;                 // joins the tuner thread
        self.engine = None;
    }
}

impl Drop for Audio {
    fn drop(&mut self) { self.stop(); unsafe { mt_audio_destroy(self.raw) } }
}
