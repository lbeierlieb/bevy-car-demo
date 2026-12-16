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
  time, `CARGO_TARGET_DIR=$PWD/target/sandbox`, no whole-filesystem searches.
- Deleting: only named files in the scratch folder or the repo's `target/`, never `rm -rf`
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

### Step 3b: collision boxes from the builder, only near the car

Added by the user after step 3: a motorway group's collision boxes (`Stage::Boxes`, the
ground lookups) were the main thread's biggest streaming cost, and at the motorway
shot's speed it fell behind. The game only predicts its own car (other cars and traffic
are dead reckoned), so the client's boxes are for that alone; the server keeps every
group's (it reads the whole map; unchanged). User's decisions:

1. **The builder makes each group's collision boxes**: the same code and messages on the
   web (the Worker) and natively (its thread), handed back as flat arrays (as meshes);
   the main thread only puts them into its tiles (`Tile`, `gather_obstacles`). The boxes
   are bit for bit those the main thread made (the same keys, the same order in tiles,
   contacts in the same order), groups left partial made again once a group beside them
   comes, as before.
2. **The client keeps boxes only near its car, by speed and direction**: always a circle
   round the car (some 150–200 m), plus a stretch ahead along its way of its speed times
   a few seconds (the time to get boxes made, with margin), dropped only beyond a larger
   distance (slack, so weaving or braking doesn't churn); constants chosen by measurement
   and named with the reason; groups are the unit. Whatever places the car (the join, the
   rescue, far moves: `settled`, `Rings::hold`) waits for its boxes there too. Other
   readers of the obstacles on the client get what they need or do fine without far
   boxes.
3. **Measured** as every step, plus a Tracy capture of a Baunach drive in a shot (towards
   Breitengüßbach, traffic) broken down by span: the main thread's longest frames' systems
   there, whatever their step, written under "Progress" for steps 4 and 5.
4. Other `Changing` stages still expensive on the main thread afterwards (inflate and
   read, grid blocks, lists): measured; moved to the builder too if that's clean and
   keeps the same answers, else noted.

### Step 4: entities, only what changed

For each consumer that follows `Terrain::revision` (find them all: grep `revision()`
and `is_changed` on `Terrain`), make it add what arriving groups bring and remove what
leaving groups had, keyed by `Terrain::id` or the group; nothing else touched. At least:
the edge barricades, parked cars (their list, their grid and the drawn ones within
`SHOW`), lantern lights, the audio's places (`Places` in `src/audio/ambience.rs`), event
objects, crop tufts, markers. Spawning goes under a per-frame budget where a group can
bring many. For each: a test that adding and removing groups in any order gives the
same entities (or data) as loading all at once; the per-batch cost before and after.

### Step 4b: the wind without rewriting materials (added by the user)

`src/wind.rs` rewrites the shared tree material every frame (`Assets::get_mut`), so bevy
prepares every mesh using it again each frame (about 150–190 chunk tree meshes in
Baunach, `prepared_mesh_producer`); `src/crops.rs` and maybe `src/water.rs` do the same
with theirs. Take what changes every frame out of the materials: the time from bevy's
`globals.time` in the shaders; the gust (or whatever else moves) changed rarely, e.g. a
target and its start time the shader eases towards, so the material is written a few
times a second at most, or less (no storage buffer: WebGL 2). Trees, crops and water must
look the same (screenshots before and after, the `visuals` skill). Measured: in the
Baunach drive, meshes prepared a frame and `prepared_mesh_producer` / the main app's
per-frame cost (`town.py`), before and after.

### Step 4c: traffic cars' small parts only near (added by the user)

A car is about 50 entities (`add_car_meshes` in `src/visuals.rs`: body, underside, lamp
lenses, and per corner tire, flat tire, rim, two spokes, upright, coilover, four arm
links); a moving one changes all of them every frame, about 1,200 traffic part meshes
re-prepared a frame in Baunach. Give the small parts (arms, uprights, coilovers, spokes,
the flat tire) a `VisibilityRange` of a few tens of metres (popping is fine, user's
decision), and skip posing parts that are hidden where it's cheap to know. Measured: traffic's
share of the Baunach drive's frame (`town.py`: the parts' posing, transform propagation,
visibility, `extract_meshes_for_gpu_building`, `prepared_mesh_producer`) before and
after.

### Step 4d: the ground under the wheels, and no catch-up spiral (added by the user)

Found in a Chromium trace of the web build driving through Baunach (the deployed wasm's
functions matched by their constants, not names): in runs of 140–180 ms frames, about
85% of the main thread is our own car's physics steps, most of it the replay after the
server's state (`reconcile`, "replay" in `src/net/predict.rs`), and about three quarters
of a car step is `Terrain::ground` (finding each wheel's road and summing its
`relief::Waves`). A slow frame leaves more fixed steps and a longer replay for the next
one: rewinds and teleports. Firefox, a little quicker there, stays under the edge.
Not the Worker (idle), GC or the GPU process.

1. **Measure natively first**: `Terrain::ground`'s share of a car step and of the
   replay in the Baunach drive (add spans or a cost test beside `ground_cost`).
2. **A cheaper ground lookup**: e.g. each wheel's road from the step before tried first,
   the waves' sums cheaper. The results stay the same to the bit (a test against the
   old lookup over a drive), so the physics doesn't change; a hint kept outside the
   physics state, or in `snapshot!` if it must be in it.
3. **Bound the spiral**: a cap on fixed steps caught up in one frame and on a replay's
   length; past them take the server's state as it is (snap) instead of replaying, never
   stalling the frame (user's decision: never block). Check the replay test drives and
   the net tests still pass.
4. Measured: the Baunach drive's car step, replay and `main app` figures before and
   after. The user can repeat the Chromium recording (DevTools, Performance) after the
   deploy.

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

### How to measure (step 0 set this up; repeat it exactly)

Helpers in `tools/dev/streaming/` (each script's header says what it does; deleted
with this plan in step 6). Results go in a folder per step in the session's scratchpad
(big Tracy traces deleted once summarised: the root filesystem is RAM). Earlier steps'
result folders are gone; their figures are below.

- **A step's "before" is the step before's "after"** (user's decision): the same code,
  so a step doesn't measure again what the previous one measured last, and starts from
  its figures and summaries (each step keeps its "after" results as text, the Tracy
  summaries from `frames.py`, `town.py`, `spans.py` and `tracy-csvexport`, in its result
  folder, and says where under "Progress"). Measure "before" only what the previous step
  didn't (a new span, a new test, a figure only this step looks at), or where code in
  between changed what's measured.

- **Tests** (`tests.sh OUTDIR [test …]`): each test alone, one after another, as
  `systemd-run --user --scope -q -p MemoryMax=13G nix develop -c bash -c
  'CARGO_TARGET_DIR=$PWD/target/sandbox cargo test --profile release-dev --lib <name> --
  --include-ignored --nocapture --test-threads 1'`, for
  `a_streamed_drive_through_baunach_has_no_long_frames`,
  `a_streamed_player_stepping_the_map_in_the_frame_drives_as_one`,
  `a_streamed_player_drives_across_groups_as_one_on_the_whole_map`, `change_costs`,
  `stream_update_costs`, `step_cost`, `a_full_grid_costs` (default `GRID_SECONDS`),
  `map_memory`, `chunk_build_costs`, `ground_cost`, `worker_memory`. The noisy ones
  (the Baunach drive, `change_costs`, `stream_update_costs`, `step_cost`) run three
  times; give the range.
- **Server binary** (`server.sh`): `cargo build --profile release-dev --bin server`
  (plain features: a shot leaves a `shot,profile` server there, so build again after
  one), then three runs each of `server --port 47613 --traffic 0` and with the default
  traffic: time from launch to the "Listening" line and to the first frame done (the
  "… traffic cars" report line), and `VmRSS` / `VmHWM` from `/proc/<pid>/status` 20 s later.
- **Motorway drive** (`motorway.sh OUTDIR`): `FEATURES=shot,profile TRAFFIC=30 STEP=0.1
  SLOWFRAMES=50 DRIVE="30,150;2359,4398;5482,678"`, a fresh `XDG_CONFIG_HOME`
  (default preset), `shot.sh out.png 2100`; `tracy-capture -o game.tracy -p <port> -f`
  beside it on the game's port (the server takes 8086, the game the next: found with
  `ss -ltnpH` for `"car-sim"`). DRIVE's route is 4997 m, done at frame 1815.
- **The 99th percentile by span** (`frames.py`): `tracy-csvexport -u -s $'\t'
  game.tracy | python3 -I frames.py` (in the dev shell). Frames are the `main app` spans
  (one a frame; rendering, lavapipe's, is on the render thread, outside them); frames
  from 151 on (the join and DRIVE's route search at frame 150 left out). A frame's
  streaming work is the sum of these systems' spans starting in it (on any thread: the
  executor runs systems on its pool; nested ones counted once): `map_stream::stream_map`,
  `scenery::reload` (the parts again), `scenery::stream`, `edge::draw_barricades`,
  `parked::park`, `parked::show_parked`, `crops::stream_tufts`, `shops::place`,
  `events::place`, `events::objects::objects`, `things::tall::respawn`,
  `things::wires::respawn`, `rail::keep_railway`, `lanterns::light_nearest`,
  `audio::ambience::cue`. Printed: the worst `main app` frame (and less `shot::drive`,
  the shot's own corrections), p99 and worst streaming work a frame, each span's p99 a
  frame, worst and total, and the custom `map: …` spans off the frame (the native
  background change). A step that moves streaming work into a new system adds it to
  `STREAMING` there and says so.
- **Chunks spawned a frame** (`spawns.py`, step 5): `tracy-csvexport -u -s $'\t'
  game.tracy | python3 -I spawns.py [FROM] [TO]` on the Baunach shot's trace: frames by
  the chunks spawned in them, with `scenery::stream`, the systems new meshes make work
  and the meshes' upload in the render world.
- **Not measured**: the headless Chromium smoke test. Its page (a `smoke.html` driving
  the Worker by hand) wasn't kept, and a wasm build plus Chromium is too heavy to
  repeat every step here. Stand-ins: `worker_memory` (the Worker's code natively) and the
  `InFrame` runs (the web's main thread). For reference only, that test on an earlier
  `main` (wasm in headless Chromium): the Worker read the layer in 1.25 s, took 9 groups
  in 41 ms, built 81 chunks in 2.48 s. Nor the editors' startup (step 1 measures its own
  before and after).

### Step 0: baseline (on `main` at 23c2b3a)

- **Headless Baunach drive** (three runs; 10630 frames, 30 batches put in place): the
  longest frame 4.5–5.5 ms native, 5.6–5.8 ms in the frame; the longest with a batch
  2.4–4.0 ms native, 2.3–2.6 ms in the frame. In-frame `Stats::stepped` 3.1 ms; batch
  work 1.1 s native (thread), 1.0 s in steps.
- **`a_streamed_player_stepping_the_map_in_the_frame_drives_as_one`**: 9 batches,
  `stepped` 2.8 ms (the longest frame's steps), the longest put in place 0.58 ms; the
  thread twin (`…_on_the_whole_map`) 0.62 ms, work 0.32 s.
- **Motorway drive** (shot, Tracy, frames 151–2120): the worst `main app` frame 62.8 ms
  (frame 151, the first after DRIVE's start, 32 ms of it streaming), then 59.3, 58.0,
  57.6, 56.4 ms (frames 365, 520, 521, 364: 43–44 ms streaming each); `main app` p99
  41.0 ms, mean 14.2; `shot::drive` never in a worst frame. **Streaming work a frame:
  p99 27.5 ms, worst 43.9 ms**, 97 frames over 2 ms, 42 over 8 ms. By span (p99 a frame
  / worst / total): `scenery::reload` (the parts again, 41 times) 25.9 / 40.1 / 1119 ms;
  `crops::stream_tufts` 1.8 / 9.4 / 275; `rail::keep_railway` 1.5 / 2.8 / 78;
  `edge::draw_barricades` 1.0 / 1.2 / 42; `stream_map` 0.7 / 1.6 / 153 (of it the parked
  cars put back 0.6 / 1.5); `audio::ambience::cue` 0.5 / 1.2 / 86; `scenery::stream`
  0.4 / 0.8 / 484; the rest under 0.2. Off the frame (the native thread): a group's
  obstacles worst 4.6 ms, the lists 3.3, a group read 3.3. SLOWFRAMES: the join's frames
  up to 375 ms and DRIVE's route search 515 ms at frame 150 (the shot's own), then
  nothing over 59 ms.
- **Per batch** (`change_costs`, 49 groups here, 124 k obstacles): a batch of one
  4.7–5.0 ms; by step mean / longest ms: the lists 0.69 / 1.73, boxes 0.58 / 1.43, a
  read 0.44 / 0.98, inflate 0.32 / 0.59, obstacles 0.27 / 0.35, chunks 0.12 / 0.38,
  apply 0.02, roads 0.01. **Per consumer** (`stream_update_costs`, 256 chunks here, per
  group): `add_group` 7–8 ms (2.4 MiB); `Parts::again` 10–11 ms (7.4 MiB; the forest 6,
  the track 2, delineators 2, fences 1); the parked cars 1 ms; their grid, the edge
  barricades, the railway under 1 ms each; a streamed `Parts::new` 0.33 s, 11.8 MiB
  (42.7 peak).
- **Server**: `step_cost` 175.5–176.1 µs a step (2.11 % of a core). `a_full_grid_costs`
  (µs a server step: car steps / collisions / think / traffic / whole frame):
  1 × (1 + 15 AI) 3827 / 8 / 54 / 0 / 3981 (48 %); 2 × (1 + 12 AI) 6141 / 11 / 79 / 0 /
  6362 (76 %); 1 × (2 + 0 AI) with traffic 268 / 5 / 0 / 133 (17 cars) / 469 (6 %).
  The binary on Gerach: listening after 1.91–1.99 s, first frame 3.81–3.88 s, VmHWM =
  VmRSS 393.7–394.3 MB, the same with and without traffic.
- **Native whole map**: `map_memory`: `Terrain::parse` 239.4 MiB held (317.4 peak),
  1.80 s; `obstacles::build` 83.6 MiB (102.5 peak), 1.55 s; `Network::new` 11.0 MiB,
  0.27 s; `Parts::new` 25.1 MiB, 0.56 s; the map's data in the running game 371.2 MiB.
  `chunk_build_costs`: 36 chunks mean 8.23 ms, longest 18.48 (ground 4.34, roads 2.50).
  `ground_cost`: 646 ns a call, sum 171005361.2851547.
- **Web stand-in**: `worker_memory`: the layer and its parts 57.3 MiB held (152.7 peak),
  0.86 s; 25 groups 9.5 MiB more (19.1 peak), 38 ms; a chunk built 17 ms, 4779 KB
  handed back. The `InFrame` runs above.

### Step 1: one map form everywhere (done)

- **What changed**: `Terrain::parse` reads the file whole (`Terrain::parse_whole`, now
  only for `split` and the tests' checks) and puts it into its groups
  (`stream/whole.rs`, `into_groups`): split in memory with the split's own `carried` and
  road blocks, nothing encoded, chunks and lakes shared, every group here, each group's
  obstacles' tile made on up to `THREADS` (4) threads. The server, both editors, the
  shots' `LINEUP` and the tests' `Terrain::baked` all have it. Every map's obstacles are
  tiles (the made-up maps' `obstacles::build` one tile); `Obstacles` keeps its plain grid
  only for the barriers, parked cars and the tests' walls. Gone: the `is_streamed`
  branches in `Forest::new`, `obstacles::each`, `predict::reconcile`, the parked cars'
  spots and `power::ground` (supports keep their ground from the parse); kept:
  `is_streamed` (now "made from a layer") for the fetcher and `traffic::lights`.
- **Decisions this step made** (within the plan): a map read whole keeps no `Overview`
  (its consumers work it out as before) and its lists are the file's own (the groups
  carry no things: a copy of them cost 34 MiB), so it keeps every group for good
  (`Changing` refuses). A group makes only the fence pieces reaching its chunks (it made
  every piece of every fence it carries: 1.20 M fence boxes in the tiles for 0.77 M
  pieces), and the tiles' keys are packed: both for memory. The made-up maps
  (`Terrain::flat`, `Terrain::empty`, the fixtures) stay outside groups.
- **Same answers**: `a_map_read_whole_is_its_groups_all_here` checks the map read into
  groups against its split's files all read (chunks, places, road grid, every tile's
  boxes, barricades, supports) and against the map read whole (every chunk with
  `check_chunk`, every obstacle in key order, the parked cars' spots, the barricades);
  `ground_cost`'s sum is unchanged. Tests changed: those that built Gerach's obstacles
  again now use the map's own (the server's form); `the_road_grid_holds_what_lists_per_
  cell_would` reads the groups' grid; `masked` takes a map read whole; the rescue's
  timing test clears the obstacles (its map had none before; with the village's houses
  the cable is longer and the flight 0.26 s over the test's bound).
- **Server fallback**: not needed (`step_cost` +1.3 %).
- **Figures** (step 0 -> step 1, same tools; helpers' results in `step1/`, `step1-run2/`,
  `step1-run3/`, the editors' before in `step1-before/`; `editors.sh` added to the
  helpers: each editor run headless to its third frame, wall time and VmHWM):
  - Server: `step_cost` 175.5–176.1 -> 178.0–178.5 µs a step (+1.3 %);
    `a_full_grid_costs` 1 × (1 + 15 AI) 3981 -> 4000 µs (collisions 8 -> 6), 2 × (1 + 12
    AI) 6362 -> 6426 (collisions 11 -> 9), 2 players with traffic 469 -> 488 (+4 %).
  - The server binary on Gerach: first frame done 3.81–3.88 -> 3.36–3.53 s (−10 %:
    the obstacles are made on 4 threads); "Listening" 1.91–1.99 -> 3.01–3.15 s (the
    obstacles are made before it now, inside `parse`; it has no players before its first
    frame either way); VmHWM 394 -> 466–467 MB (+18 %), VmRSS 394 -> 439–440 MB
    (+12 %), with and without traffic alike. (On 16 threads it was 2.9 s and 518 MB:
    hence `THREADS`.)
  - The editors: the map editor 10.1–10.3 -> 11.2–11.3 s to its third frame, VmHWM
    1.81 -> 1.89–1.91 GB; the race editor 7.9–8.7 -> 9.6–9.9 s, 1.46–1.47 -> 1.57 GB
    (they now make the map's obstacles, which they had not).
  - `map_memory`: `parse_whole` 239.4 MiB (317.4 peak) 1.82 s, `into_groups` 102.8 MiB
    more (121.4 peak) 1.59 s, of it the tiles 83.7 MiB (1.95 M boxes in 861 tiles, 1.77 M
    once each); before `parse` 239.4 + `obstacles::build` 83.6 MiB, 3.35 s together; the
    map's data in the running game 371.2 -> 390.4 MiB. `ground_cost` 646 -> 648 ns, the
    same sum. `chunk_build_costs` mean 8.23 -> 8.18 ms, longest 18.48 -> 18.59.
    `worker_memory` unchanged (57.3 / 9.5 MiB, a chunk 17 ms).
  - Streaming (client, unchanged code but the tiles): `change_costs` a batch of one
    4.4–4.7 ms (4.7–5.0); `stream_update_costs` the same (`add_group` 7–8 ms,
    `Parts::again` 10 ms). Headless Baunach drive (three runs): longest frame 4.5–7.3 ms
    native (4.5–5.5), 5.2–8.2 in the frame (5.6–5.8; the 8.2 at frame 51, the join), the
    longest with a batch 2.5–2.9 native, 2.4–3.2 in the frame; in-frame `stepped` 3.1–3.9
    ms. `…_stepping_the_map_in_the_frame…` `stepped` 3.3 ms, longest put in place 0.64;
    the thread twin 0.63 ms, work 0.24 s.
  - Motorway drive: worst `main app` frame 62.9 ms (frame 151, 30 ms streaming; was
    62.8), p99 40.6 (41.0), mean 14.2; streaming work a frame p99 28.6 ms (27.5), worst
    44.2 (43.9), 105 frames over 2 ms (97), 45 over 8 ms (42): within noise, still
    `scenery::reload` (the parts again) by far. Off the frame a group's obstacles total
    260 ms (353: the fence pieces).
- **Not done / to know**: an unfiltered `Obstacles::near` (a candidate set, cells of 8 m)
  now gives the tiles' candidates on the server too, which differ from the old single
  grid's: whatever filters exactly (contacts, the tests' comparisons, `any` with a
  distance test) is the same; the rescue's cable (the highest top among the candidates)
  and anything else taking the raw set may differ slightly from before.

### Step 2: one builder (done)

- **What changed**: the chunks' builder (`scenery::worker::Builder`, the same code and
  messages as the web's Worker) runs natively on a thread of its own
  (`worker::native::start`, put in by `SceneryPlugin`), building up to a quarter of the
  cores' chunks side by side (1 to 4, as bevy's async compute threads did:
  `Builder::work_side_by_side`, scoped threads). It reads the layer and every batch of
  groups `net::map_stream` tells it (the same `ToWorker::Layer` / `Groups`) into a map of
  its own and makes its `Parts` again there; the main thread keeps no `Parts`, asks
  `remote_in_flight` chunks at a time and reads what comes back from the arrays within
  `TAKE_IN_BUDGET` (`Remote::reply`, one at a time now on both platforms). Nothing builds
  on bevy's task pool; `Parts::again` is never on the main thread natively.
- **Decisions this step made** (within the plan): a map read whole (the editors, the
  game's empty start, the tests' `Terrain::baked`, the map editor's re-bake) has no files
  to tell, so it's handed to the builder as it is (`Builders::whole`, natively only; the
  web never has one). A far move's near ring: natively the frame still waits for the
  builder's (`Remote::wait`, `NEAR_WAIT` at most), as it waited for its own builds; the
  web's come a few frames later as before. Without a Worker the web still builds in the
  frame (`start`).
- **Same answers**: `a_streamed_maps_chunks_from_the_worker_are_the_whole_maps` unchanged
  and green; its twin `a_streamed_maps_chunks_built_here_are_the_whole_maps` is now
  `…_from_the_builders_thread_…` (nothing builds "here" natively any more: the same
  check, every spawned chunk the whole map's to the bit, through the native thread). The
  other scenery tests tell the builder the layer and groups as the game does
  (`a_streamed_maps_chunks_come_and_go_with_its_groups`); none had to change otherwise.
  `chunk_build_costs`, `stream_update_costs`, `worker_memory` unchanged.
- **Figures** (step 1 -> step 2; results in `step2/`):
  - Motorway drive: worst `main app` frame 62.9 -> 42.8 ms (frame 153, 5.3 ms of it
    streaming; the next 42.5, 31.4, 31.0 ms: lavapipe and the rest, not streaming), p99
    40.6 -> 26.2, mean 14.2 -> 13.7. **Streaming work a frame: p99 28.6 -> 5.7 ms, worst
    44.2 -> 16.5** (frame 165, right after DRIVE's start: `scenery::stream`), frames over
    2 ms 105 -> 147, over 8 ms 45 -> 7. By span (p99 / worst / total): `scenery::stream`
    2.1 / 16.4 / 808 ms (was 0.4 / 0.8 / 484: it now reads the arrays and, after a far
    move, waits for the near ring); `crops::stream_tufts` 2.9 / 8.8 / 326;
    `scenery::reload` 1.4 / 8.3 / 75 (was 25.9 / 40.1 / 1119: no parts any more; what's
    left is mostly the old map's clone dropped, the evicted groups freed here);
    `rail::keep_railway` 1.7 / 2.5; `stream_map` 0.8 / 1.8. Off the frame the builder's
    parts again 28 times, worst 34 ms, 638 ms in all.
  - `a_far_move_fills_the_near_ring_at_once_and_the_rest_over_frames` (no figures
    before): the first far move's first frame 630 ms (the builder still making the whole
    map's `Parts::new` it was just handed: tests only), the second's 33 ms; the longest
    frame after 5–6 ms.
  - Editors (third frame, three runs): map editor 11.2–11.3 -> 10.8–11.1 s, VmHWM
    1.89–1.91 -> 1.98–2.03 GB (+5 %: the builder's `Parts::new` at startup on its thread
    beside the rest); race editor 9.6–9.9 -> 8.9–9.2 s, 1.57 -> 1.66 GB (+6 %).
  - Unchanged (code not touched): the headless Baunach drive (no scenery in it: longest
    frame 4.4 ms native, 5.3 in the frame); `map_memory`; `chunk_build_costs` mean 8.15
    ms, longest 18.5; `stream_update_costs` (`Parts::again` 11 ms, now the builder's);
    `worker_memory` (57.3 / 9.5 MiB, a chunk 17 ms); the server (no scenery: not run
    again).
- **To know**: the native game now holds the builder's own copy of the layer and groups
  (`worker_memory`: some 57 MiB, 153 at the layer's read beside the main thread's) and no
  `Parts` on the main thread (12 MiB and more). `scenery::stream`'s near-ring wait can
  hold a far move's frame behind a batch's parts in the builder (up to ~35 ms seen; `NEAR_WAIT`, 10 s, only guards against a reply that never comes).

### Step 3: one way to update the map for physics (done)

- **First stopped for the user**: the one path alone (the branch at e327b85) took the
  motorway shot's worst frame from 42.8 to 110.9 ms: a motorway group's obstacles (the
  guard rails) cost too much for 1 ms a frame, groups came late, and natively the frame
  waited for their chunks from the builder (93 ms). The user's decisions, then built in
  this order:
  1. **No frame waits for chunks** (user's decision; 3878966): `NEAR_WAIT` and
     `Remote::wait` gone; a far move's near ring is asked first and lands when it comes,
     natively as on the web. `a_far_move_fills_the_near_ring_at_once_and_the_rest_over_frames`
     is now `…_first_…` (it asserted the ring in the first frame, which only the wait
     gave); its longest frame 630 -> 11.4 ms (first move) and 33 -> 7.9 ms (second), the
     ring there after 1026 and 43 frames.
  2. **Guard rails' obstacles cheaper, the same boxes** (e1b08f4): profiled first (`guard_rail_costs`, ignored: the five groups with the most
     guard rail pieces): the fences are 60–70 % of such a group's obstacles, the ground
     lookups 90 % of the fences' (420–640 ns each, 13–20 road segments near every post);
     cutting pieces 0.1–0.3 ms, the tile 0.3–0.6. Each post's ground is now found once:
     the fences' time 2.6–5.7 -> 1.5–3.2 ms, a group's obstacles 3.7–8.2 -> 2.7–5.6 ms.
     No cheaper exact lookup: the land and the road grid are only 10–15 % of a lookup,
     the rest is each near segment's road, all needed for the exact blend.
  3. **Straight, level guard rail pieces joined into longer collision boxes** (user's
     decision; 4f30098, PROTOCOL 222): `fences::JOINED` (3 pieces, 6 m) at most, while
     every post is within `STRAIGHT` (3 cm) of the box's line and the ground within
     `LEVEL` (5 cm); runs of three from the rail's start, so every group makes the same
     boxes. 16 m boxes (8 pieces, first tried) made a car glancing off the rail stop dead
     at a box's end, 8 m ones made it bounce off; at 6 m it slides as along the pieces
     (`a_car_slides_along_a_joined_guard_rail_as_along_its_pieces`, 5–30 degrees).
     Gerach's boxes 1 767 144 -> 1 734 859; the motorway groups' fence boxes 30–45 %
     fewer; no time saved (the lookups are the time), the tile a little quicker.
  4. **The one path**, with **a budget that grows while our car waits** for the map
     (`GROWS`, up to `BEHIND_BUDGET`, 8 ms; `Stats::behind`): without it the shot's car
     was held some 300 frames more than on the thread (its DRIVE done at frame 2113
     against 1815), with it some 220 (2031).
- **Same answers**: every streamed-equals-whole and server-agreement test unchanged and
  green; the joined boxes are the whole map's on every group.
- **Figures** (results in `step3-final*/` and `step3-final-tests/` of the helpers'
  folder; `step3-final1` the one path without the growing budget, `step3-final2` a run
  on a loaded host, all frames slow, not used):
  - Motorway shot (step 2 -> now): worst `main app` frame 42.8 -> 65.9 ms (frame 367:
    32.7 ms of it `visuals::add_car_meshes`, a traffic car's meshes, not streaming,
    10.0 ms streaming; step 2's trace had that system at up to 40.8 ms too); the next
    36.3, 34.1, 31.6 ms; p99 26.2 -> 24.8, mean 13.7 -> 14.9. Streaming work a frame
    p99 5.68 -> 6.44 ms, worst 16.5 -> 12.0, over 2 ms 147 -> 462 frames, over 8 ms 7 ->
    7. `stream_map` a frame p99 0.75 -> 3.30 ms, worst 1.81 -> 5.93 (lavapipe's load
    stretches the 1 ms budget's steps). Groups read on the frame 93 (step 2: 150 on the
    thread; the one path without growth 100). The car waited for the map about 220
    frames more than on the thread at the shot's 3 m a frame (a car at 70 m/s and 60 fps
    goes 1.2 m).
  - Baunach drive (headless, one run): longest frame 5.6 ms, with a batch 3.6;
    `stepped` 3.2 ms, 22 of 780 frames over 2 ms, `behind` 8.3 ms (the join).
  - drives_across_groups: placed after 304 frames (322 on the branch, 310 on the
    thread), `stepped` 2.5 ms, 2 of 115 frames over 2 ms.
  - Unchanged: the server (`step_cost`, startup), `map_memory`, `chunk_build_costs`,
    `stream_update_costs`, `worker_memory` (the code they measure is untouched but for
    the fence boxes, which `guard_rail_costs` measures).

### Step 3b: collision boxes from the builder, only near the car (done)

- **What changed**: a group's collision boxes are `Boxed` in `Streamed::boxes` (apart
  from the group, with `partial` and the revision `made`; `Group::came` is the revision
  a group came at). The game's batches go in without them (`Changing::elsewhere`: no
  `Boxes` stage; those of groups gone or come again dropped, the rest carried over from
  the world's map, `keep_boxes_of`). `map_stream::keep_boxes` asks the builder for the
  groups' near our car (`ToWorker::Boxes`, queued before any build, the builder's parts
  made again only before its next build), puts what comes back in (`FromWorker::Boxes`,
  a tile's own arrays, `Tile::parts` / `from_parts`: nothing rebuilt on the main thread;
  `put_boxes`, `gather_obstacles` with the layer's tile kept per revision; not a change of
  `Terrain` for change detection) and drops those far off. `Terrain::settled` asks for
  boxes made with the groups it needs here (a group's left partial for a group farther
  off that came since miss nothing within the radius); the shots' `LINEUP` waits for
  the ground only (`ground_settled`). Without a builder the boxes are made in the frame.
  `Changing::new` (tests, tools) still makes them as before.
- **The near reach** (constants in `map_stream`): `BOXES_ROUND` 150 m round the focus
  always (more than a two-second replay behind, room to turn); along the car's velocity
  for `BOXES_AHEAD` 4 s, every `BOXES_STEP` (50 m), the groups `settled` will want there
  (`HOLD` plus the things' reach, 166 m on Gerach: a ring round the car smaller than that
  had the car held where a group needed there came in its ring's edge); dropped beyond
  `BOXES_KEEP` 600 m and not wanted. Measured: the builder makes a group's boxes in 1.9
  ms mean, 6 ms the longest (`change_costs`; a batch of a few up to 43 ms in the motorway
  shot under lavapipe); the longest wait for boxes asked was 0.9–1.1 s, at the join (the
  builder reading the layer first), otherwise within a frame or two; 4 s at 70 m/s is
  280 m, a group's side is 384 m.
- **Same answers**: `the_builders_collision_boxes_are_the_maps_own` (new): groups coming
  and going in a random order round two spots, the game's way (no boxes in the batch, the
  builder told the same files, asked through the messages, sometimes only some groups):
  each tile the builder hands back equals the main thread's `group_boxes` of the same
  groups, keys, boxes, grid and extent to the bit, partial alike; with every group's put
  in, the map's boxes are those `Changing::new` makes, by key, and the boxes near 200
  points come in the same order. `a_streamed_player_drives_across_groups_as_one_on_the_whole_map`
  green with corrections as Anna's (0 differing); every other streamed-equals-whole test
  unchanged. Tests changed: `a_map_read_whole_is_its_groups_all_here` reads the tiles
  from `Streamed::boxes` (moved out of `Group`, the same comparison); the streamed
  players of `net/tests/streaming.rs` get a builder thread (`Builders::on_thread`), as the
  game's scenery has one; `change_costs` also times the game's batches;
  `messages_to_and_from_the_worker_read_back` has the boxes' messages.
- **Figures** (step 3 -> 3b; results in `step3b-*` of the helpers' folder; `spans.py`
  added there: every main-app system's p99 and worst a frame and the worst frames'
  longest systems, the render world's left out):
  - Motorway shot: DRIVE done at frame 1815 (2031; the old thread's finish 1815): the
    car waits no longer than on the thread. Worst `main app` frame 65.9 -> 43.4 ms (frame
    151, the first after DRIVE's start: `add_car_meshes` 8.7, the fixed steps 7.3, crop
    tufts 6.1), p99 24.8 -> 23.7, mean 14.9 -> 14.1. Streaming work a frame p99 6.44 ->
    5.49 ms, worst 12.0 -> 14.4 (frame 1773: `crops::stream_tufts` 10.4), frames over 2
    ms 462 -> 222, over 8 ms 7 -> 5. `stream_map` p99 3.30 -> 1.88 ms, worst 5.93 -> 2.70.
    Groups handed 121 in 50 batches; groups with boxes at most 12 (before: every group
    here, up to some 49); 59 groups' boxes made, 37 dropped. Off the frame the builder's
    boxes 20 asks, 190 ms in all, 43 ms the longest (several groups).
  - Per batch (`change_costs`): the game's batch of one 2.5–2.6 ms mean, 3.3–3.5 the
    longest (with boxes, as before, 4.4–4.5), its steps 0.18 ms mean, 0.73 the longest;
    a group's boxes 1.9 ms mean, 6.0 the longest (now the builder's); handed over (a
    tile's parts out and back) and put in under 0.01 ms.
  - Headless Baunach drive (three runs): longest frame 5.6 -> 4.4–4.5 ms, with a batch
    3.6 -> 4.1–4.3 (frame 71: the join, the budget grown while waiting); `stepped` 3.2 ->
    1.6–2.0 ms, 0–1 of 137–143 frames over 2 ms; groups with boxes at most 13 (of some 27
    here), 34 made, 24 dropped; `behind` 8.1–8.3 ms.
  - drives_across_groups: placed after 610–628 frames (304: the builder reads the layer,
    0.9 s, before it makes the first boxes; the test's frames take a few ms, so that's
    some 300 frames), `stepped` 1.7 ms, none of 21 frames over 2 ms, corrections 0 as
    Anna's.
  - Unchanged: the server (`step_cost` 178.0 µs, it keeps every group's tiles:
    `map_memory`'s tiles 82.3 MiB, 1.92 M boxes in 861 tiles, the map's data 389 MiB);
    `worker_memory` 57.3 MiB for the layer (its 25 groups 9.7 MiB, 26 ms: their parts
    are now made at the next build, so the chunk after costs that).
- **Other `Changing` stages** (decision 4): all well under the step budget now
  (`change_costs`: a slice inflated 0.32 / 0.60 ms, a read 0.17 / 0.45, its road grid
  0.25 / 0.51, the lists 0.19 / 0.57, the chunks 0.09, the obstacles together 0.25 /
  0.33; in the motorway trace `stream_map` p99 1.9 ms a frame). Moving them to the
  builder isn't clean: the main thread needs the group itself (its chunks, lakes, road
  blocks and things, for the ground and the physics), so the builder would hand back
  every group's parts as arrays, as large as the group's file inflated (about 180 KB a
  group), to be gathered on the main thread all the same, and a second encoding of every
  group would have to stay equal to the files'. Not done.
- **To know**: a join now waits for the builder to read the layer (about a second)
  before its first boxes; the builder could make its `Parts::new` after the first boxes
  (not done: `Parts::again` of none isn't `Parts::new`).
- **Baunach in a shot** (decision 3; `baunach.sh` in the helpers: `DRIVE="20,150;645,2572;2600,4360"`,
  3543 m from Baunach towards Breitengüßbach, traffic 30, `STEP=0.1`, 2000 frames, Tracy;
  `spans.py` and `frames.py` over frames 151–2020): before (on step 3) DRIVE wasn't done by
  frame 2000, now at 1921. Streaming work a frame p99 6.25 -> 5.48 ms, worst 15.6 -> 7.7
  (before: frame 171, a group's obstacles 14.3 ms on the frame), over 8 ms 9 -> 0;
  `stream_map` worst 14.9 -> 3.9 ms. `main app` worst 50.5 -> 49.5 ms, p99 25.9 -> 24.0,
  mean 14.4 -> 14.1. **The main thread's longest frames there, by system** (worst a frame
  before / after, p99 a frame; for steps 4 and 5 and beyond, whatever their step):
  - `visuals::add_car_meshes` (a traffic car's meshes added): 11.9 / 20.0 ms, p99 about
    1; the worst frame of both Baunach runs and of the motorway one (9.2 there; 32.7 in
    step 3's). The biggest single spike.
  - The fixed steps (`run_fixed_main_schedule`, of it `sim::simulate`, our car): 23.9 /
    15.5 ms, p99 10–11 (`simulate` 15.7 / 11.4, p99 6.5–7). Under `STEP=0.1` a frame
    takes a tenth of a second of steps (several of them), so the shot overstates this;
    at 60 fps a frame has one or two.
  - bevy's `check_entities_needing_specialization` for our extended materials (`WetLook`,
    `Sway`, `WireLook`): 15.4 / 10.7 ms in single frames (meshes of those materials
    spawned: chunks, wires), p99 under 1.
  - bevy's visibility: `reset_view_visibility` 24.1 ms (frame 151, before; 5.6 after),
    `check_dir_light_mesh_visibility` 18.2 (before), `propagate_parent_transforms` 6.2,
    `update_mesh_previous_global_transforms` up to 4.1.
  - `bevy_egui::run_egui_context_pass_loop_system`: 10.7 / 5.5 ms (the HUD and panels).
  - Streaming's own: `scenery::stream` 8.2 / 6.7 ms (p99 2.2–2.6: reading a chunk's
    arrays, spawning), `crops::stream_tufts` 6.2 / 5.8 (10.4 on the motorway),
    `rail::keep_railway` p99 2.0–2.2 a frame (made again on every change of `Terrain`),
    `scenery::reload` 6.5 / 3.4, `backdrop::compose` 6.0 (after), `terrain::edge::draw_barricades`
    p99 1.0, `traffic::parked::park` p99 0.6.

### Step 4: entities, only what changed (done)

- **What changed**: `stream::Following` (`src/terrain/stream/follow.rs`) tells a consumer
  which groups came and went since it last looked (by the revision each came at, so a
  group gone and come again is both; another map or the same one read again: all came).
  An item made of the map is made again only when a group its making may look at
  (`ByGroup`: a box round it, a superset) came while it was left out or went while it
  was made (`to_redo`): a function of the map and of those groups, so the same as all at
  once. Following the groups now:
  - the edge barricades (`edge::draw_barricades`: despawned and drawn all on every
    batch before);
  - the parked cars (`park`: each spot's car kept, only spots a group came or went near
    set down again; the list and the obstacles' grid only when a car changed, in the
    spots' order as before; `show_parked` keyed by spot, so a batch takes away only
    those whose ground went: before, every drawn car was despawned and spawned again);
  - the level crossings (`rail::keep_railway`: made whole on every change of `Terrain`,
    most frames while streaming; now per map for the timetables and per segment of the
    line, `Terrain::segment_crossings` / `gather_crossings`);
  - the ambience's places (`cue`: gathered anew, and what's heard started afresh, on every
    change of `Terrain`; now the houses by `Terrain::id`, the rest per map);
  - crops' tufts (`stream_tufts`: the waiting tiles all tried again and every outline
    dropped on a miss; now a waiting tile is tried again only when a group came near,
    a built one dropped when one went, only outlines with all their chunks round here
    kept, and the outlines a tile looks into made first, each a budgeted piece of its
    own; a piece isn't started when the longest of its kind lately wouldn't fit the
    budget).
  Already only what changed, unchanged: the shops' and events' markers and event objects
  (only those whose ground was missing, `shops::Missed`), the lanterns' lights (by
  `Terrain::id`), the scenery's chunks. `things::tall` / `things::wires` respawn only on
  `scenery::Reload` (another map); `backdrop::compose` is a render node, not a consumer.
- **Decisions this step made** (within the plan): nothing follows `is_changed` on
  `Terrain` any more (the fetcher's boxes and the parked cars touch it every frame).
  No spawning budget beyond the tufts': a group brings a few barricades and some tens of
  parked cars (a quarter of a millisecond at most below), only a new map spawns them
  all (as before). The parked cars' grid is still made whole when a car changes (a few
  hundred boxes, well under 0.1 ms; a grid per group would need the boxes' order kept
  across tiles).
- **Same answers**: a test per consumer, groups of a pool coming and going in made-up
  orders (`stream::tests::comings_and_goings`, some groups coming again replaced) against
  the groups at the end all at once, to the bit:
  `the_edge_barricades_follow_the_groups_as_drawn_all_at_once` (each barricade's place
  and mesh), `parked_cars_follow_the_groups_as_parked_all_at_once` (the cars, their
  boxes in the obstacles in order, those drawn), `level_crossings_follow_the_groups_as_found_all_at_once`
  (and the whole map's once every group came), `the_places_follow_the_groups_as_found_all_at_once`,
  `tufts_follow_the_groups_as_built_all_at_once` (each tile's mesh, those waiting, every
  tile in reach tried). No existing test changed; every streamed-equals-whole and
  server-agreement test unchanged and green.
- **Figures** (results in `step4/`, `step4-motorway/`, `step4-motorway-v1/` (before the
  tufts' outlines were pieces of their own), `step4-baunach/` of the helpers' folder):
  - Per batch (`stream_update_costs`' new lines: 16 groups here, all of them at once,
    which each did on every batch before, against one group coming; noisy, a frame
    without a change 0.06-0.1 ms): the edge barricades 1.1-3.2 -> 0.27-0.42 ms; the
    parked cars with their grid and those drawn 1.6-1.8 -> 0.24-0.28; the level
    crossings 2.0-2.2 -> 0.12-0.14 (and none on frames without a batch). The ambience's
    places (its test's batches, some 700 houses) 0.16 -> 0.02-0.03 ms.
  - Motorway shot (step 3b -> now; DRIVE done at frame 1815 as before): worst `main app`
    frame 43.4 -> 52.8 ms (frame 151: `visuals::add_car_meshes` 20.3, out of scope; 8.0
    ms of it streaming), p99 23.7 -> 21.4, mean 14.1 -> 13.7. **Streaming work a frame
    p99 5.49 -> 4.90 ms, worst 14.4 -> 8.0**, over 2 ms 222 -> 153 frames, over 8 ms 5 ->
    1. By span, p99 a frame / worst: `crops::stream_tufts` 3.29 / 10.39 -> 2.30 / 6.91
    (a tile now 0.94 / 1.64, an outline 5.5 / 6.9: one outline is the worst left, the
    backlog); `rail::keep_railway` 1.79 / 2.95 -> 0.02 / 0.28;
    `terrain::edge::draw_barricades` 1.06 / 1.27 -> 0.02 / 0.12; `traffic::parked::park`
    0.57 / 1.59 -> 0.15 / 0.62 ("map: parked cars put back" 0.59 / 1.60 -> 0.17 / 0.63);
    `audio::ambience::cue` 0.56 / 1.72 -> 0.14 / 0.20; `show_parked` 0.01 / 0.09 ->
    0.01 / 0.05; unchanged: `scenery::stream` 2.08 / 3.54 -> 1.79 / 4.16,
    `scenery::reload` 1.47 / 6.19 -> 1.44 / 2.94, `stream_map` 1.88 / 2.70 -> 1.74 /
    2.94. (The first run, before the outlines were pieces: tufts 2.77 / 9.79, a single
    tile up to 9.8 ms with its outlines.)
  - Baunach shot (step 3b -> now; DRIVE done at frame 1921 as before): worst `main app`
    49.5 -> 51.4 ms (frame 1308: `bevy_egui::output::process_output_system` 23.4, 0.4
    ms streaming), p99 24.0 -> 23.1, mean 14.1 -> 13.8. **Streaming work a frame p99
    5.48 -> 3.93 ms, worst 7.7 -> 6.7**, over 2 ms 224 -> 160, over 8 ms 0 -> 0. By
    span: `crops::stream_tufts` 2.66 / 5.78 -> 1.80 / 5.55; `rail::keep_railway` 2.16 /
    2.90 -> 0.02 / 0.74; `draw_barricades` 1.05 / 1.19 -> 0.02 / 0.13; `park` 0.66 /
    1.16 -> 0.14 / 0.45; `cue` 0.59 / 1.27 -> 0.15 / 0.22; `show_parked` 0.03 / 0.25 ->
    0.02 / 0.26.
  - Headless Baunach drive (one run; its only consumer of these the parked cars):
    longest frame 4.4-4.5 -> 5.2 ms (frame 151, no batch), with a batch 4.1-4.3 -> 4.1,
    a batch put in place 2.7 ms at most (the parked cars put back in it), `stepped` 1.7
    ms: within noise.
  - Not measured again (code not touched): the server, `map_memory`,
    `chunk_build_costs`, `worker_memory`, `change_costs`.
- **To know**: the main thread's longest frames are now bevy's and the traffic cars'
  meshes (`visuals::add_car_meshes` up to 20 ms, egui's output once 23 ms), the fixed
  steps under the shots' `STEP`, then the scenery's chunks (`scenery::stream`, step 5)
  and a tuft outline (up to some 7 ms under the shots' load).

### Crops' tufts on the builder, their ring by speed (done; added by the user before step 5)

- **What changed**: the tiles of tufts are made by the chunks' builder
  (`crops::TuftBuilder` in `scenery::worker`'s `Builder`; the same messages natively and
  on the web: `ToWorker::Tufts`, a tile's mesh back through `arrays`). It keeps the
  tiles in a queue of their own, a piece (an outline a tile looks into, or the tile) at a
  time and only when nothing else is asked, so tufts never delay chunks or collision
  boxes, and its own outlines for them (only the whole map's, as before). The main
  thread only asks (the tiles wanted nearest first, the list replacing the one before,
  sent when the wanted set changed) and spawns what comes back within `TUFT_BUDGET`; it
  never waits (user's decision), and takes a tile only at its map's revision. The ring
  follows the camera's speed (`TuftRing`): all of `TUFT_FADE` up to about 40 km/h, none
  from about 85 km/h (`TUFT_SPEEDS`; user's decision: skip them at speed), the shader's
  fold with it. No network message changed (no `PROTOCOL` bump).
- **Decisions this made** (within the request): without a builder (the web without a
  Worker) there are no tufts; the builder's tuft outlines are apart from the chunks'
  (theirs may be kept from a build that missed a neighbour).
- **Same answers**: `tufts_follow_the_groups_as_built_all_at_once` now goes through the
  builder (in place) and also checks every tile against `tufts` on the map read whole,
  every attribute and index to the bit; `the_tufts_ring_is_empty_at_speed` (new): no
  tile and nothing asked at 120 km/h, the ring back once stopped.
- **Figures** (main thread, the same tools; before on 58a810f; results in
  `tufts-before-*` and `tufts-after-*` of the helpers' folder):
  - Baunach shot (DRIVE done at frame 1921 both): `crops::stream_tufts` p99 a frame
    2.22 -> 0.12 ms, worst 6.56 -> 0.30, total 304 -> 29 ms. Streaming work a frame p99
    4.62 -> 3.35 ms, worst 8.0 -> 6.8, over 2 ms 164 -> 98 frames. `main app` p99 21.9
    -> 21.7, worst 32.2 -> 32.3 (not streaming). Off the frame the builder: 1430 tiles
    (183 ms, the longest 1.6 ms) and 76 outlines (78 ms, the longest 5.8); before, on the
    frame, 1502 tiles (188 ms) and 133 outlines (103 ms, the longest 6.5).
  - Motorway shot (DRIVE done at frame 1815 both): `crops::stream_tufts` p99 3.69 ->
    0.02 ms, worst 7.47 -> 0.17, total 343 -> 15 ms. Streaming work a frame p99 4.87 ->
    3.00 ms, worst 11.0 -> 6.5, over 2 ms 157 -> 86 frames, over 8 ms 1 -> 0. `main app`
    p99 21.0 -> 19.9, worst 31.4 -> 33.9 (frame 385, 1.9 ms streaming). The builder made
    205 tiles and 25 outlines (39 ms in all) where the frame made 2233 tiles and 205
    outlines (326 ms): at speed there are none.

### Town frames (done; added by the user before the tufts)

- **What changed**: still cars are posed once (`pose_parts` and the lights write only
  what changed); lantern lights faded out or out of view are hidden; car body meshes are
  built about 5x faster (colours made linear once per tone); at most `CARS_A_FRAME` new
  cars get their meshes a frame, the nearest first (our own always); our car is spawned
  with `Visibility` (no B0004 warnings); the rule "change only what changed, measure in
  a town" in `CLAUDE.md`.
- **Found not to matter** (sandbox, Baunach): parked cars' entity count (all off: the
  same frame time), the lights' count (clustering costs per view), egui.
- **Found to matter, left for 4b and 4c**: the wind's material rewritten every frame;
  traffic cars' part count. Worst `add_car_meshes` frame 38.5 -> 6.8 ms.

### Step 4b: the wind without rewriting materials (done)

- **What changed**: the trees' and crops' shaders take the time from bevy's
  `globals.time` (the main pass from the view bindings; the prepass's layout, the
  shadows' too, has it at binding 1, which the shaders declare themselves). The gust is
  told every `wind::TOLD_EVERY` (0.5 s; `wind::Told`, `wind::Eased`: from what the
  shaders showed then to the gust now, linearly, so the shown gust is the wind's half a
  second late), with the lull and gust amounts as constants in the uniforms. The crops
  also get the wave trains' phases at the gust's start (`crops::Rolling`; the shader
  rolls them on by the integral of the easing gust's speed), the tufts' ring share eased
  on the same beat (`TuftRing::shown`; tiles kept out to the larger of it and the ring's
  own, so none is dropped while shown), and the camera from the view
  (`view.world_position`). The water's sky tint and sun are written at most every
  `TOLD_EVERY` (at once on a change of setting). So the three materials are written
  only on those beats, not every frame. A shot diagnostic counts the meshes marked
  changed a frame, by material (`MESHES="from,to"`, its own commit).
- **Decisions this step made** (within the plan): a linear ease towards the gust now
  (aimed ahead, extrapolating from the last half second, it strayed further: 0.21 off
  against 0.18; the gust is too rough to foresee over half a second); the time wraps
  every hour (bevy's `elapsed_secs_wrapped`, as the water already had): the trees and
  crops jump once then.
- **Same answers / same look**: no physics touched. Screenshots before and after (`STEP`,
  `TIME=day`, the recipes' trees over the forest pond at frames 100 and 120, ripe grain
  with tufts by a track, the waves from 6 m at 100 and 120, the village stream, the
  pond): mean pixel difference 0.001–0.52 (0.00–0.44 % of pixels over 16), against 3.8
  and 1.5 between the same view's frames a second apart; looked at, the same. New test
  `the_gust_is_told_rarely_and_shown_smoothly` (written 120 times in 60 s at 60 fps,
  never more than 0.006 a frame, within 0.04 of the wind's gust half a second before);
  `the_trees_lean_with_the_gust_and_stand_still_when_off` rewritten for the new
  uniforms (the same assertions).
- **Figures** (Baunach shot, `baunach.sh` with `MESHES=151,2000`, frames 151–2020; DRIVE
  done at frame 1921 both; before on 28736e6 with the diagnostic, results in
  `step4b-before/` and `step4b-after/` of the session's scratchpad, the after one with
  `frames.py`, `town.py`, `spans.py` and `tracy-csvexport`'s stats (`stats.tsv`; the
  `-u` export, 1.8 GB, not kept)):
  - **Meshes marked changed a frame: 246 -> 118** (trees 99.5 -> 20.1, crops 25.8 ->
    5.3, water 32.9 -> 9.5; the rest unchanged: car parts 30 / 25, standard 27 / 26,
    other 31 / 32, for 4c). Under `STEP=0.1` a frame is 0.1 s, so the trees are still
    told every fifth frame; at 60 fps it's every thirtieth.
  - `prepared_mesh_producer` 0.564 -> 0.496 ms a frame (worst 1.76 -> 2.41);
    `extract_meshes_for_gpu_building` 0.273 -> 0.249; `collect_meshes_for_gpu_building`
    0.266 -> 0.227; the trees' and crops' `prepare_erased_assets` 0.107 / 0.077 -> 0.026
    / 0.018; `specialize_material_meshes` 0.115 -> 0.085 (render world, lavapipe's
    thread).
  - `main app` median 14.0 -> 14.1 ms, mean 15.2 -> 14.9, p99 30.3 -> 27.6, worst 58.3
    -> 45.1 (frame 398: the fixed steps 9.9 ms; mostly noise: the main app's work this
    step touches was some 0.01 ms a frame). Streaming work a frame p99 4.25 -> 4.03 ms,
    worst 13.3 -> 8.0, over 2 ms 149 -> 130 (untouched code: noise).
- **To know**: what's left re-prepared every frame is the moving cars' parts (4c) and
  the rest (`standard`, `other`: the sky dome, tire marks, spray and so on: some 58 a
  frame).

### Step 4c: traffic cars' small parts only near (done)

- **What changed**: another car's small parts (arms, uprights, coilovers, spokes, the
  flat tire: `PartKind::small`) and a rig's spokes get an abrupt `VisibilityRange` of
  `visuals::PARTS_RANGE` (40 m); our own car's have none. A part of another car or rig
  that no view saw last frame (beyond the range, out of sight, hidden) isn't posed
  (`Part::stale`, `RigWheel::stale`) until one does: it shows its old pose for that one
  frame. The shots' `MESHES` also counts the meshes moved and seen a frame, by material,
  and those moved unseen (its own commit; the before drive measured again for it).
- **Decisions this step made** (within the plan): 40 m (a 3.5 cm arm is under a pixel
  there at 1080p, a spoke about one); every close view (chase, driver's seat, the shops'
  scenes in their rooms, watching) is well within. Our own car is left out all the same.
  Parked cars get the range too (they're other cars: fewer meshes drawn, nothing posed
  anyway). Abrupt ranges are fine on the web (`scenery::crossfades`).
- **Same answers / same look**: no physics touched. Screenshots before and after (our
  flat tire close, a lined-up car close, a traffic car close and one at 45 m): the parts
  show close up as before. `a_car_standing_still_touches_none_of_its_meshes` now also
  checks an unseen car's parts wait and are posed once seen;
  `another_cars_small_parts_have_a_range` (new).
- **Figures** (Baunach shot, `baunach.sh` with `MESHES=151,2000`, frames 151–2020, DRIVE
  done at frame 1921 both; before on e72afa1, the diagnostic's commit, since step 4b's
  after had no moved count; results in `step4c-before/` and `step4c-after/` of the
  session's scratchpad (`frames.txt`, `town.txt` with traffic's systems, `spans.txt`,
  `stats.tsv`, `shot.log`); `step4c-after-loaded/` a first after run on a loaded host,
  every system slower, the untouched car step's worst 62 ms, not used):
  - **Meshes moved and seen a frame 579.5 -> 259.8, of them car meshes 465.4 -> 154.7**
    (moved unseen 431.8 -> 792.2; meshes marked changed 110.6 -> 99.3).
  - ms a frame: `pose_parts` 0.150 -> 0.053; `prepared_mesh_producer` 0.479 -> 0.295;
    `extract_meshes_for_gpu_building` 0.242 -> 0.217; `check_visibility_cpu_culling`
    0.204 -> 0.180; `check_dir_light_mesh_visibility` 0.153 -> 0.150;
    `propagate_parent_transforms` 0.125 -> 0.141 (hidden parts still propagate: noise);
    `check_visibility_ranges` 0.048 -> 0.048; `extract_visibility_ranges` 0.018 -> 0.069
    (every ranged entity extracted). Those together 1.42 -> 1.15 ms.
  - `main app` median 13.4 -> 13.1 ms, mean 14.3 -> 13.6, p99 28.3 -> 21.0, worst 45.4 ->
    30.6 (mostly noise). Streaming work a frame p99 3.73 -> 3.43 ms, worst 11.5 -> 5.9
    (untouched code: noise).
- **To know**: the moving cars' tires, rims, bodies, undersides and lamps (some 155
  meshes a frame here) are still extracted and prepared every frame, and hidden parts
  still have their transforms propagated (bevy does that whatever the visibility).

### Step 4d: the ground under the wheels, and no catch-up spiral (done)

- **What changed**: measured first (a500025 fixes the `replay` span's step count, which
  wrapped below zero after the history was cleared; f42e7db adds
  `ground_in_a_car_step`, ignored: the Baunach drive's route, `baunach_drive` in
  `sim::handling`, the car put on it every second at 20 m/s as `DRIVE` does, its car steps
  timed and its ground lookups recorded, `Terrain::lookups_in`, and made again alone). A
  car step makes 267 lookups (six a wheel a substep, the body's box), three quarters of
  its time. Then (0b1fc19) the lookup: a road's segment whose box is too far from the
  point is passed over before the exact reckoning (beyond its road's reach, or no further
  over the point than a segment of its road found before; `SURE` covers the rounding;
  7.6 of a cell's 22 segments reckoned, from all), the waves' sines summed side by side
  with the quarter picked without a branch (a jump table mispredicted half the time),
  stored by field, and the ribs and the body's box ask for no surface
  (`Terrain::height_under`, `ground_under`). No hint kept: nothing in or beside the
  physics' state. Then (9fad518) the caps: a frame runs at most `client::MOST_FRAME`
  (0.1 s, 12 steps; was 1 s) of fixed steps, the time past it dropped (the server drives
  the steps again and corrects our car); a correction drives at most
  `predict::MOST_REPLAYED` (216 steps) again, past it the server's state is taken as it
  is (`Report::snapped`, logged), also for `Prediction::start` and driving on after
  holding.
- **Decisions this step made** (within the plan): the replay's cap is 1.8 s, not lower:
  at half a second `over_bad_wifi_the_server_keeps_correcting_our_car` (1.5 s stalls:
  some 200 steps to drive again) and `a_way_getting_quicker_moves_the_offset_without_pulling_our_car_back`
  (250 ms each way: about 90) failed, every correction taken as it was putting the car
  seconds back. A correction's length follows the round trip, not the frames, so the
  frame's cap is what ends the spiral; the replay's only bounds a one-off. The frame's at
  0.1 s: at 10 fps and up nothing is dropped. Not tried: keeping each wheel's road from
  the step before (the lookup must still see every segment of the cell for the same
  answer; the box test does the passing over instead), precomputed segment lengths
  (memory, and what's left of the reckoning is small).
- **Same answers**: `the_ground_is_what_it_was_to_the_bit` (new) holds every lookup of
  60 s of the Baunach drive, points along every road and 200 000 over the map, with and
  without the surface, to the lookup as it was (`ground_and_roads_before`, kept for the
  tests in `src/terrain/ground_before.rs`), and the surfaceless heights and normals to
  the old lookup's with it; `waves_are_what_they_were_to_the_bit` (new) the waves and
  sines. With `SURE` at -0.5 it fails. `ground_cost`'s sum unchanged. Every physics,
  replay, streamed-equals-whole and net test unchanged and green; new
  `a_slow_frame_catches_up_a_tenth_of_a_second_and_the_server_corrects_our_car`,
  `a_correction_too_long_to_drive_again_is_taken_as_it_is`.
- **Figures** (before: `ground_in_a_car_step` on f42e7db, two runs each, and step 4c's
  Baunach shot; after: the same, and one Baunach shot (`baunach.sh` with
  `MESHES=151,2000`, frames 151–2020, DRIVE done at frame 1921 both), results in
  `step4d-after/` of the session's scratchpad (`frames.txt`, `town.txt` with the car's
  spans, `spans.txt`, `stats.tsv`, `shot.log`)):
  - `ground_in_a_car_step` (21 258 steps, 3.5 km): a car step 200.4–201.1 -> 153.8–154.0
    µs (-23 %); a lookup 574 -> 393–394 ns (-31 %); **the ground's share of a car step
    76.2–76.4 -> 68.3 %**. The replay is car steps (in step 4c's shot its one long
    replay, 71 steps, took 290 µs a step against 282 for a car step): the ground about
    74 -> 66 % of it.
  - `step_cost` 175.7 -> 138.4 µs a step (the server's too); `ground_cost` 513 ns (step
    1's 648), the same sum.
  - Baunach shot: `car step` mean 282.3 -> 213.3 µs (-24 %), worst 2.72 -> 2.01 ms;
    `sim::simulate` 3.60 -> 2.73 ms a frame; the fixed steps (`run_fixed_main_schedule`)
    6.71 -> 6.00 ms a frame; `reconcile` worst 20.7 -> 1.0 ms (before: the join's
    71-step replay, 20.6 ms; this run had only replays of 3–5 steps, 0.7–1.0 ms each).
    `main app` median 13.1 -> 12.5 ms, mean 13.6 -> 13.1, p99 21.0 -> 22.0, worst 30.6 ->
    47.7 (frame 436: bevy's `check_visibility_cpu_culling` 30.5 ms, untouched; the other
    untouched systems as before, egui 847 / 850 µs a frame, so not a loaded host).
    Streaming work a frame p99 3.43 -> 3.52 ms, worst 5.9 -> 7.5 (untouched: noise).
    The shot's `STEP` (0.1 s) is exactly `MOST_FRAME`: its frames still run 12 steps.
- **To know**: the user can repeat the Chromium recording after the deploy. On the web
  (`opt-level = "z"`, no SIMD) the passing over and the branch-free quarters help as
  natively; the side-by-side waves only natively.

### Step 5: mesh uploads (done)

- **Measured first** (a Baunach shot on 3f4e53e, step 4d's code, `baunach.sh` with
  `MESHES=151,2000`; `spawns.py` added to the helpers: frames by the chunks spawned in
  them, with `scenery::stream`, the systems new meshes make work in the main world
  (`check_entities_needing_specialization`, `calculate_bounds`,
  `mark_3d_meshes_as_changed_if_their_assets_changed`) and the upload in the render world
  (`allocate_and_free_meshes`, `prepare_assets` / `extract_render_asset` of `RenderMesh`,
  counted for the frame they extracted)). Outside a fill the builder's chunks already
  landed one a frame; while the view filled after a far move (the join, and DRIVE's
  start at frame 150: its car put at the route's start) every finished one landed, 4–5 a
  frame for some 30 frames. In the drive (frames 151–2020), by chunks spawned a frame
  (frames; `main app` mean / worst; `scenery::stream` mean / worst; the new meshes'
  systems mean; the upload mean / worst, ms):
  - 0: 1432; 12.5 / 35.0; 0.29 / 1.2; 1.12; 0.23 / 1.5
  - 1: 413; 13.2 / 29.1; 0.70 / 3.0; 1.28; 1.15 / 6.8
  - 2–3: 8; 16.9–18.0 / 18.6; 1.9–2.1 / 3.0; 1.85; 2.7–3.0 / 4.6
  - 4–5: 17; 17.6 / 22.1; 3.04 / 7.5; 1.76; 4.68 / 9.1; 3 of them over the drive's
    `main app` p99 (20.5 ms), against 3 of the 413 with one.
  So a chunk costs about 1 ms on the main thread (its arrays read, mostly; spawning it,
  the `chunk spawned` span, 0.03) and about 1 ms of upload, and frames landing several
  were some 4.5 ms longer: long. Headless (`a_far_move_fills_the_near_ring_first_and_the_rest_over_frames`,
  no render world, frames well under a millisecond, the fill the builder's pace): 111
  and 107 chunks in 1713–1808 and 898–912 frames, the longest frame 5.4–11.4 and 4.4–4.9
  ms (the first frames').
- **What changed**: the builder's finished chunks land `scenery::SPAWNS_A_FRAME` (1) a
  frame, the nearest first, also while the view fills; a far move's near ring still
  lands, all of it, as it comes (it counts against the frame's one). Finished chunks
  wait in `Scenery::building` meanwhile (at most `remote_in_flight` of them: no more are
  asked while they wait). The web without a Worker unchanged (its builds in the frame
  are what's long there, within its budgets).
- **Decisions this step made** (within the plan): one a frame, the rule outside a fill
  already, rather than a second cap for fills: a fill after a far move now takes about as
  many frames as chunks beyond the near ring (DRIVE's start in the shot: 106 frames, was
  some 32; at 60 fps under two seconds, the nearest first, the near ring at once).
- **Same answers**: no physics, mesh or protocol change; the chunk tests
  (`a_streamed_maps_chunks_from_the_builders_thread_are_the_whole_maps`, `…_from_the_worker_…`,
  `…_come_and_go_with_its_groups`, `chunks_come_as_the_camera_drives_on`, the far move's)
  unchanged and green.
- **Figures** (before -> after; results in `step5-before/` and `step5-after/` of the
  session's scratchpad: `spawns.txt` (frames 1–2020), `spawns-drive.txt` (151–2020),
  `farmove.txt`, `stats.tsv`, `shot.log`, and for the after also `frames.txt` and
  `spans.txt`; no `town.txt`; the before's `frames.py` figures are step 4d's (same
  code)). DRIVE done at frame 1921 both.
  - Frames landing several chunks in the drive: 25 -> 1 (frame 151, the near ring's 4:
    `main app` 21.7 ms, upload 7.6).
  - The join's frames (1–150): frames with 2–5 chunks 53 -> 1 (frame 2, the near ring).
  - `scenery::stream` a frame p99 2.42 -> 1.76 ms, worst 5.94 -> 5.73; a frame with one
    chunk 0.70 -> 0.81 mean (the fill's chunks are among them now).
    Streaming work a frame p99 3.52 -> 3.25 ms, worst 7.5 -> 6.1, over 2 ms 110 -> 98.
  - `main app` (untouched systems, noise): p99 22.0 -> 22.8, worst 47.7 -> 38.8 (frame
    921, the fixed steps 10.3), mean 13.1 -> 13.2; frames with one chunk 13.2 -> 13.9 mean,
    those with none 12.5 -> 12.9 (this run a little slower throughout).
  - The upload: a frame with one chunk 1.15 -> 1.27 ms mean (one frame left out: both
    `allocate_and_free_meshes` and a material's `prepare_erased_assets`, on two threads,
    stalled the same 345 ms at once at frame 231, the main app's frame 14.5 ms: a wait
    on lavapipe or the host, not the data; 0.51 ms a frame mean over the run either
    way); its worst 9.1 -> 7.6 (the near ring's).
  - Headless far move: 1762–1844 and 877–892 frames, the longest frame 6.8–11.9 and
    3.8–4.9 ms (the same: the builder's pace).
- **What this can and can't tell about a real GPU**: lavapipe draws on the CPU (650 ms a
  render frame here), so the render world's spans are CPU time; the upload's
  (`allocate_and_free_meshes` writing the meshes with `write_buffer`) is a copy into
  wgpu's staging memory on a real GPU too, so about as long on the render thread, the
  transfer itself the GPU's and not measured. The main thread's share (reading the
  arrays, the new meshes' systems) is the same on any GPU. On the web the render world
  runs on the main thread (WebGL 2's `bufferData` there), so a chunk's whole cost, some
  2 ms here, is in the one thread's frame: the cap matters most there.
- **Not measured again** (code not touched): the motorway shot, the headless Baunach
  drive and the other tests of "Measuring" (`change_costs`, `stream_update_costs`, the
  server's, `map_memory`, `chunk_build_costs`, `ground_cost`, `worker_memory`): step
  4d's and earlier figures stand for step 6.

### Step 6: the result (done)

- **Thresholds**: `a_streamed_drive_through_baunach_has_no_long_frames` and the new
  `a_streamed_drive_along_the_motorway_has_no_long_frames` (the motorway's longest
  carriageway at 40 m/s) share `LONGEST_FRAME`, 50 -> 15 ms (one loading path now, so one
  threshold for both of the old ones).
- **Final figures** (step 0 -> now; results in `step6-tests-1..3/`, `step6-server.txt`,
  `step6-motorway/` of the session's scratchpad; the Baunach shot is step 5's, no game
  code changed since):
  - Headless Baunach drive: longest frame 4.5–5.5 ms (thread) / 5.6–5.8 (in the frame)
    -> 3.1; with a batch 2.4–4.0 / 2.3–2.6 -> 3.0–3.1 (the join); `stepped` 3.1 ->
    1.5–1.7 ms. Headless motorway drive (new): 2.7–2.9 ms, with a batch 1.9–2.0.
  - Across groups: longest put in place 0.62 -> 0.69 ms, `stepped` 2.8 -> 1.7 ms;
    placed after 670 frames (304 at step 1: the builder reads the layer first).
  - Motorway shot (DRIVE done at frame 1815 both): `main app` worst 62.8 -> 30.4 ms, p99
    41.0 -> 21.4, mean 14.2 -> 13.1; streaming work a frame p99 27.5 -> 2.90 ms, worst
    43.9 -> 11.2 (one frame's `scenery::stream`, 10.8 ms, spawning one chunk; its next
    worst 3.1), over 2 ms 97 -> 66 frames, over 8 ms 42 -> 1.
  - Baunach shot (first measured on step 3): `main app` worst 50.5 -> 38.8, p99 25.9 ->
    22.8; streaming p99 6.25 -> 3.25 ms, worst 15.6 -> 6.1; DRIVE not done by frame 2000
    -> done at 1921.
  - `change_costs`: a batch of one 4.7–5.0 -> 4.2–4.4 ms (the game's, boxes made by the
    builder, 2.4–3.6). `stream_update_costs`: `add_group` 7–8 -> 7 ms, `Parts::again`
    10–11 ms (now the builder's, off the frame); a group coming: parked cars 1 -> 0.19–0.23
    ms, barricades under 1 -> 0.26–0.33, railway under 1 -> 0.12–0.14.
  - Server: `step_cost` 175.5–176.1 -> 136.8–137.2 µs (-22 %); `a_full_grid_costs`
    3981 -> 3027, 6362 -> 4905, 469 -> 390 µs. The binary: first frame 3.81–3.88 ->
    3.33–3.54 s, "Listening" 1.91–1.99 -> 2.99–3.20 s (the obstacles made before it),
    VmHWM 394 -> 464–465 MB (+18 %), VmRSS 394 -> 436–439.
  - `map_memory`: the map's data in the running game 371.2 -> 388.9 MiB (+4.8 %);
    `parse` and the obstacles 3.35 -> 3.39 s. `chunk_build_costs` mean 8.23 -> 7.14 ms,
    longest 18.5 -> 16.6. `ground_cost` 646 -> 519 ns, the same sum. `worker_memory`
    57.3 -> 57.1 MiB (153 peak), 25 groups 9.5 -> 9.7 MiB, a chunk 17 -> 37 ms (the
    groups' parts made before it now).
  - Not measured: the editors (step 2's stand), the Chromium smoke test.
- No stop condition hit: the server's step cost is better, its memory +18 % and the
  map's data +5 % (under 25 %).
