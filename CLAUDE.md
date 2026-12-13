# pedalz (Linux app)

Rust + egui + miniaudio pedalboard for an iRig HD 2: tuner, 14 reorderable pedals (GE-7, Dynamic EQ, AC-3, OD-3, TS10, JB-2, MT-2, MD-2, ML-2, NS-2, CH-1, BF-2, PH-3, RV-6), then a fixed AMP and CAB (neural models the user loads at run time, `src/rig.rs`) and an RC-5 looper that is always last.
Three documents, keep them in step with any change: `README.md` is the **user guide for musicians** (plain language, no technical information, no measurements, no command lines except pointing to `BUILD.md`; describe what a pedal does and how to use it); `BUILD.md` explains step by step how to build and install (for non-experts); `TECHNICAL.md` is the project's record of how every pedal works, what was measured and what was not (all the fits, tables, tests and limits go there, and the verification bullets).
The project was called mt2pedal until it grew past the MT-2; the crate, binary, config folder (`~/.config/pedalz/`) and `PEDALZ_MODELS` use the new name. `settings::migrate_legacy` copies the old config folder once; the old name survives only there and in the model search path.
The code lives in this folder (`linux/`); `/tmp/pedal/linux` is an old copy, do not edit it.

## Build and test: only in the container
Nothing is installed on the host (no rustc/cargo). Do not try to install a toolchain.
```
export XDG_CACHE_HOME=<scratchpad>/cache      # keep the build cache out of ~/.cache
./build-in-container.sh [test|build|all]      # podman, docker.io/library/rust:latest -> dist/pedalz
TEST_ARGS="--test ts10" ./build-in-container.sh test   # one test file; a bare filter after it runs one test
```
The script already appends `-- --nocapture`: never put another `--` in `TEST_ARGS`. Always finish a change with `all` and report the number of tests.

## Neural model files (`models/*.nam`): never distribute
The TONE3000 captures (AC-3, TS10, OD-3) are licensed for use in software and for publishing what you record, **not** for redistribution.
Never copy them into a repository, a package, `dist/`, an artifact or any upload. Tests that need them must skip themselves when they are absent.
Loader: `src/nam.rs` (fast const-generic engine for the pedal captures: one layer array of 3 or 8 channels) with `src/namgen.rs` as the general engine (standard multi-array WaveNet, gated/blended, LSTM) for amp and cab files; anything else (FiLM, grouped, ConvNet...) is refused with a message. `Bank` = the files of one pedal, `Switcher` = glitch-free switching between its models
(warm-up on the live signal, then a 10 ms crossfade), `global_*_bank()` find the files (`--models`, `$PEDALZ_MODELS`, `models/` next to or above the exe, `~/.config/pedalz/models`).
Models are for 48 kHz only. Without files every pedal falls back (AC-3: EQ voicing; OD-3, MT-2, JB-2 and TS10: their built-in engine).
Built-in engines fitted to the captures (same recipe for all: a `Tuning` struct with `legacy()` = the original hand-made numbers, kept and tested, and `fitted()` = the default, found by a separable CMA-ES in `examples/<pedal>fit.rs`: `mt2fit`, `ts10fit`, `od3fit`, `ac3fit`, `jb2fit`; run them in the container like `mt2fit`, with `MT2FIT_DIR` holding `in.wav`/`test.wav` and `baseline | fit --out F [--init F] [--gens N] | spec I | dump I DIR`; fitted numbers are copied into the source, the captures are only read). Entry points: `dsp::Tuning`, `ts10::Tuning`, `overdrive::Tuning` + `Overdrive::with_tuning`, `ac3::Tuning` (4 `Voice`s) + `Ac3::with_tuning`, `jb2::Tuning` + `Jb2::with_tuning`; `tests/<pedal>model.rs` compare fitted vs legacy vs the captures and skip without the files. Several fitted ranges are NOT constrained by the captures (TONE ends, DRIVE minimum): `jb2` BD TONE range was widened by hand, BD min gain capped at 8 dB in the fit; AC-3's air shelf is capped at +18 dB (hiss). Changing a fitted number changes preset loudness: `tests/presets.rs` hears the built-in engines, so rebalance preset LEVELs (and say it affects the capture engines too).
AC-3 has an ENGINE switch too (`P::Ac3Neural`, default on, not a preset param): `Ac3.eng_neural` is the engine being processed and changes only while the output is dipped; BODY/TOP are neutral at noon for the capture and scale the voicing's peaks (0..2x) for the EQ voicing. Do not reset the compressor state on a mode change (it made a click).
MT-2 built-in engine: `dsp::Tuning` holds every number; `Tuning::legacy()` is the original JS port (`tests/parity.rs` uses it, keep it bit-identical), `Tuning::fitted()` (the default) was fitted to the captures by `examples/mt2fit.rs` (a dev tool: build/run it in the container like `build-in-container.sh` does, with the model folder mounted and `MT2FIT_DIR` pointing at in.wav/test.wav). Do not run two such containers at once with `:Z` mounts (the second one relabels the first one's files).
MT-2 (`src/mt2neural.rs`, engine in `dsp.rs` `MetalZone`): the captures are found **by file name** ("Metal Zone" + "MT-2", any number of them), the name is parsed into a voicing (`L.. H.. M.. MF..`) and a DIST number; VOICING (`P::MtVoicing`) picks a group, DIST the nearest capture, `P::MtNeural` is the engine switch (default on, not a preset param). `rig.rs::scan` must keep leaving these names out of the AMP/CAB lists.
TS10 (`src/ts10.rs`): two engines. REAL TS10 = the three captures (SETTING picks one; INPUT/TONE/LEVEL around it), BUILT-IN = `Circuit` (schematic: op-amp stage with the 51k + DRIVE feedback, 51 pF and two diodes solved per sample with Newton at 2x oversampling, then fitted post filters, a TONE tilt and LEVEL), `Tuning::initial()` = textbook values, `Tuning::fitted()` (default) fitted by `examples/ts10fit.rs` (same run recipe as mt2fit: `MT2FIT_DIR` with in.wav/test.wav, `cargo run --release --example ts10fit`). `P::TsNeural` is the engine switch (default on, not a preset param); DRIVE/TONE/LEVEL reuse `TsInput/TsTone/TsLevel`, so presets keep their meaning; SETTING does nothing in the circuit. TONE of the circuit is NOT fitted (all captures are at tone noon).
JB-2 (`src/jb2neural.rs`, engine in `jb2.rs`): same idea, names `JB-2 - <kind> - Boss L.. T.. D.. JHS L.. T.. D...nam` (clock positions; "Boss" = BD side, "JHS" = AC side); the kind is the MODE, the knobs that differ within a mode's captures pick the nearest capture, `P::JbNeural` is the engine switch (default on, not a preset param). Clock -> dial fraction assumes a 7-to-5 o'clock sweep (unverified).

## GE-7 (`src/ge7.rs`)
Seven peaking filters (100 Hz .. 6.4 kHz, Q 1.4, +-15 dB) in series plus LEVEL (+-15 dB), re-tuned every 32 samples (`SLICE`) with LEVEL ramped inside each slice: re-tuning once per block makes ticks. `curve_db` draws the curve on the screen and must stay the same filters as the audio (`tests/ge7.rs` checks it).
It is the first pedal of `DEFAULT_CHAIN` and `expand12` puts it first in every older saved order. Its sliders are in `PRESET_PARAMS`, so starting on a preset resets them (like every pedal's knobs). Do not advise cutting the 100 Hz slider against thumps: it sits on the low E and A.

## Dynamic EQ (`src/dyneq.rs`)
Three peaking bands (Q 1.4); each has a detector (two band-passes in series: a single one let a loud low note trigger the high band, a test covers it) -> instant-attack peak follower -> level in dB -> amount = clamp((level - THRESHOLD)/6 dB, 0, 1) -> smoothed by ATTACK/RELEASE -> gain = GAIN x amount. THRESHOLD must stay "peak level of the band": do not put ATTACK/RELEASE on the follower (a slow follower reads a rectified sine far below its peak, which made the threshold depend on ATTACK).
The audio thread publishes per-band gain and level for the panel with `Params::raise` (`dq_gain`, `dq_level` = dB + `LEVEL_OFFSET`), the UI takes them with `Params::take`. Second in `DEFAULT_CHAIN`; `expand13` puts it after the GE-7 in older orders. `--demo-dyneq` fakes the live values for screenshots. 14 of the 16 ids a chain can hold (4 bits each) are used.

## AMP and CAB (`src/rig.rs`, `src/ir.rs`)
The AMP plays `.nam` models; the CAB plays `.wav` impulse responses (`ir.rs`: FIR, 4096 taps max, resampled to 48 kHz, first channel) or `.nam`. `Voice` = NAM or IR. Treat IR packs like the neural models (do not redistribute; `models/amps/` and `models/cabs/` are ignored by git).
Models are loaded at run time on a worker thread (`ModelSlot::load_async`/`load_blocking`) and reach the audio thread through a `try_lock` mailbox: nothing is allocated or freed on the audio thread (retired models go back through the mailbox and the UI frees them in `collect_garbage`).
`Stage` does warm-up on the live signal, a 10 ms crossfade, and sleeps (does not run the model) while its switch is off. The slots live in `Params` (`params.amp`, `params.cab`); the chosen files are saved as `ampFile`/`cabFile`/`ampRecent`/`cabRecent`.
The AMP/CAB switches and models are **not** in presets on purpose. No real amp/cab files have been available: tests use synthetic networks (`tests/namgen.rs` checks the engine against a naive reference, `tests/rig.rs` the stage).

## Active flow strip (`main.rs` `flow_strip`)
One line above the IN/OUT meters: GUITAR > the pedals that are on (chain order; `fx_active` = card logic, NS-2 MUTE counts as on) > AMP > CAB > LOOP when active > OUT; chips open the pedal. A new pedal needs a short name in `SHORT` there (next to `FX_TITLES`/`FX_COLORS`).

## Web site (`docs/`, GitHub Pages)
Static site, English (`docs/index.html`) and French (`docs/fr/index.html`), shared `docs/style.css`, images in `docs/img/` (screenshots of the app taken with `--no-models` and a scratch `XDG_CONFIG_HOME`, so no local path or model status shows; cropped and quantised with PIL). Served from branch `main`, folder `/docs` (Settings > Pages); `.nojekyll` is there. The download button points to `https://github.com/m-i-k-e-e/pedalz/releases/latest/download/pedalz-linux-x86_64`: the user attaches `dist/pedalz-linux-x86_64` (a copy of `dist/pedalz`, needs glibc 2.39+) to a GitHub release; keep the file name. Keep the site in step with README.md (same pedals, same claims, both languages). Never put model files, the Boss PDFs or local paths on it.

## Adding a pedal: places that must change together
`params.rs` (enum `P` appended at the end, `COUNT`, `ALL`, `key`, `default_value`, `is_switch` for its bypass, `FX_*` id, `FX_COUNT`, `FX_NAMES`, `DEFAULT_CHAIN`,
an `expandN` for the previous chain length, `parse_chain`, `legacy_chain`; chain ids are stored 4 bits each, so at most 16 pedals), `pedalboard.rs` (field, `snap_parameters`, dispatch),
`presets.rs` (`PRESET_PARAMS`, `BYPASS`, the old-file knob/flag counts in `parse`, a `put`-style helper, factory presets),
`main.rs` (colour, panel, `knob_specs`, `FX_COLORS/TITLES/BYPASS`, `sel_from_name`/`sel_name`, the `match self.selected`, card subtitle, help text), `lib.rs`,
`tests/chain.rs` and `tests/presets.rs` (hard-coded counts and orders), a new `tests/<pedal>.rs`, the README (what it does, for players) and TECHNICAL.md (how it works, what was measured). Old saved orders and preset files must keep loading.
New pedals start OFF. Anything that is not a sound (input trim, tuner, engine switches) stays out of `PRESET_PARAMS`.

## Checking things by ear is impossible here: measure instead
- Offline rendering: `dist/pedalz --process IN.wav OUT.wav --set KEY=VALUE ... [--preset NAME] [--tail S]` (starts from an all-off board; keys are `P::key()`, e.g. `odBypass=0`, `odNeural=0`).
- Screenshots: `env -u WAYLAND_DISPLAY XDG_CONFIG_HOME=<scratch dir> dist/pedalz --select NAME --screenshot FILE.ppm --size 1800x1020` (the Wayland session may be locked, so XWayland).
- Always use a scratch `XDG_CONFIG_HOME` for runs and screenshots: the real `~/.config/pedalz/` holds the user's settings and presets.
- `--probe SECONDS` runs the audio path headless and muted. Do not kill the user's own running instance; stop only processes you started.
- Say plainly what was measured and what was not (nothing has been listened to; no real-pedal comparison unless a capture was used).

## Conventions
- The user writes English and French: answer in the language of the last message.
- The folder is a git repository (remote `origin` = github.com/m-i-k-e-e/pedalz, branch `main`) but the user does the committing and pushing: do not commit or push unless asked. `.gitignore` keeps the model files out; never add them.
- Real-time audio code must not allocate or lock: `process_in_place` and `Switcher::tick` are the model.
- Python that reads untrusted files: `python3 -I` (but numpy scripts cannot use `-I`).
