#!/usr/bin/env bash
# Installs pedalz for the current user (no root): ~/.local/bin, launcher entry and icon.
set -euo pipefail
cd "$(dirname "$0")"
bin="dist/pedalz"
[[ -x "$bin" ]] || bin="${CARGO_TARGET_DIR:-target}/release/pedalz"
[[ -x "$bin" ]] || { echo "No binary yet. Run ./build-in-container.sh (or: cargo build --release) first." >&2; exit 1; }
install -Dm755 "$bin" "$HOME/.local/bin/pedalz"
install -Dm644 pedalz.desktop "$HOME/.local/share/applications/pedalz.desktop"
install -Dm644 icon-512.png "$HOME/.local/share/icons/hicolor/512x512/apps/pedalz.png"
# the neural models and impulse responses, if you put them in ./models (see BUILD.md and README.md: the pedals' recordings, and the amps/ and cabs/ folders, sub-folders included):
# the installed program looks in ~/.config/pedalz/models
while IFS= read -r -d '' f; do
    install -Dm644 "$f" "${XDG_CONFIG_HOME:-$HOME/.config}/pedalz/$f"
done < <(find models -type f \( -iname '*.nam' -o -iname '*.wav' \) -print0 2>/dev/null)
command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true
echo "Installed. Launch 'Pedalz' from your app menu, or run: pedalz"
