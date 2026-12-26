#!/usr/bin/env bash
# A drive in a shot with a Tracy capture of the game beside it ("Measuring a drive" in
# the screenshots skill's recipes.md).
# usage: drive.sh OUTDIR [baunach|motorway]
#   -> OUTDIR/shot.log, OUTDIR/game.tracy, OUTDIR/capture.log, OUTDIR/<route>.png
# baunach (default): Baunach towards Breitengüßbach, 2000 frames; motorway: the sprint
# "Autobahn Kurz", 2100 frames. Both with traffic, STEP=0.1, SLOWFRAMES=50, a fresh
# config folder (the default preset). FRAMES and other shot variables (GRAPHICS,
# MESHES, TIME) pass through, and KEYS is its keys argument (the driver's view: KEYS=c
# KEYSHELD=80,121). Then summarise the trace with frames.py, spans.py, town.py
# or spawns.py beside this script.
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
out=${1:?outdir}
route=${2:-baunach}
case "$route" in
baunach) drive="20,150;645,2572;2600,4360" frames=${FRAMES:-2000} ;;
motorway) drive="30,150;2359,4398;5482,678" frames=${FRAMES:-2100} ;;
*)
    echo "usage: $0 OUTDIR [baunach|motorway]" >&2
    exit 2
    ;;
esac
mkdir -p "$out/cfg"
TRACY=$(cd "$REPO" && nix build .#tracy --no-link --print-out-paths)/bin
cd "$REPO" || exit 1
(
    FEATURES=shot,profile TRAFFIC=30 STEP=0.1 SLOWFRAMES=50 DRIVE="$drive" \
        XDG_CONFIG_HOME="$out/cfg" bash tools/dev/shot.sh "$out/$route.png" "$frames" \
        "${KEYS:-}" \
        >"$out/shot.log" 2>&1
    echo "shot exit $?" >>"$out/shot.log"
) &
shot=$!
# The shot's server takes Tracy's port first; the game (process car-sim) the next.
port=
while kill -0 $shot 2>/dev/null && [ -z "$port" ]; do
    port=$(ss -ltnpH 2>/dev/null | grep '"car-sim"' | awk '{print $4}' | sed 's/.*://' | sort -n | head -1)
    sleep 0.5
done
echo "game's Tracy port: $port" >"$out/capture.log"
[ -n "$port" ] && "$TRACY/tracy-capture" -o "$out/game.tracy" -p "$port" -f >>"$out/capture.log" 2>&1
wait $shot
