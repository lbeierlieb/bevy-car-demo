#!/usr/bin/env bash
# usage: run-local.sh [server options…]   (e.g. --traffic 0, --day-start 21:00, --map
#   other.terrain: a path from the repo's root)
# FEATURES=profile (or any of the game's cargo features, comma-separated) builds the game
#   with them, e.g. to profile it with Tracy (see "Profiling (Tracy)" in the `screenshots`
#   skill's recipes.md); the
#   server is built without.
# Plays on a server of one's own, the way the game plays on any (it has no server or map
# of its own): builds the game and the server (`cargo run`'s profile, release-dev) if
# needed, splits the map for streaming (once per map, into target/local-map), starts the
# server with the repo's shops and events and a file server for its map
# (`local-server.sh`), runs the game joined to it, and stops them when the game ends.
# The player's cars are kept as playing alone kept them, in
# ~/.local/share/car-sim/alone.db (under XDG_DATA_HOME if set). Logs of the server and
# the file server: the folder it names at the start.
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$REPO" || exit 1
if [ -z "${CAR_SIM_DEV_SHELL:-}" ]; then
    CAR_SIM_DEV_SHELL=1 exec nix develop "$REPO" -c bash "$REPO/tools/dev/run-local.sh" "$@"
fi
TARGET="${CARGO_TARGET_DIR:-$REPO/target}"
GAME_FEATURES=()
[ -n "${FEATURES:-}" ] && GAME_FEATURES=(--features "$FEATURES")
cargo build --profile release-dev --bin server || exit 1
cargo build --profile release-dev --bin car-sim "${GAME_FEATURES[@]}" || exit 1
source "$REPO/tools/dev/local-server.sh"
trap local_down EXIT
trap 'exit 143' TERM INT
DATA="${XDG_DATA_HOME:-$HOME/.local/share}/car-sim"
echo "Starting the server (logs in ${LOCAL_LOGS:=$(mktemp -d)}) …"
local_up "$TARGET/release-dev/server" --shops assets/shops.cfg --events assets/events.cfg --travel assets/travel.cfg \
    --map-players all --chat off --alone "$DATA/alone.db" --maps-dir "$DATA/maps" "$@" || exit 1
CAR_SIM_INSECURE=1 CAR_SIM_JOIN="$LOCAL_JOIN" cargo run --bin car-sim "${GAME_FEATURES[@]}"
