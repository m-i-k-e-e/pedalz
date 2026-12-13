# Pedalz: technical notes, measurements and limits

*This is the developer's record of how every pedal works, what was measured and what was not. The guide for players is `README.md`; how to build the program is in `BUILD.md`.*

*Pedalz was called mt2pedal while it only held the MT-2 distortion. The program, the crate and the settings folder are now `pedalz`; see "Former name" below.*

A small pedalboard for the iRig HD 2 (or any audio interface): a TU-3 style tuner; fourteen reorderable effects (a GE-7 style graphic equalizer, a dynamic EQ, an AC-3 style acoustic simulator, an OD-3 style overdrive, a TS10 style tube screamer (captures of a real one, or a circuit model of its own), JB-2 style angry driver, MT-2 style distortion, MD-2 style mega distortion, ML-2 style metal core, NS-2 style noise suppressor, CH-1 style chorus, BF-2 style flanger, PH-3 style phaser and RV-6 style reverb); and an RC-5 style loop station (with a drum-machine rhythm section) at the end. Rust + egui GUI, miniaudio for
audio. It talks to PipeWire through its PulseAudio interface (falls back to ALSA, then JACK), so it coexists with
the rest of your desktop audio. The distortion is the same DSP as the web and iPad versions (`../mt2-worklet.js`);
everything else is new and currently exists only in this Linux app.

## Build

You don't need Rust installed:

```bash
./build-in-container.sh        # runs the tests, builds dist/pedalz (podman or docker)
./install.sh                   # ~/.local/bin/pedalz + app-menu entry + icon
```

or, with a Rust toolchain: `cargo build --release && ./install.sh`.
No `-dev` packages are needed: the audio libraries and the Wayland/X11/GL libraries are loaded at runtime.

## Use

1. Guitar into the iRig HD 2, **headphones into the iRig's output**, iRig into USB.
2. `pedalz` → the iRig is picked automatically (input *and* output) → **Power on**.
3. Turn the HD 2's gain knob down if the IN meter reaches red. Settings are remembered in `~/.config/pedalz/`.

**Former name (mt2pedal).** The first time Pedalz starts and `~/.config/pedalz/` does not exist, it **copies** `settings.conf` and `presets.conf` from `~/.config/mt2pedal/` if that folder exists (nothing is moved or deleted, so
the old folder can be removed by hand afterwards). Model files are not copied: Pedalz also looks in `~/.config/mt2pedal/models`, and the old `MT2PEDAL_MODELS` variable still works. The old launcher entry and
`~/.local/bin/mt2pedal`, if you installed them, are not removed by `install.sh`: delete them yourself (`rm ~/.local/bin/mt2pedal ~/.local/share/applications/mt2pedal.desktop ~/.local/share/icons/hicolor/512x512/apps/mt2pedal.png`).

Signal chain: **guitar → AC-3 → overdrive → JB-2 → MT-2 distortion → MD-2 → ML-2 → NS-2 → chorus → flanger → phaser → reverb → AMP → CAB → RC-5 looper → output** by default, with
the tuner listening to the clean guitar *before* the effects.

**Layout.** The window has two parts:
- **Left column = the signal flow.** Every device is listed top to bottom in the order the sound goes through it
  (GUITAR at the top, OUT at the bottom): the tuner, the fourteen pedals, then the AMP, the CAB and the RC-5. Each is a small **preview card**: an LED
  and ON/OFF badge, and miniature knobs with their current values (the distortion also shows input trim; the JB-2 shows its mode and the NS-2 whether it is reducing; the RC-5 shows
  its state, time, layers, the REC/STOP/UNDO/REDO/CLEAR/TRIM buttons, the loop level and the rhythm's tempo, volume and pattern).
  The cards are **read-only**: you cannot change a knob or switch a pedal from there. They update live as you play.
- **Right side = the pedal you picked.** Click a card on the left and that pedal appears on the right exactly as before, with
  full-size knobs and its footswitch (the RC-5 shows its loop station and rhythm panels, the tuner its meter). The open pedal is
  outlined on the left, and the choice is remembered. The presets bar and the IN / OUT meters stay at the top of the right side.

**Reordering = moving the cards.** Press the up / down arrow on a pedal's card to move it towards the guitar / the output
(*Reset order* restores the default). The tuner, the AMP, the CAB and the RC-5 are fixed: the AMP and the CAB close the chain (see below), and the RC-5 records what you hear, so it is always last. The
order is saved (an order saved by the older three-pedal version is upgraded automatically). Switching is click-free: the output dips
for ~5 ms, the order changes while silent, and it fades back. (Distortion after a phaser sounds very different from before it; try
both.) For testing, `--order reverb,phaser,dist,md2,ml2,jb2,ns2,ac3,...` sets the order for one run (all fourteen names; the older thirteen-, twelve-, eleven-, ten-, eight-, six- and three-name forms still work: the GE-7 goes first, nearest the guitar, and the dynamic EQ right after it; the AC-3 goes first, the JB-2 goes after the overdrive, the NS-2 after the ML-2, the MD-2 and ML-2 after the distortion). An order saved by the previous version loads the same way, and
`--select NAME` opens a given pedal. At startup the board is put in the **last preset you applied** (the name is remembered between sessions: knobs, which pedals are on, and the order), or in the **Clean** preset
(everything off) if there was none, if you have since deleted it, or on a first run; `--preset NAME` overrides this and `--order` overrides the order. Knobs you moved after applying a preset
(the bar says "(modified)") are not restored: the preset comes back as it was, so save your own version if you want to keep it. Input trim, the tuner, the OD-3, MT-2 and JB-2 engine switches (and the MT-2 voicing) and the looper's REC action
are not part of a preset and keep their saved values. Click ON / OFF on the right to engage pedals. The window is at least 1060 px wide.

**Active flow strip.** Under the Power bar, above the IN and OUT meters, one line shows the path the sound takes right now: GUITAR, then only the pedals that are switched on, in their chain order, then the AMP, the CAB and the RC-5 loop station when they play, then OUT. Each pedal is a small chip in its own colour (the JB-2's is blue, red or purple like its light); click a chip to open that pedal. With nothing on, it says so. It follows the switches, the order arrows and the presets as they change; the tuner is not in it (it only listens).

**Shortcuts F1 to F4** (the *SHORTCUTS* row under the two combo boxes; the keys work anywhere in the window, the buttons do the same): **F1 always loads the Clean preset** (everything off), and F2, F3 and F4 load the preset you assign
to them with the small *set* box next to each (any built-in or saved preset, or *(none)*). The slot of the preset that is applied lights up. The assignments are remembered between sessions (`fkey2` to `fkey4` in `settings.conf`)
and are not part of a preset. A slot whose preset was deleted shows "(missing)" and its key only says so. A new install has F2 to F4 free.

**MD-2 Mega Distortion** (MD-2 style): a dual-stage distortion with a gain boost and a heavy low end, for modern metal and
hard rock. Boss describes it as "a special dual-stage distortion circuit with an added gain boost plus new Bottom and Tone controls"
that gives "massive low end"; the exact circuit is not published, so this is my own voicing of that description, not a model of the
components. Signal: boost into stage 1 (full-band gain, so the lows are kept, soft asymmetric clip), then stage 2 (hard clip), then BOTTOM
and TONE, then level. 2x oversampled. Boss's page lists a combined "TONE/BOTTOM" control without saying how it works, so I made them
two separate knobs.

| Knob | Range | What it does |
|---|---|---|
| LEVEL | 0 - 10 | output volume |
| TONE | -9 .. +9 dB | tilt: high shelf at 1.2 kHz up, low shelf at 400 Hz down (centre = flat) |
| BOTTOM | -6 .. +12 dB | low shelf at 100 Hz: the weight for 6- or 7-string guitars |
| DIST | 6 - 46 dB | gain of stage 1 |
| GAIN BOOST | 0 - 18 dB | extra gain before stage 1: more distortion and sustain |

**ML-2 Metal Core** (ML-2 style): Boss's heaviest distortion, "ultra-heavy distortion with sharp-edged attack". Boss lists four
controls (LEVEL, LOW, HIGH, DIST) and describes LOW as "heavy, low frequency sound a la 7-string guitar or dropped tuning" and HIGH as
"screaming, metallic tone". Again the circuit is not published: this is my voicing. A 95 Hz high-pass for a tight attack, two stages
of hard symmetric clipping (28 - 60 dB of gain in total), a gentle -3 dB scoop at 650 Hz (my choice, not from Boss), then LOW and HIGH. 2x
oversampled. It has no noise gate of its own (neither has the real one): at this gain a noisy guitar hisses, so put the NS-2 pedal
after it.

| Knob | Range | What it does |
|---|---|---|
| LEVEL | 0 - 10 | output volume |
| LOW | -12 .. +12 dB | low shelf at 110 Hz |
| HIGH | -12 .. +12 dB | high shelf at 3.2 kHz |
| DIST | 28 - 60 dB | total gain of the two stages |

**JB-2 Angry Driver** (JB-2 style): two overdrives in one box. Boss's page says it combines its own BD-2 Blues Driver with JHS
Pedals' Angry Charlie in "an all-new combined circuit", with a mode selector for each overdrive alone, two series connections ("one
overdrive works as a booster for the other") and a parallel connection, and dual-concentric DRIVE, TONE and LEVEL knobs giving "independent
drive, tone, and level control for each overdrive type". The one-page owner's manual (`JB-2_M_eng02_W.pdf`, English, 2017) adds the names of the six selector positions: **JHS**, **BOSS**, **JHS/BOSS**
(both effects ready, the pedal switch turns the effect on and off and a footswitch on the REMOTE jack picks which of the two is heard), **J>B** (JHS then BOSS in series), **B>J** (BOSS then JHS) and **PARALLEL**; the colour of the CHECK
indicator (red = JHS, blue = BOSS, purple = both, which is also how the series and parallel modes show); and the electrical figures (nominal input and output level -20 dBu, input impedance 1 megohm, output impedance 1 kilohm, 55 mA).
It does not give the circuit, any frequency, gain or tone figure, or which half of each concentric knob belongs to which side, so the sound is my own design, tuned on the captures: **two independent sets of three knobs**
instead of concentric ones (BD = Blues Driver side, BOSS in the manual; AC = Angry Charlie side, JHS in the manual) and **five modes** instead of six (the manual's JHS/BOSS position is my two single modes, which a mouse switches directly). My BD > AC is
the manual's B>J and AC > BD its J>B (the capture files' "Boss-JHS" = Boss first). The knobs of a side that is not in the current mode are drawn in grey and do nothing. Like the real pedal's CHECK indicator, the JB-2's light (on its card and above the footswitch) is **blue** with the Blues Driver side alone, **red** with the Angry Charlie side alone and **purple** when both sides play (the three series and parallel modes). The manual's words for the sides ("JHS: high-gain distortion, rich low-frequency range and thick mids";
"BOSS: broad range of expression, responds to guitar volume and picking dynamics, crunch to hard rock") are marketing descriptions, not measurements: the fit of the AC side came out with a tight low end (high-passes at 140 and 570 Hz), which does not match "rich low-frequency range"; I trust the captures over the sentence, but I have not checked the low end of the AC captures any further.

| Mode | Signal |
|---|---|
| BLUES DRIVER | the BD side alone |
| ANGRY CHARLIE | the AC side alone |
| BD > AC | in series, BD first: its LEVEL is the booster that drives the AC side |
| AC > BD | in series, AC first |
| PARALLEL | both sides hear the guitar, outputs added |

*BD voicing* ("lower-gain side, carrying everything from boost to overdrive"): 50 Hz high-pass, one gain stage of 2 - 34 dB with an
op-amp style bandwidth limit, a soft asymmetric clip so it stays dynamic (a soft pick is clean, a hard one overdrives; it cleans up
with the guitar's volume knob), TONE as a low-pass from 1.5 to 9 kHz, LEVEL. *AC voicing* ("medium-high overdrive all the way to
distortion"): a 110 Hz high-pass for a tight low end, two stages (14 - 46 dB in total; the first treble-weighted with a soft clip, the
second a hard clip), TONE as a steeper low-pass from 2 to 10 kHz, LEVEL. Everything runs in one 2x oversampler, so every mode costs the
same 0.66 ms.

Changing MODE while you play dips the sound for 5 ms and comes back (no click).

**JB-2, REAL JB-2 engine.** Like the OD-3 and the MT-2, the panel has an **ENGINE** switch, BUILT-IN / REAL JB-2 (the default). REAL JB-2 plays 12 neural captures of a real Boss JB-2 Angry Driver (files named
`JB-2 - Boss-JHS 1 - Boss L1, T1, D7. JHS L12, T12, D12.nam` and so on; same places and same licence as the other captures: use them, do not redistribute them, they are not included; `models/`, `~/.config/pedalz/models`, `--models DIR`,
`PEDALZ_MODELS`, `install.sh` copies them). The program finds them **by their names** (`.nam` files starting with "JB-2 - ") and reads the kind and the knob positions from the name: "Boss" is the Blues Driver side, "JHS" the Angry Charlie side,
L = LEVEL, T = TONE, D = DRIVE as clock positions (12 and 1200 are 12 o'clock, 130 is 1:30). The kind is the MODE: "Boss" = BLUES DRIVER, "JHS" = ANGRY CHARLIE, "Boss-JHS" = BD > AC, "JHS-Boss" = AC > BD, "Parallel" = PARALLEL.
What is in the 12 files and what the panel offers in each mode (only the knobs that differ between the captures of a mode are shown, since the others are the same in every one of them):

| MODE | captures | knobs that pick one | LEVEL |
|---|---|---|---|
| BLUES DRIVER | 3: DRIVE at 12, 1:30, 3 o'clock (TONE and LEVEL at 12) | BD DRIVE | BD LEVEL |
| ANGRY CHARLIE | 4: DRIVE 12 or 1:30 x TONE 12 or 3 (LEVEL at 12) | AC DRIVE, AC TONE | AC LEVEL |
| BD > AC | 2: Boss at L1 D7 with TONE 1 or 3 o'clock, JHS all at 12 | BD TONE | AC LEVEL |
| AC > BD | 1 (Boss L1 T12 D7, JHS all at 12) | none | BD LEVEL |
| PARALLEL | 2 (Boss L1:30 T12 D1:30 + JHS D1; Boss L12 T1:30 D1:30 + JHS T2 D1:30) | BD TONE, AC DRIVE, AC TONE | AC LEVEL |

The knobs that pick a capture choose the nearest one (distance in dial fractions, over the knobs that differ; the first of two equally near), so the sound follows them in steps. The readouts are plain 0 to 10 dial numbers, and the panel shows the file that plays.
LEVEL is an output gain, 5 = as captured (it follows the knob of the side heard last; there is no way to balance two sides of a parallel capture). **An assumption:** to turn clock positions into dial fractions I take the knobs to sweep from 7 o'clock (0) to 5 o'clock (10), so 12 o'clock is 5 and 3 o'clock is 8; I have not checked that against the real pedal.
A common make-up of -6 dB brings the five modes of the captures, on average, to the level of the five built-in modes on a synthetic plucked chord (peaks 0.3): captures -13.1 / -8.8 / -7.7 / -11.9 / -11.0 dB rms against built-in -17.4 / -18.2 / -14.7 / -12.0 / -19.0 dB rms before the make-up; the individual captures
differ by up to 7 dB, as the real pedal's settings do, and I kept that. Changing the capture, the mode or the engine starts the new capture in the background and crossfades to it (about 140 ms, as for the other captured pedals). A mode whose file is missing is played by the built-in circuits.
Without the files, with `--no-models` or at a sample rate other than 48 kHz the built-in JB-2 plays, bit for bit as before. The switch is remembered between sessions and is not part of a preset (the four JB-2 factory presets were made for the built-in circuits and will pick captures by their knobs).
Cost: one capture about 6 times real time on a shared machine, i.e. 15 to 20 % of a core, next to the built-in circuits which keep running. **Not verified:** how any capture sounds (nobody has listened to them here), that the clock positions mean what I assume, and anything with files other than these 12.

**Fitting the built-in JB-2 to the captures** (`examples/jb2fit.rs`, a developer tool, not shipped; same method as the other pedals: `in.mp3` through each REAL JB-2 capture, with its own make-up of -6 dB, and through the built-in circuits at the knob positions in the file name; 26 numbers searched: an input gain, the DRIVE ranges of
both sides, the high-passes, the op-amp bandwidth limits, the middle of each TONE range, the clip asymmetry, the LEVEL scales and a peaking filter per side). Fitted on **six of the twelve captures (every other one)**, on two excitations (`in.mp3` 0 to 6 s and 8.5 to 13 s at -12 dB; about 140 generations of a CMA-ES in two runs plus 70 more with a constraint, see below); the
other six and other audio are held out. Mean band-level error over the twelve captures:

| audio | original numbers | fitted |
|---|---|---|
| `in.mp3` 0 to 6 s (fitted) | 5.7 dB | 2.4 dB |
| `in.mp3` 8.5 to 13 s at -12 dB (fitted) | 9.9 dB | 3.0 dB |
| `in.mp3` 0 to 6 s at -24 dB (not fitted) | 9.1 dB | 3.5 dB |
| `test.mp3` 0 to 10 s (not fitted) | 4.6 dB | 3.0 dB |
| `test.mp3` 0 to 6 s at -12 dB (not fitted) | 7.1 dB | 2.9 dB |
| `in.mp3` 13 to 16.5 s (not fitted) | 8.1 dB | 4.3 dB |

The mean overall level difference went from 3.0 - 5.8 dB to 1.0 - 1.4 dB. **What this does not tell you:**
- the worst captures are the two **BD > AC** ones with the Blues Driver side at LEVEL 1 o'clock ("Boss-JHS 1 and 2": 6 - 8.3 dB on audio that was not fitted), and the **AC > BD** capture "JHS-Boss" is 3.5 - 5 dB **too quiet**; the PARALLEL ones are up to 4.8 dB too loud. The series and parallel modes combine the two sides with an assumption of mine, which the fit only partly absorbed;
- the fit first drove the Blues Driver side's minimum DRIVE to 18 dB of gain (so that side distorted heavily at DRIVE 0, 26 % THD on a -16 dBFS 220 Hz sine, against a "gentle boost" in the original): the captures barely constrain that corner (the BD-only ones are at DRIVE 12, 1:30 and 3 o'clock). I limited its minimum to 8 dB and fitted again for 70 generations, which cost 0.3 dB of the fit objective (3.14 to 3.47);
- the clock to knob mapping (7 to 5 o'clock sweep) is my assumption; the TONE ends of both sides are not fitted (only their middle: the AC range became 1.6 - 7.8 kHz with the original ratio; the BD range, with the same ratio, came out at 4.1 - 24 kHz, which made TONE move the upper harmonics of a low note by only 1.9 dB, so I widened it **by hand** to 2 - 50 kHz around the fitted middle of 10 kHz: the part above about 15 kHz is simply open); the numbers are empirical, not the circuit; both sides' distortion at mid DRIVE is now much alike (BD 34 %, AC 38 % THD at DRIVE 3 on a 220 Hz sine, where the original had BD 3 % and AC 10 %): the "AC is the angrier side" holds only at the top of the knob, and
nothing was listened to. `tests/jb2model.rs` repeats the comparison on a synthetic six-string signal and `tests/jb2_ns2.rs` keeps the original numbers' behaviour tested through `jb2::Tuning::legacy()`.

**NS-2 Noise Suppressor** (NS-2 style): replaces the MT-2's old noise gate. Boss describes "an advanced VCA and high-speed
envelope-detecting circuits" that suppress noise smoothly while keeping "the instrument's natural playing feel and note decay"; THRESHOLD
"determines the level at which noise suppression begins" (start at the lowest and turn it up until the noise disappears), DECAY "adjusts how
long it takes for the sound to fade to silence after the input drops below the threshold", a MODE switch picks Reduction (the pedal
switch turns the suppression on and off) or Mute (the pedal switch toggles between suppression and silence, for tuning or changing
guitars), and for distortions and other noisy pedals "the best results are achieved by inserting them in the NS-2's send/return loop", so
the circuit keeps detecting the input signal while it suppresses the noise of the pedals in the loop. Boss does not publish the detector
or the amount of reduction, so those are my choices.

| Control | What it does here |
|---|---|
| THRESHOLD | -80 .. -25 dBFS: where the suppression begins |
| DECAY | 0.03 .. 1.5 s: how long the fade to silence takes (60 dB along a straight line) |
| MODE: REDUCTION | the pedal switch turns suppression on and off |
| MODE: MUTE | suppression always runs; the pedal switch silences the sound (10 ms ramp) |
| DETECT: GUITAR (LOOP) | the detector listens to the clean guitar, the VCA acts where the pedal sits in the chain |
| DETECT: THIS INPUT | the detector listens to what reaches the pedal |

The send/return loop is not a physical loop here: the NS-2 is one more pedal in the chain, and **GUITAR (LOOP)** gives the same result as
putting the noisy pedals in the loop, namely it detects your clean guitar and attenuates after the pedals in front of it, so put it after
the noisy ones (that is where it starts, right after the ML-2). Because the clean guitar reaches the detector slightly ahead of the
processed sound, the gate even opens before the note. Detector: peak envelope with instant attack, 15 ms hold and a 3 ms release;
VCA: a soft-knee downward expander (3:1, 6 dB knee, at most 60 dB of reduction) smoothed in dB, which opens in about 0.5 ms and closes
along a line that takes DECAY seconds to go 60 dB down. No look-ahead delay is added. The REDUCTION lamp lights when it is reducing by
more than 3 dB.

**AC-3 Acoustic Simulator** (AC-3 style): makes an electric guitar sound more like an acoustic one. Boss's manual (the French PDF
"AC-3 Mode d'emploi", read in full) says it uses COSM processing, which analyses what shapes an instrument's sound (electrical and physical
characteristics) and builds a digital model of it. COSM is not published, so what is below is **my own voicing**, built the classic way an
electric-to-acoustic EQ is built, not a COSM model. What the manual does say, and what the app follows:

| Control | The manual | Here |
|---|---|---|
| MODE | STANDARD: the sound of a standard American folk guitar. JUMBO: an oversized body with a wide bass foundation and particularly carefully treated highs. ENHANCE: a sharper attack than the standard voicings, to come forward of other instruments even in large ensembles. PIEZO: the characteristic sound of composite round-back folk guitars, whose body resonance is attenuated and whose attack is very specific | the four voicings in the table below |
| BODY | "the resonance of the simulated guitar body": more or less ample, more or less soft | the low body resonance |
| TOP | "the attack sound and the harmonic content of the upper part of the spectrum" | the upper resonance and, with it, the highs; at the top of its range it can distort, as the manual warns |
| REVERB | the level of the built-in reverb | the amount of the board's own reverb at about 1.3 s (the manual gives no decay time) |
| LEVEL | "balances the level between the active and inactive effect" | output volume, balanced so that on is about as loud as off |

REVERB and LEVEL are one concentric knob on the real pedal (the pictures in the manual show an inner and an outer ring); here they are two
separate knobs. The manual also says the real pedal has two outputs: LINE OUT carries the processed sound only while the effect is on (muted
when off, whatever else is plugged in), and G.AMP OUT carries the processed sound when it is the only output plugged in, or the unprocessed
sound when both are plugged in and the effect is off (muted when the effect is on). The app has a single output, so there is no such split.
Other facts from the manual: nominal input and output level -20 dBu, input impedance 1 megohm, output impedance 1 kilohm, buffered bypass,
39 mA. The AC-3 sits **first** in the chain by default (it shapes the pickup sound before anything else).

Earlier in this project I had worked from a retailer's listing and Boss's web page, which are consistent with the manual except for one
thing: the retailer had BODY and TOP swapped (TOP is attack and highs, BODY is the body resonance). Boss's web page names less than the manual: it does not describe the modes or the concentric knob.

Chain inside: high-pass, a compressor with automatic make-up gain (an acoustic's even dynamics, see *Level and compression* below), a "box" dip, a mid scoop, the BODY resonance (a peak), the TOP
resonance (a peak), an air shelf, a two-pole low-pass, LEVEL, the reverb, a soft limiter. All filters are minimum-phase: **no delay**.
Each MODE is a set of those frequencies and amounts:

| Mode | Voicing |
|---|---|
| STANDARD | dreadnought-like: body resonance at 105 Hz, top at 2.8 kHz, air shelf at 7 kHz |
| JUMBO | a bigger body: resonance at 85 Hz (+8 dB), scooped mids around 400 Hz, clear highs (top at 2.6 kHz, shelf at 7 kHz, as in STANDARD; before the manual I had made them darker) |
| ENHANCED | a sharper attack: a slower compressor attack (14 ms instead of 4 ms) lets the pick through (the level 5 to 15 ms into a note is 5.9 dB over the steady level, against 2.0 dB for the other modes), plus brighter highs (shelf at 7.5 kHz, +7 dB, top peak at 3.5 kHz) |
| PIEZO | the least body resonance (+2 dB at 140 Hz, high-pass at 110 Hz), a quacky peak at 1.7 kHz for the "specific attack", a tighter low-pass (9 kHz), harder compression |

| Knob | What it does here |
|---|---|
| BODY | the body resonance (the low peak): 0 = none, 5 = the mode as designed, 10 = twice as much (in dB) |
| TOP | the attack and high-frequency content (the upper peak): same scale |
| REVERB | the amount of the built-in reverb (the board's own FDN reverb at about 1.3 s, run privately); 0 = no tail at all |
| LEVEL | output volume; 5 = the reference: +2 dB over the input on a hard-played guitar (my calibration), the same in every mode and in both the model and the EQ voicing |

**Neural models of the real pedal (the sound that matters).** The EQ voicing as I first wrote it (described below) was my own guess and, honestly, it did not
sound like an acoustic guitar; it has since been fitted to the captures (see "Fitting the AC-3's EQ voicing"), which makes it a better stand-in, not a copy. What does is a neural model of the real pedal: TONE3000 hosts "BOSS ACOUSTIC SIMULATOR AC-3" by neonradians,
four Neural Amp Modeler captures of a real AC-3, one per mode, recorded with LEVEL, BODY and TOP at 12 o'clock. When the four files
(`BOSS-AC-3-StandardV2.nam`, `...Jumbo1V2.nam`, `...EnhanceV2.nam`, `...PiezoV2.nam`) are found, the AC-3 runs them instead of the EQ
voicing, and the panel says "AC-3 models: 4 of 4 loaded from ...". **The files are not included**: their licence ("T3K") lets you use them in
software and publish what you record with them, but not redistribute the files, so you download them yourself from
https://www.tone3000.com/tones/boss-acoustic-simulator-ac-3--71126 (the files I tested are the version-0.7.0 "V2" ones of the default download, about 290 KB each) and put them in a
folder called `models` next to `dist` (that is, `models/` beside this README), or in `~/.config/pedalz/models`, or anywhere with
`--models DIR` / the `PEDALZ_MODELS` variable. `install.sh` copies the files of `models/` to `~/.config/pedalz/models` for the installed program. `--no-models` switches them off (the EQ voicing is then used, and it is used for any mode whose
file is missing).

How it is wired: MODE picks the model. The captures have no BODY, TOP, REVERB or LEVEL, so those are mine and relative to the capture:
BODY and TOP are neutral at 5 and cut or boost around it (BODY: the model's low resonance, +/-8 dB at 85 Hz in JUMBO; TOP: the upper
region, +/-4 dB), LEVEL is my output gain (5 = +2 dB over the input on a hard-played guitar, the four modes trimmed to equal loudness: the
raw gains of the captures differ by 3 dB between modes), REVERB is my own reverb. The models behave as the real pedal does: the same gain
from -40 to 0 dBFS to within 0.6 dB, so unlike the EQ voicing there is no compressor on this path (the real pedal does not compress either).
The model has no delay at all (it is causal, sample by sample) but needs about 130 ms of input to have its whole memory; a mode change
therefore starts the new model on the live signal in the background for 132 ms, then crossfades to it over 10 ms (no click; two models
run during that time). At rest the models output silence (below -60 dBFS). Only 48 kHz is supported; at another rate the EQ voicing is used.

The program implements only what these files use (a WaveNet with one layer array, plain residual layers, a convolutional head), written from
the open-source NeuralAmpModelerCore's format (MIT licence); other `.nam` files (gated, FiLM, LSTM) are refused with a message instead of being
run wrongly. The small ("lite", 3 channels) and big ("full", 8 channels, 11,776 multiply-adds per sample) networks of each
file are both in the loader; the app uses the full one: **about 18 to 22 % of one core** for the model, on top of the rest of the board. If
that is too much for your machine, `--no-models` is the way out (the lite networks are not offered as an option yet).

**The EQ voicing's level and compression** (used without model files). The compressor starts at -24 dBFS and its make-up gain is automatic: a guitar that peaks at -6 dBFS (played
hard) comes out at about the level it went in, whatever the mode's ratio (2.5:1 standard and jumbo, 2.8:1 enhanced, 3.1:1 piezo). Softer
playing is lifted towards it (about +3 dB at -12 dBFS peaks, +9 to +11 dB at -24 dBFS), and a full-scale guitar is brought down by about 4.5 dB.
So the volume depends much less on how hard you play, but a very soft guitar and its noise are lifted too: with a quiet pickup, turn the
guitar up or LEVEL down. (The first version had a fixed make-up gain, so a hot guitar came out 8 to 10 dB quieter than it went in; I found
this by running one of your clean recordings through the program. Note that I once mistook a recording made with *this program* for
a recording of the real pedal, so the +2 dB and the soft/loud figures I first quoted as "the real AC-3" were my own output, not Boss's; the real
pedal, as captured, does not compress at all.)

**ENGINE switch.** The panel has the same **ENGINE** switch as the other captured pedals: EQ VOICING or REAL AC-3 (the default; the real captures play only if the file of the mode is found). Changing it, like changing MODE, dips the sound for 5 ms and comes back, and it is remembered but not part of a preset.

**Fitting the AC-3's EQ voicing** (`examples/ac3fit.rs`, a developer tool, not shipped). Same method as the other pedals: `in.mp3` through each of the four captures (BODY and TOP at noon, LEVEL as in the app, so the target is what the REAL AC-3 engine plays) and through the EQ voicing, and 21 numbers per mode are searched (high-pass,
box dip, mid scoop, BODY and TOP peaks, air shelf, low-pass, compressor, make-up gain and a harmonic exciter) to minimise the 1/3-octave band-level difference plus the level difference; 200 generations per mode on three excitations (`in.mp3` 0 to 6 s, 8.5 to 13 s at -12 dB, 0 to 6 s at -24 dB). **The numbers stay what a
voicing is, not what the pedal is**, and the fit shows how far it is from the pedal: the mean error went from 9.5 - 10.4 dB (the original numbers) to 4.8 - 5.7 dB on the fitted audio and from 8.6 - 9.3 dB to 4.8 - 4.9 dB on audio that was not fitted (`test.mp3`, `in.mp3` 13 to 16.5 s). The level matches within 0.1 dB on the fitted audio (the original numbers: 0.7 - 8.9 dB off) and within 0.5 - 1.6 dB on the others (2.7 - 5.2 dB). The reason it stops there: the captures
carry a lot of energy at 7 - 14 kHz (20 dB or more above what an EQ can produce from a guitar that has almost nothing there), so the air shelf wanted +40 dB. I limited it to **+18 dB** (the fit at +40 dB reached 3.7 - 4.5 dB, but amplifies the guitar's hiss by 40 dB; `tests/ac3model.rs` checks that -80 dBFS noise stays under -45 dBFS) and added a harmonic exciter
(a saturator whose high-passed output is added) to create content that is not in the input: the fit left it at -40 dB for STANDARD and off for the others, so **it does not help** (I left it in the code, off). What the fit changed in the voicings: the compressor ended up (almost) off, as the real pedal does not compress; the mid scoop is at 2.3 - 2.5 kHz in all modes (-10 to -12 dB, the bottom of its range);
BODY peaks sit at 190, 225, 170 and 90 Hz and TOP at 0.96, 1.9, 8.0 and 1.9 kHz (the originals: 105/85/110/140 Hz and 2.8/2.6/3.5/1.7 kHz). **Not checked:** BODY and TOP away from noon (the captures are all at noon: the knobs scale the fitted peaks, as they scale the captured path's), attack and dynamics, REVERB, and by ear anything. `tests/ac3model.rs` repeats the comparison on a synthetic
six-string signal (original 9.1 dB, fitted 4.1 dB, levels within 2.5 dB). The mode table above lists the original numbers (`ac3::Tuning::legacy()`); the fitted ones are `Tuning::fitted()`.

Changing MODE while you play dips the sound for 5 ms and comes back (no click).

Both start switched off. The MD-2, ML-2 and JB-2 oversampling filters delay the sound by 0.66 ms each (when they are in the chain); the NS-2 adds no delay.

**MT-2 distortion, REAL MT-2 engine.** The MT-2's own engine is my model of the circuit (a port of the original web version, with its numbers since fitted to these captures, see "Fitting the built-in MT-2" below). The panel now has the same **ENGINE** switch as the OD-3,
BUILT-IN / REAL MT-2 (the default). REAL MT-2 plays the neural captures of a real BOSS Metal Zone MT-2 by drprophecystudio on TONE3000 (19 files named `DRPS BOSS Metal Zone MT-2 L8 H3.8 M10 MF 5.5 DIST 6.nam` and so on; same
places and same licence as the other captures: use them, do not redistribute them, they are not included; `models/` beside this README, `~/.config/pedalz/models`, `--models DIR`, `PEDALZ_MODELS`, `install.sh` copies them).
The program finds them **by their names** (any `.nam` file in a model folder whose name has "Metal Zone" and "MT-2"), so a capture you add later is picked up without a code change.
A capture is one fixed setting of the real pedal, so what the file name says (L = LOW, H = HIGH, M = MID, MF = MID FREQ, DIST, in the units of the pedal's dial, which I did not check) cannot be changed afterwards. What the panel offers:
- **VOICING**: captures that share the same LOW, HIGH, MID and MID FREQ form a voicing; the 19 files make six: `L5 H5 M5 MF5` (noon, the default; it also holds "Everything 12 0 clock", which I take to be DIST 5: an assumption, the file does not say), `L3 H12 M10 MF10`,
  `L6 H4 M4.8 MF0`, `L6 H4 M6 MF5`, `L8 H3.8 M10 MF5.5` and `L9 H7 M7 MF7.8`. The buttons list them; the panel shows which capture is playing and at which DIST values the voicing was captured.
- **DIST** picks the capture of the voicing whose DIST is nearest (0 to 10 on the knob = the number in the file name; the first of two equally near; there is nothing between two captures, so the sound follows the knob in steps). `L3 H12 M10 MF10 DIST12.2` and `L6 H4 M4.8 MF0 DIST5` are single captures: DIST does nothing for them. `L6 H4 M6 MF5` has two files at DIST 2.7 (`DIST2.7` and `DIST2.7_1`); the first one plays.
- **LEVEL** is the output volume; **input trim** is the gain into the model (+0 dB at its default; the captures distort more when hit harder, so trim acts like extra drive). LOW, MID, MID FREQ and HIGH do nothing while the captures play and are hidden. The MT-2's presets set them for the built-in engine; the captures ignore them.
- A common make-up of -2.5 dB brings the *noon, DIST 5* capture to the level of the (fitted, see below) built-in engine at its defaults on your recording `in.mp3` (built-in -13.1 dB rms, captures -12.9 dB; measured, then rounded: a choice of mine, not the real pedal's calibration). The captures differ by 9 dB or more between DIST 2.7 (-16.3 dB rms) and DIST 10 (-8.1 dB rms) on that take, as the real pedal does, and I kept that.
- Changing the capture, the voicing or the engine starts the new capture in the background on the live signal and crossfades to it after its memory is full (about 140 ms), as for the OD-3 and the TS10.
- Without the files (or with `--no-models`, or at a sample rate other than 48 kHz) the built-in distortion plays, bit for bit as before; the panel says "none found". The switch and the voicing are remembered between sessions and are not part of a preset.
Cost, measured in the container on a shared machine: the engine (both models, the built-in distortion runs alongside) 6x real time, about 17 % of a core; the built-in alone 43x. **Not verified:** how any capture sounds (nobody has listened to them here), whether the file-name numbers are the pedal's dial positions, and what happens with files other than these 19.

**Fitting the built-in MT-2 to the captures.** The built-in engine used to be a port of the original web version's numbers, which I had chosen by ear-less guesswork. With the captures available I tuned its numbers against them
(`examples/mt2fit.rs`, a developer tool that is not part of the app; run it in the container, see its first lines). The structure is unchanged (two clipped gain stages, post filter, a mid scoop, LOW shelf, MID peak, HIGH shelf, level): only 23 numbers moved.
- *Method.* Your guitar recording `in.mp3` (8.5 s at its own level and 4.5 s of it 12 dB lower) goes through each of the 17 usable captures (the target; `L3 H12 M10 MF10 DIST12.2` is left out because its numbers are beyond the 0 to 10 scale, and the duplicate `DIST2.7_1`) and through the model with the matching LOW, HIGH,
  MID, MID FREQ and DIST knobs (file-name number / 10, LEVEL at 5, trim at 0 dB). The score is the mean absolute difference in dB of the level of 1/3-octave bands from 80 Hz to 16 kHz, frame by frame (4096-point FFT), after matching the overall level, plus the overall level difference in dB. A separable CMA-ES searched the 23 numbers.
- *Result*, mean over the 17 captures, original -> fitted (lower is better): spectral distance 5.8 -> 2.9 dB on the first 8.5 s of `in.mp3` (the fitted part), 7.1 -> 3.4 dB on the quieter part (fitted too), and on material the fit never saw: `test.mp3` 5.8 -> 3.0 dB (and 8.5 -> 2.7 dB at -12 dB), the last 3.5 s of `in.mp3` 7.2 -> 4.2 dB;
  overall level error on the first part 2.4 -> 1.1 dB. `tests/mt2model.rs` repeats the comparison on a synthetic six-string signal that is neither of your recordings: 3.9 -> 1.95 dB, and 16 of the 17 captures come out clearly closer (the 17th, `L5 H5 M5 MF5 DIST 10`, 1.63 -> 1.42 dB, is also better).
- *What does not extrapolate.* I also fitted without one voicing, `L8 H3.8 M10 MF5.5`, and measured it afterwards: 6.5 dB (the original: 7.7 dB; in the final fit, which includes it: 4.0 dB). The LOW, MID and HIGH ranges and corners come from six knob settings only, so how the tone knobs behave **between and beyond** those settings is my interpolation, not something I measured.
  I kept each tone control at 6 dB or more of range (the unconstrained fit had shrunk them to about 3 dB, which would make them nearly useless); the fitted ranges are LOW +-9.8 dB, MID +-7.1 dB, HIGH +-9.9 dB (they were +-15), and the tests check that 0 to 10 still moves the band by 17.8 / 14.2 / 19.7 dB.
- *What the numbers say about the circuit.* Not much, and I would not read them as the real circuit: the two stages' bandwidths ended up at 860 and 780 Hz, the DIST range of the second stage at 6.6 to 57 dB, and the HIGH corner at 2.3 kHz. They are what matched the captures best on one guitar and two levels. A search that also let the clips be asymmetric or sharper, a DIST taper and three free filters did not beat the plain one (4.78 against 4.74 dB after 45 generations, then I stopped it).
- *Side effects.* The sound, the level and the noise of the built-in MT-2 change, so **the presets that use it (and your own) sound different**: white noise at -80 dB rms into DIST 10 comes out at -36.6 dB instead of -30.0 dB. The loudness test of the factory presets caught four presets that had become 3 to 5 dB louder than the others (the fitted model is louder at low DIST), so I lowered their LEVEL: Blues-Rock Drive 6.8 -> 4.8, Classic Rock Crunch 5.7 -> 4.5, Eruption-style 5.2 -> 4.4, Unchained-style 5.3 -> 4.6 (each now within 0.5 dB of the other gain presets, as before). Presets you saved yourself are not touched. The captures' make-up was re-measured (now -2.5 dB: on `in.mp3`, noon voicing at DIST 5, built-in -13.1 dB rms, captures -12.9 dB). The original numbers stay as `Tuning::legacy()`, and `tests/parity.rs` checks that against the JavaScript version (error 0).
- *Not verified:* how it sounds (nothing was listened to), the pedal's dynamics, attack and noise behaviour in time (only band levels and overall level were compared), levels other than the two used, and any guitar but yours.

**Overdrive** (OD-3 style): a warm, dynamic overdrive. Gain stage (gain above ~500 Hz, bandwidth-limited like an op-amp) into an
*asymmetric* soft clip (the negative half clips later than the positive half, giving even harmonics like a tube) into a 2-pole
tone low-pass, then DC blocker and level. 2x oversampled. That is **my own model of an overdrive of this family, not a copy of the OD-3's circuit**, and next to the real
pedal it is different (see below). The panel has an **ENGINE** switch, BUILT-IN / REAL OD-3. REAL OD-3 (the default) plays ten neural captures of a real
Boss OD-3 by mfaudioworks on TONE3000 (`Boss OD-3 G1.nam` ... `G10.nam`, DRIVE at positions 1 to 10) **if all of them are found**, in the same places and with the same licence
as the AC-3 and TS10 files (use them, do not redistribute them: they are not included; `models/` beside this README, `~/.config/pedalz/models`, `--models DIR`,
`PEDALZ_MODELS`). If the files are missing, or `--no-models` is given, or the switch is on BUILT-IN, the built-in overdrive plays, and the panel says which one is
playing. In REAL OD-3 mode DRIVE picks the nearest of the ten recorded positions (the knob shows the capture number 1 to 10; there is nothing between two captures),
TONE becomes my own +/-6 dB tilt around 1 kHz (5 = as recorded; the files do not say where the real TONE knob was, I assume noon), and LEVEL is the volume (5 = as recorded, plus a common
+1.5 dB that brings the ten captures, on average, to the level of the bypassed guitar on a hard-played take). Changing DRIVE starts the new capture in the background and crossfades
to it after about 140 ms, so the sound follows the knob a moment after you stop turning it, in steps. Changing the engine crossfades too. The captures cost about 10 to 17 % of a core while
selected. The switch is remembered between sessions but is not part of a preset: the factory presets that use the OD-3 were balanced with the built-in engine and will sound different with the captures.

*Is the built-in engine the same as the real pedal?* It was not: measured on your clean recording (`in.mp3`, DRIVE 5, TONE noon), the original numbers (my own guesses: 3 to 40 dB of gain, a 0.7 to 9 kHz tone filter) were 6 to 8 dB away from the ten captures
in 1/3-octave band levels, the capture being a lot brighter (the 10 - 20 kHz octave 49 dB under the total against 71 dB for mine) and compressing less. **So the built-in overdrive was fitted to the captures, as the MT-2 and the TS10 were**
(next paragraph); the original numbers are kept as `overdrive::Tuning::legacy()`.

**Fitting the built-in OD-3 to the captures** (`examples/od3fit.rs`, a developer tool, not shipped; the same method as for the MT-2 and TS10: `in.mp3` is rendered through each capture, with the +1.5 dB make-up, and through the built-in
engine at the matching knob positions, and 17 numbers are searched to minimise the 1/3-octave band-level difference plus the overall level difference). It is fitted on **five of the ten captures (G2, G4, G6, G8, G10)**, TONE and LEVEL at noon, on three excitations
(`in.mp3` 0 to 6 s, 8.5 to 13 s at -12 dB, 0 to 6 s at -24 dB), 120 generations of a CMA-ES; the other five captures (G1, G3, G5, G7, G9) and other audio are held out. What was searched: an input gain, the DRIVE gain range and its curve, the corner above which the gain
stage amplifies, its bandwidth limit, an input high-pass, the middle of the tone range, the softness of the negative half of the clip, the LEVEL scale and two peaking filters after the stage (the fit used them to take about 3.6 dB out at 780 Hz and 2.6 dB at 2.7 kHz). Mean band-level error over the ten captures (the first five rows are not held-out audio but the held-out captures are among the ten):

| audio | original numbers | fitted |
|---|---|---|
| `in.mp3` 0 to 6 s (fitted) | 8.0 dB | 2.0 dB |
| `in.mp3` 8.5 to 13 s at -12 dB (fitted) | 7.5 dB | 2.5 dB |
| `in.mp3` 0 to 6 s at -24 dB (fitted) | 5.4 dB | 1.6 dB |
| `test.mp3` 0 to 10 s (not fitted) | 6.3 dB | 3.4 dB |
| `test.mp3` 0 to 6 s at -12 dB (not fitted) | 5.5 dB | 2.9 dB |
| `in.mp3` 13 to 16.5 s (not fitted) | 6.1 dB | 3.7 dB |

The mean overall level difference to the captures went from 3.3 - 5.2 dB to 0.2 - 1.3 dB. **What this does not tell you:** it generalises less well than the TS10 fit (2.9 - 3.7 dB on audio that was not fitted, against 0.6 - 1.3 dB), the
captures being heavily level dependent and ten of them; the numbers are empirical (the "gain" range of 8.7 to 37.8 dB plus a 16 dB input gain is what matched, not a reading of the circuit); **the TONE range is not fitted** (every capture is at one TONE position,
which I assume to be noon: only the middle of the range was fitted and the ratio between its ends kept); the DRIVE low end, below G1, is not covered; DRIVE 0 is no longer almost clean (the fitted pedal is about 25 dB gain at its minimum, as the G1 capture shows);
and nothing was listened to. `tests/od3model.rs` repeats the comparison on a synthetic six-string signal. A side effect: "Edge of Breakup" was louder than the other overdrive presets with the fitted engine and its LEVEL went from 8.0 to 6.2 (the REAL OD-3 engine, which was not touched, plays it 4.4 dB softer than before as a result).

| Knob | Range | What it does |
|---|---|---|
| DRIVE | 8.7 – 37.8 dB of gain (fitted; the original numbers were 3 – 40 dB) | how hard it clips; low settings stay dynamic, it cleans up with your volume knob |
| TONE | 1.0 – 13 kHz (middle fitted, ends not) | low-pass corner (exponential) |
| LEVEL | 0 – 10 | output volume |

**Chorus** (CH-1 style): two short modulated delays (about 9 and 12.5 ms, LFOs a quarter-cycle apart) mixed with the dry
signal. The effect signal is high-passed (180 Hz, so the bass stays solid) and has no feedback.

| Knob | Range | What it does |
|---|---|---|
| RATE | 0.1 – 8 Hz | LFO speed |
| DEPTH | 0 – 100 % | sweep of the delays (up to ±3.5 ms) |
| TONE | 1.5 – 12 kHz | low-pass on the effect signal |
| LEVEL | 0 – 100 % | how much effect is mixed in (overall level is kept steady) |

**Reverb** (RV-6 style, plate/hall character): pre-delay, four all-pass diffusers and an 8-line feedback delay network with
an energy-preserving Hadamard matrix, so it cannot run away. Bypass is **"trails"**: the tail that is already ringing keeps
decaying after you switch the pedal off instead of being cut.

| Knob | Range | What it does |
|---|---|---|
| DECAY | 0.3 – 8 s | RT60 (measured within ~2 % of the knob) |
| PRE-DLY | 0 – 120 ms | gap before the reverb starts, keeps picking clear |
| TONE | 1.2 – 12 kHz | damping: how quickly the highs die in the tail |
| MIX | 0 – 100 % | wet amount |

**RC-5 loop station** (the panel at the bottom): one footswitch cycles **REC → OVERDUB → PLAY → OVERDUB …**: press to
start recording, press again to close the loop (it plays immediately, and starts overdubbing unless you tick *go to PLAY* in the
panel), press to overdub, press to go back to play. **STOP** returns to the start of the loop (the footswitch restarts it),
**UNDO** removes the last layer, **REDO** brings it back, **CLEAR** erases. **LOOP LEVEL** sets the loop's volume (default is
unity). What it records is the finished sound from the chain (what you hear), so the loop already has its distortion and
reverb baked in; each overdub is its own layer, up to 8 layers (the recording plus 7 overdubs), up to 60 s per loop. Overdubbing
for several passes adds up on each pass, like a real looper. Every start/stop/undo/overdub is faded over ~2 ms, so none of
them clicks.

**TRIM / UNTRIM** (next to CLEAR, available while the loop is playing or stopped): cuts the silence at the beginning and the end
of the loop, which is what you get when you press the footswitch a moment late or early. It looks for the first and last
sound across *all* layers (anything below -50 dB relative to the loop's peak, and never louder than about -56 dBFS, counts as
silence), keeps 5 ms before the first sound and 20 ms after the last so attacks and decays are not clipped, and eases the new
seam over 2 ms. It is not destructive: the button turns into **UNTRIM**, which brings the original length back exactly. The
panel says how much was removed ("Trimmed: 0.52 s off the start, 0.68 s off the end"), or "Nothing to trim". If the loop is locked
to bars (see below), only whole silent bars are removed, so the drums stay in step. The search runs a slice per audio block,
so a 60-second loop does not cause a glitch.

**Rhythm** (the second RC-5 panel): a drum machine built into the app, with every sound synthesised (kick, snare, closed and
open hi-hat, ride, rim, tom, crash; nothing is a sample). There are 18 patterns: *Click* (a metronome with an accented first
beat), *Rock* (Rock Basic, Rock Driving, Hard Rock, Punk, Pop), *Metal* (Double-Kick, Thrash Gallop, Half-Time), *Groove* (Funk,
Disco, Hip-Hop, Reggae One-Drop, Bossa Nova) and *Blues & jazz* (Blues Shuffle, Jazz Swing, Ballad 6/8, Waltz 3/4), each with accents
and ghost notes. Controls: **START / STOP RHYTHM** (the dots show the beat), pattern list with `<` / `>`, **TEMPO** 40 - 300 BPM
(or **TAP TEMPO**: tap at least three times), **VOLUME**. The drums are mixed in after the loop, so they are **not recorded** into it
and you can stop them without affecting the loop.

How the rhythm and the loop work together:
- Start the rhythm, then press REC: bar 1 of the drums is the start of your recording.
- When you press the footswitch again to end the recording, the loop **closes on the next bar line** (the panel says "Closing the
  loop on the next bar line..."), so the loop is a whole number of bars and loops in time with the drums. Press the footswitch
  once more while it waits to close right away instead. Untick *Close a new loop on a bar line* to turn this off.
- The drums restart with the loop at every pass, so they cannot drift against it, and the tempo is **locked** while a
  bar-locked loop exists (the TEMPO knob greys out; CLEAR frees it).
- If you start the rhythm while a loop is already playing, it waits and starts at the next loop start (it shows "starts with the
  loop"). The rhythm is always off when the app starts.
- The tempo of a loop recorded without the rhythm is not detected (there is no beat detection), so the rhythm just starts at
  the loop start with whatever tempo you set.

**Not in this version:** the real RC-5's 99 memories, import/export of loops, drum kits other than this one, count-in, per-track
volume, and the loop (and the locked tempo) is lost when you power the audio off. The rhythm patterns and drum sounds are my own
simple designs, not the RC-5's.

**TS10 Tube Screamer** (the sound of an Ibanez TS10 Tube Screamer Classic, from neural captures). It is built exactly like the AC-3's model
path and uses the same loader: three Neural Amp Modeler captures of a real TS10 by zocguitar on TONE3000, one per knob setting, which you download yourself
(their licence, like the AC-3 ones, lets you use them in software but not redistribute the files, so they are **not included** and must not be copied into a
repository or a package): `Ibanez TS10 All 12 o'Clock.nam` (DRIVE, TONE and LEVEL at 12 o'clock), `Ibanez TS10 D10 T12 L12.nam` (DRIVE at 10 o'clock,
TONE and LEVEL at 12) and `Ibanez TS10 D9 T12 L3.nam` (DRIVE at 9, TONE at 12, LEVEL at 3 o'clock: low gain, lots of level, the classic boost). Put them next to the AC-3 ones
(`models/` beside this README, `~/.config/pedalz/models`, `--models DIR` or `PEDALZ_MODELS`; `install.sh` copies the whole `models/` folder). **Without them the
built-in TS10 circuit plays** (see "The built-in TS10 circuit" below) and the panel says "TS10 models: none found". `--no-models` does the same.
You called it "ts210": the pedal in the files and in the card is the **TS10**, the Tube Screamer Classic; I have taken them to be the same thing.

**The built-in TS10 circuit (ENGINE switch).** The panel has the same **ENGINE** switch as the OD-3, MT-2 and JB-2: BUILT-IN or REAL TS10 (default REAL TS10 whenever the capture file of the chosen CAPTURE is found,
otherwise the circuit plays by itself, and the panel says so). It is my model of the Tube Screamer's well known schematic, with the real **DRIVE**, **TONE** and **LEVEL** knobs (they are the INPUT, TONE and LEVEL parameters, so
presets and the saved knob positions are shared). What is in it: an op-amp stage whose feedback is the 51 k + DRIVE pot (500 k) network in parallel with a capacitor and two silicon clipping diodes, and a 4.7 k + 47 nF
ground leg (the stage's mid hump: its gain is 1 + Rf/Zg, rising 6 dB/octave up to about 720 Hz and flat above it); the diode equation is solved sample by sample (trapezoidal capacitor, Newton iterations) at twice the sample rate
(`src/ts10.rs`, `Circuit`), then a low-pass and a peaking filter that stand in for the tone stage and the op-amp, then **TONE** (a treble shelf of +-10 dB from 1.5 kHz up; the lows are untouched, as on the pedal, whose
tone control only cuts or boosts the treble) and **LEVEL** (gain = (2 x knob)^1.44, 5 = as fitted, 10 = +8.7 dB, 0 = silence). CAPTURE does nothing in this engine. It costs about 3 % of a core (35x realtime in the tests), against 12 to 18 %
for a capture.

The numbers that are not component values were **fitted to your three captures** with `examples/ts10fit.rs` (a developer tool, not shipped; same method as for the MT-2: the guitar recording `in.mp3` is rendered through each capture,
with the 9.6 dB make-up the pedal applies, and through the circuit at the matching knob positions, and the numbers are searched to minimise the 1/3-octave band-level difference plus the overall level difference; the knob positions are
taken from the file names on a 7 o'clock to 5 o'clock sweep: DRIVE 9 / 10 / 12 o'clock = 0.2 / 0.3 / 0.5, LEVEL 3 o'clock = 0.8). 16 numbers were searched (input gain, diode saturation current and ideality, DRIVE taper, ground-leg corner, feedback capacitor,
rail, low-pass, two peaking filters, output gain, LEVEL curve) over 270 generations of a CMA-ES, on three excitations (`in.mp3` 0 to 8.5 s, 8.5 to 13 s at -12 dB, and 0 to 8.5 s at -24 dB). Mean band-level error, over the three captures:

| audio | textbook values | fitted |
|---|---|---|
| `in.mp3` 0 to 8.5 s (fitted) | 7.0 dB | 0.70 dB |
| `in.mp3` 8.5 to 13 s at -12 dB (fitted) | 6.9 dB | 0.47 dB |
| `in.mp3` 0 to 8.5 s at -24 dB (fitted) | 7.9 dB | 0.59 dB |
| `test.mp3` 0 to 10 s (not fitted) | 7.0 dB | 1.08 dB |
| `test.mp3` 0 to 6 s at -12 dB (not fitted) | 7.3 dB | 0.64 dB |
| `in.mp3` 13 to 16.5 s (not fitted) | 7.1 dB | 1.34 dB |

The overall level matches the captures within 0.5 dB on every excitation, and `tests/ts10model.rs` repeats the comparison on a synthetic six-string signal that was not used in the fit (textbook 6.6 dB, fitted 0.3 dB, levels within 0.3 dB, and the
compression is the same: +12 dB in gives +6.9 dB out for the capture, +6.8 dB for the circuit). **What this does not tell you:**
- the fit is empirical. The feedback capacitor came out at 227 pF (textbook 51 pF), the low-pass at about 1 kHz and the diode numbers are not a 1N914's: those numbers stand in for the tone stage, the op-amp's bandwidth and the capturing chain, and the circuit
  is therefore a model of what the three captures sound like, not a faithful copy of the schematic;
- **the three captures all have TONE at noon**, so TONE is not fitted at all: it is a treble shelf I chose (+-10 dB from 1.5 kHz). How the real knob moves between its ends is not checked;
- DRIVE was fitted at 9, 10 and 12 o'clock only. Above noon, and the taper of the pot (it came out as knob^1.77), are an extrapolation; the gain rises little above DRIVE 5 in this model (1 kHz gain +0.9 dB from DRIVE 5 to 10 at low level), so the top of the knob may be less aggressive than the pedal's;
- LEVEL was fitted from the L3 capture alone (exponent 1.44 against the 2 I used for the capture engine);
- only band levels and the overall level were compared: not the attack or the feel under the fingers, and not any guitar but yours;
- I have not listened to either engine.

A capture is one fixed knob setting, so the real DRIVE, TONE and LEVEL knobs cannot be rebuilt from three files. What the panel offers instead: **CAPTURE** (NOON,
D10, D9 L3: which of the three captures is used), **INPUT** (the gain into the model, -12 to +12 dB, 5 = 0 dB: an overdrive clips harder when you hit it harder, so this
is the one knob that really changes how much it distorts; it works as a drive knob around the capture), **TONE** (my own tilt after the model, +/-6 dB around 650 Hz: the lows go down
as the highs go up; 5 = flat; it is not the pedal's tone knob) and **LEVEL** (output volume, a quadratic gain, 5 = as the capture comes, 10 = +12 dB). Unlike the AC-3's captures,
these ones are strongly level dependent, as an overdrive is: +6 dB at the input gives only about +3.7 dB at the output. The files say they were made with 0 dBFS = +17.27 dBu; I feed the model the guitar as it is
and apply one make-up gain of +9.6 dB to the three (the captures come out about 9.6 dB under what goes in), so that NOON at LEVEL 5 is as loud as the bypassed guitar
(measured on `in.mp3`: 0.0 / -0.1 dB for NOON / D10, +5.6 dB for D9 L3, which really is louder on the real pedal). Changing CAPTURE works as the AC-3's MODE: the new model is
started in the background on the live signal, then crossfaded in over 10 ms (no click). Both models run for a moment, and one running model costs about 10 to 13 % of a core
(the program uses the full networks, 8 channels). The pedal sits after the OD-3 in the default order, like a real one stacked in front of the amp; move it anywhere. Four presets use it:
Screamer Blues, Screamer Edge, Screamer Lead and Tight Metal Boost (a TS10 boost in front of the MT-2). Without the model files the built-in circuit plays them (its DRIVE, TONE and LEVEL use the same knobs as INPUT, TONE and LEVEL, so a preset's middle position is the middle of both; the CAPTURE setting a preset stores does nothing in the circuit, so the D10 and D9 L3 flavours are only in the real-capture engine).

**GE-7 Graphic Equalizer** (GE-7 style; the pedal Boss describes as a seven-band equalizer): one slider per octave at **100, 200, 400, 800 Hz and 1.6, 3.2, 6.4 kHz**, each **-15 .. +15 dB** (centre = flat), and a **LEVEL** slider (-15 .. +15 dB) for the volume of the whole pedal. Boss does not publish the filter shapes; mine are seven peaking filters in series, each about an octave wide (Q 1.4), so neighbouring sliders overlap and moving several together adds up (all seven at +15 dB make a 220 Hz note about 22 dB louder: use LEVEL). With every slider flat and the pedal on, the output equals the input to within rounding (measured: 0); off, it is bit-exact. The panel draws the curve of the seven sliders (computed from the same filters the audio uses; LEVEL is not in it). Drag a slider or click on its track, double-click to flatten it, mouse wheel nudges it; *FLAT* puts all of them back. Moving a slider re-tunes the filters every 32 samples and ramps LEVEL, so it does not click (see the tests). It costs about 0.1 % of a core.
It starts **first in the chain** (nearest the guitar; an older saved order or preset gets it there, off, with flat sliders) because that is the useful place against **finger and fret noise**: the squeaks of fingers sliding on wound strings and the tick of the fretting hand sit mostly in the top octaves, and everything in front of a distortion is amplified by its gain, so cutting there is worth more than cutting after it. Cut **6.4 kHz** (all the way) and **3.2 kHz** (about -10 dB): measured on test tones that leaves 110 to 659 Hz within 0.4 dB, 1 kHz at -0.9 dB and 2 kHz at -4.6 dB, and cuts 3.2 kHz by 13 dB, 4.5 kHz by 11.8 dB, 6.4 kHz by 16.8 dB, **9 kHz by only 7.3 dB and 12 kHz by 2.9 dB** (the top slider is at 6.4 kHz, so the very top is barely reached; the figures come from the filter formulas, which the tests check against the audio to 0.1 dB). The cut also spills a little into 1 to 2 kHz, where the pick attack lives, so the sound gets darker. **Do not cut the 100 Hz slider to tame thumps**: it is centred on the low E (82 Hz) and the A (110 Hz), and -6 dB there takes them down by 4.6 and 5.6 dB. An equalizer cannot tell a squeak from a note that has the same pitch: it turns the highs down, and the guitar gets darker with them. For the noise *between* notes the NS-2 is the tool, and it only helps while you are not playing. The sliders are part of the **presets** (a preset made before the GE-7 loads with them flat), so the board starts on the sliders of the preset you start with, not on the ones you last left (save your setting with *Save current sound*, and start with it).

**Dynamic EQ** (my own design; there is no Boss pedal behind it): three EQ bands whose gain depends on **how loud the sound is in that band**. A normal EQ cuts the highs all the time; this one leaves them alone until they get loud, so it is the better tool for a *squeak*, which is a short loud burst in the top octaves, than a static cut. Each band has **FREQ** (band 1: 60 to 600 Hz, band 2: 300 Hz to 3 kHz, band 3: 1.5 to 12 kHz), **THRESHOLD** (-60 to 0 dB) and **GAIN** (-15 to +15 dB: a cut if negative, a boost if positive); **ATTACK** (0.5 to 30 ms) and **RELEASE** (20 to 500 ms) are shared. Each band is a peaking filter about an octave wide (Q 1.4) with its own **detector**: two band-passes in series at the same frequency (24 dB per octave skirts, so a loud low note does not trigger a high band) feeding a peak follower. Below THRESHOLD the band is flat; the full GAIN is in from 6 dB above it (a 6 dB soft knee: half the GAIN at 3 dB over). **THRESHOLD is always the peak level of the band's part of the signal, in dB below full scale**: ATTACK and RELEASE do not move it, they only set how quickly the amount of gain follows (a time constant: the full cut is 92 % in place after 2.5 attack times). The detectors listen to the input of the pedal, never to the band's own output, so it cannot oscillate. The panel draws the three bands as a curve (faint = what the GAIN knobs ask for, bright = what is applied now), shows for every band a **level bar** (the band's level, the threshold as a white marker and the knee shaded) and writes "cutting -x dB" beside it, so you can set THRESHOLD by looking while you play. The pedal starts **second in the chain**, right after the GE-7, off; its defaults are bands 1 and 2 flat and band 3 at 5 kHz, cutting 9 dB above -36 dB, attack 2 ms, release 100 ms.
**Measured** (`tests/dyneq.rs`, 11 tests, synthetic tones): a 5 kHz band with THRESHOLD -30 dB and GAIN -12 dB leaves tones at -50, -40, -31 and -30 dB unchanged (0.00 dB), cuts a -27 dB tone by 6.00 dB, and a -24, -15 or -6 dB tone by 12.00 dB; a boost band at 1.2 kHz (+9 dB) leaves a -45 dB tone alone and adds 9.00 dB to a -10 dB one; a loud 220 Hz tone (-10 dB) changes the 5 kHz band by less than 0.2 dB; with a quiet 5 kHz part, a 0.3 s squeak 33 dB louder and a quiet part again, the cut is 0.00 dB before, 12.00 dB during and 0.00 dB after (RELEASE 30 ms); a steady tone 6.5 dB over the threshold gets to within 1 dB of the full cut in 2.0 ms with ATTACK 0.5 ms and 75 ms with 30 ms, and a cut of 12 dB has shrunk to 2 dB 40 ms after the sound stops with RELEASE 20 ms and 720 ms after with 400 ms; a loud low note (196 and 392 Hz at -14 dB) with a faint 5 kHz part leaves the 5 kHz band at 0.00 dB (this was 1 dB with a single band-pass as detector: the test came from a render that showed it, and the detector was changed); the curve drawn on the screen agrees with the audio to within 0.6 dB (the limit the test allows) at seven frequencies; knob jumps and the on/off switch make no larger a sample step than the signal's own (within 15 % and 10 %), and off is bit-exact (also with a cut set on every band); in the whole board the 5 kHz part of a test signal passes at 1.00 when it is quiet and is cut to 0.38 (-8.5 dB) when it is loud; 0.15 to 0.3 % of one core (300 to 650 times realtime). `--process` on a made-up file (a 196 + 392 Hz note, a faint 5 kHz part at -48 dB, a 5 kHz squeak at -24 dB for half a second) with `--set dqBypass=0` and the defaults: the quiet 5 kHz part stays at -48.0 dB, the squeak goes from -24.1 to -33.1 dB (-9.0), the note stays at -14.2 dB; with the pedal off the output equals the input exactly.
**What it can and cannot do for finger noise.** It acts only on what the detector sees as loud in its band, so a squeak that is *quieter* than your playing in that band passes through; and if your own notes have loud highs (a hard pick attack at 4 kHz) it cuts those too: that is the same thing, seen from the pedal. THRESHOLD has to be found on *your* guitar: play normally and raise it until the bar only passes the marker on a squeak. I have no recording of your guitar, so the defaults (-36 dB) are a guess, not a measurement of finger noise, and nothing has been listened to. Two things to know: the detectors are one octave wide, so the level they see for broadband noise is lower than the level of a pure tone of the same loudness; and the highest band cannot reach above about 12 kHz.

**AMP and CAB** (the last two stages, after the fourteen pedals and before the RC-5): an amp (a Neural Amp Modeler `.nam` model) and a cabinet (a **WAV impulse response**, e.g. an IR pack from TONE3000, or a `.nam` model) that you **load while the program runs**. Click the *AMP* or
*CAB* card on the left and, on the right, pick the **MODEL** from the list (the files in `models/amps/` or `models/cabs/` of the model folders listed above, **looking into sub-folders** so an IR pack can stay in its own folder: `.nam` for the amp, `.nam` and `.wav` for the cab; the loose `.nam` files
that are in `models/` and are not one of the pedal captures; and the last eight files you used) or press **Browse...** (a system file dialog, `zenity`, which GNOME has; any `.nam` anywhere on the disk).
"(none)" takes the model out. The file is read on another thread, started on the live signal until its memory is full, then crossfaded in over 10 ms, so changing amp or cabinet while you play does not click and
never stops the sound; a file that cannot be read leaves the previous model playing and says why in red. The last amp and cab are remembered (`ampFile`, `cabFile`, `ampRecent`, `cabRecent` in `settings.conf`) and
come back at the next start (the ON/OFF switches, like every pedal's, start OFF). `--amp FILE.nam` / `--cab FILE` load a file from the command line (with `--process` they also switch the stage on).
The amp has **INPUT** (the gain into the model, -18 to +18 dB, 5 = 0 dB: a capture distorts more the harder it is hit, so this is the amp's gain knob) and **LEVEL**; the cab has **LEVEL** (quadratic, 5 = 0 dB,
10 = +12 dB).
**Impulse responses** (`src/ir.rs`) are run as a plain FIR filter, sample by sample, with no latency: the first channel of the file (so a stereo IR plays as mono), resampled to 48 kHz with a windowed sinc if it was recorded at another rate (the filter keeps its gain), cut at 4096 samples (85 ms, with a short fade at the cut; cabinet responses are over long before) and trailing silence removed. Cost: about 3 % of one core for 4096 taps. For an IR **AUTO LEVEL** scales it so that its average gain over 100 Hz to 5 kHz is 0 dB (the number a `.nam` file would have given), because IRs of the same cabinet are recorded at very different levels. Several IRs of one pack are different microphones and positions: pick them from the list while you play, like amp models (switching is the same warm-up and 10 ms crossfade). The licence of a TONE3000 IR pack is not something I have read: treat it like the neural models, use it, do not redistribute it (`models/amps/` and `models/cabs/` are in `.gitignore`). **AUTO LEVEL** (on by default, shared) brings every model to the same loudness with the `loudness` number stored in its file, **target -18 dB, a number I chose** (it
is what I remember the NAM plugin's output normalisation using; I did not verify that), so changing files does not change the volume by 20 dB; a file without that number is left as it is. A stage that is OFF does not run its model
(an amp costs about 25 % of a core): switching it ON starts the model on the live signal and passes the plain guitar for its memory time (~0.1 s for a standard amp) before fading in. With the stage ON and no model, the guitar passes unchanged.
The presets **do not touch the AMP and the CAB** (nor does F1 Clean): they are chosen for the whole session, not per sound, and a model's INPUT/LEVEL depends on the file. Say so if you would rather have them in presets.

What files it can run (`src/namgen.rs`, written from the open-source NeuralAmpModelerCore): the **standard WaveNet** (any number of layer arrays and channels, e.g. 16 and 8; plain, *gated* or *blended* layers, a bottleneck, a head kernel; both the older
`head_size` files and the newer `head` object) and the **LSTM**. Files with FiLM, grouped convolutions, a head 1x1, a post-stack head, a condition model, several input channels, or the **ConvNet** architecture are **refused with a message**, never run wrongly,
and the weight count is checked exactly. The small WaveNets of the pedal captures still use the faster special engine. Models are for 48 kHz: at another rate the stage is ignored, and a file made for another rate plays but gets a yellow warning.
A standard-size amp (16 + 8 channels, 13,320 multiply-adds per sample) measured 27 % of one core, so an amp and a cabinet together may take half a core.

**Presets** (the *Presets* bar): 57 built-in whole-board presets in five groups (the fifth, *Acoustic*, is for the AC-3): *Clean & ambient* (Clean, Funk Phase,
Dreamy Swirl, Chorus-like Shimmer, Jet Plane, Lush Chorus, Small Room, Big Hall, Ambient Pad, Shoegaze Wash, Surf Splash),
*Rock* (Blues-Rock Drive, Classic Rock Crunch, Hard Rock Rhythm, Punk Buzzsaw, Grunge Wall, Tube-style Overdrive, Edge of
Breakup, Boosted Crunch, Stadium Lead), *Metal* (Heavy Metal Rhythm, Thrash Chug, Modern Djent, Doom Sludge, Metal Lead,
Singing Lead + Flange, Swirling Gain, which puts the phaser *before* the distortion, Lead with Hall, six for the MD-2 and ML-2: Mega Chug, Mega Lead, Drop-Tuned Doom, Metal Core Rhythm, Metal Core Scream, Tight Stack, and four for the JB-2: Blues Drive, Charlie Crunch, Booster Stack, Parallel Grit, and nine *Acoustic* ones for the AC-3: Strummed Dreadnought, Big Jumbo, Sparkling Enhanced, Piezo Pickup, Acoustic Ballad (with chorus and a hall) and four taken from the examples in Boss's manual (Finger Picking, Solo Phrases, Chord Rhythm, Humbucker Special: MODE, BODY, TOP and REVERB read off the pictures of the knobs to about 0.3 on a 0-10 scale, LEVEL set by my own calibration); none of the presets turns the NS-2 on) and *Song-inspired*
(Eruption-, Unchained-, Teen Spirit-, Enter Sandman-, Master of Puppets-, Walk-style). A preset sets every knob of the pedals (the GE-7's sliders and the dynamic EQ's knobs too), which pedals are on, and the order (not the looper). It does **not** touch input trim, the tuner, the AMP or the CAB (those depend on your guitar and interface; switch the NS-2 on
for the high-gain ones if your guitar is noisy). Pick a **STYLE** in the first combo box (Clean & ambient, Rock, Metal, Song-inspired, Acoustic, and *My presets* once you have saved one; the number is how many it holds), then a preset of that style in the second, or step through that style with `<` / `>` (it wraps around). The style follows the preset that is applied, unless you pick another style to browse. If you then move a knob the bar shows
"(modified)". **Save current sound** stores the board under a name (same name overwrites; stored in
`~/.config/pedalz/presets.conf`), **Delete** removes one of yours. `--list-presets` prints the built-ins and `--preset NAME`
starts with one. *The song-inspired ones are my approximation of the general character of those tones from the usual
description of the gear, not the actual settings of those players' rigs, and I have not compared them with the recordings;
treat them as starting points and adjust by ear.*

**Tuner** (TU-3 style, the strip across the top): press ON, play a string, read the note, octave, Hz and a −50…+50 cent
gauge (green = within ±5 cents, yellow ≤ 20, red beyond). **REF A4** sets the reference pitch, 430–450 Hz in whole-Hz steps
(default 440). **Mute output while tuning** (on by default) fades the sound to silence while the tuner is on, like a tuner
pedal; untick it to hear yourself. It detects 55 Hz – 1.5 kHz, i.e. down to a drop-tuned low string. The tuner is off at
every start. Pitch detection runs on its own thread, never in the audio callback.

**Flanger** (BF-2 style, mono, 50/50 mix):

| Knob | Range | What it does |
|---|---|---|
| MANUAL | 0.5 – 10 ms | centre delay of the sweep (low = jet / metallic, high = slow whoosh) |
| DEPTH | 0 – 100 % | how far the delay sweeps around the centre (100 % = 0.1× … 1.9× the centre) |
| RATE | 0.05 – 10 Hz | triangle LFO speed |
| RES | 0 – 95 % | regeneration; low-passed and soft-clipped so it can't run away |

**Phaser** (PH-3 style, mono, 50/50 mix): a cascade of first-order all-pass filters swept by a sine LFO.

| Knob | Range | What it does |
|---|---|---|
| RATE | 0.1 – 10 Hz | LFO speed |
| DEPTH | 0 – 100 % | sweep width around 800 Hz (100 % ≈ 120 Hz … 5 kHz); 0 = static filter |
| RES | 0 – 90 % | feedback around the whole cascade; soft-clipped, so it is bounded |
| STAGE | 4 / 6 / 8 / 10 / 12 | number of all-pass stages = 2 / 3 / 4 / 5 / 6 notches; more stages = deeper, more "liquid" |

```
pedalz --list-devices          show capture / playback devices
pedalz --select reverb            (dev) open this pedal on the right: dist flanger phaser overdrive chorus reverb md2 ml2 jb2 ns2 ac3 ts10 ge7 dyneq amp cab looper tuner
pedalz --amp "Plexi.nam" --cab "4x12.nam"   load an amp and a cabinet at start (--process IN.wav OUT.wav --amp ... --cab ... renders a file through them)
pedalz --press-key F2           (dev) press F1..F4 shortly after start, e.g. with --screenshot to see a shortcut at work
pedalz --list-presets          list the built-in presets;  --preset NAME starts with one
pedalz --probe 3               run the audio path headless for 3 s with the OUTPUT MUTED, print stats
pedalz --period 64             buffer size in frames (default 32 = 1.3 ms; raise to 64 or 128 if you hear crackles)
pedalz --no-realtime           do not ask for real-time priority for the audio thread
pedalz --backend jack          pulse | alsa | jack | null
pedalz --autostart             start audio on launch
```

## Latency

The default is `--period 32`: with PipeWire the device buffer is then **1.3 ms** (`--period 64` = 2.7 ms, `--period 128` = 5.3 ms).
The figure in the status line is the configured buffering, **not** a measured round trip: the iRig's USB and converters add
to it (probably another 2 - 3 ms, I could not measure it without a loopback cable). The effects add a little too: the
distortion's oversampling filters delay the sound by 0.67 ms and the overdrive's by 1.04 ms (measured); the chorus, reverb pre-delay
and the like are delays by design. The DSP itself takes about 0.12 ms per block, so there is nothing to win by optimising the code.

**Real-time priority.** At a buffer this small, any other program getting the CPU at the wrong moment makes a crackle, so the audio
thread asks to run with real-time scheduling. It tries, in order: already real-time; directly (works if your user may use
real-time priorities, e.g. the `audio` group); then through **RTKit**, the system service made for this (it is what PipeWire
does for desktop users), with priority 20. The status line shows the outcome, e.g. `real-time priority 20 (granted by RTKit) [kernel:
SCHED_RR 20]`, or why it stayed at normal priority. A runaway real-time thread cannot freeze the machine: the process is limited to 200 ms of CPU
without sleeping (RLIMIT_RTTIME), after which the kernel stops it. `--no-realtime` turns it off.

If you hear crackles anyway, raise `--period` to 64, then 128. `--backend alsa` talks to the card directly but
only works if PipeWire isn't using it; `--backend jack` needs `pipewire-jack` installed
(`sudo dnf install pipewire-jack-audio-connection-kit-libs`).

## Verification status

- Distortion DSP: `cargo test` checks the Rust output with the original numbers (`Tuning::legacy()`) against the JavaScript DSP sample-for-sample (max error 0); the fitted numbers the pedal now uses are checked against the captures in `tests/mt2model.rs` (5 tests: legacy kept and different from the default, clearly closer to 16+ real captures on a synthetic signal, tone knobs keep 17.8 / 14.2 / 19.7 dB of range and turn the right way, finite and under full scale at the extremes, hiss figure),
  plus stability across the Dist range; ~3% of one core.
- Flanger DSP (`tests/flanger.rs`): with depth 0 it is a true comb filter (notch gain 0.0000 at the predicted
  frequency, +3 dB at the peaks); depth/rate make a steady tone wobble (~7× level swing at depth 100 %, none at 0);
  Res raises the peaks; stays finite and bounded at the extreme settings and rings out in silence; bypass is
  bit-transparent; the output meter reads the end of the chain.
- Audio path: verified on real hardware with `--probe` (iRig HD 2 via PipeWire, 48 kHz, callbacks on schedule at
  periods 256/128/64/32, input signal seen).
- Real-time priority (`tests/realtime.rs` + the real system): the hand-written D-Bus messages are checked (our Hello message is
  byte-identical to the canonical 128-byte one; the RTKit call is well-formed and our parser reads replies and errors). On
  this machine (`ulimit -r` = 0, so no direct access) RTKit granted priority 20, and `ps -L` confirmed it independently (`RR 20` for
  the audio thread). With 16 spinning processes on 8 cores, `--probe 8` at `--period 32` processed 98.8 % of the expected frames with
  real-time priority and 96.0 % without it (one run each, idle is about 99.7 %), so it helps but is not a guarantee.
- GUI: launches and renders on Wayland and XWayland (`--screenshot` renders it to an image).
- Phaser DSP (`tests/phaser.rs`): the notches land exactly where an independent all-pass model predicts (2 / 4 / 6
  notches for 4 / 8 / 12 stages, measured gain < 0.06 at each predicted notch, peaks within 0.08 of the model);
  depth/rate wobble a steady tone (none at depth 0); Res raises the peaks (≈ 1.9x at small signal) and stays bounded;
  switching the stage count mid-note does not click; bypass is bit-transparent.
- Tuner (`tests/tuner.rs`): two stages: McLeod pitch method picks the octave, then the fundamental partial is located
  in the Blackman-windowed spectrum (autocorrelation alone reads up to ~8 cents sharp on strings with inharmonic
  overtones; this removes that). All six strings at 44.1 / 48 kHz, including a weak-fundamental low E: worst error
  0.8 cents; decaying, inharmonic plucks: 0.35 cents (the remainder is the fundamental's own real inharmonic shift);
  detunings of -30..+25 cents with noise: < 3 cents; rejects silence, DC, white noise and sub-gate signals; note names
  and cents sign; mute fades click-free and releases when the tuner is off; the ring buffer + analysis thread pipeline
  detects live and shuts down cleanly.
- Tuner on the real audio path: a synthetic A2 (+12.0 cents) played into a temporary virtual PipeWire device was read
  as `A2 +12.2 cents` through miniaudio + the audio callback (`pedalz --probe 5 --tuner --capture NAME`).
  Your iRig, with nothing played, correctly reported nothing (its noise floor is about -62 dBFS).
- Reordering (`tests/chain.rs`): all 6 orders match a reference chain of the separate effects exactly (max difference 0),
  and every pair of orders sounds different; changing order mid-note produces no click (largest sample step 0.0090 vs 0.0080
  normal; a click would be ~0.4) and lands exactly on the new order; 300 rapid changes stay finite; invalid orders are
  rejected; the order text round-trips. (The test caught a real bug in my first version: the switch landed mid-block, leaving
  a small step during the fade-in. Fixed by splitting blocks at the fade's zero crossing.)
- Presets (`tests/presets.rs`): every preset has valid, in-range values and a valid order; applying then reading back matches;
  capture/save/parse round-trips (and skips garbage lines); input trim is untouched; every preset renders finite and
  non-clipping through the real board; all 18 distortion presets are loudness-matched to -14.0 dBFS rms (+-0.3 dB, a chord at
  your iRig's level, about +7.5 dB over clean; the test caught uneven first drafts: Metal Lead was +12.5 dB, Blues-Rock Drive
  -4 dB); flanger/phaser-only presets are never louder than clean; no two presets sound the same. A hand-written
  `presets.conf` loads and `--preset` finds it. (Bug found while testing: a saved order used to override a preset's order at startup. Fixed.)
- Overdrive (`tests/overdrive.rs`): bypass is bit-exact; bounded to ±1 at maximum settings; harmonic distortion grows with
  drive (0.7 % → 20 % → 37 % at drive 0.05 / 0.6 / 1.0) and the asymmetric clip gives a clear 2nd harmonic (4 % at 0.6); it
  compresses (20× louder input gives 6.8× louder output); TONE removes 22 dB of upper harmonics; LEVEL is monotonic and 0 is
  silent; no DC offset; aliasing of an 11 kHz tone at full drive is 43 dB below the fundamental; ~2 % of one core.
- MT-2 captures (`tests/mt2neural.rs`, 11 tests; the ones that need the real files skip themselves when they are absent): the 19 file names are read as six voicings with their DIST numbers (noon first), DIST picks the nearest capture (2.7 / 4.9 / 6 / 10 at knob 0.3 / 0.45 / 0.6 / 1), single-capture voicings always play it, the capture files are not offered as amp models, without files the engine switch changes nothing (bit for bit); with the files all 19 load, the neural engine is active and differs from the built-in one, every capture stays finite and under full scale on a plucked chord and sits between -16.3 and -6.9 dB rms (printed by the test), moving DIST and VOICING or the engine switch mid-signal produces no larger a step than the settled sound (0.260 against 0.231 and 0.053 against 0.135), bypassed = the dry signal.
- JB-2 captures (`tests/jb2neural.rs`, 10 tests; the ones that need the real files skip themselves when they are absent): clock positions turn into dial fractions (12 / 1200 = 0.5, 130 = 0.65, 3 = 0.8, 7 = 0); the 12 file names are read as a mode and the knob positions of each side (a name without a DRIVE is refused); only the knobs that differ between the captures of a mode pick one; the nearest capture is picked in every mode (drive 0 / 0.55 / 0.62 / 0.75 / 1 pick 12 / 12 / 1:30 / 3 / 3 o'clock for the BD); a mode without a capture has none; LEVEL follows the side heard last; the capture files are not offered as amp models; without files the engine switch changes nothing (bit for bit); with the files all 12 load, each capture is the one selected by its own knob positions, the neural engine is active and differs from the built-in one in all five modes, stays finite and under full scale, switching engine, DRIVE and MODE mid-signal gives no larger a step than the settled sound (0.042 / 0.084 / 0.050 against 0.077), bypassed = the dry signal.
- OD-3 captures (`tests/od3_neural.rs`, 6 tests; the ones that need the real files skip themselves when they are absent): DRIVE maps 0 to 1 onto G1 to G10 (nearest, monotonic); without files, or
  with the switch off, the output equals the built-in engine bit for bit; with the files the two engines differ (largest difference over 0.05), every capture stays finite and under full scale
  at extreme knobs and sits between -8 and +8 dB of the clean guitar (+2.4 dB at G1 to +7.9 dB at G10 on a plucked chord, which is softer than your take); LEVEL 10 / 2.5 give
  +12 / -12 dB; TONE 10 / 0 give +5.8 / -5.8 dB at 3 kHz; switching the engine off and on and moving DRIVE mid-signal produces no click (steepest sample step 0.023 / 0.008 / 0.029 against 0.024 / 0.011 / 0.008 without
  a change; the DRIVE change is a real change of sound) and ends on exactly the level of the new capture; bypass is bit-exact; 6x realtime (17 % of a core, measured with other tests running). I have not listened to it.
- Chorus (`tests/chorus.rs`): bypass is bit-exact; the two voices sit at 9.00 and 12.50 ms; no feedback (nothing rings after
  the taps); depth 0 is perfectly static and depth 1 modulates a steady tone by 8.5 %; level stays within 2.5 dB of the dry
  level; bass at 50 Hz passes at the makeup gain; TONE filters the effect; ~0.3 % of one core.
- Reverb (`tests/reverb.rs`): bypass and mix 0 are bit-exact; measured RT60 matches the DECAY knob within 2 % at four settings
  (a first version came out 21 % short consistently, so it is calibrated), monotonic; PRE-DLY adds exactly 60 ms at 0.5; TONE 0
  makes the late tail 52 dB darker than TONE 1; 12 s of loud noise at maximum settings stays bounded with no level drift;
  bypass lets the tail ring out and afterwards is exactly dry; ~0.3 % of one core.
- Looper (`tests/looper.rs`): recording reproduces exactly on playback (to 1e-6, ends faded) and loops identically; live sound
  is heard on top; overdub = base + new layer, aligned to the loop position; UNDO / REDO / double undo to empty and redo back;
  STOP restarts from position 0; CLEAR; a new recording of a different length after a clear; auto-stop at 60 s; blips under 4 ms
  are ignored; the 8-layer limit; redo history is dropped by a new overdub; loop level (unity at the default, -12 dB at 0.4); the
  sum with a hot live signal never exceeds full scale; a 12-second scripted session of every transport action has no click (the
  strictest check, the largest second difference of the output, is 0.0028; a click would be 0.01+), and the loop through
  the real pedalboard replays the *processed* (distorted) sound to within 0.002. Two things the tests caught: the loop position slipped
  one sample at every undo/redo/stop (fixed), and linear fade ramps left slope corners (fixed with eased ramps).
- Rhythm and trim (`tests/rhythm.rs`, 12 tests):
  - Drum voices: every voice is finite, bounded and decays on its own; none is cut off while still audible (a first version cut
    the crash and ride at 4 s and 2.5 s while they were still 26 - 27 dB above silence, a click; the cut-offs now come at
    -80 dB); accent and ghost notes differ in level (the rim ignored velocity at first); the kick sits at 40 - 75 Hz and the
    closed hat is over 20x quieter than the open hat after 100 ms.
  - Patterns: all 18 are well-formed (lane lengths match the bar, valid characters, none empty, unique names).
  - Timing: every hit lands within one sample of the grid at 60, 91, 120, 133.3 and 240 BPM for 4/4, 3/4, 6/8 and shuffle bars,
    with the right lane and velocity.
  - Loop sync: with the rhythm running, a loop ends on a whole number of bars (3 bars when stopped at 2.3; 1 bar when stopped at
    a quarter bar); a second press closes immediately; with quantize off or without rhythm the loop ends exactly where you pressed.
    The tempo stays locked while the loop exists and is free again after CLEAR. The drums are not recorded into the loop. Across 8
    loop passes the bar-to-bar spacing of the crash stays within 1 sample of the bar length, so a loop wrap does not shift the groove.
    A rhythm started during playback waits for the exact loop start.
  - Trim: on a loop with 0.5 s of silence before and 0.7 s after a note, 1.2 s are removed and the rest equals the original
    sample for sample (max difference < 1e-6); the seam has no click; UNTRIM gives the original back exactly. A fully silent loop
    and a loop with no silence report "nothing to trim"; trimming is refused while recording; a scan is abandoned if you start
    overdubbing. For a 4-bar loop with sound only in bars 2 - 3, trim removes exactly 1 bar from each end and the drums stay in step,
    before and after UNTRIM. (The test found a real bug: with the bar length as a float, 3.0000000000000004 bars rounded up to 4 and
    kept a silent bar; fixed with a tolerance.)
- MD-2 and ML-2 (`tests/md2_ml2.rs`): bypass is bit-exact and silence stays silent; bounded and finite at the extreme settings;
  distortion grows with DIST, and the gain boost takes a quiet note from 8 % to 39 % THD; BOTTOM adds 9.8 dB at 90 Hz; the TONE tilt
  adds 16 dB of upper harmonics; the ML-2's LOW adds 13.5 dB at 98 Hz and HIGH 8.7 dB at 3 kHz; the ML-2 compresses 20x more input
  to about 1x more output; aliasing: the 5th harmonic of a clipped 7.3 kHz tone, which would fold into the band at 11.5 kHz, is 75 dB
  below the fundamental; no DC; the filters have the gains they claim; 0.66 ms latency and about 1.5 % of a core each. Two things
  the tests made me change: both pedals were 7 dB louder than the rest of the board at their default LEVEL (the output gain is now
  6 dB lower), and the MD-2 was already 30 % distorted with DIST at zero (its range now starts lower, at 6 dB).
- Presets with the new pedals: the ten are loudness-matched to the others (-14.5 .. -13.8 dBFS rms on the test chord); an old preset
  file (3 flags/14 knobs, 6 flags/25 knobs or 8 flags/34 knobs) still loads and turns the pedals it predates off; a 10-flag line with the
  old 34 knobs loads too, the missing knobs take their defaults.
- JB-2 and NS-2 (`tests/jb2_ns2.rs`, 17 tests). JB-2: bypass is bit-exact in every mode, silence stays silent, bounded and finite at every
  extreme in every mode; BD alone ignores every AC knob and vice versa (bit for bit), the other modes use both; the two series orders and the
  parallel mode all differ; THD grows with DRIVE on each side and the AC side is the more distorted one (10 % against 2.7 % at drive 3,
  35 % against 21 % at drive 7); BD at minimum drive is a gentle boost (0.3 % THD) and it is dynamic (0.2 % THD on a soft pick, 20 % on a hard
  one, same drive); in BD > AC raising the BD level pushes the AC side from 0 % to 7.7 % THD on a quiet note; TONE opens the upper harmonics
  by 6.8 dB (BD) and 9.8 dB (AC); changing MODE mid-note does not click and lands on the new mode; the 5th harmonic of a clipped 7.3 kHz tone,
  which would alias to 11.5 kHz, is 62 - 88 dB down; no DC; 0.66 ms in every mode; 1.3 - 1.8 % of a core. NS-2: the reduction curve is
  continuous, monotonic and capped at 60 dB; bypass is bit-exact; a note above the threshold passes untouched (< 1e-5); hiss at -75 dBFS
  is cut by 31 dB at a -55 dB threshold while hiss above the threshold is not touched; a higher THRESHOLD reduces a given signal more; a
  quiet hum is 20 dB down 25 ms after a note with the shortest DECAY and 352 ms with a 1 s DECAY (60 dB / 3 would be 337 ms); a note after
  silence is back at full level within 5 ms; with LOOP on, 30 dBFS hiss added by the pedals ahead is cut by 60 dB while the guitar is silent
  and the distorted note passes untouched when the guitar plays, with LOOP off the same hiss keeps it open; MUTE mode silences within 10 ms
  without a click and unmutes; the lamp value is reported; 0.5 % of a core. Three things the tests made me change: the NS-2's first detector
  released over 20 ms, which kept the gate open about 90 ms after a note, so DECAY did not mean what it says (now a 15 ms hold and a 3 ms
  release); the mute ramp was exponential and never reached silence (now a straight 10 ms ramp); the AC TONE (one pole) only moved the treble
  by 4.9 dB, now two poles.
- Upgrading: a settings file from the previous version (with a `gate` value and an eight-name `order`) loads, the `gate` line is dropped on the
  next save and the order becomes ten names; a `presets.conf` with an 8-pedal line still loads (checked with a copy in a scratch config folder).
- The MT-2's noise gate is removed. `tests/parity.rs` compares the MT-2 with the JavaScript version sample by sample: the reference vectors
  (`tests/reference.json`) are now rendered by `test/gen-reference.js` with `NO_GATE=1` (the PWA and iOS versions keep their gate), and the
  Rust output matches them exactly (max difference 0, all four cases).
- AC-3 (`tests/ac3.rs`, 11 tests): bypass is bit-exact in every mode and silence stays silent; bounded and finite at every extreme; the four
  modes differ by more than 3 dB somewhere, and each has the voicing described (Jumbo has more 85 Hz relative to the mids than Standard,
  Enhanced more 8 kHz, the Piezo is 5 dB thinner at 60 Hz and 4 dB up at 1.7 kHz); BODY and TOP go 0 / 5 / 10 in clear steps at their own
  frequencies (Standard: -1.6 / +4.4 / +10.4 dB for BODY, -0.4 / +3.6 / +7.6 dB for TOP) and BODY leaves 8 kHz alone; LEVEL is a quadratic
  gain (+12 dB from 5 to 10, silent at 0); the compressor turns 20 dB more input into 9.6 dB more output (8.2 dB in piezo mode); a sine peaking at -6 dBFS comes out within 1 dB of its input level in all four modes (-1.0 to -0.6 dB), at full scale it is 4.2 to 4.7 dB down (it was 6 and 10 dB before the automatic make-up), at -24 dBFS it is lifted by 9.4 to 11.2 dB; with REVERB
  at 0 there is no tail at all, the tail grows with the knob and is mostly gone after about 2 s; changing MODE mid-note does not click; the
  first output sample of an impulse appears at once (no delay); 0.6 - 0.8 % of a core; the level at 5 to 15 ms into a note sticks out 5.9 dB over the steady level in ENHANCE and about 2 dB in the other modes ("attaque plus franche"). What the tests made me change: the Enhanced air shelf
  was only 2 dB above Standard at 8 kHz, now more. The make-up gain was first a fixed few dB per mode, which made a hot guitar 8 to 10 dB
  quieter than it went in; it is now automatic (see *Level and compression*). Measured on your clean recording (`in.mp3`, 16 s, peaks at
  0 dBFS), the four modes at neutral knobs come out +2.0 dB louder (my chosen calibration, not a measurement of the real pedal). The nine acoustic presets are balanced to +1.8 to +2.1 dB over a chord
  at that level (the preset-loudness test feeds them a chord 6 dB hotter than the other presets' chord for that reason).
- Neural models (`tests/nam.rs`, 10 tests; the ones that need the real files skip themselves when they are absent): a small synthetic network is run
  by `nam.rs` and by a naive whole-signal reference written from the format description (3 and 8 channels, kernels up to 15, dilations up to
  239, LeakyReLU and tanh): the largest relative difference is 8.4e-7; the weight count of every real submodel matches its config exactly
  (1,871 and 12,146 weights); files with the wrong weight count, an unknown version, gating, a second head or another architecture are refused;
  the lite/full choice in a container works; a restored model equals a fresh one bit for bit and rests steadily on silence; the four real models
  at 40 dB apart in level change gain by less than 0.6 dB (Standard -4.1 dB, Jumbo -6.2, Enhance -5.6, Piezo -7.7 on a chord); the AC-3 with
  models is bit-exact in bypass, bounded, equally loud in its four modes within 2.5 dB at LEVEL 5 (measured 1.6), LEVEL 5 to 10 is +12 dB, BODY
  goes -7.9 / +0.1 / +8.1 dB at 85 Hz and TOP -19.6 / -15.6 / -11.6 dB at 2.6 kHz for 0 / 5 / 10; with mode changes the steepest sample step is
  0.028 against 0.019 without; the last of three quick mode requests wins; the slowest 128-sample block (while two models run) takes 1 ms
  of the 2.67 ms it lasts; the full model uses 18 to 22 % of a core. What the tests made me fix: switching to a model that had not been fed
  the signal gave a burst of 1.35 (a click), now it is warmed up on the live signal first.
  On your clean recording the model's output has, unlike my EQ voicing (which can only reshape what is in the input), energy at 8 to 16 kHz
  (23 to 29 dB under the total, where the input has almost none). I have not listened to any of it.
- TS10 (`tests/ts10.rs`, 7 tests; the ones that need the real files skip themselves when they are absent): without model files the built-in circuit plays (the signal changes, is finite, and CAPTURE changes nothing); bypassed it is bit-exact; on a plucked chord the NOON and D10 captures land within 3 dB of the bypassed level (measured +2.0 / +1.9 dB) and
  D9 L3 sits 5.7 dB over NOON; +6 dB at the input gives +3.7 dB at the output; no output ever exceeds full scale at maximum INPUT and LEVEL; LEVEL 10 / 2.5 give +11.7 / -12.0 dB;
  TONE 0 / 10 give +6.0 / -6.0 dB at 150 Hz and -6.0 / +6.0 dB at 3 kHz; changing CAPTURE mid-signal has a steepest sample step of 0.025 against 0.013 without
  and ends at the new capture's level (within 1.5 dB); one model runs at 8x realtime (12.6 % of a core). The four TS10 presets are in the generic
  preset tests (well formed, unique names, distinct, loudness) which run without model files. I have not listened to it, and I have not compared it with a real pedal.
- TS10 built-in circuit (`tests/ts10circuit.rs`, 8 tests, and `tests/ts10model.rs`, 3 tests which skip themselves without the capture files): small-signal gain rises with DRIVE at every frequency (measured at 100 Hz: +5.9 / +15.7 / +22.6 dB for DRIVE 0 / 5 / 10;
  3 kHz: +11.5 / +17.0 / +17.6 dB) and at DRIVE 0 the 1 kHz gain is 11 dB over the 100 Hz one (the mid hump); a loud sine gives a 3rd harmonic that grows with the level (-76 dB quiet, -27 dB loud, relative to the fundamental) and no even harmonics at all
  (symmetric diodes); +12 dB in gives less than +9 dB out; LEVEL 10 is +8.7 dB and LEVEL 0 is silence; TONE 0 / 10 give -9.8 / +9.8 dB at 4 kHz and 0.0 dB at 150 Hz; stable and bounded at full scale square waves and noise at every knob extreme, silent in silence;
  a knob jump does not click; bypassed it is bit-exact; it runs 35x realtime (2.9 % of a core); with the captures the engine switch changes the sound, with the switch off the output is bit-identical to a pedal without captures, switching live in either direction
  does not click (steepest step 0.011 / 0.009 against 0.011 settled), and at the middle knobs the circuit is 0.1 dB from the capture's loudness. The comparison with the captures is the table above. I have not listened to it, and I have not compared it with a real pedal other than through the captures.
- OD-3 fitted numbers (`tests/od3model.rs`, 3 tests; the comparison skips itself without the ten capture files): on a synthetic six-string signal that was not used in the fit, the band-level error to the ten captures is 4.7 dB for the original numbers and 1.4 dB for the fitted ones (every capture better, levels within 0.7 dB); the original numbers are still there (`Tuning::legacy()`), the extremes of DRIVE, TONE and LEVEL stay finite and under full scale. `tests/overdrive.rs` was adapted to the fitted engine (DRIVE 0 is no longer nearly clean: 21 % THD against 35 % at the top; the alias limit at 11 kHz and full drive went from -40 to -35 dB, it measures -37.4 dB).
- AC-3 fitted voicings and ENGINE switch (`tests/ac3model.rs`, 4 tests; two skip themselves without the four captures): on the same kind of signal the error to the captures is 9.1 dB for the original voicings and 4.1 dB for the fitted ones (levels within 2 dB; STANDARD -1.1, JUMBO -1.9, ENHANCED +0.1, PIEZO -0.5); switching the engine on or off while playing makes steps no steeper than the engines themselves (0.77 against 0.78 and 0.21 around the switch to the capture, 0.32 against 0.32 and 0.10 back); with the switch off the output is exactly the voicing alone; -80 dBFS hiss comes out at -58 to -66 dBFS (the +18 dB air shelf; the +40 dB one did not pass the -45 dBFS limit with margin); the extremes stay finite and bounded. `tests/ac3.rs` keeps testing the original voicings (`Tuning::legacy()`).
- JB-2 fitted circuits (`tests/jb2model.rs`, 3 tests; one skips itself without the twelve captures): on the synthetic signal, 2.5 dB for the original numbers and 1.5 dB for the fitted ones over the twelve captures (the exceptions: "JHS-Boss" is still 5.0 dB too quiet and "Parallel" 3.7 dB too loud); all extremes finite and bounded. `tests/jb2_ns2.rs` checks the original behaviour (BD gentle, AC the angrier side) through `Tuning::legacy()` and, for the fitted numbers, that the two sides stay comparable (BD 32 %, AC 36 % THD at DRIVE 3).
- Presets: the loudness test hears the built-in engines (no capture files in its run), so the refits changed three presets: Edge of Breakup (OD-3 LEVEL 8.0 to 6.2), Blues Drive (JB-2 BD LEVEL 4.65 to 6.6) and Piezo Pickup (AC-3 LEVEL 4.9 to 4.4). The REAL-capture engines play these three about 4.4 dB softer, 6.1 dB louder and 1.9 dB softer than before.
- AMP and CAB (`tests/namgen.rs`, 9 tests, `tests/rig.rs`, 10 tests and `tests/ir.rs`, 5 tests; **no real amp or cabinet file was available**, so all of it ran on small synthetic networks with random weights written by the tests):
  the general engine agrees with a naive whole-signal reference written from the format description (standard two-array WaveNet in the old and the new file styles, gated and blended layers, a bottleneck, a head kernel, no layer 1x1, LSTMs of 1 and 2 layers) to better than 2e-5 and 1e-4,
  and with the fast engine of the pedal captures on a model both can run (< 1e-5); the weight count must match exactly and FiLM, grouped, head 1x1, post-stack-head and ConvNet files are refused; `restore_from` gives the state of a fresh copy; a standard-size
  16 + 8 channel WaveNet runs at 4x realtime (27 % of one core). The stage: no model or switched off = the input bit for bit; a model arriving while playing, a model replaced by another, and a model removed all have a steepest sample step
  no larger than the guitar's own (0.0122 against 0.0122 on the test signal; 0.0010 to 0.0012 for the replacement); after unloading the guitar comes back unchanged; AUTO LEVEL turns the model that claims to be 30 dB louder down by exactly 30.00 dB, is ignored when off, and a file without a loudness is left alone;
  switching ON passes the guitar while the model warms up and does not click; no model is used at 44.1 kHz; a bad file keeps the previous model and reports the error; the folder listing leaves out the AC-3, TS10 and OD-3 files; in the whole board both stages are bit-transparent when off, each changes the sound when on, and a preset (Clean) leaves them as they are.
  Impulse responses: the filter equals a direct convolution (1 to 2047 taps, < 1e-5), a delayed click is delayed exactly, WAV files at 44.1 and 96 kHz come out at the right sample (480 and 240) with their gain, the same smooth filter recorded at 48, 44.1 and 96 kHz has the same DC gain (0.610 / 0.610 / 0.605), long files are cut to 4096 taps, a stereo file plays its first channel, a silent or invalid file is refused, AUTO LEVEL brings a x0.5 IR to x1.00 and leaves it at x0.50 when off, the CAB list shows WAV files in sub-folders (an IR pack) and the AMP list does not, 4096 taps cost 2.6 to 3.7 % of one core. **No real IR pack was available** (the pack you linked needs a TONE3000 download).
  `--process` with `--amp` / `--cab` was run end to end on synthetic files (a missing file exits with an error). **Not verified:** any real amp or cabinet capture (so whether *your* files load, how they sound, and what level AUTO LEVEL gives); the file dialog,
  the model list, the *(none)* entry and the switches in a live window (only the rendering of both panels and cards was inspected); the real-time behaviour with the audio running and a model being loaded (the stage is tested block by block, offline); no listening.
- GE-7 (`tests/ge7.rs`, 8 tests): every one of the seven sliders gives +15 / +7.5 / -7.5 / -15 dB at its own centre (within 0.15 dB) and less than 1 dB three octaves away; LEVEL is a plain +-15 dB gain (within 0.05 dB at 100 Hz, 1 kHz and 6.4 kHz); every slider flat and the pedal on returns the input unchanged (difference 0), off it is bit-exact even with every slider at an extreme; the curve drawn on the screen matches the audio to 0.1 dB at 11 frequencies; throwing three sliders at once mid-note gives a steepest sample step of 0.0177 against 0.0178 once settled, and switching on and off with all sliders at +15 dB gives no step larger than the boosted tone's own (0.1062); it ends bit-exact; with 6.4 kHz at -15 dB and 3.2 kHz at -10 dB the notes 110 to 659 Hz move by less than 0.4 dB and the 5 kHz part of a test signal drops to 0.22 of its level in the whole board (0.0459 to 0.0103); about 1,000 times realtime (0.09 % of a core). The old order, preset and knob-count formats (12 names and flags, 54 knobs) load with the GE-7 first, off and flat (`tests/chain.rs`, `tests/presets.rs`). The panel and the card were rendered and inspected; `--process` with `geBypass=0 ge6400=0 ge3200=0.17` was run end to end on a test file (off: identical to the input; on: 2 to 4 kHz -9.6 dB, 4 to 9 kHz -15.9 dB). **Not verified:** dragging the sliders in a live window (only the rendering), and above all whether it cures *your* finger noise: no real guitar recording was available and nothing was listened to.
- Dynamic EQ: see the *Measured* paragraph of its section above (`tests/dyneq.rs`, 11 tests). The old order, preset and knob-count formats (13 names and flags, 62 knobs) load with it right after the GE-7, off, with default knobs (`tests/chain.rs`, `tests/presets.rs`). The panel (with made-up levels from `--demo-dyneq`: the real ones need audio) and the card were rendered and inspected. **Not verified:** the knobs in a live window, the level bars with real audio (the numbers they would show were only tested through the values the audio thread publishes), and above all whether it helps with your finger noise: nothing was listened to and no recording of a guitar was available.
- Whole board: with all fourteen effects on and the looper overdubbing, about 9.5 % of one core (measured alone; the test only demands < 20 %
  because the tests of a binary run in parallel); 20,000 random orders out of 10! = 3,628,800 and 2,000 random order strings round-trip,
  and 12 sampled orders (with the GE-7 in them) match a hand-built reference chain exactly (max difference 0).
  Memory: the loop buffers are reserved but only touched when used (8 MB resident when idle).
- Layout: rendered and inspected (preview cards for the fourteen pedals, selected-pedal outline, each pedal's panel on the right, the tuner and RC-5 panels, the minimum 1060 px window). The cards and the panels draw their knobs from one shared list, so they cannot disagree.
- **Not verified:** clicking the cards, the up / down arrows and *Reset order* in a live window (only rendering was checked; the reorder logic itself is covered by `tests/chain.rs`), the rhythm and TRIM buttons, TAP TEMPO, the pattern list and the transport buttons, the preset controls and the `<` / `>` buttons in a live window (rendering and the engine
  were tested, not the clicks); how the drums, the new effects (including the JB-2 and NS-2) or the presets *sound* (no listening; the drum voices are simple synthesis and may not please you), tap tempo with a real hand; the preset dropdown, Save and Delete buttons in a live window (rendering and the file logic were tested,
  not the clicks); how any preset *sounds*; clicking the `<` / `>` buttons in a live window (only the rendering and the engine were tested); a real guitar through the iRig into the tuner (no guitar was playing during my tests), listening to the processed sound (so the *musical* voicing of the flanger and phaser, e.g. sweep
  ranges and how they sit behind the distortion, is untested by ear), interactive knob dragging, and glitch-free playback at the
  smallest periods. I deliberately avoided playing audio into your headphones while testing.
