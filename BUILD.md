# Building and installing Pedalz

This page explains, step by step, how to turn the Pedalz folder you were given into a program you can open from your applications menu. You do it **once** (and again when you get a newer version).

No programming knowledge is needed. You will copy a few lines into a **terminal**, the text window where you type commands. Each line below is shown in a grey box: type or paste it, then press **Enter**.

> **Why is there a "build" step at all?** Pedalz is shared as its recipe (the source code), not as a ready-made program. "Building" means letting the computer cook the program from the recipe. It takes a few minutes and you can do other things meanwhile.

---

## What you need

- A computer running **Linux** with an internet connection (only for the first build).
- About **4 GB of free disk space** (the build tools are downloaded once and kept for faster rebuilds).
- A tool called **Podman** (or **Docker**). It runs the build inside a sealed box, so nothing else gets installed on your computer. This is the easy way, and the one this page describes.

You do **not** need to install a programming language, and you do not need administrator rights except to install Podman itself.

## Step 1. Open a terminal

- On GNOME (Fedora, Ubuntu): press the **Super** key (the one with the Windows logo), type `terminal`, press Enter.
- Or look for "Terminal", "Konsole" or "Console" in your applications menu.

## Step 2. Install Podman (skip it if you already have Podman or Docker)

Choose the line for your Linux, paste it, press Enter, and type your password when asked (nothing shows while you type a password: that is normal).

| Your Linux | Command |
|---|---|
| Fedora | `sudo dnf install podman` |
| Ubuntu, Debian, Linux Mint | `sudo apt install podman` |
| Arch, Manjaro | `sudo pacman -S podman` |
| openSUSE | `sudo zypper install podman` |

To check that it works, type `podman --version`. You should see a version number.

## Step 3. Go to the Pedalz folder

The Pedalz folder is the one that contains the files `build-in-container.sh`, `install.sh` and this `BUILD.md`. In the terminal, move into it with `cd` followed by its path. For example, if it is in your Documents folder:

```
cd ~/Documents/pedalz
```

(Tip: you can type `cd ` with a space, then drag the folder from your file manager into the terminal window: the path is written for you.)

To check you are in the right place, type `ls`. You should see `build-in-container.sh` in the list.

## Step 4. Build

```
./build-in-container.sh
```

What happens: the build tools are downloaded the first time (this can take several minutes), then Pedalz is **tested** (a few hundred small checks, which takes a few more minutes), then built. At the end you see a line starting with `built:`. The program is now in the `dist` folder, as `dist/pedalz`.

- If you see *"Permission denied"*, type `chmod +x build-in-container.sh install.sh` and try again.
- If you are in a hurry and just want the program, skip the checks: `./build-in-container.sh build`.
- If the checks report a failure, do not install: copy the last lines and send them to whoever gave you Pedalz.
- Later builds are much faster, because the downloaded tools are kept (in `~/.cache/pedalz-build`).

## Step 5 (optional). Add the real pedal sounds, amps and cabinets

Pedalz works without any extra file. If you want the **real recordings of the pedals**, the **amps** or the **cabinets** (see section 9 of `README.md` for what to download and the licence), put the downloaded `.nam` files **before the next step** in a folder called `models` inside the Pedalz folder:

```
models/                   ← the pedal recordings (.nam files), as downloaded
models/amps/              ← amp files (.nam)
models/cabs/              ← cabinet files (.wav or .nam)
```

Create the folders if they are not there yet. Never share these files with others: their licence forbids it. Pedalz keeps them out of everything it makes, and so should you.

## Step 6. Install

```
./install.sh
```

This puts Pedalz in your personal space (no administrator rights needed):

- the program in `~/.local/bin/pedalz`,
- an entry **Pedalz** in your applications menu, with its icon,
- a copy of the files of your `models` folder (recordings, amps and cabinets, sub-folders included) in `~/.config/pedalz/models`.

Then open your applications menu and start **Pedalz**. (If the entry does not show up straight away, log out and in again.)

If you prefer, you can also start it from the terminal with `pedalz` (or `~/.local/bin/pedalz` if the first form is not found), or without installing at all with `./dist/pedalz`.

---

## Getting a newer version

1. Replace the Pedalz folder with the new one (keep your own `models` folder: copy it over).
2. Do Step 4 and Step 6 again.

Your settings and your own presets live in `~/.config/pedalz/` and are not touched.

## Removing Pedalz

```
rm ~/.local/bin/pedalz ~/.local/share/applications/pedalz.desktop ~/.local/share/icons/hicolor/512x512/apps/pedalz.png
```

This removes the program, the menu entry and the icon. Your settings, presets and model files stay in `~/.config/pedalz/` (delete that folder too if you want everything gone).

---

## If you hear crackles

The program asks the audio system for a very small buffer to keep the sound fast. If your computer is busy, you may hear crackles. Start Pedalz from a terminal with a bigger buffer:

```
pedalz --period 64
```

If it still crackles, try `--period 128`. (The default is 32.) The larger the number, the safer the sound and the slightly later it arrives.

To make your menu entry always use it, open `~/.local/share/applications/pedalz.desktop` in a text editor and change the line `Exec=pedalz` into `Exec=pedalz --period 64`.

Other options, if needed: `--backend alsa` talks to the sound card directly (only works if nothing else is using it), `--no-realtime` turns off the request for priority, `--list-devices` lists your audio devices, and `pedalz --help` shows everything.

## If the build fails

| What you see | What to do |
|---|---|
| `podman: command not found` | Step 2 was not done (or the terminal was open before the install: close it and open a new one). |
| `Permission denied` on a `.sh` file | `chmod +x build-in-container.sh install.sh` |
| `no space left on device` | Free some disk space (the build needs a few GB), then run Step 4 again. |
| A very long wait at the start | Normal the first time: the build tools are being downloaded. |
| Errors about a network or registry | Check your internet connection and run Step 4 again. |
| Something else | Copy the last 20 lines of the terminal and send them to whoever gave you Pedalz. |

---

## Without the container (advanced)

If you already have the Rust toolchain (`rustup`), you can build directly:

```
cargo build --release
./install.sh
```

No extra development packages are needed: the audio and window libraries are loaded when the program runs. To run it you need a desktop with OpenGL and PulseAudio or PipeWire (any recent Linux desktop). The **Browse…** button in the AMP and CAB pages needs the `zenity` tool (GNOME has it).

## For people who work on the code

- Run only some of the checks: `TEST_ARGS="--test ts10" ./build-in-container.sh test` (one test file). Do not add `--` to `TEST_ARGS`.
- Only one container build at a time: two at once disturb each other's files.
- Process a recording through the whole board without a window or a sound card: `dist/pedalz --process IN.wav OUT.wav --preset "Heavy Metal Rhythm"` (add `--set key=value` to change knobs; `pedalz --help` lists the keys' format).
- A picture of a window without opening one: `dist/pedalz --select ac3 --screenshot shot.ppm --size 1800x1020` (use a scratch `XDG_CONFIG_HOME` so your real settings are not used).
- The files of the pedal recordings are never part of the repository or of `dist/`: `.gitignore` keeps `models/*.nam`, `models/amps/` and `models/cabs/` out.
- Where things are written down: `README.md` (guide for players), `TECHNICAL.md` (how each pedal works, what was measured and what was not), `CLAUDE.md` (notes for the assistant working on the code: conventions, places to change together).
- The tools that tune the built-in pedals to the recordings are in `examples/` (`mt2fit.rs`, `ts10fit.rs`, `od3fit.rs`, `ac3fit.rs`, `jb2fit.rs`); `TECHNICAL.md` and `CLAUDE.md` explain how to run them.
