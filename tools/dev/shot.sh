#!/usr/bin/env bash
# usage: shot.sh out.png [frames] [keys]   (keys: w a s d c t f k r 2 3 4 5 6, T (key T), E (Enter), space; BIN=editor for the editor, ARGS="harbour" its arguments)
# Builds the app with the `shot` feature (the hook, `src/shot.rs`) and renders headless
# with Xvfb and Mesa's software Vulkan (lavapipe), both from the nixpkgs pinned in
# flake.lock (fetched on first use).
# The shot always plays on a server (the game's own unless JOIN): there's no offline mode.
if [ -n "${OFFLINE+x}" ]; then
  echo "shot.sh: there is no OFFLINE mode: shots play on the game's own server (TRAFFIC=0 for no traffic; TRIM, UNFIT, FIT, FITIDS work there)" >&2
  exit 1
fi
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$REPO" || exit 1
REV=$(grep -A6 '"nixpkgs": {' flake.lock | grep '"rev"' | head -1 | cut -d'"' -f4)
pkg() { nix build --no-link --print-out-paths "github:NixOS/nixpkgs/$REV#$1"; }
MESA=$(pkg mesa)
XVFB=$(pkg xvfb-run)
# Playing alone keeps the car in the data folder: a fresh one each shot (or DATA=dir).
DATA="${DATA:-$(mktemp -d)}"
export VK_ICD_FILENAMES=$(ls $MESA/share/vulkan/icd.d/lvp_icd*.json | head -1)
XDG_DATA_HOME="$DATA" CAR_SIM_TRUST_PLACEMENTS=1 SHOT="$1" FRAMES="${2:-120}" KEYS="$3" nix develop -c $XVFB/bin/xvfb-run -a -s "-screen 0 1280x720x24" env CARGO_TARGET_DIR="$REPO/target/sandbox" cargo run --features shot --bin "${BIN:-car-sim}" -- $ARGS 2>&1 | grep -vE "^\s*$" | grep -iE "error|panic|warn|^WHEEL" | grep -v "Git tree"
