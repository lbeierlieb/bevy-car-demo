# Plan: smooth streaming, one way everywhere

The user's goal: the smoothest possible frame rate, no stutters, and one way of doing
things on every platform so native and the web can't drift apart (user's decisions, all
of this plan unless marked otherwise). Built unattended, one step after another, each by
a subagent; read this whole file and "Read first" before any step.

## Where things stand

- The game is a pure client and streams the map: a whole-map layer plus groups of 4 × 4
  chunks over HTTP (`net::map_stream`, "Streaming the map" in `src/editor/CLAUDE.md`,
  "The fetcher" in `src/net/CLAUDE.md`). The server and the editors load the whole file.
- One `Terrain` type and one set of lookups, but two internal forms underneath: the
  collision boxes are one big grid on a whole map and a list of per-group tiles on a
  streamed one (`Obstacles::tiled`, its own search path); the road grid is built whole
  or assembled from groups' blocks (`assemble` in `src/terrain/ribbons.rs`); about ten
  places branch on `is_streamed()`.
- Natively a batch of groups is put together into a copy of the map on a thread and
  swapped in (`put_changed`); on the web it's applied in budgeted steps on the main
  thread (`stream::Changing`, `STEP_BUDGET`, `InFrame` natively for tests). The web's
  chunk meshes and scenery parts come from a Web Worker (`web/worker.js`,
  `src/scenery/worker.rs`, `src/scenery/arrays.rs`); natively meshes are built on Bevy's
  task pool (`build_chunk`) and the scenery's parts again on the main thread after each
  batch (`Parts::again` in `src/scenery.rs`, 12–25 ms natively).
- After a swap, consumers follow `Terrain::revision`. Some redo everything: the edge
  barricades despawn and respawn all of theirs (`draw_barricades` in
  `src/terrain/edge.rs`); parked cars work out their whole list again and rebuild their
  grid (`src/traffic/parked.rs`); the scenery's parts are rebuilt whole. Markers, event
  objects and crop tufts only redo the ones whose ground was missing. Chunk entities of
  unchanged chunks stay.
- The worst frames now: about 90 ms on the shot drives, from the shot's own `DRIVE`
  corrections and lavapipe, not streaming; the headless Baunach drive's worst frame
  about 5–6 ms (`a_streamed_drive_through_baunach_has_no_long_frames`, ignored, 50 ms
  threshold).

## The design (user's decisions)

1. **One map form everywhere.** A whole map is a streamed map with every group loaded:
   the server, the editors and the tests load the file, split it in memory and add all
   groups, through the same code the game uses. One collision search (tiles), one road
   grid assembly; `is_streamed()` branches go, except where "only the layer is here yet"
   matters.
2. **One builder.** The same builder code and messages on every platform: the Worker on
   the web, a thread natively. It builds the chunk meshes and the scenery's data (parts)
   and sends back the same arrays. Natively it may use several threads inside it.
3. **One way to update the map for physics.** The budgeted steps on the main thread on
   every platform (no native background swap: a few ms spread over frames isn't felt,
   and one path means every native run and test exercises the web's).
4. **Entities: only what changed.** Each consumer adds what arriving groups bring and
   removes what leaving groups had, keyed by the whole-map id (`Terrain::id`) or the
   group; never despawning and respawning unchanged chunks' things. Spawning under a
   per-frame budget where counts are large.
5. **Mesh uploads capped per frame** if several chunk meshes in one frame make long
   frames (each is about 1.3 MB).
6. **Judged by the worst frames**, not averages.

## Rules for every step

- CLAUDE.md applies throughout: `check.sh` full under
  `systemd-run --user --scope -q -p MemoryMax=13G` before every code commit (its own exit
  status), atomic commits with the session's attribution lines, one build/test/shot at a
  time, `CARGO_TARGET_DIR=/repo/target/sandbox`, no whole-filesystem searches.
- Deleting: only named files in the scratch folder or `/repo/target/`, never `rm -rf`
  with wildcards elsewhere (the user gets prompted, and is asleep).
- **Same answers**: physics, collisions, contacts' order, server agreement, chunk meshes
  equal to today's whole map's, bit for bit. Every existing streamed-equals-whole test
  keeps passing; a test that had to change says why in the commit.
- **Measure before and after** every step, with the same tools, and write the figures in
  the step's commit message and in "Progress" below.
- Notes: what's true now in the topic notes ("Streaming the map", net's "The fetcher",
  the `visuals` skill's "The map's chunks", `src/editor/NOTES-reference.md`'s "The map in
  memory"); this file's "Progress" gets each step's outcome.
- **Stop and leave it for the user** (write why under "Progress", commit what's done and
  green, start nothing further) if: a physics, collision or server-agreement test can't
  be kept identical; the server's step cost gets more than 10 % worse and the fallback
  below doesn't fix it; native whole-map startup or memory gets more than 25 % worse;
  or a step needs a decision this plan doesn't make.

## Read first

`CLAUDE.md`; "Streaming the map" and "Chunks" in `src/editor/CLAUDE.md`;
`src/editor/NOTES-reference.md` ("The map in memory"); `src/net/CLAUDE.md` (Server
authority, "The server's map", "The fetcher"); `src/net/NOTES-reference.md` ("Server
authority: load"); the `visuals` skill; the `screenshots` skill (`DRIVE`, `SLOWFRAMES`,
`FEATURES=shot,profile`); "Profiling (Tracy)" in CLAUDE.md; `src/traffic/CLAUDE.md`
("Parked cars"); the streaming items in `docs/backlog.md`.

## Measuring (the same every step)

- **Frames**: the headless Baunach drive (`a_streamed_drive_through_baunach_has_no_long_frames`,
  both loading paths) and a motorway drive in the normal world with traffic (a shot with
  `DRIVE` and `SLOWFRAMES`, plus Tracy with `FEATURES=shot,profile`). Report the worst
  frame and the 99th percentile of the main thread's streaming work (by span, so the
  shot's own `DRIVE` corrections and lavapipe are told apart).
- **Per batch**: `change_costs` (ignored), the main thread's cost per batch and per
  consumer.
- **Server**: `step_cost` (`src/sim/handling.rs`) and `a_full_grid_costs` (see "Server
  authority: load" in the net reference) for the collision lookups; startup time and
  memory of the server binary on Gerach (`map_memory`, the real binary's VmHWM).
- **Native whole map**: `chunk_build_costs`, `ground_cost`, `map_memory`.
- **Web stand-in**: the `InFrame` path natively, and the Worker's memory
  (`worker_memory`). Where possible, the headless Chromium smoke test from 9.3 (see
  the backlog item on the web's join) for the Worker.

## Steps

### Step 0: baseline

Measure everything in "Measuring" on the current `main` and write it under "Progress"
(a docs-only commit). No code changes.

### Step 1: one map form everywhere

- Loading a whole map (`Terrain::parse` and everything built from it: obstacles, the
  road grid, the network for the server's traffic) goes through the split in memory and
  `change_groups` with every group: the server, the editors, the bake's checks if they
  load the map, the tests' `Terrain::baked`.
- One collision search: the tiled one. Remove the whole-map grid path. One road grid
  path: assembled from groups.
- Remove `is_streamed()` branches that only told the two forms apart; keep (and rename
  if clearer) what asks "is only the layer here yet".
- Things built of the whole map on the server (traffic's `Network`, parked spots, AI
  racing lines, the edge barricades) must come out the same: the tests that pin them
  stay green.
- **Server fallback**: if the server's step cost (collision lookups through tiles: a
  box in two tiles is found twice and de-duplicated) is more than 10 % worse, keep the
  server's map as one tile covering everything (the same tiled code, just one tile), and
  measure again. Only if that's still over 10 % worse, stop for the user.
- Also report the editors' startup and the server's startup and memory before and after.

### Step 2: one builder

- The builder runs the same code and the same messages (`src/scenery/worker.rs`,
  `src/scenery/arrays.rs`) natively on a thread (or a few) as on the web in the Worker:
  it keeps its own copy of the layer and the groups here, builds chunk meshes and the
  scenery's parts, and hands back the arrays; the main thread turns them into Bevy
  meshes the same way on both.
- Natively nothing builds chunks on Bevy's task pool or runs `Parts::again` on the main
  thread any more.
- Graphics settings changes and map switches drop what was asked and rebuild, as on
  the web.
- Native chunk meshes stay identical (`a_streamed_maps_chunks_from_the_worker_are_the_whole_maps`
  and the chunk comparison tests).

### Step 3: one way to update the map for physics

- The budgeted steps (`stream::Changing` within `STEP_BUDGET`) on the main thread on
  every platform; the native background copy-and-swap (`put_changed` from a thread)
  goes. Keep the budget such that no frame's streaming steps go over about 2 ms
  natively.
- The car holding until `settled` and the prefetch behaviour stay as they are.

### Step 4: entities, only what changed

For each consumer that follows `Terrain::revision` (find them all: grep `revision()`
and `is_changed` on `Terrain`), make it add what arriving groups bring and remove what
leaving groups had, keyed by `Terrain::id` or the group; nothing else touched. At least:
the edge barricades, parked cars (their list, their grid and the drawn ones within
`SHOW`), lantern lights, the audio's places (`Places` in `src/audio/ambience.rs`), event
objects, crop tufts, markers. Spawning goes under a per-frame budget where a group can
bring many. For each: a test that adding and removing groups in any order gives the
same entities (or data) as loading all at once; the per-batch cost before and after.

### Step 5: mesh uploads

Measure whether frames where several chunks are spawned (meshes made into Bevy assets
and uploaded) are long, natively and on the in-frame path. If they are, cap new chunk
spawns per frame (nearest first), keeping the near ring's behaviour after a far move.

### Step 6: the result

- Tighten the long-frame test's threshold to what's reached (with some margin), both
  loading paths; add the motorway drive as a kept ignored test too if practical.
- Final figures for everything in "Measuring" against step 0's.
- Notes updated; backlog items this resolves removed (the native `Parts::again` one at
  least); what's left goes in the backlog. Then this plan's content worth keeping moves
  into the notes and the plan is deleted (CLAUDE.md's rule for plans), in a last commit.

## Progress

(Each step adds its outcome and figures here.)
