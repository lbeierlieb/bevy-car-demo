# Cleanup plan

A maintenance series: an audit of the whole repo (client leftovers from the single-player
days, stale notes, tests, dead code, special cases), then the fixes in chunks, one agent
per chunk, one after the other (never two agents in the repo at once: one working tree,
one target dir). This file is the brief for the chunks still to do. Delete a chunk's
section when it's done; delete the file when all are (what's left open goes into
`docs/backlog.md`).

Line numbers are the audit's and have moved since: find things by name.

## Rules for every chunk

- Read `/repo/CLAUDE.md` first and follow it; then the topic notes named in the chunk.
- Work in `/repo` on `main`. Build and test only through `bash tools/dev/check.sh` (full,
  about 100 s; must pass before every commit) or the single-test command in "Sandbox
  workflow". `check.sh fix` formats.
- Atomic commits, nothing left uncommitted, never push. Subjects in the style of
  `git log --oneline`; "(protocol N)" in the subject when `PROTOCOL` was bumped.
- Verify every item against the code before changing it (grep the callers). If the
  audit was wrong, skip the item and say so in the report.
- No behaviour change beyond what the chunk says. Physics numbers and wire bytes stay
  as they are unless the chunk says otherwise.
- Keep the notes true (topic `CLAUDE.md`, `NOTES-reference.md`, the skills): no
  history, open items only in `docs/backlog.md`.
- Load the `screenshots` skill before taking a screenshot. A stationary car without
  traffic is `PARKED=1` (there is no offline mode any more).
- Scratch files go in the session's scratchpad, not the repo, and are deleted after.
- If a part proves much bigger than expected: finish the rest, leave that part reverted
  or in a working committed state, and say exactly what blocked it. Never leave the tree
  broken.
- Report at the end: commits (hash, subject), what was skipped or decided at a fork,
  net lines, whether the last full `check.sh` passed.

## Done (for context, nothing to do)

1. Dead code deleted, test-only helpers `#[cfg(test)]`, stale lint allows, tests keep
   their files in a temp folder (`storage::Folder` under test).
2. Notes, README, source comments and the fake wheel's `wheel.cfg` put right.
3. Saved cars: only format 4 is read. Database: one schema (`BASE` 6), older refused.
4. The blow-up guard is the server's (`Shadow::recover`, `snapshot::sound`). Dyno runs
   are the server's (`ToServer::Dyno`, `Shadow::roll`; the game's copy only shows).
5. No offline screenshots: `PARKED`, `TRAFFIC`, the trusted `ToServer::PutSpec`;
   `LINEUP` cars are only drawn; `ActiveCar` and `Car::index` are gone (one car,
   `cars.single()`).
6. (Running when this was written; check `git log`.) Shops send their settings as
   explicit `Work`s instead of the spec diff (`Connection::ask_changes`,
   `fitting::only_settings`, `fitting::changes` go); fuel pumping no longer edits the
   predicted car; the first car appears where the server puts it (`Welcome::spawn`
   goes); `EventState::started` goes. Read its commits before starting chunk 7: if a
   part was left open, it is the first thing to finish.

## Chunk 7: test time

Notes to read: "Sandbox workflow" (test run time, shared fixtures),
`src/events/NOTES-reference.md`, `src/net/NOTES-reference.md`.

Measure first and last: per-test times with
`RUSTC_BOOTSTRAP=1 <test binary> -Z unstable-options --report-time --format json`
(the binary is the newest `target/sandbox/release-dev/deps/car_sim-*` executable), wall
time from `check.sh`. Put the before/after of the ten longest tests and the wall time in
the report, and the current numbers into the root note's test-time bullet.

1. `ai_drivers_race_from_the_grid_to_the_results` (`src/net/mod.rs`): a server, a
   client and two bots drive a whole RING lap, then the 60 s `FINISH_GRACE` runs out
   because the player never finishes; it asserts the grid, names, realm, the result
   order, a time band and the bots being gone, none of which need the RING. Run it on a
   short route (the hillclimb in `events::LIST`, or a cut-down course) and adjust the
   band. Driving quality on the RING stays covered in `src/events/ai.rs`.
2. `src/events/ai.rs`: the RING is lapped in full by `an_ai_driver_laps_the_ring`,
   `an_ai_driver_laps_the_ring_in_the_roadster` and
   `a_fast_bot_passes_a_slow_one_without_touching_it`, the first two through the older
   single-car harness (`race`/`Run`/`laps`), everything else through
   `race_field`/`drive_route`. Drop the solo roadster lap and assert its pace and
   `touched == 0`, `off_road == 0` for the Merrow inside the passing test; port `laps`
   and the ignored `every_car_laps_the_ring` to `drive_route`; delete the old harness.
   Lost: the Merrow at skill 1.0 (the pass runs 0.96) and the `widest` measure; say so
   in the reference note.
3. `top_speed` (`src/sim/handling.rs`): a linear search in 1 m/s steps of 2 s runs,
   four uses in the Harlow's and the Corwin's tests, against bands 45 km/h wide. Coarse
   steps then bisection, the same result within the bands.
4. Three net tests each run a real engine bake outside the shared cache
   (`the_engine_shop_bakes_a_rebored_engine_while_the_old_one_runs`,
   `the_server_bakes_a_trial_build_once_for_everyone`,
   `the_dyno_fits_a_cam_change_with_the_servers_maps`): `shadow::bake` calls
   `EngineMaps::bake`, not `store::bake_once`. Route the server's bake through the
   test cache under `cfg(test)`, or give two of them the same build, or stub as
   `the_server_bakes_two_trial_builds_at_a_time` does (`Trials::with_start`). One real
   end-to-end bake stays.
5. Long single-threaded tests that are several runs in a row run in parallel when
   split: `a_bot_put_off_the_road_or_the_wrong_way_gets_back_into_the_race` (six runs),
   `a_steady_pedal_doesnt_hunt` (2 selectors × 4 pedals × 60 s). Split by a shared
   helper and thin per-case tests, as the per-car wrappers elsewhere do. Only if the
   timing shows they set the wall time.
6. Fixtures built again per test: `Network::new(&Terrain::baked())` with `Lanes`
   (traffic, police, `events::resolve` when an event has escapes) and the RING's course
   and racing line (`Path::new`) in about seven `ai.rs` tests. Share them behind
   `cfg(test)` like `with_obstacles`, only where the timing shows a gain.
7. Helpers written several times:
   - `rolling(car, speed)` (`sim/automatic.rs`, `sim/shifting.rs`, inlined in `sim.rs`,
     `sim/handling.rs`, `sim/kerbs.rs`, `car.rs`) and `standing(trim)` (four places):
     one `cfg(test)` helper each beside `Car::warm_tires`.
   - Four "saved, loaded, drives on to the bit" tests
     (`the_live_axle_replays_to_the_bit`, `modified_knuckles_replay_to_the_bit`,
     `knock_control_replays_to_the_bit`, `broken_shafts_are_in_the_snapshot`) share 15
     lines each: one `assert_drives_on(&car, &terrain)`.
8. Names that say history: `the_b_series_turbo_is_as_before`,
   `the_manifolds_are_the_old_headers`: rename to what they check; drop the second if
   it only restates the catalogue's constants.
9. Small overlaps, only if cheap: the idle is checked per factory engine in both
   `every_factory_engine_idles_and_pulls` and `every_factory_engine_starts_on_the_starter`
   (one loop is enough); the two-player join/leave/chat/ping net tests share one setup.
10. Measure what `Shadow::recover` costs a step (it saves and loads the car's snapshot
    twice a step): `a_full_grid_costs` (ignored, `src/net/mod.rs`) before and after
    commenting the calls out, or a timing loop. Over about 5 % of a car's step (~180 µs):
    check once a step, or check the few floats that matter first and only then the
    snapshot. Put the number into `src/net/NOTES-reference.md`.

Not in this chunk: moving tests off the test-only W20 and B16T engines (see "Not
planned").

## Chunk 8: drawing and lookups from data

Notes to read: `src/catalogue/CLAUDE.md` (parts, effects, the chassis shop, drive
shafts, the rear-engine subframe), `src/physics/CLAUDE.md` ("Engine model"),
`tools/models/CLAUDE.md`. The goal in "Server authority": the client knows nothing of
cars but generic code.

1. `src/mechanicals.rs` decides what to draw by the built-in catalogue's display names
   (`part()` by the slot's name, then `"Stock"`, `"Bigger"`, `"Biggest"`,
   `"Long runners"`, `"Short runners"`, `"Open cone"`, `"Sport panel"`, `"Big bore"`,
   `"High-flow"`, `"Sport"`, `"None"`, the supercharger kinds). A renamed part or
   another server's catalogue draws wrong without a word. Draw from the resolved
   `EngineHardware` and the fitted items' kinds instead: pipe radius from the exhaust's
   pipe area, a cat from `cat_area` being there, the plenum's reach from the runner
   length, the throttle body from its diameter, the filter from its area, "nothing
   fitted" from `PartDef::absent` or the empty slot. The two supercharger shapes need
   the kit's kind (find what the hardware or the item says; if nothing does, that is
   the one thing to add). Sizes become continuous: compare screenshots of the bays
   before and after (the Vireo's bay, the manifolds, the blower recipe) and keep the
   stock engines looking as they do.
2. Factory parts found by built id strings in generic code: `src/items.rs`
   (`format!("{id}.rear-subframe")`, `"{id}.prop-shaft"`, `"{chassis}.rear-drive-shafts"`,
   `by_id(catalogue, "differential.open")`) and `src/car.rs`
   (`format!("{}.drive-shafts", …)`, `driveline_masses`). Take them from the chassis'
   first trim's tree by `Kind`, and the open differential as the first definition of
   its kind, with no wire change. `driveline_masses` feeds the physics: the fixtures'
   fingerprint (`saved_cars_load_as_their_fingerprints`) must stay byte-identical,
   which also proves it.
3. `src/traffic/police.rs` picks the patrol car by `name == "Aldine"`. Pick by data
   the catalogue already has (class, doors, the traffic weight); a flag on the chassis
   would need a `PROTOCOL` bump and isn't worth it.
4. `audio::LAYOUTS` repeats `Layout::ALL` (`physics/engine/families.rs`): use the one
   list; per-layout numbers (banks, pipes; the block's angle and width in
   `garage/bay.rs`) as methods on `Layout` if that removes a second match.
5. The engine to look at is spelled out three times (`CarSetup::to_look_at`,
   `looked_at` in `src/car.rs`, `src/shot.rs`; `setup_with(EngineMaps::blank())`
   elsewhere): one `EngineBuild::blank(&parts)`.

## Chunk 9: wire macros

Notes to read: `src/net/CLAUDE.md`, `src/catalogue/CLAUDE.md` (the catalogue's wire).

`src/catalogue/wire.rs` has `fields!` (a struct as its fields in order) and `listed!`,
private to it. About 60 other `Wire` impls write `put` and `get` field by field, the
two mirrored by hand: `src/net/protocol.rs` (`CarState`, `HeliPose`, `Motion`,
`WheelMotion`, `EngineRun`; `ToServer`, `ToClient`: about 450 lines), `src/events/`
(`race.rs`, `drag.rs`, `hunt.rs`, `round.rs`), `src/trade.rs`, `src/owned.rs`,
`src/spec.rs`, `src/tunes.rs`, `src/dyno/rollers.rs`.

- Move `fields!` and `listed!` to `src/net/wire.rs`; add a check on reading where an
  impl validates (`HeliPose`, `Route`, `race::Settings`), and a macro for tagged enums
  (`tag => Variant { fields }`). Hand-written stay: `ToClient::Whole`'s packing, impls
  that clamp (`EngineCharacter`), anything with a custom encoding.
- `Layout` is encoded by place by hand in `protocol.rs` though `listed!` gives it.
- **The bytes must not change** (no `PROTOCOL` bump). Prove it before touching
  anything: a test that encodes one value of every message variant and wire type and
  compares with bytes recorded from the old code (a file under a `testdata` folder,
  written by an ignored test as `write_saved_cars` does). Keep that test afterwards.
- Convert in a few commits (the small structs; `ToServer`; `ToClient`), the check
  passing at each.

## Chunk 10: one shop scene

Notes to read: `src/garage/CLAUDE.md` (scenes, `Away`, ghosts, `scene_back`), the
`screenshots` skill's recipes for every shop.

Nine scenes repeat the same scaffolding: `src/gas.rs`, `src/alignment.rs`,
`src/paint.rs`, `src/garage/bay.rs`, `showroom.rs`, `park.rs`, `gift.rs`,
`src/dyno/mod.rs`, `src/events/bank.rs`.

- Going in: the same signature, the door (`at.door(&shops, ShopKind::…)`), the ground
  at the marker, the lens (`fov`, `near`), `away.0 = true`, `audio.hushed = true`.
- `leave` and `leave_when_gone`: despawn the scene's entities, restore the camera's
  lens, clear `inside`, `away`, `hushed`; identical but for the marker component.
- `struct Builder { commands, origin, cube }` with `block`/`put`, six times.
- `look`: the orbit camera (the pointer's swing, the scroll's zoom, the same ease),
  differing in limits (clamp or wrap, walls, the two-point "aside" one).
- `looks_on_lift`, `looks_at_pump`, `looks_in_booth`.

Build a `scene` module: what a scene is (origin, inside, the orbit and its limits), one
marker component, `enter`, one `leave`/`leave_when_gone` pair for all, one `Builder`,
one orbit update. Each shop keeps its room and its window. A plugin of its own; no mode
flags. Convert one scene first (the gas station), take its screenshot before and after,
then the rest, a commit per scene or two. Every scene's screenshot must match before
and after (camera, room, car, window); the ones that differ on purpose are named in the
report.

## Chunk 11: smaller dedupes

Notes to read: `src/events/CLAUDE.md`, `src/net/CLAUDE.md`, `src/editor/CLAUDE.md`.

1. `src/events/rounds.rs`, `run_rounds`: the bot peer is spawned by the same lines for
   drag and for race (`Shadow::direct()`, `set_spec`, `server.next_player()`,
   `Peer::bot`): one `spawn_bot`. The `known` trim clamp is the same closure in
   `events/drag.rs` and `events/race.rs`: one function. The two helicopters' send
   throttles (`heli_sent`, `police_heli_sent`) are the same thing twice: one helper.
2. A car pushed off a body that doesn't move is written in `src/net/client.rs`
   (`push_off`, the prediction) and inline in `src/net/server.rs` (the car against
   traffic): one function beside `sim::collide_cars`, the same operations in the same
   order (the prediction must match the server to the bit). The bounding-sphere check
   before `Obb::contact` is written six times: fold it into the contact or an
   `Obb::touches`.
3. "Stopped on a marker until driven off" exists three times (`src/shops.rs`
   `STOPPED`/`LEAVE`, `src/events/lobby.rs`, `src/net/server.rs`
   `MARKER_STOPPED`/`MARKER_LEAVE`), the radii differing on purpose: one small type for
   the hysteresis, the radii passed in. Only if it reads simpler.
4. The two editors add the same base (`src/editor/mod.rs`, `src/race_editor/mod.rs`:
   the ambient light, terrain, scenery, sky, map, egui, the keyboard shield, the fly
   camera, the sun, the map's key and click; `src/bin/editor.rs` and `src/bin/races.rs`
   the same load-or-exit): an `editor::BasePlugin`.
5. Wasm gates item by item: `src/physics/engine/maps.rs` (25 attributes),
   `src/catalogue.rs` (10), `src/net/map_file.rs` (native and web versions function by
   function). One gated submodule each. `maps.rs`'s text is in the maps' fingerprint
   (`include_str!`): moving code out of it needs the fingerprint to cover the new file
   and the stock maps re-baked ("Sandbox workflow"); leave `maps.rs` if that isn't
   clean.
6. `src/net/mod.rs` is 174 lines of code and one test module of 5750: split the tests
   into `src/net/tests/` (the harness: `app`, `server`, `player*`, `run`, the links;
   then logs, prediction, map download, accounts, hunt, race, heist, links). A pure
   move; fix the notes' paths.
7. `store::BAKED` (`src/physics/engine/store.rs`) pairs each code with its
   `include_str!` by hand: a macro taking the codes. Low value; skip if it doesn't read
   better.

## Not planned (the user's call)

- Tests on engines no car has: `EngineSetup::default()`, `EngineBuild::new`, the W20
  and the B16T (`#[cfg(test)]` hardware, but their maps are in `BAKED` and ship) carry
  about 70 test uses. Moving them to factory engines means re-pinning many numbers.
- `run_rounds` as a dispatcher over a per-game state enum (`Live` holds every game's
  fields flat): medium risk in server logic.
- `src/terrain.rs` split into the file format, the test fixtures and the road ribbons.
- The dyno run's log recorded by the server instead of uploaded (in the backlog).
- The net tests place cars by `ToServer::Put` (trusted placements); moving them from
  the server side would test the production path.
