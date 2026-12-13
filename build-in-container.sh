#!/usr/bin/env bash
# Builds (and tests) pedalz inside a Rust container, so nothing needs installing on the host.
# Usage: ./build-in-container.sh [test|build|all]   (default: all)  ->  dist/pedalz      TEST_ARGS="--test reverb" narrows the tests
set -euo pipefail
cd "$(dirname "$0")"
step="${1:-all}"
cache="${XDG_CACHE_HOME:-$HOME/.cache}/pedalz-build"
old_cache="${XDG_CACHE_HOME:-$HOME/.cache}/mt2pedal-build"          # the cache of the program's former name: reuse it instead of downloading everything again
[[ -d "$old_cache" && ! -e "$cache" ]] && mv "$old_cache" "$cache"
mkdir -p "$cache/registry" "$cache/target" dist
engine="$(command -v podman || command -v docker)"
cmds=""
[[ "$step" == test  || "$step" == all ]] && cmds+="cargo test --release --no-fail-fast ${TEST_ARGS:-} -- --nocapture && "
[[ "$step" == build || "$step" == all ]] && cmds+="cargo build --release && cp /cache/target/release/pedalz /src/dist/pedalz.new && mv -f /src/dist/pedalz.new /src/dist/pedalz && "
"$engine" run --rm \
  -v "$PWD":/src:Z -v "$cache/registry":/usr/local/cargo/registry:Z -v "$cache/target":/cache/target:Z \
  -w /src -e CARGO_TARGET_DIR=/cache/target -e CARGO_TERM_COLOR=never \
  docker.io/library/rust:latest bash -c "${cmds}true"
[[ -f dist/pedalz ]] && echo "built: $PWD/dist/pedalz"
