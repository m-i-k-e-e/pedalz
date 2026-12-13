use eframe::egui::{self, pos2, Color32, CursorIcon, Pos2, Sense, Stroke, vec2};
use pedalz::audio::Audio;
use pedalz::params::{Params, ALL, P};
use pedalz::settings;
use pedalz::tuner::{note_from_freq, ref_hz};
use pedalz::presets::{self, clean_name, Preset};
use pedalz::looper::{cmd as lp_cmd, state as lp_state, trim as lp_trim, MAX_SECONDS};
use pedalz::params::{format_chain, moved, parse_chain, Chain, DEFAULT_CHAIN, FX_COUNT};
use pedalz::{ac3, chorus, dyneq, ge7, jb2, md2, ml2, ns2, overdrive, reverb, rhythm, rig, ts10};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const ORANGE: Color32 = Color32::from_rgb(255, 122, 26);
const BLUE: Color32 = Color32::from_rgb(64, 168, 255);
const VIOLET: Color32 = Color32::from_rgb(176, 120, 255);
const GREEN: Color32 = Color32::from_rgb(80, 220, 130);
const YELLOW: Color32 = Color32::from_rgb(245, 205, 60);
const TEAL: Color32 = Color32::from_rgb(60, 205, 200);
const PINK: Color32 = Color32::from_rgb(240, 120, 175);
const RED: Color32 = Color32::from_rgb(235, 70, 70);
const LIME: Color32 = Color32::from_rgb(170, 220, 70);
const SILVER: Color32 = Color32::from_rgb(205, 205, 218);
const AQUA: Color32 = Color32::from_rgb(90, 205, 245);
const SLATE: Color32 = Color32::from_rgb(150, 170, 195);
const WOOD: Color32 = Color32::from_rgb(222, 160, 100);
const SCREAMER: Color32 = Color32::from_rgb(120, 205, 70);
const AMP_COL: Color32 = Color32::from_rgb(214, 92, 66);
const CAB_COL: Color32 = Color32::from_rgb(205, 190, 150);
type Fmt = fn(f64) -> String;
const BG: Color32 = Color32::from_rgb(11, 11, 13);
const PANEL: Color32 = Color32::from_rgb(22, 22, 26);
const EDGE: Color32 = Color32::from_rgb(43, 43, 49);
const TRACK: Color32 = Color32::from_rgb(58, 58, 65);
const DIM: Color32 = Color32::from_rgb(125, 125, 133);
const RATE: u32 = 48_000;

const HELP: &str = "\
pedalz — Pedalz, a guitar pedalboard (standalone)

USAGE: pedalz [options]
  --backend pulse|alsa|jack|null   audio backend (default: PulseAudio/PipeWire, then ALSA, then JACK)
  --period FRAMES                  device period in frames (default 32 = 1.3 ms of buffering; raise it, e.g. 64 or 128, if you hear crackles)
  --no-realtime                    do not ask for real-time priority for the audio thread
  --autostart                      start audio immediately
  --list-devices                   print capture/playback devices and exit
  --probe [SECONDS]                run audio headless for a few seconds with the output MUTED, print stats, exit
  --screenshot FILE.ppm            (dev) render the UI once, save it as a PPM image and exit
  --scroll PX                      (dev) scroll the page down by PX before a --screenshot
  --select NAME                    (dev) which pedal is open on the right: dist|flanger|phaser|overdrive|chorus|reverb|md2|ml2|jb2|ns2|ac3|ts10|ge7|dyneq|amp|cab|looper|tuner
  --amp FILE.nam                   load this Neural Amp Modeler file into the AMP stage (the last stages of the chain are the AMP and the CAB; you can also pick files in the window)
  --cab FILE                       same for the CAB: a .nam model or a .wav impulse response (with --process they also switch that stage on; --set ampBypass=1 turns it off again)
  --press-key F1..F4               (dev) press that key shortly after start (for screenshots of the preset shortcuts)
  --demo-looper                    (dev) show the loop station mid-loop with a fake status, no audio needed
  --demo-dyneq                     (dev) show made-up levels and gain changes in the dynamic EQ panel, no audio needed (for screenshots)
  --preset NAME                    start with this preset applied (see --list-presets)
  --process IN.wav OUT.wav         no window, no audio device: run a WAV file through the whole board and write a float WAV; starts with every pedal OFF and
                                   default knobs (not your saved ones), then applies --preset, --order and --set; adds --tail seconds of silence (default 2) for reverb tails
  --set KEY=VALUE                  (with --process) set one knob 0..1, e.g. --set ac3Bypass=0 --set ac3Mode=0.3333 --set ac3Body=0.34 (repeatable; keys as in settings.conf)
  --models DIR                     where the neural models are (BOSS-AC-3-*V2.nam for the AC-3, Ibanez TS10 *.nam for the TS10, Boss OD-3 G*.nam for the OD-3; amps and cabinets are picked in the window, from models/amps/ and models/cabs/ or with a file dialog); default: models/ next to the program or one level up,
                                   ~/.config/pedalz/models, ./models, or $PEDALZ_MODELS
  --no-models                      do not load them: the AC-3 then uses its EQ voicing, the OD-3, MT-2, JB-2 and TS10 their built-in circuits
  --tail SECONDS                   (with --process) silence appended after the file (default 2)
  --list-presets                   print the built-in presets and exit
  --order A,B,...                  effect order for this run: all fourteen names, e.g. ge7,dyneq,ac3,overdrive,ts10,jb2,dist,md2,ml2,ns2,chorus,flanger,phaser,reverb
                                   (the older thirteen-, twelve-, eleven-, ten-, eight-, six- and three-name forms also work)
  --capture NAME                   with --probe: use the capture device whose name contains NAME (case-insensitive)
  --tuner                          with --probe: also engage the tuner and print live readings (still muted)
  --demo-tuner HZ                  (dev) switch the tuner on and show a fake reading, no audio needed
  --size WxH                       (dev) initial window size, e.g. 900x1200 
  -h, --help
";

struct Cli { backend: Option<String>, period: u32, autostart: bool, list: bool, probe: Option<f64>, screenshot: Option<String>, size: Option<[f32; 2]>, demo_tuner: Option<f64>, tuner_probe: bool, capture: Option<String>, order: Option<Chain>, preset: Option<String>, demo_looper: bool, demo_dyneq: bool, scroll: Option<f32>, select: Option<usize>, no_realtime: bool, process: Option<(String, String)>, sets: Vec<String>, tail: f64, models: Option<std::path::PathBuf>, no_models: bool, press_key: Option<usize>, amp: Option<std::path::PathBuf>, cab: Option<std::path::PathBuf> }

fn parse_cli() -> Cli {
    let mut c = Cli { backend: None, period: 32, autostart: false, list: false, probe: None, screenshot: None, size: None, demo_tuner: None, tuner_probe: false, capture: None, order: None, preset: None, demo_looper: false, demo_dyneq: false, scroll: None, select: None, no_realtime: false, process: None, sets: vec![], tail: 2.0, models: None, no_models: false, press_key: None, amp: None, cab: None };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--backend" => { i += 1; c.backend = args.get(i).cloned(); }
            "--period" => { i += 1; c.period = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(32); }
            "--autostart" => c.autostart = true,
            "--no-realtime" => c.no_realtime = true,
            "--screenshot" => { i += 1; c.screenshot = args.get(i).cloned(); }
            "--order" => { i += 1; c.order = args.get(i).and_then(|s| parse_chain(s)); if c.order.is_none() { eprintln!("--order wants all fourteen names (or the older thirteen, twelve, eleven, ten, eight, six or three), e.g. reverb,phaser,dist,md2,ml2,jb2,ns2,ac3,flanger,chorus,overdrive"); std::process::exit(2); } }
            "--demo-looper" => c.demo_looper = true,
            "--demo-dyneq" => c.demo_dyneq = true,
            "--scroll" => { i += 1; c.scroll = args.get(i).and_then(|s| s.parse().ok()); }
            "--select" => {
                i += 1;
                let n = args.get(i).map(|s| s.to_lowercase()).unwrap_or_default();
                c.select = sel_from_name(&n);
                if c.select.is_none() { eprintln!("--select wants dist, flanger, phaser, overdrive, chorus, reverb, md2, ml2, jb2, ns2, ac3, ts10, ge7, dyneq, amp, cab, looper or tuner"); std::process::exit(2); }
            }
            "--preset" => { i += 1; c.preset = args.get(i).cloned(); }
            "--process" => {
                let (a, b) = (args.get(i + 1).cloned(), args.get(i + 2).cloned());
                match (a, b) { (Some(a), Some(b)) => c.process = Some((a, b)), _ => { eprintln!("--process wants IN.wav OUT.wav"); std::process::exit(2) } }
                i += 2;
            }
            "--models" => { i += 1; c.models = args.get(i).map(std::path::PathBuf::from); }
            "--no-models" => c.no_models = true,
            "--amp" => { i += 1; c.amp = args.get(i).map(std::path::PathBuf::from); if c.amp.is_none() { eprintln!("--amp wants a .nam file"); std::process::exit(2); } }
            "--cab" => { i += 1; c.cab = args.get(i).map(std::path::PathBuf::from); if c.cab.is_none() { eprintln!("--cab wants a .nam file"); std::process::exit(2); } }
            "--set" => { i += 1; match args.get(i) { Some(t) => c.sets.push(t.clone()), None => { eprintln!("--set wants KEY=VALUE"); std::process::exit(2) } } }
            "--tail" => { i += 1; c.tail = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(2.0); }
            "--list-presets" => {
                for p in presets::factory() { println!("{:<18} {:<26} {}", p.category, p.name, p.desc); }
                std::process::exit(0);
            }
            "--tuner" => c.tuner_probe = true,
            "--capture" => { i += 1; c.capture = args.get(i).cloned(); }
            "--press-key" => { i += 1; c.press_key = args.get(i).and_then(|s| s.strip_prefix('F').or(Some(s.as_str()))).and_then(|s| s.parse::<usize>().ok()).filter(|n| (1..=4).contains(n)).map(|n| n - 1); if c.press_key.is_none() { eprintln!("--press-key wants F1..F4"); std::process::exit(2); } }
            "--demo-tuner" => { i += 1; c.demo_tuner = args.get(i).and_then(|s| s.parse().ok()); }
            "--size" => {
                i += 1;
                c.size = args.get(i).and_then(|s| s.split_once('x')).and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]));
            }
            "--list-devices" => c.list = true,
            "--probe" => {
                c.probe = Some(args.get(i + 1).and_then(|s| s.parse().ok()).map(|v| { i += 1; v }).unwrap_or(2.0));
            }
            "-h" | "--help" => { print!("{HELP}"); std::process::exit(0) }
            other => { eprintln!("unknown option: {other}\n\n{HELP}"); std::process::exit(2) }
        }
        i += 1;
    }
    c
}

/// `--process`: a WAV file through the board, offline. Exits when done.
fn run_process(cli: &Cli, input: &str, output: &str) -> ! {
    let fail = |m: String| -> ! { eprintln!("--process: {m}"); std::process::exit(1) };
    let bytes = std::fs::read(input).unwrap_or_else(|e| fail(format!("cannot read {input}: {e}")));
    let wav = pedalz::wavio::parse_wav(&bytes).unwrap_or_else(|e| fail(format!("{input}: {e}")));
    let params = Arc::new(Params::new());
    pedalz::wavio::clean_board(&params);       // everything off; --preset and --set switch things on
    if let Some(name) = &cli.preset {
        let all: Vec<Preset> = presets::factory().into_iter().chain(presets::parse(&settings::read_file("presets.conf"))).collect();
        match all.into_iter().find(|p| p.name.eq_ignore_ascii_case(name)) { Some(p) => p.apply(&params), None => fail(format!("unknown preset {name:?}; try --list-presets")) }
    }
    if let Some(o) = cli.order { params.set_chain_order(o); }
    for (slot, file, bypass, what) in [(&params.amp, &cli.amp, P::AmpBypass, "--amp"), (&params.cab, &cli.cab, P::CabBypass, "--cab")] {
        if let Some(f) = file { slot.load_blocking(f).unwrap_or_else(|e| fail(format!("{what}: {e}"))); params.set(bypass, 0.0); }
    }
    for t in &cli.sets { pedalz::wavio::apply_assignment(&params, t).unwrap_or_else(|e| fail(e)); }
    let out = pedalz::wavio::process(&wav, &params, cli.tail);
    std::fs::write(output, pedalz::wavio::encode_wav_f32(&out)).unwrap_or_else(|e| fail(format!("cannot write {output}: {e}")));
    let secs = out.channels.first().map_or(0, |c| c.len()) as f64 / wav.rate as f64;
    println!("{input} -> {output}: {} channel(s), {} Hz, {:.2} s ({:.2} s of it the tail), order {}", out.channels.len(), wav.rate, secs, cli.tail, format_chain(params.chain_order()));
    std::process::exit(0)
}

/// "Monitor of X" entries are loopbacks of an output, not real inputs.
fn is_monitor(name: &str) -> bool { name.starts_with("Monitor of") }

fn find_irig(list: &[String]) -> Option<usize> {
    list.iter().position(|n| !is_monitor(n) && n.to_lowercase().contains("irig"))
}

fn db01(peak: f64) -> f32 { (((20.0 * (peak + 1e-6).log10()) + 60.0) / 60.0).clamp(0.0, 1.0) as f32 }

fn main() -> eframe::Result {
    let cli = parse_cli();
    pedalz::nam::configure(!cli.no_models, cli.models.clone());
    let _ = pedalz::nam::global_bank();      // load the AC-3 models now, not while the first sound is being made
    let _ = pedalz::nam::global_ts_bank();   // and the TS10's
    let _ = pedalz::nam::global_od_bank();   // and the OD-3's

    if let Some((input, output)) = &cli.process { run_process(&cli, input, output); }

    if cli.list || cli.probe.is_some() {
        let mut audio = match Audio::new(cli.backend.as_deref()) { Ok(a) => a, Err(e) => { eprintln!("{e}"); std::process::exit(1) } };
        audio.realtime = !cli.no_realtime;
        let (ins, outs) = audio.devices();
        println!("backend: {}", audio.backend());
        if cli.list {
            println!("capture:");  for (i, n) in ins.iter().enumerate()  { println!("  [{i}] {n}") }
            println!("playback:"); for (i, n) in outs.iter().enumerate() { println!("  [{i}] {n}") }
        }
        if let Some(secs) = cli.probe {
            let ci = match &cli.capture {
                Some(n) => ins.iter().position(|d| d.to_lowercase().contains(&n.to_lowercase())),
                None => find_irig(&ins),
            };
            let po = find_irig(&outs);
            println!("probe: capture={:?} playback={:?} (None = system default), output muted", ci.map(|i| &ins[i]), po.map(|i| &outs[i]));
            let params = Arc::new(Params::new());
            match audio.start(params.clone(), ci, po, RATE, cli.period, true) {
                Err(e) => { eprintln!("start failed: {e}"); std::process::exit(1) }
                Ok(info) => {
                    println!("running: {} Hz, device period {} x {} @ {} Hz ≈ {:.1} ms buffered", info.sample_rate, info.period_frames, info.periods, info.device_rate, info.buffer_ms());
                    if cli.tuner_probe {
                        params.set(P::TnBypass, 0.0);
                        let steps = (secs / 0.5).ceil() as usize;
                        for _ in 0..steps {
                            std::thread::sleep(Duration::from_millis(500));
                            let hz = f64::from_bits(params.tuner_hz.load(std::sync::atomic::Ordering::Relaxed));
                            if hz > 0.0 { let n = note_from_freq(hz, 440.0); println!("  tuner: {hz:8.2} Hz  {}{} {:+.1} cents", n.name, n.octave, n.cents); }
                            else { println!("  tuner: (nothing detected)"); }
                        }
                    } else {
                        std::thread::sleep(Duration::from_secs_f64(secs));
                    }
                    let cb = audio.callbacks.load(std::sync::atomic::Ordering::Relaxed);
                    let fr = audio.frames.load(std::sync::atomic::Ordering::Relaxed);
                    let pin = Params::take(&params.peak_in);
                    println!("callbacks={cb} frames={fr} (expected ≈ {:.0}) input peak={:.1} dBFS", secs * RATE as f64, 20.0 * (pin + 1e-9).log10());
                    println!("audio thread: {}", match audio.realtime_status() { t if t.is_empty() => "(not seen)".to_string(), t => t });
                    audio.stop();
                    std::process::exit(if cb > 0 { 0 } else { 1 });
                }
            }
        }
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(cli.size.unwrap_or([1800.0, 1020.0]))
            .with_min_inner_size([1060.0, 640.0])
            .with_title("MT-2 style pedal")
            .with_app_id("pedalz"),
        ..Default::default()
    };
    eframe::run_native("Pedalz", options, Box::new(move |cc| Ok(Box::new(PedalApp::new(cc, cli)))))
}

struct PedalApp {
    params: Arc<Params>,
    factory: Vec<Preset>,
    user: Vec<Preset>,
    last_applied: Option<String>,
    /// The style (category) chosen in the first preset combo box; None = follow the preset that is applied.
    style_sel: Option<String>,
    /// Preset names on F2, F3 and F4 (F1 is always the Clean preset).
    fkeys: [Option<String>; 3],
    save_name: String,
    preset_msg: String,
    audio: Option<Audio>,
    inputs: Vec<String>,
    outputs: Vec<String>,
    sel_in: Option<usize>,
    sel_out: Option<usize>,
    period: u32,
    status: String,
    running: bool,
    meter_in: f32,
    meter_out: f32,
    saved: BTreeMap<String, String>,
    dirty: bool,
    last_save: f64,
    shot: Option<String>,
    frame: u32,
    scale: f32,
    // tuner display state
    tn_hz: f64,
    tn_seen: f64,
    tn_cents: f32,
    demo_hz: Option<f64>,
    taps: Vec<f64>, shot_scroll: Option<f32>, press_key: Option<usize>,
    /// NS-2 gain reduction in dB, smoothed for the REDUCTION lamp.
    ns_gr: f32,
    /// Dynamic EQ per band, for the panel: gain change in dB (absolute) and detector level (dB + 100), both falling smoothly; `demo_dyneq` = fake values for screenshots.
    dq_gr: [f32; 3], dq_lvl: [f32; 3], demo_dyneq: bool,
    /// Which pedal is open on the right: an effect id (0..FX_COUNT), SEL_LOOPER, SEL_TUNER, SEL_AMP or SEL_CAB.
    selected: usize,
    /// AMP (0) and CAB (1): the model files offered, the ones used recently, the file dialog's answer, and a message.
    rig_files: [Vec<(String, std::path::PathBuf)>; 2],
    rig_scan_at: f64,
    rig_recent: [Vec<std::path::PathBuf>; 2],
    rig_picked: Arc<std::sync::Mutex<Option<(usize, Result<Option<std::path::PathBuf>, String>)>>>,
    rig_browsing: [bool; 2],
    rig_msg: String,
    models_dir: Option<std::path::PathBuf>,
}

impl PedalApp {
    fn new(cc: &eframe::CreationContext<'_>, cli: Cli) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.selection.bg_fill = ORANGE;
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(31, 31, 36);
        cc.egui_ctx.set_visuals(visuals);

        let params = Arc::new(Params::new());
        let mut saved = settings::load();
        saved.remove("gate");      // the MT-2's noise gate was removed (the NS-2 pedal does that now)
        for p in ALL {
            if p.is_switch() { continue }
            if let Some(v) = saved.get(p.key()).and_then(|s| s.parse::<f64>().ok()) { params.set(p, v.clamp(0.0, 1.0)); }
        }

        // The board starts in a preset: --preset NAME, else the last one applied in the previous session, else "Clean" (everything off).
        // (A saved name that no longer exists, e.g. a deleted preset of yours, also means Clean.)
        let all: Vec<Preset> = presets::factory().into_iter().chain(presets::parse(&settings::read_file("presets.conf"))).collect();
        let find = |name: &str| all.iter().find(|p| p.name.eq_ignore_ascii_case(name)).cloned();
        let start = match &cli.preset {
            Some(name) => match find(name) {
                Some(p) => p,
                None => { eprintln!("unknown preset {name:?}; try --list-presets"); std::process::exit(2); }
            },
            None => saved.get("preset").and_then(|n| find(n)).or_else(|| find("Clean")).expect("the factory presets include Clean"),
        };
        start.apply(&params);
        let start_preset = Some(start.name.clone());
        if let Some(v) = saved.get("recAction").and_then(|s| s.parse::<u32>().ok()) { params.looper.rec_action.store(v.min(1), std::sync::atomic::Ordering::Relaxed); }
        // order priority: --order, then the starting preset's own order
        if let Some(o) = cli.order { params.set_chain_order(o); }

        let (audio, status) = match Audio::new(cli.backend.as_deref()) {
            Ok(mut a) => { a.realtime = !cli.no_realtime; (Some(a), "Plug in the iRig HD 2, headphones into its output, then press Power on.".to_string()) }
            Err(e) => (None, format!("Error: {e}")),
        };
        // saved as a name; an older version saved a number (0-5 = the pedals, 6 = the looper, 7 = the tuner)
        let saved_sel = saved.get("selected").and_then(|v| sel_from_name(v).or_else(|| v.parse::<usize>().ok().map(|n| match n { 6 => SEL_LOOPER, 7 => SEL_TUNER, n => n })));
        let fkeys: [Option<String>; 3] = std::array::from_fn(|i| saved.get(&format!("fkey{}", i + 2)).filter(|n| !n.is_empty()).cloned());
        let recent: [Vec<std::path::PathBuf>; 2] = ["ampRecent", "cabRecent"].map(|k| saved.get(k).map(|v| v.split('|').filter(|s| !s.is_empty()).map(std::path::PathBuf::from).filter(|p| p.is_file()).collect()).unwrap_or_default());
        let mut app = PedalApp {
            fkeys,
            factory: presets::factory(), user: presets::parse(&settings::read_file("presets.conf")),
            last_applied: start_preset, save_name: String::new(), preset_msg: String::new(), style_sel: None,
            params, audio, inputs: vec![], outputs: vec![], sel_in: None, sel_out: None, period: cli.period, status,
            running: false, meter_in: 0.0, meter_out: 0.0, saved, dirty: false, last_save: 0.0,
            shot: cli.screenshot.clone(), frame: 0, scale: 1.0, tn_hz: 0.0, tn_seen: -10.0, tn_cents: 0.0, demo_hz: cli.demo_tuner, shot_scroll: cli.scroll, press_key: cli.press_key, taps: vec![], ns_gr: 0.0, dq_gr: [0.0; 3], dq_lvl: [0.0; 3], demo_dyneq: cli.demo_dyneq,
            selected: cli.select.or_else(|| saved_sel).filter(|n| *n <= SEL_CAB).unwrap_or(0),
            rig_files: [vec![], vec![]], rig_scan_at: -10.0, rig_recent: recent, rig_picked: Arc::new(std::sync::Mutex::new(None)), rig_browsing: [false; 2], rig_msg: String::new(), models_dir: cli.models.clone(),
        };
        // the amp and the cabinet: --amp / --cab, else the files of the last session (if they are still there)
        for (i, (cli_file, key)) in [(&cli.amp, "ampFile"), (&cli.cab, "cabFile")].into_iter().enumerate() {
            let file = cli_file.clone().or_else(|| app.saved.get(key).map(std::path::PathBuf::from).filter(|p| p.is_file()));
            if let Some(f) = file { app.rig_slot(i).load_async(f); }
        }
        if app.demo_hz.is_some() { app.params.set(P::TnBypass, 0.0); }
        if cli.demo_looper {
            use std::sync::atomic::Ordering::Relaxed;
            let l = &app.params.looper;
            l.state.store(lp_state::OVERDUBBING, Relaxed); l.len.store(8 * 48000 + 12000, Relaxed); l.pos.store(3 * 48000 + 7000, Relaxed);
            l.layers.store(3, Relaxed); l.redo.store(1, Relaxed);
            l.rh.store(1 | 2 << 8 | 4 << 16, Relaxed); l.locked.store(1, Relaxed); l.bpm_x100.store(9200, Relaxed);
            app.params.set(P::RhBypass, 0.0);
        }
        app.refresh_devices();
        if cli.autostart { app.start(); }
        app
    }

    fn refresh_devices(&mut self) {
        let Some(a) = self.audio.as_mut() else { return };
        let (ins, outs) = a.devices();
        let pick = |list: &[String], key: &str, saved: &BTreeMap<String, String>| -> Option<usize> {
            saved.get(key).and_then(|n| list.iter().position(|d| d == n)).or_else(|| find_irig(list))
        };
        self.sel_in = pick(&ins, "input", &self.saved);
        self.sel_out = pick(&outs, "output", &self.saved);
        self.inputs = ins;
        self.outputs = outs;
    }

    fn start(&mut self) {
        let Some(a) = self.audio.as_mut() else { return };
        match a.start(self.params.clone(), self.sel_in, self.sel_out, RATE, self.period, false) {
            Ok(info) => {
                self.running = true;
                self.status = format!("{} · {} kHz · {} × {} frames ≈ {:.1} ms buffered (one way)",
                    a.backend(), info.sample_rate / 1000, info.period_frames, info.periods, info.buffer_ms());
            }
            Err(e) => { self.running = false; self.status = format!("Error: {e}"); }
        }
    }

    fn stop(&mut self) {
        if let Some(a) = self.audio.as_mut() { a.stop(); }
        self.running = false;
        self.status = "Stopped.".into();
    }

    fn mark_dirty(&mut self) { self.dirty = true; }

    fn save_now(&mut self) {
        for p in ALL { if !p.is_switch() { self.saved.insert(p.key().into(), format!("{:.4}", self.params.get(p))); } }
        self.saved.insert("order".into(), format_chain(self.params.chain_order()));
        self.saved.insert("selected".into(), sel_name(self.selected).into());
        self.saved.insert("recAction".into(), self.params.looper.rec_action.load(std::sync::atomic::Ordering::Relaxed).to_string());
        match &self.last_applied { Some(n) => { self.saved.insert("preset".into(), n.clone()); } None => { self.saved.remove("preset"); } }
        for (i, f) in self.fkeys.iter().enumerate() {
            let key = format!("fkey{}", i + 2);
            match f { Some(n) => { self.saved.insert(key, n.clone()); } None => { self.saved.remove(&key); } }
        }
        for (i, (file_key, recent_key)) in [("ampFile", "ampRecent"), ("cabFile", "cabRecent")].into_iter().enumerate() {
            match self.rig_slot(i).info().loaded { Some(l) => { self.saved.insert(file_key.into(), l.path.to_string_lossy().into_owned()); } None => { self.saved.remove(file_key); } }
            let list: Vec<String> = self.rig_recent[i].iter().map(|p| p.to_string_lossy().into_owned()).filter(|s| !s.contains('|')).collect();
            if list.is_empty() { self.saved.remove(recent_key); } else { self.saved.insert(recent_key.into(), list.join("|")); }
        }
        match self.sel_in.and_then(|i| self.inputs.get(i)) { Some(n) => { self.saved.insert("input".into(), n.clone()); } None => { self.saved.remove("input"); } }
        match self.sel_out.and_then(|i| self.outputs.get(i)) { Some(n) => { self.saved.insert("output".into(), n.clone()); } None => { self.saved.remove("output"); } }
        settings::save(&self.saved);
        self.dirty = false;
    }
}

impl eframe::App for PedalApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        if let (Some(n), 3) = (self.press_key, self.frame) {      // (dev) --press-key F1..F4: send that key to the window on the 4th frame
            let key = [egui::Key::F1, egui::Key::F2, egui::Key::F3, egui::Key::F4][n];
            ctx.input_mut(|i| i.events.push(egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }));
        }
        if let Some(hz) = self.demo_hz { self.tn_hz = hz; self.tn_seen = now; }
        if self.running && self.params.get(P::TnBypass) < 0.5 {
            let hz = f64::from_bits(self.params.tuner_hz.load(std::sync::atomic::Ordering::Relaxed));
            if hz > 0.0 { self.tn_hz = hz; self.tn_seen = now; }
        }
        if self.running {
            self.meter_in = db01(Params::take(&self.params.peak_in)).max(self.meter_in - 0.04);
            self.meter_out = db01(Params::take(&self.params.peak_out)).max(self.meter_out - 0.04);
            self.ns_gr = (Params::take(&self.params.ns_reduction) as f32).max(self.ns_gr - 2.0);
            for i in 0..3 {
                self.dq_gr[i] = (Params::take(&self.params.dq_gain[i]) as f32).max(self.dq_gr[i] - 1.0);
                self.dq_lvl[i] = (Params::take(&self.params.dq_level[i]) as f32).max(self.dq_lvl[i] - 2.5);
            }
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            self.meter_in = 0.0; self.meter_out = 0.0; self.ns_gr = 0.0;
            (self.dq_gr, self.dq_lvl) = if self.demo_dyneq { ([0.0, 2.0, 7.5], [70.0, 68.0, 66.0]) } else { ([0.0; 3], [0.0; 3]) };
        }

        self.poll_rig(ctx, now);
        let order = self.params.chain_order();
        let sel_before = self.selected;
        egui::SidePanel::left("effects").exact_width(SIDE_W).resizable(false)
            .frame(egui::Frame::new().fill(Color32::from_rgb(15, 15, 18)).stroke(Stroke::new(1.0_f32, EDGE)).inner_margin(10.0))
            .show(ctx, |ui| {
                let mut side = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if let Some(y) = self.shot_scroll { side = side.vertical_scroll_offset(y); }
                side.show(ui, |ui| self.effect_list(ui, order, now));
            });
        if self.selected != sel_before { self.mark_dirty(); }

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(16.0)).show(ctx, |ui| {
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(y) = self.shot_scroll { area = area.vertical_scroll_offset(y); }
            area.show(ui, |ui| {
                let avail = ui.available_width();
                let w = avail.min(1100.0);
                ui.horizontal(|ui| {
                    ui.add_space(((avail - w) / 2.0).max(0.0));
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        self.top_bar(ui);
                        ui.add_space(8.0);
                        self.flow_strip(ui, order);
                        ui.add_space(8.0);
                        meter(ui, "IN", self.meter_in);
                        meter(ui, "OUT", self.meter_out);
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("Click a pedal on the left to edit it   ·   F1 = Clean, F2-F4 = your preset shortcuts   ·   the order on the left is the signal flow (use the arrows)   ·   drag knobs up/down · double-click to reset · scroll wheel works too").size(11.0).color(Color32::from_rgb(95, 95, 103)));
                        ui.add_space(10.0);
                        self.preset_strip(ui, w);
                        ui.add_space(14.0);
                        match self.selected {
                            0 => self.distortion_panel(ui, w),
                            1 => self.flanger_panel(ui, w),
                            2 => self.phaser_panel(ui, w),
                            3 => self.overdrive_panel(ui, w),
                            4 => self.chorus_panel(ui, w),
                            5 => self.reverb_panel(ui, w),
                            6 => self.md2_panel(ui, w),
                            7 => self.ml2_panel(ui, w),
                            8 => self.jb2_panel(ui, w),
                            9 => self.ns2_panel(ui, w),
                            10 => self.ac3_panel(ui, w),
                            11 => self.ts10_panel(ui, w),
                            12 => self.ge7_panel(ui, w),
                            13 => self.dyneq_panel(ui, w),
                            SEL_AMP => self.rig_panel(ui, w, 0),
                            SEL_CAB => self.rig_panel(ui, w, 1),
                            SEL_LOOPER => {
                                self.looper_panel(ui, w);
                                ui.add_space(14.0);
                                self.rhythm_panel(ui, w);
                            }
                            _ => self.tuner_strip(ui, w, now),
                        }
                        ui.add_space(14.0);
                    });
                });
            });
        });

        if let Some(path) = self.shot.clone() { self.screenshot_step(ctx, &path); }

        if self.dirty && now - self.last_save > 1.0 { self.save_now(); self.last_save = now; }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_now();
        self.stop();
    }
}

impl PedalApp {
    /// Dev helper for `--screenshot`: wait a few frames, grab the framebuffer, write a PPM, quit.
    fn screenshot_step(&mut self, ctx: &egui::Context, path: &str) {
        self.frame += 1;
        ctx.request_repaint();
        if self.frame == 15 { ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default())); }
        let img = ctx.input(|i| i.events.iter().find_map(|e| match e { egui::Event::Screenshot { image, .. } => Some(image.clone()), _ => None }));
        if let Some(img) = img {
            let [w, h] = img.size;
            let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
            for px in &img.pixels { out.extend_from_slice(&[px.r(), px.g(), px.b()]); }
            let _ = std::fs::write(path, out);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let mut restart = false;
        ui.horizontal_wrapped(|ui| {
            let (label, fill, txt) = if self.running { ("Power off", Color32::from_rgb(43, 43, 49), Color32::WHITE) } else { ("Power on", ORANGE, Color32::BLACK) };
            let btn = egui::Button::new(egui::RichText::new(label).strong().size(15.0).color(txt)).fill(fill).corner_radius(18.0).min_size(vec2(110.0, 36.0));
            if ui.add_enabled(self.audio.is_some(), btn).clicked() { if self.running { self.stop() } else { self.start() } }

            let ins = self.inputs.clone();
            let outs = self.outputs.clone();
            let (mut sel_in, mut sel_out) = (self.sel_in, self.sel_out);
            device_combo(ui, "in", "Input", &ins, &mut sel_in);
            device_combo(ui, "out", "Output", &outs, &mut sel_out);
            if sel_in != self.sel_in || sel_out != self.sel_out {
                self.sel_in = sel_in; self.sel_out = sel_out; self.mark_dirty();
                restart = self.running;
            }
            if ui.button("⟳").on_hover_text("Rescan audio devices").clicked() { self.refresh_devices(); }
        });
        ui.add_space(4.0);
        let rt = if self.running { self.audio.as_ref().map(|a| a.realtime_status()).unwrap_or_default() } else { String::new() };
        let line = if rt.is_empty() { self.status.clone() } else { format!("{}  ·  {}", self.status, rt) };
        ui.label(egui::RichText::new(line).size(12.0).color(DIM));
        if restart { self.start(); }
    }

    fn tuner_strip(&mut self, ui: &mut egui::Ui, w: f32, now: f64) {
        let on = self.params.get(P::TnBypass) < 0.5;
        let a4 = ref_hz(self.params.get(P::TnRef));
        let live = on && (self.running || self.demo_hz.is_some()) && self.tn_hz > 0.0 && now - self.tn_seen < 0.4;
        let note = live.then(|| note_from_freq(self.tn_hz, a4));
        if let Some(n) = &note { self.tn_cents += (n.cents as f32 - self.tn_cents) * 0.4; }

        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(20.0).inner_margin(16.0).show(ui, |ui| {
            ui.set_width(w - 32.0 - 2.0);
            ui.horizontal_wrapped(|ui| {
                // on/off
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("TU-3 STYLE").size(14.0).strong().color(GREEN));
                    ui.label(egui::RichText::new("TUNER").size(10.0).color(DIM));
                    ui.add_space(6.0);
                    let (txt, fill, col) = if on { ("ON", GREEN, Color32::BLACK) } else { ("OFF", Color32::from_rgb(43, 43, 49), Color32::WHITE) };
                    let btn = egui::Button::new(egui::RichText::new(txt).strong().size(15.0).color(col)).fill(fill).corner_radius(14.0).min_size(vec2(84.0, 36.0));
                    if ui.add(btn).on_hover_text("Turn the tuner on or off").clicked() { self.params.set(P::TnBypass, if on { 1.0 } else { 0.0 }); }
                });
                ui.add_space(14.0);

                // note + frequency
                let (rect, _) = ui.allocate_exact_size(vec2(170.0, 92.0), Sense::hover());
                let p = ui.painter_at(rect);
                match &note {
                    Some(n) => {
                        let col = tuning_color(n.cents as f32);
                        p.text(pos2(rect.center().x - 8.0, rect.center().y - 8.0), egui::Align2::CENTER_CENTER, n.name, egui::FontId::proportional(66.0), col);
                        p.text(pos2(rect.center().x + 34.0, rect.center().y + 6.0), egui::Align2::LEFT_CENTER, format!("{}", n.octave), egui::FontId::proportional(20.0), DIM);
                        p.text(pos2(rect.center().x, rect.bottom() - 6.0), egui::Align2::CENTER_CENTER, format!("{:.2} Hz", self.tn_hz), egui::FontId::proportional(12.0), DIM);
                    }
                    None => {
                        let msg = if !on { "off" } else if !self.running { "power on" } else { "play a string" };
                        p.text(rect.center(), egui::Align2::CENTER_CENTER, if on { "--" } else { "" }, egui::FontId::proportional(54.0), Color32::from_rgb(70, 70, 78));
                        p.text(pos2(rect.center().x, rect.bottom() - 6.0), egui::Align2::CENTER_CENTER, msg, egui::FontId::proportional(12.0), DIM);
                    }
                }
                ui.add_space(8.0);

                // cents needle
                let mw = (w - 645.0).clamp(100.0, 1000.0);
                cents_meter(ui, mw, note.as_ref().map(|_| self.tn_cents));
                ui.add_space(8.0);

                // reference pitch + mute
                ui.vertical(|ui| {
                    let mut v = self.params.get(P::TnRef);
                    let scale = 0.7;
                    if knob(ui, "REF A4", &mut v, P::TnRef.default_value(), &format!("{a4:.0} Hz"), GREEN, scale, Some(20)) { self.params.set(P::TnRef, v); self.mark_dirty(); }
                });
                ui.vertical(|ui| {
                    ui.add_space(20.0);
                    let mut mute = self.params.get(P::TnMute) >= 0.5;
                    ui.scope(|ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        if ui.checkbox(&mut mute, "Mute output while tuning").changed() { self.params.set(P::TnMute, if mute { 1.0 } else { 0.0 }); self.mark_dirty(); }
                    });
                });
            });
        });
    }

    fn current_preset(&self) -> Option<Preset> {
        self.factory.iter().chain(self.user.iter()).find(|p| p.matches(&self.params)).cloned()
    }

    fn apply_preset(&mut self, p: &Preset) {
        p.apply(&self.params);
        self.last_applied = Some(p.name.clone());
        self.style_sel = Some(p.category.clone());
        self.preset_msg.clear();
        self.mark_dirty();
    }

    fn save_user_presets(&mut self) {
        if !settings::write_file("presets.conf", &presets::serialize(&self.user)) { self.preset_msg = "Could not write presets.conf".into(); }
    }

    /// Preset bar: pick a style, then a preset of that style, or step through the style with `<` `>`, save the current sound under a name, delete your own.
    fn preset_strip(&mut self, ui: &mut egui::Ui, w: f32) {
        let current = self.current_preset();
        let shown = current.as_ref().map(|p| p.name.clone());
        let base = shown.clone().or_else(|| self.last_applied.clone().filter(|n| self.factory.iter().chain(self.user.iter()).any(|p| &p.name == n)));
        let title = match (&shown, &base) {
            (Some(n), _) => n.clone(),
            (None, Some(n)) => format!("{n} (modified)"),
            _ => "Custom".to_string(),
        };
        let all: Vec<Preset> = self.factory.iter().chain(self.user.iter()).cloned().collect();
        // Two combo boxes: the style (category), then the presets of that style. The style follows the applied preset unless you picked another one.
        let mut styles: Vec<String> = vec![];
        for p in &all { if !styles.contains(&p.category) { styles.push(p.category.clone()); } }
        let base_style = base.as_ref().and_then(|n| all.iter().find(|p| &p.name == n)).map(|p| p.category.clone());
        let style = self.style_sel.clone().filter(|c| styles.contains(c)).or(base_style.clone()).or_else(|| styles.first().cloned()).unwrap_or_default();
        let in_style: Vec<&Preset> = all.iter().filter(|p| p.category == style).collect();
        let idx = base.as_ref().and_then(|n| in_style.iter().position(|p| &p.name == n));
        let preset_title = match (&idx, &title) {
            (Some(_), t) => t.clone(),
            _ if base.is_some() && base_style.as_deref() != Some(style.as_str()) => "Choose a preset...".to_string(),
            _ => title.clone(),
        };
        let mut pick: Option<Preset> = None;
        let mut new_style: Option<String> = None;
        let mut save = false;
        let mut delete = false;
        // Shortcuts: F1 = Clean (fixed), F2..F4 = whatever you assign. Keys and buttons do the same thing.
        let mut fire: Option<usize> = None;
        let mut assign: Option<(usize, Option<String>)> = None;
        ui.ctx().input_mut(|i| {
            for (n, k) in [egui::Key::F1, egui::Key::F2, egui::Key::F3, egui::Key::F4].into_iter().enumerate() {
                if i.consume_key(egui::Modifiers::NONE, k) { fire = Some(n); }
            }
        });
        let slot_name = |n: usize, fk: &[Option<String>; 3]| -> Option<String> { if n == 0 { Some("Clean".to_string()) } else { fk[n - 1].clone() } };

        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(20.0).inner_margin(12.0).show(ui, |ui| {
            ui.set_width(w - 24.0 - 2.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("STYLE").size(12.0).strong().color(DIM));
                egui::ComboBox::from_id_salt("style_combo").width(150.0).selected_text(style.clone()).show_ui(ui, |ui| {
                    for c in &styles {
                        let n = all.iter().filter(|p| &p.category == c).count();
                        if ui.selectable_label(*c == style, format!("{c}  ({n})")).clicked() { new_style = Some(c.clone()); }
                    }
                });
                ui.add_space(8.0);
                ui.label(egui::RichText::new("PRESET").size(12.0).strong().color(DIM));
                if ui.add_enabled(!in_style.is_empty(), egui::Button::new("<").small()).on_hover_text("Previous preset of this style").clicked() {
                    pick = Some(in_style[idx.map_or(in_style.len() - 1, |i| (i + in_style.len() - 1) % in_style.len())].clone());
                }
                egui::ComboBox::from_id_salt("preset_combo").width(260.0).selected_text(preset_title).show_ui(ui, |ui| {
                    for p in &in_style {
                        if ui.selectable_label(shown.as_deref() == Some(p.name.as_str()), &p.name).on_hover_text(&p.desc).clicked() { pick = Some((*p).clone()); }
                    }
                });
                if ui.add_enabled(!in_style.is_empty(), egui::Button::new(">").small()).on_hover_text("Next preset of this style").clicked() {
                    pick = Some(in_style[idx.map_or(0, |i| (i + 1) % in_style.len())].clone());
                }
                ui.add_space(14.0);
                ui.add(egui::TextEdit::singleline(&mut self.save_name).hint_text("name for a new preset").desired_width(180.0));
                if ui.add_enabled(!clean_name(&self.save_name).is_empty(), egui::Button::new("Save current sound")).on_hover_text("Stores all knobs, which pedals are on, and the order. Same name = overwrite.").clicked() { save = true; }
                let can_delete = base.as_ref().is_some_and(|n| self.user.iter().any(|p| &p.name == n));
                if ui.add_enabled(can_delete, egui::Button::new("Delete")).on_hover_text("Delete the selected preset (only your own)").clicked() { delete = true; }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("SHORTCUTS").size(12.0).strong().color(DIM));
                for n in 0..4 {
                    let name = slot_name(n, &self.fkeys);
                    let exists = name.as_ref().is_some_and(|nm| all.iter().any(|p| &p.name == nm));
                    let active = shown.is_some() && shown == name;
                    let label = match (&name, exists) { (Some(nm), true) => format!("F{}  {nm}", n + 1), (Some(nm), false) => format!("F{}  {nm} (missing)", n + 1), _ => format!("F{}  -", n + 1) };
                    let mut b = egui::Button::new(egui::RichText::new(label).size(12.0).color(if active { Color32::BLACK } else if exists { Color32::from_rgb(220, 220, 226) } else { DIM }));
                    if active { b = b.fill(ORANGE); }
                    let tip = if n == 0 { "F1 always loads the Clean preset: everything off".to_string() } else { format!("F{} loads the preset assigned here (use the box on the right to assign one)", n + 1) };
                    if ui.add_enabled(exists, b).on_hover_text(tip).clicked() { fire = Some(n); }
                    if n > 0 {
                        egui::ComboBox::from_id_salt(format!("fkey_assign_{n}")).width(36.0).selected_text("set").show_ui(ui, |ui| {
                            ui.label(egui::RichText::new(format!("PRESET FOR F{}", n + 1)).size(10.5).strong().color(DIM));
                            if ui.selectable_label(name.is_none(), "(none)").clicked() { assign = Some((n - 1, None)); }
                            let mut last_cat = "";
                            for p in &all {
                                if p.category != last_cat { ui.separator(); ui.label(egui::RichText::new(p.category.to_uppercase()).size(10.5).strong().color(DIM)); last_cat = &p.category; }
                                if ui.selectable_label(name.as_deref() == Some(p.name.as_str()), &p.name).on_hover_text(&p.desc).clicked() { assign = Some((n - 1, Some(p.name.clone()))); }
                            }
                        });
                    }
                    ui.add_space(10.0);
                }
            });
            let desc = all.iter().find(|p| Some(&p.name) == base.as_ref()).map(|p| p.desc.clone()).unwrap_or_else(|| "Your own settings. Pick a style and a preset above, or save this sound under a name.".into());
            ui.add_space(4.0);
            let line = if self.preset_msg.is_empty() { desc } else { self.preset_msg.clone() };
            ui.label(egui::RichText::new(line).size(11.5).color(DIM));
        });

        if let Some(c) = new_style { self.style_sel = Some(c); }
        if let Some((i, name)) = assign {
            self.preset_msg = match &name { Some(n) => format!("F{} now loads \"{n}\".", i + 2), None => format!("F{} is free again.", i + 2) };
            self.fkeys[i] = name;
            self.mark_dirty();
        }
        if let Some(n) = fire {
            match slot_name(n, &self.fkeys).and_then(|nm| all.iter().find(|p| p.name == nm).cloned()) {
                Some(p) => pick = Some(p),
                None => self.preset_msg = format!("F{} has no preset yet: use the \"set\" box next to it.", n + 1),
            }
        }
        if let Some(p) = pick { self.apply_preset(&p); }
        if save {
            let name = clean_name(&self.save_name);
            if self.factory.iter().any(|p| p.name.eq_ignore_ascii_case(&name)) {
                self.preset_msg = format!("\"{name}\" is a built-in preset name; choose another.");
            } else {
                let snap = Preset::capture(&name, &self.params);
                match self.user.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&name)) { Some(slot) => *slot = snap, None => self.user.push(snap) }
                self.last_applied = Some(name.clone());
                self.style_sel = Some(presets::USER_CATEGORY.to_string());
                self.save_name.clear();
                self.preset_msg = format!("Saved \"{name}\".");
                self.save_user_presets();       // replaces the message if writing fails
                self.mark_dirty();
            }
        }
        if delete {
            if let Some(n) = &base { self.user.retain(|p| &p.name != n); self.preset_msg = format!("Deleted \"{n}\"."); }
            self.last_applied = None;
            self.save_user_presets();
            self.mark_dirty();
        }
    }

    /// "Signal flow" bar: GUITAR > pedal > pedal > pedal > OUT. `<` / `>` on a pedal move it one slot.
    fn panel(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(26.0).inner_margin(24.0).show(ui, |ui| {
            ui.set_width(w - 48.0 - 2.0);
            add(ui);
        });
    }

    fn header(ui: &mut egui::Ui, title: &str, sub: &str, accent: Color32) {
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(title).size(32.0).strong().color(accent));
            ui.label(egui::RichText::new(sub).size(11.0).color(DIM));
        });
        ui.add_space(20.0);
    }

    fn knob_grid(&mut self, ui: &mut egui::Ui, id: &str, knobs: &[(P, &str, Fmt)], w: f32, accent: Color32) {
        self.knob_grid_dim(ui, id, knobs, w, accent, &[]);
    }

    /// Like `knob_grid`, with knob `n` drawn in grey when `dim[n]` (a knob that does nothing in the current mode).
    fn knob_grid_dim(&mut self, ui: &mut egui::Ui, id: &str, knobs: &[(P, &str, Fmt)], w: f32, accent: Color32, dim: &[bool]) {
        let cell = 124.0 * self.scale;
        let cols = (((w - 44.0) / (cell + 6.0)).floor() as usize).clamp(2, 6).min(knobs.len());
        let scale = self.scale;
        let grid_w = cols as f32 * cell + (cols - 1) as f32 * 6.0;
        let indent = (((w - 50.0) - grid_w) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(indent);
            egui::Grid::new(id).num_columns(cols).spacing([6.0, 22.0]).show(ui, |ui| {
                for (n, (p, title, fmt)) in knobs.iter().enumerate() {
                    let mut v = self.params.get(*p);
                    let readout = fmt(v);
                    let steps = if *p == P::PhStage { Some(4) } else { None };
                    let shade = if dim.get(n).copied().unwrap_or(false) { Color32::from_rgb(100, 100, 108) } else { accent };
                    if knob(ui, title, &mut v, p.default_value(), &readout, shade, scale, steps) { self.params.set(*p, v); self.mark_dirty(); }
                    if (n + 1) % cols == 0 { ui.end_row(); }
                }
            });
        });
    }

    /// LED + stomp button for one pedal. `p` is that pedal's bypass switch.
    fn stomp(&mut self, ui: &mut egui::Ui, p: P) { self.stomp_lit(ui, p, Color32::from_rgb(255, 59, 47)); }

    /// Same with the colour of the lit LED (the JB-2's shows which side is on).
    fn stomp_lit(&mut self, ui: &mut egui::Ui, p: P, lit: Color32) {
        ui.vertical_centered(|ui| {
            let engaged = self.params.get(p) < 0.5;
            let (led, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            let dim = Color32::from_rgb(lit.r() / 4 + 8, lit.g() / 4 + 8, lit.b() / 4 + 8);
            ui.painter().circle_filled(led.center(), 7.0, if engaged { lit } else { dim });
            if engaged { ui.painter().circle_stroke(led.center(), 10.0, Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(lit.r(), lit.g(), lit.b(), 70))); }
            ui.add_space(10.0);
            if footswitch(ui, "ON / OFF") { self.params.set(p, if engaged { 1.0 } else { 0.0 }); }
        });
    }

    fn distortion_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "MT-2 STYLE", "HEAVY DISTORTION", ORANGE);
            let mt = pedalz::mt2neural::global();
            let neural = self.params.get(P::MtNeural) >= 0.5;
            if let Some(m) = segmented(ui, w, "ENGINE", &["BUILT-IN", "REAL MT-2"], neural as usize, ORANGE) { self.params.set(P::MtNeural, m as f64); self.mark_dirty(); }
            ui.add_space(6.0);
            let using = neural && mt.is_some();
            let note = if !neural { "The built-in distortion (my own model of the circuit)." }
                else if mt.is_some() { "Neural captures of a real MT-2, each made at one setting of its knobs: pick a VOICING (the LOW, MID, MID FREQ and HIGH it was captured with); DIST picks the nearest capture of that voicing, LEVEL is the volume." }
                else { "REAL MT-2 is selected, but its capture files were not found: the built-in distortion is playing instead." };
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(note).size(11.0).color(DIM)));
            ui.add_space(2.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(pedalz::mt2neural::status_line()).size(10.0).color(DIM)));
            ui.add_space(10.0);
            if let (true, Some(m)) = (using, mt.as_ref()) {
                let n = m.voicings.len();
                let cur = pedalz::mt2neural::voicing_index(self.params.get(P::MtVoicing), n);
                ui.vertical_centered(|ui| ui.label(egui::RichText::new("VOICING  (LOW / HIGH / MID / MID FREQ as captured)").size(11.0).color(DIM)));
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    for (i, v) in m.voicings.iter().enumerate() {
                        let sel = i == cur;
                        let label = if v.name == pedalz::mt2neural::NOON { format!("{}  (noon)", v.name) } else { v.name.clone() };
                        let btn = egui::Button::new(egui::RichText::new(label).size(11.5).strong().color(if sel { Color32::BLACK } else { Color32::from_rgb(190, 190, 198) }))
                            .fill(if sel { ORANGE } else { Color32::from_rgb(31, 31, 36) });
                        if ui.add(btn).clicked() { self.params.set(P::MtVoicing, pedalz::mt2neural::voicing_value(i, n)); self.mark_dirty(); }
                    }
                });
                let c = &m.caps[m.pick(self.params.get(P::MtVoicing), self.params.get(P::Dist))];
                let span = { let v = &m.voicings[cur]; let ds: Vec<f64> = v.caps.iter().filter_map(|&i| m.caps[i].dist).collect();
                    if ds.len() > 1 { format!("DIST captured at {}", ds.iter().map(|d| format!("{d}")).collect::<Vec<_>>().join(", ")) } else { "one capture only: DIST does nothing here".to_string() } };
                ui.add_space(4.0);
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(format!("playing: {}", c.label)).size(10.5).color(DIM)));
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(span).size(10.0).color(DIM)));
                ui.add_space(10.0);
            }
            let knobs = mt_specs(using);
            self.knob_grid(ui, "knobs_dist", &knobs, w, ORANGE);
            ui.add_space(22.0);
            self.slider(ui, "Input trim", P::Trim, |v| format!("{:+.0} dB", -12.0 + 30.0 * v));
            ui.add_space(18.0);
            self.stomp(ui, P::Bypass);
        });
    }

    fn flanger_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "BF-2 STYLE", "FLANGER", BLUE);
            let knobs = knob_specs(1);
            self.knob_grid(ui, "knobs_flanger", &knobs, w, BLUE);
            ui.add_space(18.0);
            self.stomp(ui, P::FlBypass);
        });
    }

    fn phaser_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "PH-3 STYLE", "PHASE SHIFTER", VIOLET);
            let knobs = knob_specs(2);
            self.knob_grid(ui, "knobs_phaser", &knobs, w, VIOLET);
            ui.add_space(18.0);
            self.stomp(ui, P::PhBypass);
        });
    }

    fn overdrive_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "OD-3 STYLE", "OVERDRIVE", YELLOW);
            let have = pedalz::nam::global_od_bank().is_some();
            let neural = self.params.get(P::OdNeural) >= 0.5;
            if let Some(m) = segmented(ui, w, "ENGINE", &["BUILT-IN", "REAL OD-3"], neural as usize, YELLOW) { self.params.set(P::OdNeural, m as f64); self.mark_dirty(); }
            ui.add_space(6.0);
            let (using_neural, note) = (neural && have, if !neural { "The built-in overdrive (my own model of the circuit)." } else if have { "Neural captures of a real OD-3: DRIVE picks one of ten recorded positions, TONE is a tilt around 1 kHz (noon = as recorded), LEVEL is the volume." } else { "REAL OD-3 is selected, but its capture files were not found: the built-in overdrive is playing instead." });
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(note).size(11.0).color(DIM)));
            ui.add_space(2.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(pedalz::nam::od_status_line()).size(10.0).color(DIM)));
            ui.add_space(12.0);
            let knobs = od_specs(using_neural);
            self.knob_grid(ui, "knobs_od", &knobs, w, YELLOW);
            ui.add_space(18.0);
            self.stomp(ui, P::OdBypass);
        });
    }

    fn md2_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "MD-2 STYLE", "MEGA DISTORTION", LIME);
            let knobs = knob_specs(6);
            self.knob_grid(ui, "knobs_md2", &knobs, w, LIME);
            ui.add_space(18.0);
            self.stomp(ui, P::MdBypass);
        });
    }

    fn ml2_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "ML-2 STYLE", "METAL CORE", SILVER);
            let knobs = knob_specs(7);
            self.knob_grid(ui, "knobs_ml2", &knobs, w, SILVER);
            ui.add_space(18.0);
            self.stomp(ui, P::MlBypass);
        });
    }

    fn jb2_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "JB-2 STYLE", "ANGRY DRIVER", AQUA);
            let jb = pedalz::jb2neural::global();
            let want_neural = self.params.get(P::JbNeural) >= 0.5;
            if let Some(m) = segmented(ui, w, "ENGINE", &["BUILT-IN", "REAL JB-2"], want_neural as usize, AQUA) { self.params.set(P::JbNeural, m as f64); self.mark_dirty(); }
            ui.add_space(4.0);
            let mode = jb2::mode_of(self.params.get(P::JbMode));
            if let Some(m) = segmented(ui, w, "MODE", &jb2::MODES, mode, AQUA) { self.params.set(P::JbMode, jb2::mode_value(m)); self.mark_dirty(); }
            ui.add_space(6.0);
            let (bd_on, ac_on) = jb2_sides(mode);
            let knobs_of = |p: &Params| [P::JbBdDrive, P::JbBdTone, P::JbAcDrive, P::JbAcTone].map(|k| p.get(k));
            let playing = if want_neural { jb.as_ref().and_then(|b| b.pick(mode, knobs_of(&self.params)).map(|i| (b.clone(), i))) } else { None };
            if want_neural {
                let note = match (&jb, &playing) {
                    (None, _) => "REAL JB-2 is selected, but its capture files were not found: the built-in circuits are playing instead.".to_string(),
                    (Some(_), None) => "This mode has no capture file: the built-in circuits play it.".to_string(),
                    (Some(_), Some((b, i))) => format!("Neural captures of a real JB-2: MODE picks the group, the knobs shown pick the nearest recorded setting, LEVEL is the volume. Playing: {}", b.caps[*i].label),
                };
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(note).size(11.0).color(DIM)));
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(pedalz::jb2neural::status_line()).size(10.0).color(DIM)));
                ui.add_space(6.0);
            }
            if playing.is_none() { ui.vertical_centered(|ui| ui.label(egui::RichText::new(match mode {
                jb2::MODE_BD => "Blues Driver side alone: the BD knobs are live, the AC knobs do nothing.",
                jb2::MODE_AC => "Angry Charlie side alone: the AC knobs are live, the BD knobs do nothing.",
                jb2::MODE_BD_AC => "In series, Blues Driver first: its LEVEL is the booster that drives the Angry Charlie side.",
                jb2::MODE_AC_BD => "In series, Angry Charlie first: its LEVEL drives the Blues Driver side.",
                _ => "In parallel: both sides hear the guitar and their outputs are added.",
            }).size(11.0).color(DIM))); }
            ui.add_space(14.0);
            if let Some((b, _)) = &playing {
                let knobs = jb_specs(Some((b, mode)));
                self.knob_grid(ui, "knobs_jb2_neural", &knobs, w, AQUA);
                ui.add_space(4.0);
                ui.vertical_centered(|ui| ui.label(egui::RichText::new("BD = Blues Driver side (\"Boss\" in the file names)   ·   AC = Angry Charlie side (\"JHS\")   ·   knobs that never differ between the captures of a mode are not shown").size(10.0).color(DIM)));
            } else {
                let knobs = knob_specs(8);
                self.knob_grid_dim(ui, "knobs_jb2", &knobs, w, AQUA, &[!bd_on, !bd_on, !bd_on, !ac_on, !ac_on, !ac_on]);
                ui.add_space(4.0);
                ui.vertical_centered(|ui| ui.label(egui::RichText::new("BD = Blues Driver side (lower gain, boost to overdrive)   ·   AC = Angry Charlie side (medium-high overdrive to distortion)").size(10.0).color(DIM)));
            }
            ui.add_space(14.0);
            self.stomp_lit(ui, P::JbBypass, jb2_led(mode));
        });
    }

    fn ts10_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "TS10 STYLE", "TUBE SCREAMER", SCREAMER);
            let want_neural = self.params.get(P::TsNeural) >= 0.5;
            if let Some(m) = segmented(ui, w, "ENGINE", &["BUILT-IN", "REAL TS10"], want_neural as usize, SCREAMER) { self.params.set(P::TsNeural, m as f64); self.mark_dirty(); }
            ui.add_space(4.0);
            let set = ts10::setting_of(self.params.get(P::TsSetting));
            let neural = ts_card_neural(&self.params);
            if want_neural {
                if neural {
                    if let Some(m) = segmented(ui, w, "CAPTURE", &ts10::SETTINGS, set, SCREAMER) { self.params.set(P::TsSetting, ts10::setting_value(m)); self.mark_dirty(); }
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| ui.label(egui::RichText::new(ts10::SETTING_NOTES[set]).size(11.0).color(DIM)));
                } else {
                    // the capture of this setting is missing: the built-in circuit plays, but the user can still pick another capture
                    if let Some(m) = segmented(ui, w, "CAPTURE", &ts10::SETTINGS, set, SCREAMER) { self.params.set(P::TsSetting, ts10::setting_value(m)); self.mark_dirty(); }
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| ui.label(egui::RichText::new("REAL TS10 is selected, but the capture file for this setting was not found: the built-in circuit is playing instead.").size(11.0).color(DIM)));
                }
                ui.add_space(2.0);
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(pedalz::nam::ts_status_line()).size(10.0).color(DIM)));
            } else {
                ui.vertical_centered(|ui| ui.label(egui::RichText::new("The Tube Screamer circuit itself: op-amp stage, clipping diodes, tone and level, with the real DRIVE, TONE and LEVEL knobs.").size(11.0).color(DIM)));
            }
            ui.add_space(12.0);
            let knobs = ts_specs(neural);
            self.knob_grid(ui, "knobs_ts10", &knobs, w, SCREAMER);
            ui.add_space(4.0);
            let help = if neural {
                "The sound is a neural capture of a real TS10 at three fixed knob settings: CAPTURE picks one.   INPUT pushes the model harder (more drive), TONE tilts the result, LEVEL is the volume."
            } else {
                "A model of the Tube Screamer's circuit, fitted to the captures of a real TS10 at three DRIVE settings. DRIVE is the pedal's drive pot, TONE cuts or boosts the treble (not checked against a real pedal), LEVEL is the volume."
            };
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(help).size(10.0).color(DIM)));
            ui.add_space(14.0);
            self.stomp(ui, P::TsBypass);
        });
    }

    fn ac3_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "AC-3 STYLE", "ACOUSTIC SIMULATOR", WOOD);
            let want_neural = self.params.get(P::Ac3Neural) >= 0.5;
            if let Some(m) = segmented(ui, w, "ENGINE", &["EQ VOICING", "REAL AC-3"], want_neural as usize, WOOD) { self.params.set(P::Ac3Neural, m as f64); self.mark_dirty(); }
            ui.add_space(4.0);
            let mode = ac3::mode_of(self.params.get(P::Ac3Mode));
            if let Some(m) = segmented(ui, w, "MODE", &ac3::MODES, mode, WOOD) { self.params.set(P::Ac3Mode, ac3::mode_value(m)); self.mark_dirty(); }
            ui.add_space(6.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(match mode {
                ac3::MODE_STANDARD => "Standard: the sound of a standard American folk guitar.",
                ac3::MODE_JUMBO => "Jumbo: an oversized body with a wide bass foundation and carefully treated highs.",
                ac3::MODE_ENHANCED => "Enhance: a sharper attack than the standard voicings, to come forward of other instruments even in a big band.",
                _ => "Piezo: a composite round-back folk guitar: body resonance attenuated, a very specific attack.",
            }).size(11.0).color(DIM)));
            ui.add_space(2.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(pedalz::nam::status_line()).size(10.0).color(DIM)));
            ui.add_space(12.0);
            let knobs = knob_specs(10);
            self.knob_grid(ui, "knobs_ac3", &knobs, w, WOOD);
            ui.add_space(4.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("BODY and TOP set the two resonances of the virtual guitar body (5 = the mode as designed)   ·   REVERB and LEVEL are separate knobs here").size(10.0).color(DIM)));
            ui.add_space(14.0);
            self.stomp(ui, P::Ac3Bypass);
        });
    }

    /// The three dynamic-EQ bands as the screen shows them: centre frequencies, the gains the knobs ask for, and the gains in use right now.
    fn dq_curves(&self) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let on = self.params.get(P::DqBypass) < 0.5;
        let freqs = std::array::from_fn(|i| dyneq::freq_hz(i, self.params.get(dyneq::FREQ[i])));
        let set: [f64; 3] = std::array::from_fn(|i| dyneq::gain_db(self.params.get(dyneq::GAIN[i])));
        let now = std::array::from_fn(|i| if on { set[i].signum() * (self.dq_gr[i] as f64).min(set[i].abs()) } else { 0.0 });
        (freqs, set, now)
    }

    fn dyneq_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "DYNAMIC EQ", "THREE BANDS THAT ACT ONLY WHILE THEIR PART OF THE SOUND IS LOUD", DYNAMIC);
            let (freqs, set, now_g) = self.dq_curves();
            let on = self.params.get(P::DqBypass) < 0.5;
            let col = if on { DYNAMIC } else { Color32::from_rgb(100, 100, 108) };
            dyn_curve(ui, w - 50.0, 130.0, freqs, set, now_g, col, true);
            ui.add_space(8.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("faint line: what the GAIN knobs ask for at full effect   ·   bright line: what the EQ is doing right now").size(10.0).color(DIM)));
            ui.add_space(12.0);
            for band in 0..3 {
                ui.vertical_centered(|ui| ui.label(egui::RichText::new(["BAND 1 · LOW", "BAND 2 · MID", "BAND 3 · HIGH"][band]).size(12.0).strong().color(col)));
                ui.add_space(4.0);
                let specs = dq_specs(band);
                self.knob_grid(ui, ["knobs_dq1", "knobs_dq2", "knobs_dq3"][band], &specs, w, col);
                let thr = dyneq::thresh_db(self.params.get(dyneq::THRESH[band]));
                level_bar(ui, w - 90.0, self.dq_lvl[band] as f64 - dyneq::LEVEL_OFFSET, thr, now_g[band], set[band], col);
                ui.add_space(14.0);
            }
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("ALL BANDS").size(12.0).strong().color(col)));
            ui.add_space(4.0);
            let specs = dq_global_specs();
            self.knob_grid(ui, "knobs_dqg", &specs, w, col);
            ui.add_space(6.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("Each band has a detector tuned to its own FREQ. Below THRESHOLD the band is flat; from 6 dB above it the full GAIN is applied (a cut if negative, a boost if positive). The bar shows the level of that band's part of your signal: set THRESHOLD just above where your normal playing sits, so only the loud peaks trigger.").size(11.0).color(DIM));
                ui.label(egui::RichText::new("Against finger and fret squeaks: use BAND 3 (about 3 to 8 kHz) with a negative GAIN and a quick ATTACK; play normally and raise THRESHOLD until the bar passes it only when a squeak happens.").size(11.0).color(DIM));
            });
            ui.add_space(14.0);
            self.stomp(ui, P::DqBypass);
        });
    }

    fn ge7_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "GE-7 STYLE", "GRAPHIC EQUALIZER", GRAPHIC);
            let mut v: [f64; 8] = std::array::from_fn(|i| self.params.get(if i < 7 { ge7::BANDS[i] } else { P::GeLevel }));
            let bands: [f64; 7] = std::array::from_fn(|i| v[i]);
            let pw = w - 50.0;
            let faded = self.params.get(P::GeBypass) >= 0.5;
            eq_curve(ui, pw, &bands, if faded { Color32::from_rgb(100, 100, 108) } else { GRAPHIC });
            ui.add_space(14.0);
            let cell = ((pw - 40.0) / 8.4).clamp(40.0, 72.0);
            let row_w = cell * 8.0 + cell * 0.4;
            let mut changed = [false; 8];
            ui.horizontal(|ui| {
                ui.add_space(((pw - row_w) / 2.0).max(0.0));
                ui.spacing_mut().item_spacing.x = 0.0;
                for i in 0..8 {
                    if i == 7 { ui.add_space(cell * 0.4); }
                    let (p, title) = if i < 7 { (ge7::BANDS[i], if ge7::FREQS[i] >= 1000.0 { format!("{} kHz", ge7::FREQS[i] / 1000.0) } else { format!("{} Hz", ge7::FREQS[i]) }) } else { (P::GeLevel, "LEVEL".to_string()) };
                    let readout = format!("{:+.1} dB", ge7::gain_db(v[i]));
                    changed[i] = eq_slider(ui, &title, &mut v[i], p.default_value(), &readout, if i == 7 { Color32::from_rgb(235, 235, 240) } else if faded { Color32::from_rgb(100, 100, 108) } else { GRAPHIC }, cell);
                }
            });
            for i in 0..8 { if changed[i] { self.params.set(if i < 7 { ge7::BANDS[i] } else { P::GeLevel }, v[i]); self.mark_dirty(); } }
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                if ui.add_enabled(v.iter().any(|x| (x - 0.5).abs() > 1e-6), egui::Button::new("FLAT: put every slider (and LEVEL) back to 0 dB")).clicked() {
                    for p in ge7::BANDS { self.params.set(p, 0.5); }
                    self.params.set(P::GeLevel, 0.5);
                    self.mark_dirty();
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Seven sliders, one per octave, each +-15 dB; LEVEL (+-15 dB) makes up for what the sliders add or take away. Double-click a slider to flatten it.").size(11.0).color(DIM));
                ui.label(egui::RichText::new("Against finger and fret noise: cut 6.4 kHz and 3.2 kHz, where squeaks live (leave 100 Hz alone: that is your low E and A), and keep the GE-7 BEFORE the distortions: the gain amplifies whatever reaches it.").size(11.0).color(DIM));
            });
            ui.add_space(14.0);
            self.stomp(ui, P::GeBypass);
        });
    }

    fn ns2_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "NS-2 STYLE", "NOISE SUPPRESSOR", SLATE);
            let knobs = knob_specs(9);
            self.knob_grid(ui, "knobs_ns2", &knobs, w, SLATE);
            ui.add_space(10.0);
            let mute = ns2::is_mute_mode(self.params.get(P::NsMode));
            if let Some(m) = segmented(ui, w, "MODE", &["REDUCTION", "MUTE"], mute as usize, SLATE) { self.params.set(P::NsMode, m as f64); self.mark_dirty(); }
            ui.add_space(4.0);
            let guitar = ns2::detects_guitar(self.params.get(P::NsLoop));
            if let Some(m) = segmented(ui, w, "DETECT", &["GUITAR (LOOP)", "THIS INPUT"], !guitar as usize, SLATE) { self.params.set(P::NsLoop, if m == 0 { 1.0 } else { 0.0 }); self.mark_dirty(); }
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(if mute {
                    "MUTE: the suppression always runs; the pedal switch silences the sound completely (tuning, changing guitars)."
                } else {
                    "REDUCTION: the pedal switch turns the suppression on and off."
                }).size(11.0).color(DIM));
                ui.label(egui::RichText::new(if guitar {
                    "LOOP: the NS-2 listens to your clean guitar and cleans up what the pedals before it add. Put it after the noisy pedals."
                } else {
                    "It listens to whatever reaches it, so a distortion in front keeps it open on its own hiss."
                }).size(11.0).color(DIM));
            });
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                let on = self.ns_gr > 3.0;
                let (led, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                ui.painter().circle_filled(led.center(), 6.0, if on { Color32::from_rgb(255, 170, 30) } else { Color32::from_rgb(55, 40, 20) });
                ui.label(egui::RichText::new(if on { format!("REDUCTION  -{:.0} dB", self.ns_gr) } else { "REDUCTION".to_string() }).size(10.0).strong().color(if on { Color32::from_rgb(255, 170, 30) } else { DIM }));
            });
            ui.add_space(10.0);
            self.stomp(ui, P::NsBypass);
        });
    }

    fn chorus_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "CH-1 STYLE", "CHORUS", TEAL);
            let knobs = knob_specs(4);
            self.knob_grid(ui, "knobs_chorus", &knobs, w, TEAL);
            ui.add_space(18.0);
            self.stomp(ui, P::ChBypass);
        });
    }

    fn reverb_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        Self::panel(ui, w, |ui| {
            Self::header(ui, "RV-6 STYLE", "REVERB", PINK);
            let knobs = knob_specs(5);
            self.knob_grid(ui, "knobs_reverb", &knobs, w, PINK);
            ui.add_space(18.0);
            self.stomp(ui, P::RvBypass);
        });
    }

    /// RC-5 style loop station: one footswitch (REC -> PLAY/OVERDUB), STOP, UNDO, REDO, CLEAR, loop level.
    fn looper_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        let st = self.params.looper.status();
        let link = &self.params.looper;
        let (name_col, led) = match st.state {
            lp_state::RECORDING => (RED, RED),
            lp_state::PLAYING => (GREEN, GREEN),
            lp_state::OVERDUBBING => (Color32::from_rgb(255, 170, 30), Color32::from_rgb(255, 170, 30)),
            lp_state::STOPPED => (DIM, Color32::from_rgb(120, 110, 40)),
            _ => (DIM, Color32::from_rgb(45, 45, 50)),
        };
        let cap = (MAX_SECONDS * st.fs as f64) as f64;
        let (shown, total, frac) = if st.state == lp_state::RECORDING {
            (st.seconds(st.pos), MAX_SECONDS, st.pos as f64 / cap.max(1.0))
        } else {
            (st.seconds(st.pos), st.seconds(st.len), if st.len > 0 { st.pos as f64 / st.len as f64 } else { 0.0 })
        };
        let mut rec_play = link.rec_action.load(std::sync::atomic::Ordering::Relaxed) == 1;
        let mut changed_rec = false;
        let mut level = self.params.get(P::LpLevel);
        let mut level_changed = false;
        Self::panel(ui, w, |ui| {
            Self::header(ui, "RC-5 STYLE", "LOOP STATION  -  always the last stage: it records and replays what you hear", RED);
            let inner = w - 50.0;
            let mid_w = (inner - 190.0 - 140.0 - 2.0 * 24.0 - 24.0).clamp(280.0, 600.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(((inner - (190.0 + 24.0 + mid_w + 24.0 + 140.0)) / 2.0).max(0.0));
                // column 1: LED + footswitch (fixed width, centred inside)
                ui.allocate_ui_with_layout(vec2(190.0, 190.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 7.0, led);
                    if st.state == lp_state::RECORDING || st.state == lp_state::OVERDUBBING {
                        ui.painter().circle_stroke(r.center(), 10.0, Stroke::new(3.0_f32, Color32::from_rgba_unmultiplied(led.r(), led.g(), led.b(), 70)));
                    }
                    ui.add_space(10.0);
                    if footswitch(ui, "REC / PLAY / ODUB") { link.send(lp_cmd::PEDAL); }
                });
                ui.add_space(24.0);
                // column 2: status, time, progress, buttons
                ui.allocate_ui_with_layout(vec2(mid_w, 190.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(mid_w);
                    ui.label(egui::RichText::new(st.name()).size(28.0).strong().color(name_col));
                    let total_txt = if st.state == lp_state::RECORDING { format!("max {}", fmt_time(total)) } else { fmt_time(total) };
                    ui.label(egui::RichText::new(format!("{} / {}", fmt_time(shown), total_txt)).size(14.0).color(DIM));
                    ui.add_space(6.0);
                    let (bar, _) = ui.allocate_exact_size(vec2(mid_w, 14.0), Sense::hover());
                    ui.painter().rect_filled(bar, 7.0, Color32::from_rgb(30, 30, 35));
                    let fill = egui::Rect::from_min_size(bar.min, vec2((bar.width() * frac.clamp(0.0, 1.0) as f32).max(if frac > 0.0 { 14.0 } else { 0.0 }), bar.height()));
                    ui.painter().rect_filled(fill, 7.0, name_col);
                    let redo_txt = if st.redo > 0 { format!("   ({} to redo)", st.redo) } else { String::new() };
                    ui.label(egui::RichText::new(format!("Layers {}/{}{}", st.layers, pedalz::looper::MAX_LAYERS, redo_txt)).size(12.0).color(DIM));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let has = st.state != lp_state::EMPTY;
                        if ui.add_enabled(has, egui::Button::new("STOP")).on_hover_text("Stop and return to the start of the loop").clicked() { link.send(lp_cmd::STOP); }
                        if ui.add_enabled(has && st.state != lp_state::RECORDING, egui::Button::new("UNDO")).on_hover_text("Remove the last layer").clicked() { link.send(lp_cmd::UNDO); }
                        if ui.add_enabled(st.redo > 0, egui::Button::new("REDO")).on_hover_text("Bring back the layer you undid").clicked() { link.send(lp_cmd::REDO); }
                        if ui.add_enabled(has || st.redo > 0, egui::Button::new("CLEAR")).on_hover_text("Erase the loop").clicked() { link.send(lp_cmd::CLEAR); }
                        let can_trim = (st.state == lp_state::PLAYING || st.state == lp_state::STOPPED) && st.trim_info != lp_trim::SCANNING;
                        let (label, tip) = if st.trimmed != 0 { ("UNTRIM", "Bring back the silence that was cut off") } else { ("TRIM", "Cut the silence at the beginning and the end of the loop (reversible)") };
                        if ui.add_enabled(can_trim, egui::Button::new(label)).on_hover_text(tip).clicked() { link.send(lp_cmd::TRIM); }
                    });
                    if ui.checkbox(&mut rec_play, "After the first recording go to PLAY (not OVERDUB)").changed() { changed_rec = true; }
                    let note = match (st.trim_info, st.closing) {
                        (_, 1) => "Closing the loop on the next bar line...".to_string(),
                        (lp_trim::SCANNING, _) => "Looking for silence...".to_string(),
                        (lp_trim::NOTHING, _) => "Nothing to trim: no silence at either end.".to_string(),
                        (lp_trim::DONE, _) if st.trimmed != 0 => format!("Trimmed: {:.2} s off the start, {:.2} s off the end.", st.seconds(st.trim_head), st.seconds(st.trim_tail)),
                        _ => String::new(),
                    };
                    if !note.is_empty() { ui.label(egui::RichText::new(note).size(12.0).color(DIM)); }
                });
                ui.add_space(24.0);
                // column 3: loop level
                ui.allocate_ui_with_layout(vec2(140.0, 190.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                    let readout = format!("{:+.1} dB", 20.0 * ((level * 1.25).max(1e-4)).powi(2).log10());
                    if knob(ui, "LOOP LEVEL", &mut level, P::LpLevel.default_value(), &readout, RED, 0.9, None) { level_changed = true; }
                });
            });
        });
        if changed_rec { link.rec_action.store(rec_play as u32, std::sync::atomic::Ordering::Relaxed); self.mark_dirty(); }
        if level_changed { self.params.set(P::LpLevel, level); self.mark_dirty(); }
    }

    fn rhythm_panel(&mut self, ui: &mut egui::Ui, w: f32) {
        let st = self.params.looper.status();
        let running = self.params.get(P::RhBypass) < 0.5;
        let locked = st.locked != 0 && st.state != lp_state::EMPTY;
        let mut pat = rhythm::pattern_index(self.params.get(P::RhPattern));
        let old_pat = pat;
        let mut tempo = self.params.get(P::RhTempo);
        let mut level = self.params.get(P::RhLevel);
        let mut quant = self.params.get(P::RhQuant) >= 0.5;
        let (mut tempo_changed, mut level_changed, mut quant_changed, mut toggle) = (false, false, false, false);
        let now = ui.ctx().input(|i| i.time);
        let mut tapped = None;
        let amber = Color32::from_rgb(255, 170, 30);
        Self::panel(ui, w, |ui| {
            Self::header(ui, "RC-5 STYLE", "RHYTHM  -  a drum machine that plays along; it is not recorded into the loop", amber);
            let inner = w - 50.0;
            let mid_w = (inner - 190.0 - 2.0 * 140.0 - 3.0 * 24.0).clamp(280.0, 560.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(((inner - (190.0 + 24.0 + mid_w + 24.0 + 280.0)) / 2.0).max(0.0));
                ui.allocate_ui_with_layout(vec2(190.0, 190.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                    ui.horizontal(|ui| {
                        let beats = if st.rhythm_beats() > 0 { st.rhythm_beats() } else { rhythm::PATTERNS[pat].beats };
                        ui.add_space(((190.0 - beats as f32 * 18.0) / 2.0).max(0.0));
                        for b in 0..beats {
                            let (r, _) = ui.allocate_exact_size(vec2(14.0, 16.0), Sense::hover());
                            let on = running && !st.rhythm_armed() && st.rhythm_beat() == b;
                            let col = if on { amber } else if running { Color32::from_rgb(90, 70, 25) } else { Color32::from_rgb(45, 45, 50) };
                            ui.painter().circle_filled(r.center(), if on { 6.0 } else { 4.5 }, col);
                        }
                    });
                    ui.add_space(10.0);
                    if footswitch(ui, if running { "STOP RHYTHM" } else { "START RHYTHM" }) { toggle = true; }
                    if running && st.rhythm_armed() { ui.label(egui::RichText::new("starts with the loop").size(11.0).color(DIM)); }
                });
                ui.add_space(24.0);
                ui.allocate_ui_with_layout(vec2(mid_w, 190.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(mid_w);
                    let bpm = if locked || (running && st.bpm_x100 > 0) { st.bpm() } else { rhythm::bpm_of(tempo) };
                    ui.label(egui::RichText::new(format!("{:.0} BPM", bpm)).size(28.0).strong().color(if running { amber } else { DIM }));
                    ui.label(egui::RichText::new(if locked { "tempo locked to the loop (CLEAR it to change)" } else { "free tempo" }).size(12.0).color(DIM));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("<").clicked() { pat = (pat + rhythm::PATTERNS.len() - 1) % rhythm::PATTERNS.len(); }
                        egui::ComboBox::from_id_salt("rh_pattern").width(mid_w - 90.0).selected_text(rhythm::PATTERNS[pat].name).show_ui(ui, |ui| {
                            let mut group = "";
                            for (i, p) in rhythm::PATTERNS.iter().enumerate() {
                                if p.group != group { group = p.group; ui.label(egui::RichText::new(group).size(11.0).color(DIM)); }
                                ui.selectable_value(&mut pat, i, p.name);
                            }
                        });
                        if ui.button(">").clicked() { pat = (pat + 1) % rhythm::PATTERNS.len(); }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!locked, egui::Button::new("TAP TEMPO")).on_hover_text("Tap the beat four times or more").clicked() { tapped = Some(now); }
                    });
                    if ui.checkbox(&mut quant, "Close a new loop on a bar line (whole bars)").on_hover_text("When the rhythm is running as you start recording, the loop ends on the next bar line").changed() { quant_changed = true; }
                });
                ui.add_space(24.0);
                ui.add_enabled_ui(!locked, |ui| {
                    ui.allocate_ui_with_layout(vec2(140.0, 190.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                        let ro = format!("{:.0} BPM", rhythm::bpm_of(tempo));
                        if knob(ui, "TEMPO", &mut tempo, P::RhTempo.default_value(), &ro, amber, 0.9, None) { tempo_changed = true; }
                    });
                });
                ui.add_space(0.0);
                ui.allocate_ui_with_layout(vec2(140.0, 190.0), egui::Layout::top_down(egui::Align::Center), |ui| {
                    let ro = format!("{:.0} %", level * 100.0);
                    if knob(ui, "VOLUME", &mut level, P::RhLevel.default_value(), &ro, amber, 0.9, None) { level_changed = true; }
                });
            });
        });
        if toggle { self.params.set(P::RhBypass, if running { 1.0 } else { 0.0 }); }
        if pat != old_pat { self.params.set(P::RhPattern, rhythm::pattern_value(pat)); self.mark_dirty(); }
        if tempo_changed { self.params.set(P::RhTempo, tempo); self.mark_dirty(); }
        if level_changed { self.params.set(P::RhLevel, level); self.mark_dirty(); }
        if quant_changed { self.params.set(P::RhQuant, quant as u32 as f64); self.mark_dirty(); }
        if let Some(t) = tapped {
            if self.taps.last().map_or(false, |l| t - l > 2.0) { self.taps.clear(); }
            self.taps.push(t);
            if self.taps.len() > 8 { self.taps.remove(0); }
            if self.taps.len() >= 3 {
                let span = self.taps[self.taps.len() - 1] - self.taps[0];
                let bpm = 60.0 * (self.taps.len() - 1) as f64 / span;
                self.params.set(P::RhTempo, rhythm::tempo_of(bpm));
                self.mark_dirty();
            }
        }
    }

    fn slider(&mut self, ui: &mut egui::Ui, title: &str, p: P, fmt: fn(f64) -> String) {
        let mut v = self.params.get(p);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(title).size(12.0).color(DIM));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(egui::RichText::new(fmt(v)).size(12.0).color(DIM)));
        });
        ui.spacing_mut().slider_width = ui.available_width() - 8.0;
        if ui.add(egui::Slider::new(&mut v, 0.0..=1.0).show_value(false)).changed() { self.params.set(p, v); self.mark_dirty(); }
    }
}

/// The knobs of each effect panel (also drawn, read-only, on the left-hand preview cards).
/// The OD-3's knobs: with the captures playing DRIVE shows which recorded position is used and TONE is a tilt in dB.
fn od_specs(neural: bool) -> Vec<(P, &'static str, Fmt)> {
    if !neural { return knob_specs(3); }
    let k: [(P, &'static str, Fmt); 3] = [
        (P::OdDrive, "DRIVE", |v| format!("{}", overdrive::capture_of(v) + 1)),
        (P::OdTone, "TONE", |v| format!("{:+.0} dB", overdrive::tilt_db(v))),
        (P::OdLevel, "LEVEL", |v| format!("{:.1}", v * 10.0)),
    ];
    k.to_vec()
}
/// The JB-2 knobs: all six for the built-in circuits; with the captures of `mode` only the DRIVE and TONE knobs that differ between them (they pick the capture) and the
/// LEVEL of the side heard last. Their readouts are plain 0 to 10 dial numbers (a tone knob that picks a capture is not a frequency).
fn jb_specs(neural: Option<(&pedalz::jb2neural::JbBank, usize)>) -> Vec<(P, &'static str, Fmt)> {
    let all = knob_specs(8);
    let Some((b, mode)) = neural else { return all };
    let var = b.varying(mode);
    let lvl = pedalz::jb2neural::level_param(mode);
    let plain: Fmt = |v| format!("{:.1}", v * 10.0);
    all.into_iter().filter(|(p, _, _)| match p {
        P::JbBdDrive => var[0], P::JbBdTone => var[1], P::JbAcDrive => var[2], P::JbAcTone => var[3], other => *other == lvl,
    }).map(|(p, t, _)| (p, t, plain)).collect()
}
/// The MT-2 knobs: all six for the built-in engine; with the captures only LEVEL and DIST (the other four are baked into each capture).
fn mt_specs(neural: bool) -> Vec<(P, &'static str, Fmt)> {
    let all = knob_specs(0);
    if !neural { return all; }
    all.into_iter().filter(|(p, _, _)| matches!(p, P::Level | P::Dist)).collect()
}
fn knob_specs(id: usize) -> Vec<(P, &'static str, Fmt)> {
    match id {
        0 => {
            let k: [(P, &'static str, Fmt); 6] = [
                (P::Level, "LEVEL", |v| format!("{:.1}", v * 10.0)),
                (P::High, "HIGH", |v| format!("{:+.0} dB", (v - 0.5) * 30.0)),
                (P::Mid, "MID", |v| format!("{:+.0} dB", (v - 0.5) * 30.0)),
                (P::Low, "LOW", |v| format!("{:+.0} dB", (v - 0.5) * 30.0)),
                (P::MidFreq, "MID FREQ", |v| { let f = 200.0 * 25f64.powf(v); if f >= 1000.0 { format!("{:.1} kHz", f / 1000.0) } else { format!("{:.0} Hz", f) } }),
                (P::Dist, "DIST", |v| format!("{:.1}", v * 10.0)),
            ];
            k.to_vec()
        }
        1 => {
            let k: [(P, &'static str, Fmt); 4] = [
                (P::FlManual, "MANUAL", |v| format!("{:.1} ms", pedalz::flanger::manual_to_ms(v))),
                (P::FlDepth, "DEPTH", |v| format!("{:.0} %", v * 100.0)),
                (P::FlRate, "RATE", |v| format!("{:.2} Hz", pedalz::flanger::rate_to_hz(v))),
                (P::FlRes, "RES", |v| format!("{:.0} %", v * 100.0)),
            ];
            k.to_vec()
        }
        2 => {
            let k: [(P, &'static str, Fmt); 4] = [
                (P::PhRate, "RATE", |v| format!("{:.2} Hz", pedalz::phaser::rate_to_hz(v))),
                (P::PhDepth, "DEPTH", |v| format!("{:.0} %", v * 100.0)),
                (P::PhRes, "RES", |v| format!("{:.0} %", v * 100.0)),
                (P::PhStage, "STAGE", |v| format!("{} stages", pedalz::phaser::stage_count(v))),
            ];
            k.to_vec()
        }
        3 => {
            let k: [(P, &'static str, Fmt); 3] = [
                (P::OdDrive, "DRIVE", |v| format!("{:.1}", v * 10.0)),
                (P::OdTone, "TONE", |v| format!("{:.1} kHz", overdrive::tone_hz(v) / 1000.0)),
                (P::OdLevel, "LEVEL", |v| format!("{:.1}", v * 10.0)),
            ];
            k.to_vec()
        }
        4 => {
            let k: [(P, &'static str, Fmt); 4] = [
                (P::ChRate, "RATE", |v| format!("{:.2} Hz", chorus::rate_to_hz(v))),
                (P::ChDepth, "DEPTH", |v| format!("{:.0} %", v * 100.0)),
                (P::ChTone, "TONE", |v| format!("{:.1} kHz", chorus::tone_hz(v) / 1000.0)),
                (P::ChLevel, "LEVEL", |v| format!("{:.0} %", v * 100.0)),
            ];
            k.to_vec()
        }
        5 => {
            let k: [(P, &'static str, Fmt); 4] = [
                (P::RvDecay, "DECAY", |v| format!("{:.1} s", reverb::decay_s(v))),
                (P::RvPre, "PRE-DLY", |v| format!("{:.0} ms", reverb::pre_ms(v))),
                (P::RvTone, "TONE", |v| format!("{:.1} kHz", reverb::tone_hz(v) / 1000.0)),
                (P::RvMix, "MIX", |v| format!("{:.0} %", v * 100.0)),
            ];
            k.to_vec()
        }
        6 => {
            let k: [(P, &'static str, Fmt); 5] = [
                (P::MdLevel, "LEVEL", |v| format!("{:.1}", v * 10.0)),
                (P::MdTone, "TONE", |v| format!("{:+.0} dB", md2::tone_db(v))),
                (P::MdBottom, "BOTTOM", |v| format!("{:+.0} dB", md2::bottom_db(v))),
                (P::MdDist, "DIST", |v| format!("{:.1}", v * 10.0)),
                (P::MdBoost, "GAIN BOOST", |v| format!("{:+.0} dB", md2::boost_db(v))),
            ];
            k.to_vec()
        }
        7 => {
            let k: [(P, &'static str, Fmt); 4] = [
                (P::MlLevel, "LEVEL", |v| format!("{:.1}", v * 10.0)),
                (P::MlLow, "LOW", |v| format!("{:+.0} dB", ml2::eq_db(v))),
                (P::MlHigh, "HIGH", |v| format!("{:+.0} dB", ml2::eq_db(v))),
                (P::MlDist, "DIST", |v| format!("{:.1}", v * 10.0)),
            ];
            k.to_vec()
        }
        8 => {
            let k: [(P, &'static str, Fmt); 6] = [
                (P::JbBdDrive, "BD DRIVE", |v| format!("{:.1}", v * 10.0)),
                (P::JbBdTone, "BD TONE", |v| format!("{:.1} kHz", jb2::bd_tone_hz(v) / 1000.0)),
                (P::JbBdLevel, "BD LEVEL", |v| format!("{:.1}", v * 10.0)),
                (P::JbAcDrive, "AC DRIVE", |v| format!("{:.1}", v * 10.0)),
                (P::JbAcTone, "AC TONE", |v| format!("{:.1} kHz", jb2::ac_tone_hz(v) / 1000.0)),
                (P::JbAcLevel, "AC LEVEL", |v| format!("{:.1}", v * 10.0)),
            ];
            k.to_vec()
        }
        9 => {
            let k: [(P, &'static str, Fmt); 2] = [
                (P::NsThresh, "THRESHOLD", |v| format!("{:.0} dB", ns2::thresh_db(v))),
                (P::NsDecay, "DECAY", |v| format!("{:.2} s", ns2::decay_s(v))),
            ];
            k.to_vec()
        }
        11 => {
            let k: [(P, &'static str, Fmt); 3] = [
                (P::TsInput, "INPUT", |v| format!("{:+.0} dB", ts10::input_db(v))),
                (P::TsTone, "TONE", |v| format!("{:+.0} dB", ts10::tone_db(v))),
                (P::TsLevel, "LEVEL", |v| format!("{:.1}", v * 10.0)),
            ];
            k.to_vec()
        }
        10 => {
            let k: [(P, &'static str, Fmt); 4] = [
                (P::Ac3Body, "BODY", |v| format!("{:.1}", v * 10.0)),
                (P::Ac3Top, "TOP", |v| format!("{:.1}", v * 10.0)),
                (P::Ac3Reverb, "REVERB", |v| format!("{:.0} %", v * 100.0)),
                (P::Ac3Level, "LEVEL", |v| format!("{:.1}", v * 10.0)),
            ];
            k.to_vec()
        }
        _ => vec![],
    }
}

/// The JB-2 captures and the capture-less mode check for the card: Some((bank, mode)) when the neural engine is what plays in the current mode.
fn jb_card_neural(params: &Params) -> bool {
    if params.get(P::JbNeural) < 0.5 { return false; }
    let Some(b) = pedalz::jb2neural::global() else { return false };
    let mode = jb2::mode_of(params.get(P::JbMode));
    b.pick(mode, [P::JbBdDrive, P::JbBdTone, P::JbAcDrive, P::JbAcTone].map(|k| params.get(k))).is_some()
}
fn jb_card_specs(params: &Params) -> Vec<(P, &'static str, Fmt)> {
    if !jb_card_neural(params) { return knob_specs(8); }
    let b = pedalz::jb2neural::global().unwrap();
    jb_specs(Some((&b, jb2::mode_of(params.get(P::JbMode)))))
}

/// True when the TS10's neural capture is what plays now (switch on and the file for the current setting found).
fn ts_card_neural(params: &Params) -> bool {
    if params.get(P::TsNeural) < 0.5 { return false; }
    pedalz::nam::global_ts_bank().map_or(false, |b| b.get(ts10::setting_of(params.get(P::TsSetting))).is_some())
}
/// The TS10's knobs for the engine that plays: INPUT/TONE/LEVEL of the capture, or DRIVE/TONE/LEVEL of the circuit.
fn ts_specs(neural: bool) -> Vec<(P, &'static str, Fmt)> {
    if neural { return knob_specs(11); }
    let k: [(P, &'static str, Fmt); 3] = [
        (P::TsInput, "DRIVE", |v| format!("{:.1}", v * 10.0)),
        (P::TsTone, "TONE", |v| format!("{:.1}", v * 10.0)),
        (P::TsLevel, "LEVEL", |v| format!("{:.1}", v * 10.0)),
    ];
    k.to_vec()
}

/// Which sides of the JB-2 take part in `mode`: (Blues Driver, Angry Charlie).
fn jb2_sides(mode: usize) -> (bool, bool) { (mode != jb2::MODE_AC, mode != jb2::MODE_BD) }

/// The JB-2's CHECK indicator colours (owner's manual): red = JHS (the Angry Charlie side), blue = BOSS (the Blues Driver side), purple = both.
fn jb2_led(mode: usize) -> Color32 {
    match jb2_sides(mode) { (true, false) => Color32::from_rgb(60, 130, 255), (false, true) => Color32::from_rgb(255, 59, 47), _ => Color32::from_rgb(176, 88, 255) }
}

/// A row of buttons that picks one option (a selector switch). Returns the index clicked, roughly centred in `w`.
fn segmented(ui: &mut egui::Ui, w: f32, label: &str, options: &[&str], current: usize, accent: Color32) -> Option<usize> {
    let mut pick = None;
    let est: f32 = 44.0 + options.iter().map(|o| o.len() as f32 * 7.6 + 22.0).sum::<f32>();
    ui.horizontal(|ui| {
        ui.add_space(((w - 50.0 - est) / 2.0).max(0.0));
        ui.label(egui::RichText::new(label).size(11.0).color(DIM));
        for (i, name) in options.iter().enumerate() {
            let sel = i == current;
            let btn = egui::Button::new(egui::RichText::new(*name).size(11.5).strong().color(if sel { Color32::BLACK } else { Color32::from_rgb(190, 190, 198) }))
                .fill(if sel { accent } else { Color32::from_rgb(31, 31, 36) });
            if ui.add(btn).clicked() { pick = Some(i); }
        }
    });
    pick
}

const SIDE_W: f32 = 344.0;
const SEL_LOOPER: usize = FX_COUNT;
const SEL_TUNER: usize = FX_COUNT + 1;
const SEL_AMP: usize = FX_COUNT + 2;
const SEL_CAB: usize = FX_COUNT + 3;
const GRAPHIC: Color32 = Color32::from_rgb(110, 225, 175);
const DYNAMIC: Color32 = Color32::from_rgb(235, 130, 95);
const FX_COLORS: [Color32; FX_COUNT] = [ORANGE, BLUE, VIOLET, YELLOW, TEAL, PINK, LIME, SILVER, AQUA, SLATE, WOOD, SCREAMER, GRAPHIC, DYNAMIC];
const FX_TITLES: [&str; FX_COUNT] = ["MT-2 Distortion", "BF-2 Flanger", "PH-3 Phaser", "OD-3 Overdrive", "CH-1 Chorus", "RV-6 Reverb", "MD-2 Mega Distortion", "ML-2 Metal Core", "JB-2 Angry Driver", "NS-2 Noise Suppressor", "AC-3 Acoustic Simulator", "TS10 Tube Screamer", "GE-7 Equalizer", "Dynamic EQ"];
const FX_BYPASS: [P; FX_COUNT] = [P::Bypass, P::FlBypass, P::PhBypass, P::OdBypass, P::ChBypass, P::RvBypass, P::MdBypass, P::MlBypass, P::JbBypass, P::NsBypass, P::Ac3Bypass, P::TsBypass, P::GeBypass, P::DqBypass];

fn sel_from_name(n: &str) -> Option<usize> {
    match n.to_lowercase().as_str() {
        "dist" => Some(0), "flanger" => Some(1), "phaser" => Some(2), "overdrive" => Some(3), "chorus" => Some(4), "reverb" => Some(5),
        "md2" => Some(6), "ml2" => Some(7), "jb2" => Some(8), "ns2" => Some(9), "ac3" => Some(10), "ts10" => Some(11), "ge7" => Some(12), "dyneq" => Some(13), "looper" | "rc5" => Some(SEL_LOOPER), "tuner" => Some(SEL_TUNER), "amp" => Some(SEL_AMP), "cab" => Some(SEL_CAB), _ => None,
    }
}
fn sel_name(id: usize) -> &'static str {
    ["dist", "flanger", "phaser", "overdrive", "chorus", "reverb", "md2", "ml2", "jb2", "ns2", "ac3", "ts10", "ge7", "dyneq", "looper", "tuner", "amp", "cab"].get(id).copied().unwrap_or("dist")
}

impl PedalApp {
    /// Is effect `id` heard right now? (The NS-2 in MUTE mode always works: its switch only mutes.)
    fn fx_active(&self, id: usize) -> bool {
        (id == pedalz::params::FX_NS2 && ns2::is_mute_mode(self.params.get(P::NsMode))) || self.params.get(FX_BYPASS[id]) < 0.5
    }

    /// The strip above the meters: the active signal path in one line, guitar to output, only what is switched on (the pedals in their chain order, then the AMP, the CAB and the loop station when they play).
    /// Click a chip to open that pedal.
    fn flow_strip(&mut self, ui: &mut egui::Ui, order: Chain) {
        const SHORT: [&str; FX_COUNT] = ["MT-2", "BF-2", "PH-3", "OD-3", "CH-1", "RV-6", "MD-2", "ML-2", "JB-2", "NS-2", "AC-3", "TS10", "GE-7", "DYN EQ"];
        let st = self.params.looper.status();
        let mut path: Vec<(usize, Color32)> = order.iter().copied().filter(|id| self.fx_active(*id)).map(|id| (id, FX_COLORS[id])).collect();
        if self.params.get(P::AmpBypass) < 0.5 { path.push((SEL_AMP, AMP_COL)); }
        if self.params.get(P::CabBypass) < 0.5 { path.push((SEL_CAB, CAB_COL)); }
        if st.state != lp_state::EMPTY || st.rhythm_running() { path.push((SEL_LOOPER, RED)); }
        let mut pick = None;
        egui::Frame::new().fill(Color32::from_rgb(20, 20, 24)).stroke(Stroke::new(1.0_f32, EDGE)).corner_radius(10.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                let dim = Color32::from_rgb(150, 150, 158);
                ui.label(egui::RichText::new("ACTIVE FLOW").size(10.0).strong().color(DIM));
                ui.label(egui::RichText::new("GUITAR").size(11.0).strong().color(dim));
                for (id, col) in &path {
                    ui.label(egui::RichText::new("›").size(13.0).color(Color32::from_rgb(90, 90, 98)));
                    let name = match *id { SEL_AMP => "AMP", SEL_CAB => "CAB", SEL_LOOPER => "LOOP", id => SHORT[id] };
                    let col = if *id == pedalz::params::FX_JB2 { jb2_led(jb2::mode_of(self.params.get(P::JbMode))) } else { *col };
                    let b = egui::Button::new(egui::RichText::new(name).size(11.0).strong().color(col)).fill(Color32::from_rgb(30, 30, 36)).stroke(Stroke::new(1.0_f32, col)).corner_radius(8.0);
                    if ui.add(b).on_hover_text("Open this pedal").clicked() { pick = Some(*id); }
                }
                ui.label(egui::RichText::new("›").size(13.0).color(Color32::from_rgb(90, 90, 98)));
                ui.label(egui::RichText::new("OUT").size(11.0).strong().color(dim));
                if path.is_empty() { ui.label(egui::RichText::new("(no pedal is on: the guitar goes straight through)").size(10.0).color(DIM)); }
            });
        });
        if let Some(id) = pick { self.selected = id; self.mark_dirty(); }
    }

    /// The left column: every device in signal order, as read-only preview cards. Click one to open it on the right;
    /// the arrows on the pedals move them in the chain (top = nearest the guitar).
    fn effect_list(&mut self, ui: &mut egui::Ui, order: Chain, now: f64) {
        let mut new_order = order;
        let mut select = None;
        ui.label(egui::RichText::new("SIGNAL FLOW").size(11.0).strong().color(DIM));
        ui.add_space(6.0);
        end_chip(ui, "GUITAR");
        flow_arrow(ui);
        if self.card(ui, SEL_TUNER, None, now).0 { select = Some(SEL_TUNER); }
        for (pos, id) in order.iter().enumerate() {
            flow_arrow(ui);
            let (clicked, mv) = self.card(ui, *id, Some(pos), now);
            if clicked { select = Some(*id); }
            if mv != 0 { new_order = moved(order, pos, mv); }
        }
        flow_arrow(ui);
        if self.card(ui, SEL_AMP, None, now).0 { select = Some(SEL_AMP); }
        flow_arrow(ui);
        if self.card(ui, SEL_CAB, None, now).0 { select = Some(SEL_CAB); }
        flow_arrow(ui);
        if self.card(ui, SEL_LOOPER, None, now).0 { select = Some(SEL_LOOPER); }
        flow_arrow(ui);
        end_chip(ui, "OUT");
        ui.add_space(10.0);
        if ui.add_enabled(order != DEFAULT_CHAIN, egui::Button::new("Reset order")).clicked() { new_order = DEFAULT_CHAIN; }
        ui.add_space(14.0);
        if new_order != order { self.params.set_chain_order(new_order); self.mark_dirty(); }
        if let Some(s) = select { self.selected = s; }
    }

    /// One preview card. Returns (clicked, move) where move is -1 / +1 for the arrow buttons. Nothing here changes a setting.
    fn card(&self, ui: &mut egui::Ui, sel: usize, pos: Option<usize>, now: f64) -> (bool, i32) {
        let selected = self.selected == sel;
        let st = self.params.looper.status();
        let (accent, title, sub) = if sel < FX_COUNT {
            (FX_COLORS[sel], FX_TITLES[sel], ["heavy distortion", "flanger", "phase shifter", "overdrive", "chorus", "reverb", "mega distortion", "metal core", "angry driver", "noise suppressor", "acoustic simulator", "tube screamer", "graphic equalizer", "level-dependent equalizer"][sel])
        } else if sel == SEL_LOOPER {
            (RED, "RC-5 Loop Station", "always last · records what you hear")
        } else if sel == SEL_AMP {
            (AMP_COL, "AMP", "neural amp model · fixed · load any .nam")
        } else if sel == SEL_CAB {
            (CAB_COL, "CAB", "neural cabinet model · fixed · load any .nam")
        } else {
            (GREEN, "TU-3 Tuner", "listens to the clean guitar")
        };
        let ns_mute = sel == pedalz::params::FX_NS2 && ns2::is_mute_mode(self.params.get(P::NsMode));
        let on = if ns_mute { true }     // in MUTE mode the suppression always runs; the switch only mutes
                 else if sel < FX_COUNT { self.params.get(FX_BYPASS[sel]) < 0.5 }
                 else if sel == SEL_LOOPER { st.state != lp_state::EMPTY || st.rhythm_running() }
                 else if sel == SEL_AMP { self.params.get(P::AmpBypass) < 0.5 }
                 else if sel == SEL_CAB { self.params.get(P::CabBypass) < 0.5 }
                 else { self.params.get(P::TnBypass) < 0.5 };
        let shade = if on { accent } else { Color32::from_rgb(100, 100, 108) };
        let mut mv = 0;
        let resp = egui::Frame::new()
            .fill(if selected { Color32::from_rgb(31, 31, 37) } else { PANEL })
            .stroke(Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, if selected { accent } else { EDGE }))
            .corner_radius(14.0).inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(SIDE_W - 20.0 - 22.0 - 2.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    let led = if sel == pedalz::params::FX_JB2 { jb2_led(jb2::mode_of(self.params.get(P::JbMode))) } else { accent };   // the JB-2's light shows which side is on
                    ui.painter().circle_filled(r.center(), 6.0, if on { led } else { Color32::from_rgb(52, 52, 58) });
                    if on { ui.painter().circle_stroke(r.center(), 8.5, Stroke::new(2.5_f32, Color32::from_rgba_unmultiplied(led.r(), led.g(), led.b(), 70))); }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(egui::RichText::new(title).size(14.0).strong().color(if on || selected { accent } else { Color32::from_rgb(150, 150, 158) }));
                        ui.label(egui::RichText::new(sub).size(9.5).color(DIM));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(i) = pos {
                            if tri_button(ui, false, i + 1 < FX_COUNT, "Move towards the output") { mv = 1; }
                            if tri_button(ui, true, i > 0, "Move towards the guitar") { mv = -1; }
                        }
                        if sel != SEL_LOOPER { let badge = if ns_mute { if self.params.get(P::NsBypass) < 0.5 { "MUTED" } else { "ACTIVE" } } else if on { "ON" } else { "OFF" };
                            pill(ui, badge, if on { Color32::BLACK } else { Color32::from_rgb(170, 170, 178) }, if on { accent } else { Color32::from_rgb(43, 43, 49) }); }
                    });
                });
                ui.add_space(6.0);
                if sel < FX_COUNT {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let (bd_on, ac_on) = jb2_sides(jb2::mode_of(self.params.get(P::JbMode)));
                        for (n, (p, t, f)) in (if sel == 3 { od_specs(self.params.get(P::OdNeural) >= 0.5 && pedalz::nam::global_od_bank().is_some()) } else if sel == 0 { mt_specs(self.params.get(P::MtNeural) >= 0.5 && pedalz::mt2neural::global().is_some()) } else if sel == pedalz::params::FX_JB2 { jb_card_specs(&self.params) } else if sel == pedalz::params::FX_TS10 { ts_specs(ts_card_neural(&self.params)) } else { knob_specs(sel) }).into_iter().enumerate() {
                            let v = self.params.get(p);
                            let shown = if p == P::PhStage { (v * 4.0).round() / 4.0 } else { v };
                            let unused = sel == pedalz::params::FX_JB2 && !jb_card_neural(&self.params) && !(if n < 3 { bd_on } else { ac_on });
                            mini_knob(ui, t, &f(v), shown as f32, if unused { Color32::from_rgb(100, 100, 108) } else { shade });
                        }
                        if sel == pedalz::params::FX_NS2 {
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(egui::RichText::new(if ns_mute { "MUTE" } else { "REDUCTION" }).size(10.0).strong().color(shade));
                                ui.label(egui::RichText::new(if ns2::detects_guitar(self.params.get(P::NsLoop)) { "loop: listens to guitar" } else { "listens to its input" }).size(9.5).color(DIM));
                                let lit = on && self.ns_gr > 3.0;
                                ui.label(egui::RichText::new(if lit { format!("reducing -{:.0} dB", self.ns_gr) } else { "not reducing".to_string() }).size(9.5).color(if lit { Color32::from_rgb(255, 170, 30) } else { DIM }));
                            });
                        }
                    });
                    if sel == pedalz::params::FX_DYNEQ {
                        let (freqs, set, now_g) = self.dq_curves();
                        dyn_curve(ui, ui.available_width().min(236.0), 52.0, freqs, set, now_g, shade, false);
                        ui.label(egui::RichText::new((0..3).map(|i| format!("{} {}{}", i + 1, fmt_hz(freqs[i]), if now_g[i].abs() >= 0.5 { format!(" {:+.0} dB", now_g[i]) } else { String::new() })).collect::<Vec<_>>().join("  ·  ")).size(9.5).color(DIM));
                    }
                    if sel == pedalz::params::FX_GE7 {
                        let v: [f64; 8] = std::array::from_fn(|i| self.params.get(if i < 7 { ge7::BANDS[i] } else { P::GeLevel }));
                        mini_eq(ui, &v, shade);
                    }
                    if sel == pedalz::params::FX_AC3 {
                        ui.add_space(2.0);
                        ui.horizontal(|ui| { pill(ui, "MODE", Color32::from_rgb(200, 200, 206), Color32::from_rgb(43, 43, 49)); ui.label(egui::RichText::new(ac3::MODES[ac3::mode_of(self.params.get(P::Ac3Mode))]).size(10.5).strong().color(shade)); });
                    }
                    if sel == pedalz::params::FX_TS10 {
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            if ts_card_neural(&self.params) { pill(ui, "CAPTURE", Color32::from_rgb(200, 200, 206), Color32::from_rgb(43, 43, 49)); ui.label(egui::RichText::new(ts10::SETTINGS[ts10::setting_of(self.params.get(P::TsSetting))]).size(10.5).strong().color(shade)); }
                            else { pill(ui, "ENGINE", Color32::from_rgb(200, 200, 206), Color32::from_rgb(43, 43, 49)); ui.label(egui::RichText::new("BUILT-IN").size(10.5).strong().color(shade)); }
                        });
                    }
                    if sel == pedalz::params::FX_JB2 {
                        ui.add_space(2.0);
                        ui.horizontal(|ui| { pill(ui, "MODE", Color32::from_rgb(200, 200, 206), Color32::from_rgb(43, 43, 49)); ui.label(egui::RichText::new(jb2::MODES[jb2::mode_of(self.params.get(P::JbMode))]).size(10.5).strong().color(shade)); });
                    }
                    if sel == pedalz::params::FX_DIST {
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            let tr = self.params.get(P::Trim);
                            mini_bar(ui, "TRIM", tr as f32, &format!("{:+.0} dB", -12.0 + 30.0 * tr), shade);
                        });
                    }
                } else if sel == SEL_LOOPER {
                    let (name_col, can) = match st.state {
                        lp_state::RECORDING => (RED, false), lp_state::PLAYING => (GREEN, true),
                        lp_state::OVERDUBBING => (Color32::from_rgb(255, 170, 30), true), lp_state::STOPPED => (DIM, true), _ => (DIM, false),
                    };
                    let total = if st.state == lp_state::RECORDING { st.pos } else { st.len };
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(st.name()).size(13.0).strong().color(name_col));
                        ui.label(egui::RichText::new(format!("{} / {}   layers {}/{}", fmt_time(st.seconds(st.pos)), fmt_time(st.seconds(total)), st.layers, pedalz::looper::MAX_LAYERS)).size(10.0).color(DIM));
                    });
                    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                    ui.painter().rect_filled(bar, 3.0, Color32::from_rgb(30, 30, 35));
                    let frac = if st.len > 0 && st.state != lp_state::RECORDING { st.pos as f32 / st.len as f32 } else { 0.0 };
                    if frac > 0.0 { ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, vec2(bar.width() * frac.clamp(0.0, 1.0), 6.0)), 3.0, name_col); }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                        let (off_fg, off_bg) = (Color32::from_rgb(110, 110, 118), Color32::from_rgb(30, 30, 35));
                        let (fg, bg) = (Color32::from_rgb(200, 200, 206), Color32::from_rgb(43, 43, 49));
                        pill(ui, "REC/PLAY", fg, bg);
                        pill(ui, "STOP", if st.state == lp_state::EMPTY { off_fg } else { fg }, if st.state == lp_state::EMPTY { off_bg } else { bg });
                        pill(ui, "UNDO", if can { fg } else { off_fg }, if can { bg } else { off_bg });
                        pill(ui, "REDO", if st.redo > 0 { fg } else { off_fg }, if st.redo > 0 { bg } else { off_bg });
                        pill(ui, "CLEAR", if st.state != lp_state::EMPTY { fg } else { off_fg }, if st.state != lp_state::EMPTY { bg } else { off_bg });
                        pill(ui, if st.trimmed != 0 { "UNTRIM" } else { "TRIM" }, if can { fg } else { off_fg }, if can { bg } else { off_bg });
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let lv = self.params.get(P::LpLevel);
                        mini_knob(ui, "LOOP LVL", &format!("{:+.1} dB", 20.0 * ((lv * 1.25).max(1e-4)).powi(2).log10()), lv as f32, RED);
                        let (tp, vl) = (self.params.get(P::RhTempo), self.params.get(P::RhLevel));
                        let amber = Color32::from_rgb(255, 170, 30);
                        let rc = if st.rhythm_running() { amber } else { Color32::from_rgb(100, 100, 108) };
                        mini_knob(ui, "TEMPO", &format!("{:.0} BPM", rhythm::bpm_of(tp)), tp as f32, rc);
                        mini_knob(ui, "VOLUME", &format!("{:.0} %", vl * 100.0), vl as f32, rc);
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(egui::RichText::new(if st.rhythm_running() { "RHYTHM ON" } else { "RHYTHM OFF" }).size(10.0).strong().color(rc));
                            ui.label(egui::RichText::new(rhythm::PATTERNS[rhythm::pattern_index(self.params.get(P::RhPattern))].name).size(10.0).color(DIM));
                            if st.locked != 0 && st.state != lp_state::EMPTY { ui.label(egui::RichText::new("tempo locked").size(9.5).color(DIM)); }
                        });
                    });
                } else if sel == SEL_AMP || sel == SEL_CAB {
                    let i = sel - SEL_AMP;
                    let info = self.rig_slot(i).info();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (p, t, f) in rig_specs(i) { let v = self.params.get(p); mini_knob(ui, t, &f(v), v as f32, shade); }
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let name = match (&info.loading, &info.loaded) {
                                (Some(_), _) => "loading...".to_string(),
                                (None, Some(l)) => shorten(&file_label(&l.path), 24),
                                _ => "no model".to_string(),
                            };
                            ui.label(egui::RichText::new(name).size(10.5).strong().color(if info.loaded.is_some() { shade } else { DIM }));
                            ui.label(egui::RichText::new(match &info.loaded { Some(l) => shorten(&l.kind, 36), None => if on { "on: guitar passes unchanged".to_string() } else { "pick a file on the right".to_string() } }).size(9.0).color(DIM));
                        });
                    });
                } else {
                    let a4 = ref_hz(self.params.get(P::TnRef));
                    let live = on && (self.running || self.demo_hz.is_some()) && self.tn_hz > 0.0 && now - self.tn_seen < 0.4;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.allocate_ui_with_layout(vec2(150.0, 62.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            if live {
                                let n = note_from_freq(self.tn_hz, a4);
                                ui.label(egui::RichText::new(format!("{}{}", n.name, n.octave)).size(26.0).strong().color(tuning_color(n.cents as f32)));
                                ui.label(egui::RichText::new(format!("{:+.0} cents", n.cents)).size(10.0).color(DIM));
                            } else {
                                ui.label(egui::RichText::new(if on { "--" } else { "off" }).size(26.0).color(Color32::from_rgb(70, 70, 78)));
                            }
                        });
                        mini_knob(ui, "REF A4", &format!("{a4:.0} Hz"), self.params.get(P::TnRef) as f32, shade);
                        ui.add_space(8.0);
                        if self.params.get(P::TnMute) >= 0.5 { ui.vertical(|ui| { ui.add_space(18.0); pill(ui, "MUTE", Color32::from_rgb(200, 200, 206), Color32::from_rgb(43, 43, 49)); }); }
                    });
                }
            });
        let rect = resp.response.rect;
        let hover = ui.rect_contains_pointer(rect);
        if hover { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        (hover && mv == 0 && ui.input(|i| i.pointer.primary_clicked()), mv)
    }
}

fn end_chip(ui: &mut egui::Ui, text: &str) {
    ui.vertical_centered(|ui| { ui.label(egui::RichText::new(text).size(12.0).strong().color(Color32::from_rgb(200, 200, 206))); });
}

/// A small arrow pointing down between two cards.
fn flow_arrow(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    let c = r.center();
    let col = Color32::from_rgb(90, 90, 98);
    let st = Stroke::new(1.5_f32, col);
    ui.painter().line_segment([pos2(c.x, r.top() + 1.0), pos2(c.x, r.bottom() - 1.0)], st);
    ui.painter().line_segment([pos2(c.x - 4.0, r.bottom() - 5.0), pos2(c.x, r.bottom() - 1.0)], st);
    ui.painter().line_segment([pos2(c.x + 4.0, r.bottom() - 5.0), pos2(c.x, r.bottom() - 1.0)], st);
}

/// Small up/down arrow button (drawn, so it does not depend on a font having the glyph).
fn tri_button(ui: &mut egui::Ui, up: bool, enabled: bool, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
    let hot = enabled && resp.hovered();
    ui.painter().rect_filled(rect, 6.0, if hot { Color32::from_rgb(58, 58, 66) } else { Color32::from_rgb(34, 34, 40) });
    let c = rect.center();
    let d = if up { -1.0 } else { 1.0 };
    let col = if enabled { Color32::from_rgb(215, 215, 222) } else { Color32::from_rgb(70, 70, 78) };
    ui.painter().add(egui::Shape::convex_polygon(vec![pos2(c.x - 5.0, c.y - 2.5 * d), pos2(c.x + 5.0, c.y - 2.5 * d), pos2(c.x, c.y + 3.5 * d)], col, Stroke::NONE));
    enabled && resp.on_hover_text(tip).clicked()
}

fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::new().fill(bg).corner_radius(8.0).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
        ui.add(egui::Label::new(egui::RichText::new(text).size(9.5).strong().color(fg)).wrap_mode(egui::TextWrapMode::Extend));
    });
}

/// A knob drawn for display only: no dragging, no scrolling.
fn mini_knob(ui: &mut egui::Ui, title: &str, readout: &str, frac: f32, accent: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(48.0, 62.0), Sense::hover());
    let c = pos2(rect.center().x, rect.top() + 21.0);
    let p = ui.painter();
    p.add(egui::Shape::line(arc_points(c, 17.0, 1.0), Stroke::new(3.0_f32, TRACK)));
    if frac > 0.002 { p.add(egui::Shape::line(arc_points(c, 17.0, frac.clamp(0.0, 1.0)), Stroke::new(3.0_f32, accent))); }
    p.circle_filled(c, 12.5, Color32::from_rgb(30, 30, 34));
    p.circle_stroke(c, 12.5, Stroke::new(1.0_f32, Color32::from_rgb(70, 70, 78)));
    let a = (135.0 + 270.0 * frac.clamp(0.0, 1.0)).to_radians();
    let dir = vec2(a.cos(), a.sin());
    p.line_segment([c + dir * 4.0, c + dir * 11.0], Stroke::new(2.0_f32, Color32::from_rgb(240, 238, 232)));
    p.text(pos2(rect.center().x, rect.top() + 43.0), egui::Align2::CENTER_CENTER, title, egui::FontId::proportional(8.5), Color32::from_rgb(205, 205, 210));
    p.text(pos2(rect.center().x, rect.top() + 54.0), egui::Align2::CENTER_CENTER, readout, egui::FontId::proportional(8.0), DIM);
}

/// The GE-7 on its card: seven small sliders and LEVEL, each +-15 dB around a centre line (`v` = the eight values 0..1).
fn mini_eq(ui: &mut egui::Ui, v: &[f64; 8], col: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(236.0), 58.0), Sense::hover());
    let p = ui.painter_at(rect);
    let (top, bot) = (rect.top() + 3.0, rect.top() + 41.0);
    let mid = 0.5 * (top + bot);
    let step = rect.width() / 8.6;
    for i in 0..8 {
        let x = rect.left() + step * (i as f32 + 0.5) + if i == 7 { step * 0.6 } else { 0.0 };
        p.line_segment([pos2(x, top), pos2(x, bot)], Stroke::new(2.0_f32, Color32::from_rgb(38, 38, 43)));
        let y = bot - (bot - top) * v[i].clamp(0.0, 1.0) as f32;
        p.line_segment([pos2(x, mid), pos2(x, y)], Stroke::new(2.0_f32, if i == 7 { Color32::from_rgb(235, 235, 240) } else { col }));
        p.rect_filled(egui::Rect::from_center_size(pos2(x, y), vec2(10.0, 4.0)), 1.5, Color32::from_rgb(225, 225, 230));
        let t = if i < 7 { ge7::band_label(i) } else { "LVL".to_string() };
        p.text(pos2(x, rect.top() + 49.0), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(8.0), DIM);
    }
    p.line_segment([pos2(rect.left(), mid), pos2(rect.right(), mid)], Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 40)));
}

/// One vertical slider of the GE-7 (+-15 dB, 0.5 = flat). Drag or click to set, double-click = default, mouse wheel nudges.
/// `cell` = the width given to it. Returns true if the value changed.
fn eq_slider(ui: &mut egui::Ui, title: &str, v: &mut f64, default: f64, readout: &str, accent: Color32, cell: f32) -> bool {
    let mut changed = false;
    let h = 170.0;
    ui.allocate_ui_with_layout(vec2(cell, h + 40.0), egui::Layout::top_down(egui::Align::Center), |ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(cell * 0.7, h), Sense::click_and_drag());
        let (top, bot) = (rect.top() + 10.0, rect.bottom() - 10.0);
        if resp.dragged() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() { *v = (1.0 - ((pos.y - top) / (bot - top)) as f64).clamp(0.0, 1.0); changed = true; }
        }
        if resp.double_clicked() { *v = default; changed = true; }
        if resp.hovered() {
            let sc = ui.input(|i| i.smooth_scroll_delta.y);
            if sc != 0.0 { *v = (*v + sc as f64 / 1500.0).clamp(0.0, 1.0); changed = true; }
        }
        let _ = resp.on_hover_cursor(CursorIcon::ResizeVertical);
        let p = ui.painter();
        let x = rect.center().x;
        let y_of = |val: f64| bot - (bot - top) * val as f32;
        for db in [-15, -10, -5, 0, 5, 10, 15] {
            let y = y_of(0.5 + db as f64 / 30.0);
            let len = if db == 0 { rect.width() * 0.5 } else { 5.0 };
            p.line_segment([pos2(x - len, y), pos2(x + len, y)], Stroke::new(if db == 0 { 1.2_f32 } else { 0.8_f32 }, if db == 0 { Color32::from_rgb(120, 120, 128) } else { Color32::from_rgb(62, 62, 69) }));
        }
        p.rect_filled(egui::Rect::from_min_max(pos2(x - 3.0, top), pos2(x + 3.0, bot)), 3.0, Color32::from_rgb(12, 12, 15));
        let (y0, y1) = (y_of(0.5), y_of(*v));
        p.rect_filled(egui::Rect::from_min_max(pos2(x - 3.0, y0.min(y1)), pos2(x + 3.0, y0.max(y1))), 2.0, accent);
        let knob = egui::Rect::from_center_size(pos2(x, y1), vec2(cell * 0.62, 18.0));
        p.rect_filled(knob.translate(vec2(0.0, 2.0)), 4.0, Color32::from_black_alpha(110));
        p.rect_filled(knob, 4.0, Color32::from_rgb(214, 214, 220));
        p.line_segment([pos2(knob.left() + 3.0, y1), pos2(knob.right() - 3.0, y1)], Stroke::new(2.0_f32, Color32::from_rgb(40, 40, 46)));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title).size(11.0).strong().color(Color32::from_rgb(207, 207, 212)));
        ui.label(egui::RichText::new(readout).size(10.5).color(DIM));
    });
    changed
}

/// The combined curve of the seven sliders, 20 Hz - 20 kHz (log axis), +-15 dB, with the seven band centres marked.
fn eq_curve(ui: &mut egui::Ui, width: f32, v: &[f64; 7], col: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 140.0), Sense::hover());
    let p = ui.painter_at(rect);
    let area = rect.shrink2(vec2(34.0, 10.0));
    p.rect_filled(area, 6.0, Color32::from_rgb(15, 15, 18));
    let x_of = |f: f64| area.left() + area.width() * ((f / 20.0).ln() / (1000f64).ln()) as f32;
    let y_of = |db: f64| area.center().y - area.height() * 0.5 * (db / 18.0).clamp(-1.0, 1.0) as f32;
    for db in [-15.0, -10.0, -5.0, 0.0, 5.0, 10.0, 15.0] {
        let y = y_of(db);
        p.line_segment([pos2(area.left(), y), pos2(area.right(), y)], Stroke::new(if db == 0.0 { 1.0_f32 } else { 0.5_f32 }, if db == 0.0 { Color32::from_rgb(85, 85, 92) } else { Color32::from_rgb(36, 36, 41) }));
        if db == 0.0 || db.abs() == 15.0 { p.text(pos2(area.left() - 6.0, y), egui::Align2::RIGHT_CENTER, format!("{db:+.0}"), egui::FontId::proportional(9.0), DIM); }
    }
    for f in ge7::FREQS {
        let x = x_of(f);
        p.line_segment([pos2(x, area.top()), pos2(x, area.bottom())], Stroke::new(0.5_f32, Color32::from_rgb(36, 36, 41)));
    }
    let freqs: Vec<f64> = (0..=160).map(|i| 20.0 * 1000f64.powf(i as f64 / 160.0)).collect();
    let db = ge7::curve_db(v, 48000.0, &freqs);
    let pts: Vec<Pos2> = freqs.iter().zip(&db).map(|(f, d)| pos2(x_of(*f), y_of(*d))).collect();
    p.add(egui::Shape::line(pts, Stroke::new(2.5_f32, col)));
    for (f, t) in [(100.0, "100"), (1000.0, "1k"), (10000.0, "10k")] {
        p.text(pos2(x_of(f), area.bottom() + 1.0), egui::Align2::CENTER_TOP, t, egui::FontId::proportional(9.0), DIM);
    }
}

fn fmt_hz(hz: f64) -> String { if hz >= 1000.0 { format!("{:.1} kHz", hz / 1000.0) } else { format!("{hz:.0} Hz") } }

fn dq_specs(band: usize) -> Vec<(P, &'static str, Fmt)> {
    let k: [(P, &'static str, Fmt); 3] = match band {
        0 => [(P::Dq1Freq, "FREQ", |v| fmt_hz(dyneq::freq_hz(0, v))), (P::Dq1Thresh, "THRESHOLD", |v| format!("{:.0} dB", dyneq::thresh_db(v))), (P::Dq1Gain, "GAIN", |v| format!("{:+.1} dB", dyneq::gain_db(v)))],
        1 => [(P::Dq2Freq, "FREQ", |v| fmt_hz(dyneq::freq_hz(1, v))), (P::Dq2Thresh, "THRESHOLD", |v| format!("{:.0} dB", dyneq::thresh_db(v))), (P::Dq2Gain, "GAIN", |v| format!("{:+.1} dB", dyneq::gain_db(v)))],
        _ => [(P::Dq3Freq, "FREQ", |v| fmt_hz(dyneq::freq_hz(2, v))), (P::Dq3Thresh, "THRESHOLD", |v| format!("{:.0} dB", dyneq::thresh_db(v))), (P::Dq3Gain, "GAIN", |v| format!("{:+.1} dB", dyneq::gain_db(v)))],
    };
    k.to_vec()
}
fn dq_global_specs() -> Vec<(P, &'static str, Fmt)> {
    let k: [(P, &'static str, Fmt); 2] = [(P::DqAttack, "ATTACK", |v| format!("{:.1} ms", dyneq::attack_ms(v))), (P::DqRelease, "RELEASE", |v| format!("{:.0} ms", dyneq::release_ms(v)))];
    k.to_vec()
}

/// The curve of the three dynamic-EQ bands on a log axis (20 Hz - 20 kHz): faint = the GAIN knobs at full effect (`set`), bright = what is applied now (`now`).
#[allow(clippy::too_many_arguments)]
fn dyn_curve(ui: &mut egui::Ui, width: f32, height: f32, freqs: [f64; 3], set: [f64; 3], now: [f64; 3], col: Color32, labels: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter_at(rect);
    let area = if labels { rect.shrink2(vec2(34.0, 10.0)) } else { rect.shrink(2.0) };
    p.rect_filled(area, 6.0, Color32::from_rgb(15, 15, 18));
    let x_of = |f: f64| area.left() + area.width() * ((f / 20.0).ln() / (1000f64).ln()) as f32;
    let y_of = |db: f64| area.center().y - area.height() * 0.5 * (db / 18.0).clamp(-1.0, 1.0) as f32;
    p.line_segment([pos2(area.left(), y_of(0.0)), pos2(area.right(), y_of(0.0))], Stroke::new(1.0_f32, Color32::from_rgb(85, 85, 92)));
    if labels {
        for db in [-15.0, 0.0, 15.0] { p.text(pos2(area.left() - 6.0, y_of(db)), egui::Align2::RIGHT_CENTER, format!("{db:+.0}"), egui::FontId::proportional(9.0), DIM); }
        for (f, t) in [(100.0, "100"), (1000.0, "1k"), (10000.0, "10k")] { p.text(pos2(x_of(f), area.bottom() + 1.0), egui::Align2::CENTER_TOP, t, egui::FontId::proportional(9.0), DIM); }
    }
    for f in freqs { p.line_segment([pos2(x_of(f), area.top()), pos2(x_of(f), area.bottom())], Stroke::new(0.5_f32, Color32::from_rgb(45, 45, 52))); }
    let at: Vec<f64> = (0..=160).map(|i| 20.0 * 1000f64.powf(i as f64 / 160.0)).collect();
    for (g, c, w) in [(set, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 70), 1.5_f32), (now, col, 2.5_f32)] {
        let db = dyneq::curve_db(freqs, g, 48000.0, &at);
        p.add(egui::Shape::line(at.iter().zip(&db).map(|(f, d)| pos2(x_of(*f), y_of(*d))).collect::<Vec<_>>(), Stroke::new(w, c)));
    }
}

/// A band's detector level on a -80..0 dB scale, its threshold (marker) and the 6 dB knee, with the gain it is applying written beside it.
fn level_bar(ui: &mut egui::Ui, width: f32, level_db: f64, thresh_db: f64, applied: f64, set: f64, col: Color32) {
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
        let (rect, _) = ui.allocate_exact_size(vec2(width * 0.7, 14.0), Sense::hover());
        let p = ui.painter_at(rect);
        let x_of = |db: f64| rect.left() + rect.width() * ((db + 80.0) / 80.0).clamp(0.0, 1.0) as f32;
        p.rect_filled(rect, 4.0, Color32::from_rgb(30, 30, 35));
        p.rect_filled(egui::Rect::from_min_max(pos2(x_of(thresh_db), rect.top()), pos2(x_of(thresh_db + dyneq::KNEE_DB), rect.bottom())), 0.0, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 40));
        let acting = level_db > thresh_db;
        p.rect_filled(egui::Rect::from_min_max(rect.min, pos2(x_of(level_db), rect.bottom())), 4.0, if acting { col } else { Color32::from_rgb(90, 90, 100) });
        p.line_segment([pos2(x_of(thresh_db), rect.top() - 2.0), pos2(x_of(thresh_db), rect.bottom() + 2.0)], Stroke::new(2.0_f32, Color32::from_rgb(240, 238, 232)));
        let txt = if level_db < -79.0 { "band level: --".to_string() } else { format!("band level {level_db:.0} dB") };
        ui.label(egui::RichText::new(txt).size(10.0).color(DIM));
        ui.label(egui::RichText::new(if set.abs() < 0.05 { "GAIN 0".to_string() } else if applied.abs() >= 0.5 { format!("{} {:+.1} dB", if set < 0.0 { "cutting" } else { "boosting" }, applied) } else { "flat now".to_string() }).size(10.0).strong().color(if applied.abs() >= 0.5 { col } else { DIM }));
    });
}

fn mini_bar(ui: &mut egui::Ui, label: &str, frac: f32, readout: &str, col: Color32) {
    ui.label(egui::RichText::new(label).size(8.5).color(Color32::from_rgb(205, 205, 210)));
    let (bar, _) = ui.allocate_exact_size(vec2(56.0, 5.0), Sense::hover());
    ui.painter().rect_filled(bar, 2.5, Color32::from_rgb(38, 38, 43));
    ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, vec2(bar.width() * frac.clamp(0.0, 1.0), 5.0)), 2.5, col);
    ui.label(egui::RichText::new(readout).size(8.0).color(DIM));
}

fn fmt_time(secs: f64) -> String { format!("{}:{:04.1}", (secs / 60.0) as u32, secs % 60.0) }

fn tuning_color(cents: f32) -> Color32 {
    let c = cents.abs();
    if c <= 5.0 { GREEN } else if c <= 20.0 { Color32::from_rgb(255, 210, 63) } else { Color32::from_rgb(255, 99, 71) }
}

/// Horizontal -50..+50 cents gauge with an in-tune zone; `None` hides the needle.
fn cents_meter(ui: &mut egui::Ui, width: f32, cents: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 92.0), Sense::hover());
    let p = ui.painter_at(rect);
    let bar = egui::Rect::from_min_max(pos2(rect.left() + 12.0, rect.top() + 24.0), pos2(rect.right() - 12.0, rect.top() + 60.0));
    p.rect_filled(bar, 8.0, Color32::from_rgb(30, 30, 35));
    let x_of = |c: f32| bar.center().x + c.clamp(-50.0, 50.0) / 50.0 * bar.width() / 2.0;
    p.rect_filled(egui::Rect::from_min_max(pos2(x_of(-5.0), bar.top()), pos2(x_of(5.0), bar.bottom())), 0.0, Color32::from_rgba_unmultiplied(80, 220, 130, 55));
    for i in -5..=5 {
        let x = x_of(i as f32 * 10.0);
        let len = if i == 0 { 12.0 } else { 7.0 };
        p.line_segment([pos2(x, bar.bottom()), pos2(x, bar.bottom() + len)], Stroke::new(1.5_f32, DIM));
    }
    let f = egui::FontId::proportional(11.0);
    p.text(pos2(bar.left(), rect.top() + 8.0), egui::Align2::LEFT_CENTER, "FLAT", f.clone(), DIM);
    p.text(pos2(bar.right(), rect.top() + 8.0), egui::Align2::RIGHT_CENTER, "SHARP", f.clone(), DIM);
    for (c, t) in [(-50.0, "-50"), (0.0, "0"), (50.0, "+50")] {
        p.text(pos2(x_of(c), bar.bottom() + 22.0), egui::Align2::CENTER_CENTER, t, f.clone(), DIM);
    }
    if let Some(c) = cents {
        let x = x_of(c);
        p.rect_filled(egui::Rect::from_center_size(pos2(x, bar.center().y), vec2(5.0, bar.height() + 10.0)), 2.5, tuning_color(c));
        p.text(pos2(x, rect.top() + 8.0), egui::Align2::CENTER_CENTER, format!("{c:+.0}"), f, tuning_color(c));
    }
}

fn device_combo(ui: &mut egui::Ui, id: &str, label: &str, list: &[String], sel: &mut Option<usize>) {
    let text = sel.and_then(|i| list.get(i)).cloned().unwrap_or_else(|| "System default".into());
    ui.label(egui::RichText::new(label).size(12.0).color(DIM));
    egui::ComboBox::from_id_salt(id).width(220.0).selected_text(text).show_ui(ui, |ui| {
        if ui.selectable_label(sel.is_none(), "System default").clicked() { *sel = None; }
        for (i, n) in list.iter().enumerate().filter(|(_, n)| !is_monitor(n)) {
            if ui.selectable_label(*sel == Some(i), n).clicked() { *sel = Some(i); }
        }
    });
}

fn arc_points(center: Pos2, radius: f32, frac: f32) -> Vec<Pos2> {
    let steps = ((frac * 64.0).ceil() as usize).max(2);
    (0..=steps).map(|i| {
        let a = (135.0 + 270.0 * frac * i as f32 / steps as f32).to_radians();
        center + radius * vec2(a.cos(), a.sin())
    }).collect()
}

/// Rotary knob. `scale` shrinks the dial; `steps` = Some(n) snaps the *displayed* dial to n+1 positions
/// (the stored value stays continuous so slow drags still accumulate). Returns true if the value changed.
fn knob(ui: &mut egui::Ui, title: &str, v: &mut f64, default: f64, readout: &str, accent: Color32, s: f32, steps: Option<u32>) -> bool {
    let mut changed = false;
    ui.allocate_ui_with_layout(vec2(124.0 * s, 116.0 * s + 48.0), egui::Layout::top_down(egui::Align::Center), |ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(116.0 * s, 116.0 * s), Sense::click_and_drag());
        if resp.dragged() { *v = (*v - resp.drag_delta().y as f64 / 220.0).clamp(0.0, 1.0); changed = true; }
        if resp.double_clicked() { *v = default; changed = true; }
        if resp.hovered() {
            let sc = ui.input(|i| i.smooth_scroll_delta.y);
            if sc != 0.0 { *v = (*v + sc as f64 / 1500.0).clamp(0.0, 1.0); changed = true; }
        }
        let _ = resp.on_hover_cursor(CursorIcon::ResizeVertical);

        let shown = match steps { Some(n) => (*v * n as f64).round() / n as f64, None => *v };
        let p = ui.painter();
        let (c, frac) = (rect.center(), shown as f32);
        p.add(egui::Shape::line(arc_points(c, 52.0 * s, 1.0), Stroke::new(5.0_f32, TRACK)));
        if frac > 0.002 { p.add(egui::Shape::line(arc_points(c, 52.0 * s, frac), Stroke::new(5.0_f32, accent))); }
        p.circle_filled(c + vec2(0.0, 4.0 * s), 42.0 * s, Color32::from_black_alpha(110));
        p.circle_filled(c, 42.0 * s, Color32::from_rgb(30, 30, 34));
        p.circle_filled(c - vec2(7.0 * s, 8.0 * s), 28.0 * s, Color32::from_rgb(40, 40, 45));
        p.circle_stroke(c, 42.0 * s, Stroke::new(1.0_f32, Color32::from_rgb(70, 70, 78)));
        let a = (135.0 + 270.0 * frac).to_radians();
        let dir = vec2(a.cos(), a.sin());
        p.line_segment([c + dir * 14.0 * s, c + dir * 36.0 * s], Stroke::new(4.0_f32, Color32::from_rgb(240, 238, 232)));

        ui.label(egui::RichText::new(title).size(12.0).strong().color(Color32::from_rgb(207, 207, 212)));
        ui.label(egui::RichText::new(readout).size(11.0).color(DIM));
    });
    changed
}

fn meter(ui: &mut egui::Ui, label: &str, level: f32) {
    ui.horizontal(|ui| {
        ui.add_sized([34.0, 12.0], egui::Label::new(egui::RichText::new(label).size(11.0).color(DIM)));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        ui.painter().rect_filled(rect, 4.0, Color32::from_rgb(38, 38, 43));
        let mut fill = rect;
        fill.set_width(rect.width() * level);
        let col = if level > 0.92 { Color32::from_rgb(255, 77, 63) } else if level > 0.75 { Color32::from_rgb(255, 210, 63) } else { Color32::from_rgb(63, 217, 127) };
        ui.painter().rect_filled(fill, 4.0, col);
    });
}

/// The big stomp button. Returns true when clicked.
fn footswitch(ui: &mut egui::Ui, label: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(170.0, 108.0), Sense::click());
    let down = resp.is_pointer_button_down_on();
    let p = ui.painter();
    let face = egui::Rect::from_min_size(rect.min + vec2(0.0, if down { 8.0 } else { 0.0 }), vec2(170.0, 90.0));
    p.rect_filled(face.translate(vec2(0.0, if down { 2.0 } else { 10.0 })), 16.0, Color32::from_rgb(75, 75, 82));
    p.rect_filled(face, 16.0, Color32::from_rgb(190, 190, 198));
    p.rect_filled(egui::Rect::from_min_size(face.min + vec2(0.0, 0.0), vec2(170.0, 38.0)), egui::CornerRadius { nw: 16, ne: 16, sw: 0, se: 0 }, Color32::from_rgb(210, 210, 217));
    p.text(face.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(13.0), Color32::from_rgb(100, 100, 108));
    let _ = resp.clone().on_hover_cursor(CursorIcon::PointingHand);
    resp.clicked()
}

fn rig_specs(i: usize) -> Vec<(P, &'static str, Fmt)> {
    if i == 0 {
        let k: [(P, &'static str, Fmt); 2] = [
            (P::AmpInput, "INPUT", |v| format!("{:+.0} dB", rig::input_db(v))),
            (P::AmpLevel, "LEVEL", |v| format!("{:+.0} dB", rig::level_db(v))),
        ];
        k.to_vec()
    } else {
        let k: [(P, &'static str, Fmt); 1] = [(P::CabLevel, "LEVEL", |v| format!("{:+.0} dB", rig::level_db(v)))];
        k.to_vec()
    }
}

/// File name without its folder and its ".nam".
fn file_label(p: &std::path::Path) -> String { p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() }
fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max.saturating_sub(1)).collect::<String>()) }
}

impl PedalApp {
    fn rig_slot(&self, i: usize) -> Arc<rig::ModelSlot> { if i == 0 { self.params.amp.clone() } else { self.params.cab.clone() } }

    /// Every frame: the file dialog's answer, the models the audio thread has retired, and (while an AMP/CAB panel is open) the folder listing.
    fn poll_rig(&mut self, ctx: &egui::Context, now: f64) {
        for i in 0..2 { self.rig_slot(i).collect_garbage(); }
        let answer = self.rig_picked.lock().ok().and_then(|mut g| g.take());
        if let Some((i, r)) = answer {
            self.rig_browsing[i] = false;
            match r {
                Ok(Some(p)) => self.pick_rig(i, p),
                Ok(None) => {}
                Err(e) => self.rig_msg = format!("No file dialog available ({e}). Copy the .nam file into models/{}/ or start with --{} FILE.nam.", if i == 0 { "amps" } else { "cabs" }, if i == 0 { "amp" } else { "cab" }),
            }
        }
        if self.rig_browsing.iter().any(|b| *b) { ctx.request_repaint_after(Duration::from_millis(200)); }
        if (self.selected == SEL_AMP || self.selected == SEL_CAB) && now - self.rig_scan_at > 2.0 {
            self.rig_scan_at = now;
            for (i, sub) in ["amps", "cabs"].into_iter().enumerate() { self.rig_files[i] = rig::scan(sub, self.models_dir.as_deref()); }
        }
        if self.rig_slot(0).info().loading.is_some() || self.rig_slot(1).info().loading.is_some() { ctx.request_repaint_after(Duration::from_millis(100)); }
    }

    fn pick_rig(&mut self, i: usize, path: std::path::PathBuf) {
        self.rig_msg.clear();
        self.rig_recent[i].retain(|p| p != &path);
        self.rig_recent[i].insert(0, path.clone());
        self.rig_recent[i].truncate(8);
        self.rig_slot(i).load_async(path);
        self.mark_dirty();
    }

    /// Open the system file dialog (zenity) on another thread; the answer comes back through `rig_picked`.
    fn browse_rig(&mut self, i: usize) {
        if self.rig_browsing[i] { return; }
        self.rig_browsing[i] = true;
        let out = self.rig_picked.clone();
        let start = self.rig_slot(i).info().loaded.and_then(|l| l.path.parent().map(|d| d.to_path_buf()))
            .or_else(|| self.rig_recent[i].first().and_then(|p| p.parent().map(|d| d.to_path_buf())))
            .or_else(|| pedalz::nam::search_dirs(self.models_dir.as_deref()).into_iter().find(|d| d.is_dir()));
        let title = if i == 0 { "Choose an amp model (.nam)" } else { "Choose a cabinet: an impulse response (.wav) or a model (.nam)" };
        std::thread::spawn(move || {
            let mut cmd = std::process::Command::new("zenity");
            cmd.arg("--file-selection").arg(format!("--title={title}")).arg(if i == 0 { "--file-filter=Neural Amp Modeler files (*.nam) | *.nam" } else { "--file-filter=Cabinet models and impulse responses (*.nam, *.wav) | *.nam *.wav *.WAV" }).arg("--file-filter=All files | *");
            if let Some(d) = start { cmd.arg(format!("--filename={}/", d.display())); }
            let res = match cmd.output() {
                Ok(o) if o.status.success() => { let t = String::from_utf8_lossy(&o.stdout).trim().to_string(); Ok(if t.is_empty() { None } else { Some(std::path::PathBuf::from(t)) }) }
                Ok(_) => Ok(None),                       // cancelled
                Err(e) => Err(e.to_string()),
            };
            if let Ok(mut g) = out.lock() { *g = Some((i, res)); }
        });
    }

    /// The AMP (i = 0) or CAB (i = 1) panel: pick the model while playing, then INPUT / LEVEL / AUTO LEVEL and the stomp switch.
    fn rig_panel(&mut self, ui: &mut egui::Ui, w: f32, i: usize) {
        let (title, sub, accent, bypass) = if i == 0 { ("AMP", "NEURAL AMP MODEL  ·  AFTER THE PEDALS", AMP_COL, P::AmpBypass) } else { ("CAB", "CABINET IMPULSE RESPONSE (.wav) OR MODEL (.nam)  ·  AFTER THE AMP", CAB_COL, P::CabBypass) };
        let slot = self.rig_slot(i);
        let info = slot.info();
        let mut choice: Option<Option<std::path::PathBuf>> = None;
        let mut browse = false;
        let mut files = self.rig_files[i].clone();
        for p in &self.rig_recent[i] { if p.is_file() && !files.iter().any(|(_, q)| q == p) { files.push((format!("(recent) {}", file_label(p)), p.clone())); } }
        let current = info.loaded.as_ref().map(|l| l.path.clone());
        let browsing = self.rig_browsing[i];
        let msg = self.rig_msg.clone();
        Self::panel(ui, w, |ui| {
            Self::header(ui, title, sub, accent);
            ui.horizontal(|ui| {
                ui.add_space(((w - 50.0 - 480.0) / 2.0).max(0.0));
                ui.label(egui::RichText::new("MODEL").size(11.0).color(DIM));
                let shown = match (&info.loading, &info.loaded) {
                    (Some(p), _) => format!("loading {}...", file_label(p)),
                    (None, Some(l)) => file_label(&l.path),
                    _ => "(none)".to_string(),
                };
                egui::ComboBox::from_id_salt(("rig_model", i)).width(330.0).height(420.0).selected_text(shorten(&shown, 46)).show_ui(ui, |ui| {
                    if ui.selectable_label(current.is_none(), "(none): the guitar passes unchanged").clicked() { choice = Some(None); }
                    if files.is_empty() { ui.label(egui::RichText::new(format!("no files in models/{}/ - use Browse", if i == 0 { "amps" } else { "cabs" })).size(11.0).color(DIM)); }
                    for (label, path) in &files {
                        if ui.selectable_label(current.as_ref() == Some(path), shorten(label, 60)).on_hover_text(path.display().to_string()).clicked() { choice = Some(Some(path.clone())); }
                    }
                });
                if ui.add_enabled(!browsing, egui::Button::new(if browsing { "choosing..." } else { "Browse..." })).on_hover_text("Pick a .nam file anywhere on the disk").clicked() { browse = true; }
            });
            ui.add_space(6.0);
            ui.vertical_centered(|ui| {
                match (&info.loading, &info.loaded) {
                    (Some(_), _) => { ui.label(egui::RichText::new("Loading the file...").size(11.0).color(DIM)); }
                    (None, Some(l)) => {
                        let is_ir = l.kind.starts_with("Impulse");
                        ui.label(egui::RichText::new(format!("{}  ·  {}  ·  {}", l.kind,
                            match l.loudness { Some(v) => format!("loudness {v:.1} dB"), None if is_ir => "AUTO LEVEL matches its average gain over 100 Hz - 5 kHz".to_string(), None => "no loudness stored in the file".to_string() },
                            format!("{} multiply-adds per sample (about {:.0} % of one core)", l.macs, l.macs as f64 * 48000.0 / if is_ir { 6.0e9 } else { 2.4e9 } * 100.0))).size(11.0).color(DIM));
                        ui.label(egui::RichText::new(l.path.display().to_string()).size(10.0).color(Color32::from_rgb(95, 95, 103)));
                        if (l.sample_rate - 48000.0).abs() > 1.0 {
                            ui.label(egui::RichText::new(format!("This file was made for {:.1} kHz but the program runs at 48 kHz: it will play, but its tone will not be exactly the capture's.", l.sample_rate / 1000.0)).size(11.0).color(YELLOW));
                        }
                    }
                    _ => { ui.label(egui::RichText::new(if i == 0 { "No amp loaded: with the stage on, the guitar passes unchanged. Put .nam files in models/amps/ or use Browse." } else { "No cabinet loaded: with the stage on, the guitar passes unchanged. Put impulse responses (.wav, an IR pack can stay in its folder) or .nam files in models/cabs/, or use Browse." }).size(11.0).color(DIM)); }
                }
                if let Some(e) = &info.error { ui.label(egui::RichText::new(format!("Could not load that file: {e}")).size(11.0).color(RED)); }
                if !msg.is_empty() { ui.label(egui::RichText::new(msg.clone()).size(11.0).color(RED)); }
            });
            ui.add_space(12.0);
            let knobs = rig_specs(i);
            self.knob_grid(ui, if i == 0 { "knobs_amp" } else { "knobs_cab" }, &knobs, w, accent);
            ui.add_space(6.0);
            let norm = (self.params.get(P::RigNorm) >= 0.5) as usize;
            if let Some(m) = segmented(ui, w, "AUTO LEVEL (both amp and cab)", &["OFF", "ON"], norm, accent) { self.params.set(P::RigNorm, m as f64); self.mark_dirty(); }
            ui.add_space(6.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new(if i == 0 {
                "INPUT is the gain into the model: a capture distorts more the harder it is hit, so it works like the amp's gain knob. LEVEL is the volume after it.   AUTO LEVEL brings every model to the same loudness (from the number stored in its file) so changing files does not change the volume."
            } else {
                "The cabinet comes after the amp (the AMP stage can be off: then the cabinet gets the pedals' sound).   An impulse response is run as it is (mono: the first channel of the file; resampled to 48 kHz if needed; at most 85 ms).   LEVEL is its volume.   AUTO LEVEL is shared with the amp: for an impulse response it matches the average gain over 100 Hz - 5 kHz."
            }).size(10.0).color(DIM)));
            ui.add_space(14.0);
            self.stomp(ui, bypass);
        });
        match choice {
            Some(None) => { slot.unload(); self.rig_msg.clear(); self.mark_dirty(); }
            Some(Some(p)) => self.pick_rig(i, p),
            None => {}
        }
        if browse { self.browse_rig(i); }
    }
}
