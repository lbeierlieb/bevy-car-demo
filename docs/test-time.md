# Plan: a quicker full check

The full `check.sh` takes about 12 minutes, the tests about 4½ of them. This plan makes
the tests quicker without losing what they check. Once done, what's worth knowing goes
into the notes (this file's "Notes to write"), and the file is deleted.

## What was measured

One run of the library's tests with a time per test (`--report-time`, through
`RUSTC_BOOTSTRAP=1` on the test binary), on the sandbox's 16 cores:

- 1,247 tests, about 2,000 s of CPU together; 264 s on the wall with 8 threads, 242 s
  with 16. Memory peaked at about 8 GB either way. More threads hardly help: the run is
  CPU-bound, and the heaviest tests start late (libtest goes by name, and `scenery`,
  `terrain` come late) and make the tail.
- 50 tests of 10 s or more make up two thirds of the CPU time; the other ~1,000 add up
  to about 2 minutes.
- The heaviest are the whole-map tests (each about the whole of Gerach):

  | Test | s |
  |---|---|
  | `a_streamed_chunk_is_built_only_with_all_it_needs_here` (`scenery.rs`) | 102 |
  | `a_streamed_chunk_is_built_as_from_the_whole_map` (`scenery.rs`) | 87 |
  | `tufts_follow_the_groups_as_built_all_at_once` (`crops.rs`) | 78 |
  | `a_map_read_whole_is_its_groups_all_here` (`terrain/stream/tests.rs`) | 51 |
  | `every_chunk_of_gerach_answers_as_on_the_whole_map` (`terrain/stream/tests.rs`) | 49 |
  | `no_barrier_stands_under_a_bridge` (`terrain/bridges.rs`) | 43 |
  | `level_crossings_follow_the_groups_as_found_all_at_once` (`rail/mod.rs`) | 36 |
  | `the_places_follow_the_groups_as_found_all_at_once` (`audio/ambience.rs`) | 35 |
  | `gerachs_tall_things_stand_clear` (`things/tall.rs`) | 32 |
  | `gerachs_objects_stand_off_the_roads_as_mapped` (`things/wayside.rs`) | 31 |
  | `every_chunk_is_cut` (`terrain/cut.rs`) | 24 |
  | `the_whole_map_is_painted_on_the_ribbons` (`markings.rs`) | 16 |

  About 600 s of CPU, a third of the suite.

The map itself is already made once per test process (`Terrain::baked`, the split in
`terrain::stream::tests::gerach`). What each test pays for is its own work on top: the
streamed terrains it assembles (`streamed`, once per sampled group), the chunks it builds
on both sides (`build_chunk`), its loops over every chunk or road.

## 1. Less work in the whole-map tests (no coverage lost)

1. Profile each test of the table (a Tracy capture of the test binary run on that one
   test with `--features profile`, or plain timers): where its time goes.
2. Share what several tests build the same way, once per test process behind
   `cfg(test)` (as the notes ask of expensive fixtures):
   - the whole map's chunks as `build_chunk` makes them, which both `scenery` tests
     compare against;
   - the streamed terrains of the groups both `scenery` tests sample, and the group
     batches the `crops`, `rail` and `ambience` tests play the same way (if they are the
     same: `comings_and_goings` with the same seed);
   - anything else the profile shows built twice.
3. Split a test that is many independent rounds (a sample of groups, a range of chunks)
   into a few tests of a part each, so they run side by side and none is a tail of
   100 s alone. Same samples, same assertions.
4. No fewer samples, no looser assertions; if a test can't get cheaper without that,
   it's listed for the user's decision instead.

Goal: the tests at about 3 minutes or less on the wall, none over ~30 s.

## 2. The whole-map tests only when the map can have changed

`check.sh` (full mode) runs the tests of the table only when the change touches what
they test; otherwise it skips them by name and says so.

- "The change": the working tree against `HEAD` plus, if the branch is ahead of
  `origin/main`, those commits (as `git diff --name-only origin/main`), so a commit
  made after a check that skipped them is still covered by the next full check.
- What counts as the map: `assets/gerach.terrain`, `src/terrain.rs`, `src/terrain/`,
  `src/scenery.rs`, `src/scenery/`, `src/crops.rs`, `src/rail/`, `src/things.rs`,
  `src/things/`, `src/markings.rs`, `src/lanes.rs`, `src/relief.rs`,
  `src/audio/ambience.rs`, `src/buildings.rs`, `src/trees.rs`, `src/obstacles.rs`, and
  `Cargo.lock` (a dependency's change reaches everything). The list lives in `check.sh`
  next to the test names, and the step's comment says to keep both up to date.
- The tests to skip are marked in their code (a name prefix, or a module of their own
  such as `whole_map`) so the skip is one `--skip` pattern, not a list of names to keep
  in step.
- `check.sh full` gains `CAR_SIM_CHECK_ALL=1` (or a mode `all`) to run them regardless;
  `nix flake check` keeps running every test.
- Predictable, not a shortcut: which tests run follows from the changed files alone,
  every time.

This changes "the full check before every commit" (user's decision to make): a model or
menu commit then skips about 600 s of CPU.

## Order

1 first (it helps every run), measured again with the same command; then 2 if the user
still wants it. One commit per test changed or fixture shared; `check.sh` passes before
each.

## Notes to write

- `CLAUDE.md`, "Sandbox workflow": how to time the tests (the command above), and the
  rule for whole-map tests (shared fixtures, split into parts, the skip's file list).
- `check.sh`'s header: the skip, and how to run everything.
