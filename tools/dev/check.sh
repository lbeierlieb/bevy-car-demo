#!/usr/bin/env bash
# Every check a commit must pass (what CI's `nix flake check` runs, done the fast way).
# usage: check.sh [full|host|quick|fix]
#   full (default): quick, then clippy native (without features, with `shot` and
#          `profile`, the game without default features as the Nix packages
#          build it) and wasm (`-D warnings`), then all tests, and `sim::same_bits` built
#          for the web under node (the physics must give the native bits).
#   host:  the same checks as full, the clippies and tests as Nix builds (`checks` in
#          `flake.nix`): in the host's memory instead of the sandbox's. Our crate is built
#          whole each time; what passed before for the same files isn't run again.
#   quick: rustfmt everywhere, Nix lints, notes-lint.sh, the stock engine maps if their
#          sources changed, and a warning if messages changed but PROTOCOL didn't.
#   fix:   runs the formatters (cargo fmt, nixfmt) instead of checking.
# Runs itself inside the dev shell (entered once); stops at the first failure.
set -uo pipefail

MODE="${1:-full}"
case "$MODE" in
full | host | quick | fix) ;;
*)
    echo "usage: $0 [full|host|quick|fix]" >&2
    exit 2
    ;;
esac

# The checkout this script is in (a git worktree checks itself, not the main one).
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$REPO" || exit 1

if [ -z "${CAR_SIM_CHECK_SHELL:-}" ]; then
    CAR_SIM_CHECK_SHELL=1 exec nix develop "$REPO" -c bash "$REPO/tools/dev/check.sh" "$MODE"
fi

export CARGO_TARGET_DIR="$REPO/target/sandbox"
START=$SECONDS

step() { printf '\n== %s\n' "$*"; }
fail() {
    printf '\nFAILED: %s\n' "$1" >&2
    shift
    for line in "$@"; do printf '  %s\n' "$line" >&2; done
    exit 1
}
NIX_FILES=(flake.nix nix/module.nix nix/tracy.nix)

if [ "$MODE" = fix ]; then
    step "Formatting"
    cargo fmt --all || fail "cargo fmt"
    (cd tools/bake && cargo fmt) || fail "cargo fmt in tools/bake"
    (cd tools/dev/fakewheel && cargo fmt) || fail "cargo fmt in tools/dev/fakewheel"
    nixfmt "${NIX_FILES[@]}" || fail "nixfmt"
    echo "Formatted. (cycle.rs, maps.rs, maps/bake.rs or ports.rs reformatted? Their text is in the maps' fingerprint: run the checks.)"
    exit 0
fi

FMT_FIX="run: bash tools/dev/check.sh fix"

step "rustfmt"
cargo fmt --all --check || fail "rustfmt (main crate)" "$FMT_FIX"
(cd tools/bake && cargo fmt --check) || fail "rustfmt (tools/bake)" "$FMT_FIX"
(cd tools/dev/fakewheel && cargo fmt --check) || fail "rustfmt (tools/dev/fakewheel)" "$FMT_FIX"

step "Nix lints (nixfmt, deadnix)"
nixfmt --check "${NIX_FILES[@]}" || fail "nixfmt" "$FMT_FIX"
deadnix --fail "${NIX_FILES[@]}" || fail "deadnix" "remove the unused bindings it lists"

step "Notes refer to code that exists"
bash tools/dev/notes-lint.sh || fail "the notes name code that isn't there (listed above)" \
    "fix the note (notes must match the code), or put a span that isn't code into" \
    "tools/dev/notes-lint.allow with a # reason"

# Files that differ from HEAD, staged, unstaged or new.
changed=$( (
    git diff HEAD --name-only
    git ls-files --others --exclude-standard
) | sort -u)

step "Stock engine maps"
if [ "$MODE" = host ]; then
    echo "among the tests below"
elif grep -qxE 'src/physics/engine/(cycle|maps|maps/bake|ports)\.rs|src/catalogue/engines\.rs|catalogue/[a-z]+-series/.*\.ron' <<<"$changed"; then
    cargo test --profile release-dev --lib physics::engine::store::tests::stock_maps_are_current -- --exact ||
        fail "the baked stock engine maps are out of date" \
            "re-bake them and commit src/physics/engine/baked/:" \
            "nix develop -c bash -c 'CARGO_TARGET_DIR=$REPO/target/sandbox cargo test --profile release-dev bake_stock_maps -- --ignored'"
else
    echo "cycle.rs, maps.rs, maps/bake.rs, ports.rs, engines.rs and the engine families' files unchanged: skipped"
fi

step "Protocol version"
# The messages are made of every type with a wire encoding (`impl Wire for`, or one of
# `net::wire`'s macros: `fields!`, `listed!`, `tagged!`).
wire_files=$(git grep --untracked -lE 'impl(<[^>]*>)? +Wire +for|^(fields|listed|tagged)!\(' -- src)
touched=$(comm -12 <(sort -u <<<"$wire_files") <(sort -u <<<"$changed") | grep -v '^$')
if [ -n "$touched" ] && ! git diff HEAD -- src/net/protocol.rs | grep -qE '^\+pub const PROTOCOL'; then
    echo "WARNING: files with message encodings changed but PROTOCOL (src/net/protocol.rs) didn't:"
    printf '  %s\n' $touched
    echo "  If a message's content changed, bump PROTOCOL."
else
    echo "ok"
fi

if [ "$MODE" = host ]; then
    # One check at a time, over all worktrees too, and two of its builds side by side (the
    # tests beside the rest; three don't fit the host's memory). The first failure ends all.
    # Nix sees the files git knows, as they are now.
    new=$(git ls-files --others --exclude-standard)
    [ -z "$new" ] || fail "files Nix wouldn't see" "git add them first:" $new
    exec 9>"$(git rev-parse --git-common-dir)/check-host.lock"
    flock 9
    builds=()
    for check in tests clippy-native clippy-wasm clippy-shot-profile clippy-game same-bits-web; do
        builds+=(".#checks.$(uname -m)-linux.$check")
    done
    step "clippies, tests, same-bits-web (in Nix, on the host)"
    nix build -j2 --no-link -L "${builds[@]}" ||
        fail "a build on the host" "its whole log: nix log on the .drv named above" "one test by hand, in the VM: cargo test --profile release-dev <name>"
fi

if [ "$MODE" = full ]; then
    touch src/main.rs
    step "clippy (native)"
    cargo clippy --all-targets -- -D warnings || fail "clippy (native)" "fix the warnings above"
    step "clippy (wasm)"
    cargo clippy --target wasm32-unknown-unknown --all-targets -- -D warnings ||
        fail "clippy (wasm)" "fix the warnings above (code behind cfg(target_arch = \"wasm32\") counts)"
    step "clippy (native, the screenshot hook and Tracy's spans)"
    cargo clippy --all-targets --features shot,profile -- -D warnings ||
        fail "clippy (--features shot,profile)" "fix the warnings above (src/shot.rs, code behind" \
            "cfg(feature = \"shot\"), or the fields of a profile_span!)"
    step "clippy (native, the game as packaged: no server's side)"
    cargo clippy --no-default-features --bin car-sim -- -D warnings ||
        fail "clippy (--no-default-features)" "fix the warnings or errors above (code behind" \
            "cfg(server) or cfg(editors) that the game uses, or that's left unused)"
    step "Tests"
    # 8 threads: with all 16 the test binary peaks at ~11.6 GB of the VM's 15 and got
    # OOM-killed (8: ~9.5 GB, about as fast). An exported RUST_TEST_THREADS wins.
    RUST_TEST_THREADS="${RUST_TEST_THREADS:-8}" cargo test --profile release-dev ||
        fail "tests" "run one: cargo test --profile release-dev <name>"
    step "The physics' bits on the web (sim::same_bits under node)"
    # The native run is in the tests above; this one must end in the same hash.
    CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
        cargo test --profile release-dev --target wasm32-unknown-unknown --lib same_bits ||
        fail "the web's physics differs from the native (or the test failed)" \
            "std's sines, exponentials or powers in a car's step? they go through crate::maths" \
            "(see \"Server authority\" in src/net/CLAUDE.md)"
fi

printf '\nAll %s checks passed in %d s.\n' "$MODE" $((SECONDS - START))
