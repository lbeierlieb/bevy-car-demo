#!/usr/bin/env bash
# A server of one's own on this machine, as the game joins any (see "The server's map" in
# src/net/CLAUDE.md): the `server` binary with its map split for streaming and a static
# file server serving that, on free ports of 127.0.0.1.
#
# Sourced (by shot.sh, run-local.sh), inside the dev shell (python3 serves the files):
#   local_up SERVER_BIN [server options…]   splits the map (the options' `--map`, else
#       Gerach's) into target/local-map (once per map: the folder is the map's
#       fingerprint, `server split` keeps one already there; other maps' folders go),
#       starts both, waits until the server listens and sets LOCAL_JOIN (host:port, for
#       the game's JOIN or CAR_SIM_JOIN; the game needs CAR_SIM_INSECURE=1 for the
#       server's throwaway certificate) and LOCAL_LOGS (the folder with server.log and
#       http.log). Returns non-zero (saying why) if they didn't start.
#   local_down   stops both (by their PIDs), letting the server save a player who just
#       left first. Put it in an EXIT trap: `trap local_down EXIT`.
# Run (two-player shots, the fake wheel by hand): `bash tools/dev/local-server.sh
# [server options…]` builds the server (release-dev, FEATURES or `shot`), starts both with
# the repo's shops, events and travel points and CAR_SIM_TRUST_PLACEMENTS=1, prints `JOIN=host:port`
# and runs until stopped (kill its PID: it stops both).

LOCAL_REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
LOCAL_PIDS=()

# A free port (udp or tcp) on 127.0.0.1.
local_port() {
    python3 -I -c "import socket,sys
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM if sys.argv[1] == 'udp' else socket.SOCK_STREAM)
s.bind(('127.0.0.1', 0))
print(s.getsockname()[1])" "$1"
}

local_up() {
    local bin=$1
    shift
    local maps="$LOCAL_REPO/target/local-map"
    LOCAL_LOGS="${LOCAL_LOGS:-$(mktemp -d)}"
    mkdir -p "$maps/map" "$LOCAL_LOGS"
    # The map split once per fingerprint (and layout version: the folder's name); folders
    # of maps before go.
    # (The server's own `--map`, relative to the repo as the server's.)
    local said fp map=() arg prev=""
    for arg in "$@"; do
        [ "$prev" = --map ] && map=(--map "$arg")
        prev=$arg
    done
    said=$(cd "$LOCAL_REPO" && "$bin" "${map[@]}" split "$maps/map") || {
        echo "local-server: splitting the map failed: $said" >&2
        return 1
    }
    fp=$(grep -oE '[0-9a-f]{16}-[0-9]+' <<<"$said" | tail -1)
    local dir
    for dir in "$maps"/map/*; do
        [ "$(basename "$dir")" = "$fp" ] || rm -rf "$dir"
    done
    local http udp
    http=$(local_port tcp) && udp=$(local_port udp) || return 1
    python3 -I -m http.server --bind 127.0.0.1 --directory "$maps" "$http" \
        >"$LOCAL_LOGS/http.log" 2>&1 &
    LOCAL_PIDS+=($!)
    (cd "$LOCAL_REPO" && exec "$bin" --port "$udp" --map-url "http://127.0.0.1:$http/map" "$@") \
        >"$LOCAL_LOGS/server.log" 2>&1 &
    LOCAL_SERVER=$!
    LOCAL_PIDS+=("$LOCAL_SERVER")
    # Up once it listens (it reads the map first: seconds).
    local waited=0
    until grep -q "Listening on UDP port" "$LOCAL_LOGS/server.log" 2>/dev/null; do
        if ! kill -0 "$LOCAL_SERVER" 2>/dev/null || [ $waited -ge 600 ]; then
            echo "local-server: the server didn't start ($LOCAL_LOGS/server.log):" >&2
            tail -20 "$LOCAL_LOGS/server.log" >&2
            return 1
        fi
        sleep 0.2
        waited=$((waited + 1))
    done
    until (exec 3<>"/dev/tcp/127.0.0.1/$http") 2>/dev/null; do
        if [ $waited -ge 650 ]; then
            echo "local-server: the file server didn't start ($LOCAL_LOGS/http.log)" >&2
            return 1
        fi
        sleep 0.2
        waited=$((waited + 1))
    done
    LOCAL_JOIN="127.0.0.1:$udp"
}

local_down() {
    [ ${#LOCAL_PIDS[@]} -eq 0 ] && return 0
    # A player who left is saved as they go (an `--alone` server's file): a moment for it.
    local log="${LOCAL_LOGS:-}/server.log" i
    for ((i = 0; i < 25; i++)); do
        [ -f "$log" ] || break
        [ "$(grep -c ' joined (player' "$log")" -le "$(grep -c ' left (player' "$log")" ] && break
        sleep 0.2
    done
    kill "${LOCAL_PIDS[@]}" 2>/dev/null
    for ((i = 0; i < 25; i++)); do
        kill -0 "${LOCAL_PIDS[@]}" 2>/dev/null || break
        sleep 0.2
    done
    kill -9 "${LOCAL_PIDS[@]}" 2>/dev/null
    wait "${LOCAL_PIDS[@]}" 2>/dev/null
    LOCAL_PIDS=()
}

# Run directly: build, start and wait until stopped.
if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    set -uo pipefail
    if [ -z "${CAR_SIM_DEV_SHELL:-}" ]; then
        CAR_SIM_DEV_SHELL=1 exec nix develop "$LOCAL_REPO" -c bash "$LOCAL_REPO/tools/dev/local-server.sh" "$@"
    fi
    export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$LOCAL_REPO/target/sandbox}"
    (cd "$LOCAL_REPO" && cargo build --profile release-dev --features "${FEATURES-shot}" --bin server) || exit 1
    trap local_down EXIT
    trap 'exit 143' TERM INT
    export CAR_SIM_TRUST_PLACEMENTS=1
    local_up "$CARGO_TARGET_DIR/release-dev/server" --shops assets/shops.cfg \
        --events assets/events.cfg --travel assets/travel.cfg "$@" || exit 1
    echo "JOIN=$LOCAL_JOIN (logs in $LOCAL_LOGS)"
    wait "$LOCAL_SERVER"
fi
