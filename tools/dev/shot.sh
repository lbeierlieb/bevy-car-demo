#!/usr/bin/env bash
# usage: shot.sh out.png [frames] [keys]   (keys: w a s d e c b m r, f (the key 1), 2 3 4 5 6, E (Enter), anything else Space; BIN=editor for the editor, ARGS="harbour" its arguments)
# Builds the app (and the server) with the `shot` feature (the hook, `src/shot.rs`) and
# renders headless with Xvfb and Mesa's software Vulkan (lavapipe), both from the nixpkgs
# pinned in flake.lock (fetched on first use).
# The game always plays on a server: unless JOIN (or MENU=1), a server of the shot's own
# (`local-server.sh`: the map split once into target/local-map and served over HTTP)
# with the repo's shops and events, one player kept in the shot's data folder, TRAFFIC
# cars of traffic (none with PARKED or LINEUP unless given); stopped when the shot ends.
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$REPO" || exit 1
if [ -z "${CAR_SIM_DEV_SHELL:-}" ]; then
    CAR_SIM_DEV_SHELL=1 exec nix develop "$REPO" -c bash "$REPO/tools/dev/shot.sh" "$@"
fi
REV=$(grep -A6 '"nixpkgs": {' flake.lock | grep '"rev"' | head -1 | cut -d'"' -f4)
pkg() { nix build --no-link --print-out-paths "github:NixOS/nixpkgs/$REV#$1"; }
MESA=$(pkg mesa)
XVFB=$(pkg xvfb-run)
export CARGO_TARGET_DIR="$REPO/target/sandbox"
BIN="${BIN:-car-sim}"
# FEATURES="shot,profile": build with those (a Tracy client, see "Profiling (Tracy)").
FEATURES="${FEATURES:-shot}"
OWN_SERVER=
if [ "$BIN" = car-sim ] && [ -z "${JOIN:-}" ] && [ -z "${MENU:-}" ]; then
    OWN_SERVER=1
fi
BINS=(--bin "$BIN")
[ -n "$OWN_SERVER" ] && BINS+=(--bin server)
if ! built=$(cargo build --profile release-dev --features "$FEATURES" "${BINS[@]}" 2>&1); then
    grep -vE "^\s+(Compiling|Building)" <<<"$built" | tail -40
    exit 1
fi

# The server keeps the player's cars in the data folder: a fresh one each shot (or DATA=dir).
DATA="${DATA:-$(mktemp -d)}"
export CAR_SIM_TRUST_PLACEMENTS=1
if [ -n "$OWN_SERVER" ]; then
    source "$REPO/tools/dev/local-server.sh"
    trap local_down EXIT
    trap 'exit 143' TERM INT
    if [ -n "${PARKED:-}${LINEUP:-}" ]; then traffic=0; else traffic=""; fi
    traffic="${TRAFFIC:-$traffic}"
    local_up "$CARGO_TARGET_DIR/release-dev/server" --shops assets/shops.cfg \
        --events assets/events.cfg --travel assets/travel.cfg --map-players all --chat off \
        --alone "$DATA/car-sim/alone.db" ${traffic:+--traffic "$traffic"} \
        ${WEATHER:+--weather "$WEATHER"} ${CATALOGUE:+--catalogue "$CATALOGUE"} || exit 1
    export JOIN="$LOCAL_JOIN"
    export CAR_SIM_INSECURE=1
fi
export VK_ICD_FILENAMES=$(ls $MESA/share/vulkan/icd.d/lvp_icd*.json | head -1)
XDG_DATA_HOME="$DATA" SHOT="$1" FRAMES="${2:-120}" KEYS="$3" \
    $XVFB/bin/xvfb-run -a -s "-screen 0 1280x720x24" cargo run --features "$FEATURES" --bin "$BIN" -- $ARGS 2>&1 |
    grep -vE "^\s*$" | grep -iE "error|panic|warn|^WHEEL" | grep -v "Git tree"
if [ -n "$OWN_SERVER" ]; then
    grep -iE "error|panic" "$LOCAL_LOGS/server.log" | sed 's/^/server: /'
fi
true
