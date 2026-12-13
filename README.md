# Pedalz

A guitar pedalboard for your Linux computer. Plug your guitar into an audio interface (made and tested with the **iRig HD 2**), put on headphones, and play through a whole board of pedals, an amp and a cabinet, with a tuner and a loop station built in.

- **Fourteen pedals** you can switch on and reorder: distortions, overdrives, an acoustic-guitar simulator, an equalizer, a noise suppressor, chorus, flanger, phaser and reverb.
- **An amp and a cabinet** that load the free sound files people share online.
- **A tuner**, and a **loop station** with a built-in drum machine.
- **More than fifty ready-made sounds** (presets) for clean, rock, metal and acoustic playing, and you can save your own.
- Several pedals can use **recordings of the real pedals**, for a sound closer to the real thing (optional, see "Real pedal sounds").

Nothing here needs an internet connection once it is installed.

> Installing Pedalz (a one-time job) is explained step by step in **`BUILD.md`**. This guide starts from the moment Pedalz is installed.

---

## 1. What you need

- A computer running Linux (Pedalz was made on Fedora with the GNOME desktop).
- Your guitar and an audio interface. The iRig HD 2 is found automatically; other interfaces work too.
- **Headphones plugged into the interface's output**, not into the computer. This keeps the sound as fast as possible (see the tips at the end).

## 2. The first time

1. Plug the guitar into the interface, and the interface into the computer's USB port.
2. Open **Pedalz** from your applications menu.
3. Check that your interface is chosen next to **Input** and **Output** at the top (it is chosen for you when it is plugged in).
4. Press the orange **Power on** button.
5. Play. Watch the **IN** bar: if it turns red, turn the **gain** knob on your interface down a little. The **OUT** bar shows what you send to your headphones.

Everything you set is remembered for next time: your last preset, the order of the pedals, your saved sounds.

## 3. The screen

- **On the left**, the list of everything the sound goes through, from the guitar at the top to the output at the bottom. Each little card shows a pedal, a light (lit = on), and its knobs. You can only *look* at the cards; to change something, click a card.
- **On the right**, the pedal you clicked, large, with its knobs and its **ON / OFF** footswitch. Click the footswitch (or drag a knob up or down) to play with it. Double-click a knob to put it back to its normal position. The mouse wheel also turns knobs.
- **Above the meters, the "Active flow" line** shows the path of your sound right now, as small coloured tags: *Guitar › pedal › pedal › … › Out*. Only the pedals that are switched on appear. Click a tag to open that pedal.
- **The presets bar** (see below) sits under the meters.

### Changing the order of the pedals

On a pedal's card on the left there are two small arrows: **up** moves it closer to the guitar, **down** moves it closer to the output. The order matters a lot: a distortion before a phaser does not sound like a distortion after it, so try both. *Reset order* puts everything back as it was. The tuner, the amp, the cabinet and the loop station have a fixed place.

## 4. Presets

A preset is a complete sound: which pedals are on, where every knob is, and the order.

- Choose a **style** in the first box (Clean & ambient, Rock, Metal, Song-inspired, Acoustic, and *My presets* once you have saved one), then a preset in the second box. The **<** and **>** buttons step through the list.
- Move any knob and the bar says "(modified)". **Save current sound** keeps your version under a name you type (the same name replaces the old one). **Delete** removes one of *your* presets.
- **Shortcuts F1 to F4**: the keys work anywhere in the window. **F1** always loads **Clean** (everything off), which is a handy panic button. F2, F3 and F4 load the presets you assign with the little *set* boxes.
- Presets do not change the input trim, the tuner, the amp or the cabinet: those depend on your guitar and your setup.

If your guitar is noisy, switch on the **NS-2 noise suppressor** with the high-gain presets.

## 5. The pedals

The knobs go from 0 to 10 unless the pedal shows other units. "Dist" and "gain" mean how much the sound is pushed into distortion.

### Overdrives and distortions

| Pedal | What it is for | Main knobs |
|---|---|---|
| **OD-3 Overdrive** | A warm, dynamic overdrive: plays clean when you pick softly, bites when you dig in. | DRIVE, TONE, LEVEL |
| **TS10 Tube Screamer** | The classic mid-heavy "screamer" drive, great to push an amp or for blues and rock. | DRIVE, TONE, LEVEL |
| **JB-2 Angry Driver** | Two overdrives in one box: the gentler **Blues Driver (BD)** and the harder **Angry Charlie (AC)**. Use one alone, one in front of the other (the first pushes the second), or both side by side. | MODE, and for each side: DRIVE, TONE, LEVEL |
| **MT-2 Distortion** | Heavy, scooped metal distortion with a three-band equalizer and a sweepable middle. | LEVEL, HIGH, MID, LOW, MID FREQ, DIST |
| **MD-2 Mega Distortion** | Modern, tight, very heavy distortion with a big low end, and a gain boost for solos. | LEVEL, TONE, BOTTOM, DIST, GAIN BOOST |
| **ML-2 Metal Core** | The heaviest of them all: a sharp, aggressive attack for rhythm and lead. | LEVEL, LOW, HIGH, DIST |

The JB-2's light shows which side is playing, like on the real pedal: **blue** for the Blues Driver, **red** for the Angry Charlie, **purple** when both play. The knobs of a side that is not in use are greyed.

### Tone shaping

| Pedal | What it is for | Main knobs |
|---|---|---|
| **GE-7 Equalizer** | Seven sliders from deep bass to treble, plus an overall level. *FLAT* puts all the sliders back to the middle. It is the first pedal by default, so it shapes the guitar before everything else. | seven sliders, LEVEL |
| **Dynamic EQ** | Three bands that only turn up or down **while their part of the sound is loud**. Good for taming a harsh note or a squeal without dulling the rest. | for each band: FREQ, THRESHOLD, GAIN (and ATTACK, RELEASE) |
| **NS-2 Noise Suppressor** | Quiets the hiss and hum between notes without cutting your notes short. In **Mute** mode its switch silences the sound completely (handy between songs). | THRESHOLD, DECAY, MODE |

To set the NS-2: start with THRESHOLD at its lowest, then turn it up until the noise disappears when you stop playing.

### Acoustic

**AC-3 Acoustic Simulator** makes an electric guitar sound like an acoustic one. Choose the **MODE**: *Standard* (a regular steel-string guitar), *Jumbo* (bigger, deeper), *Enhanced* (a sharper attack) or *Piezo* (the thin, quacky sound of an under-saddle pickup). **BODY** and **TOP** shape the body and the brightness (5 = the sound as designed), **REVERB** adds room, **LEVEL** sets the volume. It sits first in the chain, because it should hear the guitar before anything else.

### Modulation and space

| Pedal | What it does | Main knobs |
|---|---|---|
| **CH-1 Chorus** | Thickens the sound, as if two guitars played together. | RATE, DEPTH, TONE, LEVEL |
| **BF-2 Flanger** | The "jet plane" swoosh. | MANUAL, DEPTH, RATE, RES |
| **PH-3 Phaser** | A softer, swirling sweep. | RATE, DEPTH, RES, STAGE |
| **RV-6 Reverb** | Adds a room, a hall or a plate around the sound. | DECAY, PRE-DLY, TONE, MIX |

## 6. Amp and cabinet

After the pedals come an **AMP** and a **CAB** (cabinet). Both are loaded from files you choose while Pedalz is running, so they are completely up to you.

- **AMP**: a file of type **.nam** (a "Neural Amp Modeler" capture of a real amp).
- **CAB**: a **.wav** file (an "impulse response", the sound of a real speaker cabinet and microphone) or a **.nam** file.

Many are shared for free on **tone3000.com**. Put the amp files in the `amps` folder and the cabinet files in the `cabs` folder of your `models` folder (see "Where the files go" in section 9), or press **Browse…** and pick a file anywhere on your computer. Choose "(none)" to take one out. You can change the file while you play without clicks.

The amp has **INPUT** (how hard you push it: it distorts more the louder it is hit) and **LEVEL**. The cabinet has **LEVEL** and **AUTO LEVEL**, which keeps the volume similar when you switch between files. They start switched off: click the footswitch on the AMP and CAB pages to use them.

Use these files as the licence of each one allows. Most ask you not to share them with others.

## 7. The tuner

Open the tuner card, press **ON**, and play a string. You see the note, how far off it is, and a gauge: **green** is in tune. **REF A4** sets the reference pitch (440 Hz normally). By default the sound is muted while the tuner is on, like a tuner pedal; untick *Mute output while tuning* if you want to keep hearing yourself. It is off every time you start Pedalz.

## 8. The loop station (RC-5)

It records what you play, then plays it back while you add more on top. It always comes last in the chain, so the loop contains your pedals' sound.

1. Press the footswitch once to **start recording**.
2. Press it again to **close the loop**: it starts playing.
3. Press again to **overdub** (add a layer), and again to go back to simply playing.

Buttons: **STOP** (back to the start), **UNDO** (remove the last layer), **REDO** (bring it back), **CLEAR** (erase all), **TRIM** (cut the silence at the start and end), and **LOOP LEVEL** for the volume of the loop. You can stack up to 8 layers in a loop of up to a minute.

### Drums

The second panel is a **drum machine** with 18 patterns (metronome click, rock, metal, funk, disco, hip-hop, reggae, bossa nova, blues shuffle, jazz swing, ballad, waltz). Press **START RHYTHM**, choose a pattern with **<** and **>**, set the **TEMPO** (or tap it with **TAP TEMPO**), and the **VOLUME**. The drums are not recorded in your loop: you can stop them without touching the loop. Start the drums first, then press record, and the first bar of the drums is the start of your loop.

## 9. Real pedal sounds (optional)

Several pedals can use **recordings of the real pedals** instead of Pedalz's own imitation. On those pedals' pages, an **ENGINE** switch chooses between **BUILT-IN** (Pedalz's own sound, always available) and **REAL** (the recording of the real pedal, closer to the original, but it needs its files and uses more of the computer).

Pedals that can use real recordings: **AC-3, OD-3, TS10, JB-2 and MT-2**. If a pedal's files are not found, the pedal quietly uses its built-in sound, and its page tells you.

With the real recordings, a few knobs work a little differently: for example, on the OD-3 the DRIVE knob jumps between ten recorded positions instead of sliding, and the TS10 offers three recorded settings to choose from. The page of each pedal says what its knobs do.

### Where to get the files

The recordings are shared by their makers on **tone3000.com**. Search for:

| Pedal | What to look for |
|---|---|
| AC-3 | "BOSS Acoustic Simulator AC-3" (four files, one per mode) |
| OD-3 | "Boss OD-3" (ten files, G1 to G10) |
| TS10 | "Ibanez TS10" (three files) |
| JB-2 | "JB-2" (twelve files) |
| MT-2 | "BOSS Metal Zone MT-2" (many files) |

**Please respect their licence.** You can use them in Pedalz and publish what you record with them, but **you may not give or upload the files to others**. That is why Pedalz does not include them: everyone downloads their own copy.

### Where the files go

Put the downloaded `.nam` files, as they are (don't rename or unzip them into sub-folders), in the folder **`models`** inside the folder **`.config/pedalz`** of your home folder, that is `.config/pedalz/models`. If that folder does not exist yet, create it. (`.config` is a hidden folder: in your file manager, press **Ctrl + H** to show hidden folders.) Amps go in `models/amps` and cabinets in `models/cabs`.

If you built Pedalz yourself, you can also put the files in the `models` folder inside the Pedalz project folder and run the install step of `BUILD.md` again: it copies them for you.

Close and open Pedalz again. A pedal's page says how many of its files were found.

## 10. If something is wrong

| Problem | What to try |
|---|---|
| **No sound** | Is **Power on** pressed? Are your headphones in the **interface's** output? Is the right interface chosen next to Input and Output (the round arrow beside them looks for devices again)? Is any pedal switched off that should be on (check the Active flow line)? Press **F1** for the clean sound. |
| **The IN bar goes red** | Turn the **gain** knob of your interface down. |
| **Crackles or dropouts** | Close other heavy programs (browsers with many tabs, video). If it persists, ask whoever installed Pedalz to raise the audio buffer size (`BUILD.md` explains how). |
| **A lot of hiss with distortion** | Switch the **NS-2** on, and turn its THRESHOLD up until the hiss disappears. |
| **My interface is not listed** | Unplug it, plug it in again, then press the round arrow beside the Output box. |
| **A pedal sounds different from the real one** | Pedalz imitates; only the "REAL" sounds are recordings of real pedals, and only at the knob positions that were recorded. |
| **The sound is late** | Use headphones plugged into the interface (not the computer), and make sure the interface's own "direct monitoring" is off if you hear an echo of yourself. |

### Starting over

If you want to wipe your settings and your own presets, close Pedalz and delete the folder **`.config/pedalz`** in your home folder (the downloaded `models` files inside it are in that folder too; move them out first if you kept them there).

If you used the earlier version of this program, called **mt2pedal**, your presets and settings are copied over automatically the first time Pedalz starts. Nothing is deleted from the old folder.

---

*Pedalz imitates the sound of well-known pedals for personal use. Brand and product names belong to their owners and are used only to say what each pedal is inspired by. For the technical details (how each pedal works, what was measured, what is approximate), see `TECHNICAL.md`.*
