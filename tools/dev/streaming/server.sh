#!/usr/bin/env bash
# The server binary on Gerach: time from launch to "Listening" and to its first frame done
# (the "… traffic cars" report line), then VmRSS and VmHWM 20 s later; three runs each
# without traffic and with the default traffic.
# Build it first (plain features; shot.sh's builds put a `shot,profile` server there):
#   (from the repo's root) nix develop -c bash -c 'CARGO_TARGET_DIR=$PWD/target/sandbox cargo build --profile release-dev --bin server'
# usage: server.sh   (prints one line a run)
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
cd "$REPO" || exit 1
bin=target/sandbox/release-dev/server
for traffic in 0 default; do
  for run in 1 2 3; do
    log=$(mktemp)
    args=(--port 47613)
    [ "$traffic" = 0 ] && args+=(--traffic 0)
    t0=$(date +%s.%N)
    $bin "${args[@]}" > "$log" 2>&1 &
    pid=$!
    until grep -q "Listening" "$log" || ! kill -0 $pid 2>/dev/null; do sleep 0.02; done
    t1=$(date +%s.%N)
    until grep -q "traffic cars" "$log" || ! kill -0 $pid 2>/dev/null; do sleep 0.02; done
    t2=$(date +%s.%N)
    sleep 20
    mem=$(grep -E 'VmRSS|VmHWM' /proc/$pid/status | tr -s ' \n\t' ' ')
    kill $pid; wait $pid 2>/dev/null
    echo "traffic $traffic run $run: listening $(awk "BEGIN{printf \"%.2f\", $t1 - $t0}") s, first frame $(awk "BEGIN{printf \"%.2f\", $t2 - $t0}") s; 20 s later:$mem"
    grep -iE "error|panic" "$log" | head -3
    rm -f "$log"
  done
done
