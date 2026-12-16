#!/usr/bin/env bash
# The Baunach drive (shot, towards Breitengüßbach, traffic) with a Tracy capture of the game beside it.
# usage: baunach.sh OUTDIR   -> OUTDIR/shot.log, OUTDIR/game.tracy, OUTDIR/capture.log
# FRAMES (default 2000) and other shot variables (GRAPHICS, CHANGEDIAG) pass through.
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
out=${1:?outdir}; mkdir -p "$out"
S=$(cd "$(dirname "$0")" && pwd)
TRACY=$(cd "$REPO" && nix build .#tracy --no-link --print-out-paths)/bin
mkdir -p "$out/cfg"
cd "$REPO"
( FEATURES=shot,profile TRAFFIC=30 STEP=0.1 SLOWFRAMES=50 \
  DRIVE="20,150;645,2572;2600,4360" XDG_CONFIG_HOME="$out/cfg" \
  bash tools/dev/shot.sh "$out/baunach.png" "${FRAMES:-2000}" > "$out/shot.log" 2>&1; echo "shot exit $?" >> "$out/shot.log" ) &
shot=$!
# The game (process car-sim) listens on Tracy's next free port once it runs.
port=
while kill -0 $shot 2>/dev/null && [ -z "$port" ]; do
  port=$(ss -ltnpH 2>/dev/null | grep '"car-sim"' | awk '{print $4}' | sed 's/.*://' | sort -n | head -1)
  sleep 0.5
done
echo "game's Tracy port: $port" > "$out/capture.log"
[ -n "$port" ] && "$TRACY/tracy-capture" -o "$out/game.tracy" -p "$port" -f >> "$out/capture.log" 2>&1
wait $shot
