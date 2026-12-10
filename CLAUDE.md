# Notes for Claude Code

Instructions and background for working on this repo. The sandbox VM only keeps the
repo, so everything worth knowing between sessions belongs here.

## Working conventions

- Atomic commits: one logical change each, committed as soon as it works. Don't leave
  uncommitted files around.
- Run `bash tools/dev/check.sh` before every commit: rustfmt (crate, `tools/bake`,
  `tools/dev/fakewheel`), nixfmt/deadnix, the stock engine maps if their sources
  changed, a warning if message encodings changed without a `PROTOCOL` bump, then
  clippy native, wasm (`-D warnings`, as CI) and native with `--features shot` (the
  screenshot hook, `src/shot.rs`), and all tests
  (about 2 min warm, 1.5 min of it the tests). `check.sh quick` (seconds) skips clippy
  and tests; `check.sh fix`
  runs the formatters. On a failure it says which check and how to fix it. Git hooks
  can't be used in this sandbox (it forbids automatically running code outside it), so
  the script is run by hand.
  Quick mode includes `tools/dev/notes-lint.sh`: every backticked path or identifier in
  the notes (every `CLAUDE.md`, the references, the skills, the backlog) and the README
  must exist in the repo; on a miss fix the note (renamed or gone code), or
  put a span that isn't code into `tools/dev/notes-lint.allow` with the reason.
- Git author is set repo-locally (Lukas Beierlieb). Commit messages end with a
  `Co-Authored-By:` line.
- The user builds and runs the game outside the sandbox at
  `/home/lu/git-projects/bevy-car-demo` (NixOS, Fanatec CSL DD wheel base).
- Respect "stop"/"wait" messages immediately.
- Keep the notes up to date when something worth knowing next session comes up: this
  file for what applies everywhere, the topic's `CLAUDE.md` next to its code (or its
  skill) for the rest (see "Where the rest of the notes are"). Notes refer to sections
  by name (e.g. see "Helicopters"); that list says where each is.
- The README stays brief and general (what the game is, running it, a server, the map,
  attribution): no counts, lists of cars or shops, keys, options or how things work, so
  a feature doesn't make it wrong. Such detail goes in the notes (or the game's own help,
  the server's usage line, `nix/module.nix`).
- Notes say what is true now and what to watch out for (rules, invariants, where things
  live, gotchas, commands, tuned numbers); no history or dates, git keeps those. Mark
  deliberate choices that must not be reverted "(user's decision)".

## Cross-cutting rules (always apply)

- The server is in charge of every car (see "Server authority"): players send only their
  inputs and requests; the game predicts its own car and takes up the server's word.
  Nothing the game does to its car outside the simulation counts: anything gameplay
  changes about a car (moving it, filling it, fitting parts, tunes) is the server's, asked
  for by a message the server checks.
- The game never bakes engine maps (see "Engine model"): it uses maps shipped with it,
  cached, or sent by the server (`ToServer::Maps`, the dyno's `ToServer::BakeFor`); a
  car only looked at is `CarSetup::to_look_at`/`looked_at`. The bake isn't built for the
  web; natively only the server's baking threads may bake (`maps::bakes_here`).
- Any new state field in the physics goes into its module's `snapshot!` list, or replays
  and the server drift.
- Bump `PROTOCOL` (`protocol.rs`) whenever a message's content changes; a physics change
  needs client and server updated together.
- A command on an entity another system may despawn the same frame (cars above all):
  order the systems (despawning first, e.g. after `car::Placed`) or use `try_insert`,
  `try_remove`, `try_despawn`. Bevy panics on `insert` (and `with_children`, `queue`)
  for an entity gone by then, with no game file in the message; `remove` and `despawn`
  only warn. No global error handler that swallows them (it would hide real bugs). See
  "What others see and hear" in `src/net/CLAUDE.md`.
- Any text whose size follows the camera goes through `menu::scene_text` (egui's font
  atlas otherwise flickers).
- After changing `cycle.rs`, `maps.rs`, `maps/bake.rs` or `ports.rs`, re-bake the stock engine maps (see "Sandbox
  workflow"); after changing the icon's drawing (`src/icon.rs`), re-run the ignored
  `write_icon` test.
- Names of cars, shops, places in events: made up, never a real car, business or brand.
- No pedestrians, ever (user's decision): sidewalks, paths and front gardens stay empty.
- Never `pkill -f` anything matching your own command line, and never wait with
  `until ! pgrep -f …` (the pattern matches the loop itself): use `pgrep -x` or a PID.

## Where the rest of the notes are

Topic notes live next to the code and load when working there; update them there.
They hold what one needs to change code there safely (rules, invariants, gotchas, where
things live, key constants). Reference-only bulk sits beside them in
`src/<topic>/NOTES-reference.md` (test lists, measured numbers and specs, tools, the
details behind a summary), loaded on demand: each topic note's head says what's in it
and when to read it. Put new material of that kind there, not in the topic note.
Screenshot recipes go in the `screenshots` skill's `recipes.md`.

A note loads only for files in its folder, so code flat in `src/` loads none: before
changing one of these files, read its note (and put new code of a topic in its folder
where it has one):

- Owning cars and parts (`src/catalogue/CLAUDE.md`): `items.rs`, `fitting.rs`,
  `owned.rs`, `saved.rs`, `db.rs`, `trade.rs`, `dealers.rs`, `trunk.rs`, `cargo.rs`,
  `body.rs`, `body/`, `mechanicals.rs`, `laptop.rs`, `chassis.rs`, `catalogue.rs`
- Cars (`src/physics/CLAUDE.md`): `car.rs`, `wheels.rs`, `obstacles.rs`; Engine model
  (`src/physics/engine/CLAUDE.md`): `spec.rs`, `tunes.rs`, `ecu_ui.rs`, `workshop.rs`
- Shops (`src/garage/CLAUDE.md`): `shops.rs`, `gas.rs`, `paint.rs`, `alignment.rs`,
  `scene.rs`, `dyno/`
- Map editing (`src/editor/CLAUDE.md`): `terrain.rs`, `terrain/`, `relief.rs`,
  `markings.rs`, `lanes.rs`, `osm.rs`, `fences.rs`, `crops.rs`
- Server authority, Multiplayer (`src/net/CLAUDE.md`): `online.rs`, `snapshot.rs`,
  `watching.rs`, `chat.rs`, `name_tags.rs`, `storage.rs`, `looks.rs` ("What others see
  and hear")
- Menus (`src/menu/CLAUDE.md`): `ui.rs`, `camera.rs`, `map.rs`
- Wheel support (`src/input/CLAUDE.md`): `wheel_base.rs`, `rumble.rs`
- Race editor (`src/events/CLAUDE.md`): `race_editor/`
- Car models (`tools/models/CLAUDE.md`): `cockpit.rs`
- the `visuals` skill: `graphics.rs`, `grade.rs`, `night.rs`, `sky.rs`, `spray.rs`,
  `water.rs`, `wind.rs`, `wading.rs`, `wake.rs`, `blended.rs`, `buildings.rs`, `trees.rs`,
  `scenery.rs`, `visuals.rs`
- the `screenshots` skill: `shot.rs`; the `windows-build` skill: `icon.rs`
- "Beginner help" (this file): `help.rs`
- No note of their own (their module docs say what they do): `debug.rs` (the gizmos),
  `hud.rs`

- `src/menu/CLAUDE.md`: Menus
- `src/garage/CLAUDE.md`: Shops (with "Without a car")
- `src/events/CLAUDE.md`: Events (with "The game's side: the generic event view", "The
  server's side: what each game shows", "AI drivers" and "Drag races"), Race editor
- `src/heli/CLAUDE.md`: Helicopters
- `src/net/CLAUDE.md`: Server authority, Multiplayer
- `src/catalogue/CLAUDE.md`: Server catalogue, Owning cars and parts (with "The
  Merrow"), Exhaust manifolds (with "How a manifold is made"), Cylinder heads, Gadgets:
  sensors, gauges, the laptop, Horns, ECUs, The cars and engines (an index), The chassis shop,
  Drivetrains made of parts, Drive shafts, The rear-engine subframe; in its
  `NOTES-reference.md`: The Vireo's lineup, The K family, The D and H families, The F
  series, The N series, The K cars, The Harlow, The Corwin, The Linnet, The Skerry
- `src/input/CLAUDE.md`: Wheel support (with "Keys and buttons")
- `src/physics/CLAUDE.md`: Cars; `src/physics/engine/CLAUDE.md`: Engine model
- `src/sim/CLAUDE.md`: Handling
- `src/traffic/CLAUDE.md`: Traffic
- `src/editor/CLAUDE.md`: Map editing (with "The map's edge"), Map editor,
  Chunks (the chunk view and `map/gerach.chunks`)
- Lanes: the rules in the headers of `src/lanes.rs` (the lane layout), `src/markings.rs`
  and `src/traffic/network.rs`; the lane tags and their terrain fields in "Road markings"
  (`src/editor/CLAUDE.md`)
- `src/logs/CLAUDE.md`: ECU logs
- `tools/models/CLAUDE.md`: Car models (Blender)
- `src/audio/CLAUDE.md`: Audio (with "Ambience")
- Skills (`.claude/skills/`, loaded on use): `visuals` (graphics settings,
  post-processing, day/night, sky, tire smoke and dirt, trees in the wind; lamps and night
  lights, crops, the water's surface and wading cars' wake and wet look in files of their
  own beside its `SKILL.md`),
  `screenshots`
  (shot.sh; per-scene recipes in its `recipes.md`), `fake-wheel` (the virtual wheel), `windows-build`.
- Open items go in `docs/backlog.md`: known bugs and limitations, what's not done yet,
  what was never tried, the user's wishes and ideas, one line each with a pointer. Add an
  item when the user mentions something for later or a known limitation is left in;
  delete it when it's done. Topic notes don't list open items (only a short warning
  where someone working there must know).
- Plans for features being built go in `docs/<feature>.md` while they're built; once
  built, what's worth knowing moves into the topic's notes, what's left open into the
  backlog, and the plan is deleted.

## Apps (user's decision)

The game is a library (`src/lib.rs`) and apps, each the list of plugins it adds:

- the **sandbox** (`src/main.rs`): the shared `CorePlugin` (`WorldPlugin` (terrain,
  obstacles, simulation, traffic: all the server has too), scenery, input, driving,
  visuals, camera, HUD, map, sound, egui), help (quick start, hints), the car the server
  gives (its catalogue's start: the Vireo hot hatch, B16, the 8-valve 1.6), gizmos,
  telemetry, the central menu (Esc), shops, events, watching another player
  (`watching::WatchingPlugin`). Playing alone is joining a server of the
  game's own (see "Multiplayer").
- the **server** (`src/bin/server.rs`, native only, no window): `net::server_app` (`WorldPlugin`, traffic, `net::ServerPlugin`: players,
  accounts, the catalogue, shops and events), also what a game playing alone runs on a
  thread of its own (see "Multiplayer").
- the map editor (`src/bin/editor.rs`) and the race editor (`src/bin/races.rs`), both
  native only, have no `CorePlugin` (no cars): `editor::EditorPlugin` and
  `race_editor::RaceEditorPlugin` both stand on `editor::BasePlugin` (terrain,
  scenery, sky, map, egui, the keyboard shield, the fly camera, the sun, the map's
  edge barricades: `EdgePlugin`; see "Race editor").

No mode flags: something only one app has is a plugin of its own (e.g.
`ui::PanelPlugin`), and shared pieces are public functions (e.g. `spawn_sun`,
`shops::shop_window`).

- Window keys are on the number row (user's decision): 1 gizmos (with the car's map x,
  z, height and heading top right, for placing things in the server's lists; the map (M)
  shows the pointer's x, z at the bottom), 2 telemetry. The F keys belong to the browser
  on the web (`web/index.html` keeps them from winit's canvas listeners); natively F11
  toggles fullscreen in all apps (`FullscreenPlugin` in `default_plugins`). The editor
  keeps F5 (bake).
- Input while typing (user's decision: generic, no per-key checks): `ui::ShieldPlugin`
  clears all keys while egui wants the keyboard, and in the driving apps the mouse's
  buttons, motion and wheel while egui uses the pointer, so game systems just read
  `ButtonInput` and never ask `EguiWantsInput`. The wheel and pedals pass. The editor
  shields only the keyboard (its systems check the pointer themselves).
- rustfmt (user's decision): the whole repo is rustfmt-clean (`check.sh` checks it,
  `check.sh fix` formats). A format change in the bake's code (`cycle.rs`, `maps.rs`,
  `maps/bake.rs`, `ports.rs`) needs a re-bake.

## Beginner help

`help.rs` (`HelpPlugin`, sandbox); made to be easy to pick up (user's decision).

- Quick start at every start (a `kit::Panel`, rank 40; Esc or "Let's drive" closes it, H
  reopens it; the start menu waits for it): only the essentials (`QUICK_START`): how to
  drive off (engine off, neutral, parking brake on: I held, E, W), I, W/S, A/D, E/Q,
  Space, R and Esc. The rest is in the menu; the telemetry panel (2) is hidden by default.
- A car comes with its engine off (user's decision): joining, a new car, out of the
  garage and out of any shop (see "Shops"); gas with it off
  shows the hint to hold I. An event's round starts it.
- Hints over the road say what's wrong, what to press and what that does: reverse asked
  for while rolling (`car::ReverseRefused`, a message from `drive`), on the rev limiter
  in first gear (only there, user's decision), gas without moving for 3 s (R), past the
  map's edge barricades ("The map ends ahead": the server rescues the car at the line). Stating
  the problem only: in neutral, stalled, wrecked engine, empty tank, a broken drive
  shaft or prop shaft, a flat tire ("Flat tire at front left"). What the car lacks, first of all (on gas or the starter): no
  engine, a part the engine needs (`items::engine_lacks`'s words), nothing driven
  (`Driveline::problem`'s), a corner touching nothing ("No wheel at front left": its
  wheel, knuckle or rim) or a bare rim; those it can't drive on with point to the special
  rescue.
- R (a press in the step's input, for the server) puts the car, as it is (the engine
  running, stalled or off as it was), on the nearest
  road for cars inside the map's edge barricades (see "The map's edge"), never a path (`Terrain::drive_spot_along`: the right-hand lane on roads with traffic lanes;
  8–25 m along the road from the nearest point, either way at random
  (`rescue::ALONG_ROAD`, hashed from the step and the car's place), the other way if the
  road ends first, so a car stuck on a road isn't put back into the trap), carried there
  by the rescue helicopter (see "Helicopters"). On a one-way road (motorway carriageways,
  slip roads) it faces the legal way, whichever way it faced: on the motorway's
  carriageways on the hard shoulder, or the merge or exit lane where one takes its place
  (`Layout::shoulder_place`, from that road's lane layout alone, `Layouts::one`; across
  both where the shoulder turns into one), on other one-way roads in the through lane
  (`lanes::oneway_through`: the rightmost not only for turning, the middle with one lane);
  `road_spawns` and `paved_road_near` (shops' kerb spots) face the legal way too. No map
  teleport (user's decision).
- Keys (the keyboard profile's): M map, B (held) looks back, Esc the central menu
  (mute is in it).

## Sandbox workflow

- Build inside the dev shell with `CARGO_TARGET_DIR=/repo/target/sandbox`, the only
  target dir in use (the shared `target/` broke; never build into plain `target/`).
  Its `debug` and `wasm32-unknown-unknown` are clippy's (`check.sh`): keep them, or the
  next check rebuilds them (several minutes).
  `check.sh` does so, enters the dev shell once and touches `src/main.rs` so clippy
  actually re-checks.
  In a git worktree, `check.sh`, `notes-lint.sh` and `shot.sh` work on that worktree and
  build into its own `target/sandbox` (a full first build).
- Tests run with `--profile release-dev` (no LTO, incremental; the physics tests need
  the optimisation); one test: `nix develop -c bash -c
  'CARGO_TARGET_DIR=/repo/target/sandbox cargo test --profile release-dev <name>'`. All tests are in the library: the apps have `test = false` and the
  library `doctest = false`, so the crate is built once, with the tests (17 s for a full
  rebuild of it; a small change about 10 s).
- Tests don't touch the game's own folders (settings, caches): under `cfg(test)` a
  `storage::Folder` is in this run's folder under the system's temporary one
  (`Folder::dir`), as are the folders tests make themselves.
- Test run time (see "Working conventions"): tests share
  what's expensive within the one test process, behind `#[cfg(test)]`: `Terrain::baked`
  parses once and clones (1.2 s → 0.12 s), `EngineMaps::for_hardware` bakes each build
  once (`store::bake_once`), `ai.rs`'s `with_obstacles` builds once; `net/tests/mod.rs`'s test
  apps run single-threaded (`single_threaded`, as `run_server`). Keep new fixtures that
  way; a test of several long runs is better split into a test each (they run side by
  side). Per-test times: `RUSTC_BOOTSTRAP=1 <test binary> -Z unstable-options --report-time
  --format json` (the binary is the newest
  `target/sandbox/release-dev/build/car-sim/*/out/car_sim-*`). The end is set by the
  longest tests, the `events::ai` laps (in the full run, 3–5 times as long as alone:
  `a_fast_bot_passes_a_slow_one_without_touching_it` ~36 s, `…_lap_the_geracher_dorfrunde`
  ~35 s; 60 % of their time is `Terrain::ground_and_roads` and `relief::Waves::at`), with
  the engine bakes on every core beside them. cargo-nextest was tried: 9 min, every test
  a process redoing the shared work, oversubscribing the cores.
- `cargo run` in the dev shell is a wrapper for `--profile release-dev`; build that
  profile, not `dev`, before screenshots.
- python3 is in the dev shell only (`nix develop -c python3 -I …`); no perl.
- `nix build .#web` runs out of memory here (nix's build folder is in the RAM-backed
  `/tmp`, and the fat-LTO link needs ~8 GB more). To measure the web build, build it with
  cargo onto `/repo` in the dev shell: `cargo build --locked --profile wasm-release
  --target wasm32-unknown-unknown --bin car-sim` (its own `CARGO_TARGET_DIR` under
  `/repo/target/`, deleted after), then `wasm-bindgen` and `wasm-opt -Oz` as the flake's
  `wasm` does. The shipped wasm is ~28 MB (~9.6 MB gzipped).
- 16 cores, 15 GiB RAM, no swap. The root filesystem (`/tmp`, home) is RAM-backed,
  ~8 GB, so big scratch files cost memory. One build, test run or shot at a time: the
  test binary alone peaks at ~11.6 GB (run `check.sh` and test runs under
  `systemd-run --user --scope -q -p MemoryMax=13G …`: an OOM then kills only them, not the
  session; if it does, exit 143 and "oom-kill" in `journalctl --user`; `check.sh` runs
  the tests with `RUST_TEST_THREADS=8`, ~9.5 GB; do the same for a full test run by
  hand), and parallel subagents each building in a worktree
  of their own (a full first build each) ran the VM out of memory, killing the session
  and all of them. Subagents that build go one after another, in `/repo`.
- `nix flake metadata .` and `nix eval .#packages.x86_64-linux` work on the repo flake
  (`target/` is git-ignored and not copied). The `/nix/store` overlay has ~36 GB free;
  if a `.#` build ever fails on space, `nix build 'git+file:///repo#…'` (only tracked
  files) still works. To look at nixpkgs, use the pinned rev from `flake.lock` directly, e.g.
  `nix build 'github:NixOS/nixpkgs/<rev>#linuxPackages.hid-fanatecff'`.
- Passwordless sudo works.
- Never search the whole filesystem (`find /` and the like): the read-only part of
  `/nix/store` is shared from the host over virtiofs, and walking it exhausts the host's
  file descriptors. Every program then fails with "cannot open shared object file:
  Error 23". To recover, push the inode cache out with memory pressure from bash alone
  (`s=x; for ((i=0;i<30;i++)); do s=$s$s; done; unset s`, about 1 GB), then
  `sudo sh -c 'echo 2 > /proc/sys/vm/drop_caches'`.
- Dependency sources (no `~/.cargo/registry`): they're tarballs in the store, e.g.
  `ls -d /nix/store/*cargo-src-egui-0.36*`; unpack into the scratchpad with `tar xzf`.
- Gerach is the only map in the repo (user's decision): other maps (Dresden and others)
  are baked and kept outside it; the repo, its tests and `check.sh` only check Gerach,
  and the bake code isn't guaranteed to keep other maps baking the same way. No backlog items
  or notes about checking other maps (user's decision).
- Terrain bake tool: `cd tools/bake; nix develop /repo -c cargo build --release; ./target/release/bake …`
  (commands in README, "The map and baking it"; a bake of Gerach takes about 2 min and up to 6.4 GB). The native
  apps load `assets/gerach.terrain` at startup, so they see a re-bake at once (tests use
  the embedded copy, `Terrain::baked`, the fallback otherwise); commit the re-baked file.
- Engine maps of every factory engine of the built-in catalogue (see
  `catalogue/engines.rs`), plus two engines tests measure against (W20,
  `EngineHardware::default`; B16T, `EngineHardware::turbo`), are baked into
  `src/physics/engine/baked/<code>.maps` (listed in `engine/store.rs`'s `BAKED`). After
  changing `cycle.rs`, `maps.rs`, `maps/bake.rs`, `ports.rs` (outside their tests; any edit counts, their text is in
  the fingerprint) or a factory engine's cylinder side, re-bake all of them (a few
  seconds) or `stock_maps_are_current` and the tests that expect baked maps fail:
  `nix develop -c bash -c 'CARGO_TARGET_DIR=/repo/target/sandbox cargo test --profile release-dev bake_stock_maps -- --ignored'`.
  A new factory version needs an (empty) file there first, for `include_str!`, and a
  line in `BAKED`.
