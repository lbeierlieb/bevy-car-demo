#!/usr/bin/env bash
# The smooth-streaming plan's headless measurements, each test alone, one after another.
# usage: tests.sh OUTDIR [test ...]   (default: all of them)
# Each test's output goes to OUTDIR/<test>.log; a summary of the lines worth keeping to
# OUTDIR/summary.txt. Run from anywhere; builds into the repo's target/sandbox (release-dev).
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
set -u
out=${1:?outdir}; shift
mkdir -p "$out"
tests=("$@")
[ ${#tests[@]} -eq 0 ] && tests=(
  a_streamed_drive_through_baunach_has_no_long_frames
  a_streamed_player_stepping_the_map_in_the_frame_drives_as_one
  a_streamed_player_drives_across_groups_as_one_on_the_whole_map
  change_costs
  stream_update_costs
  step_cost
  a_full_grid_costs
  map_memory
  chunk_build_costs
  ground_cost
  worker_memory
)
cd "$REPO"
for t in "${tests[@]}"; do
  echo "== $t" | tee -a "$out/summary.txt"
  start=$(date +%s)
  systemd-run --user --scope -q -p MemoryMax=13G \
    nix develop -c bash -c "CARGO_TARGET_DIR=$REPO/target/sandbox cargo test --profile release-dev --lib $t -- --include-ignored --nocapture --test-threads 1" \
    > "$out/$t.log" 2>&1
  status=$?
  echo "   exit $status, $(( $(date +%s) - start )) s" | tee -a "$out/summary.txt"
done
