# Notes for Claude Code

Instructions and background for working on this repo. Of the sandbox VM, only the
repo is meant to carry project knowledge between sessions, so everything worth knowing
belongs here.

## Working conventions

- Atomic commits: one logical change each, committed as soon as it works. Don't leave
  uncommitted files around.
- Run `bash tools/dev/check.sh` before every commit (formatters, lints, the notes' lint,
  clippy native, wasm, with `--features shot` and `profile`, all tests; its header says
  what each mode does; `check.sh host` runs the same in Nix builds, in the host's memory, while
  something else builds here). `check.sh quick` (seconds) skips clippy and tests; `check.sh fix` runs the
  formatters. On a failure it says which check and how to fix it. Git hooks can't be
  used in this sandbox, so the script is run by hand.
- Look at `check.sh`'s own exit status: piping it through `tail` hides a failure.
- `tools/dev/notes-lint.sh` (in quick mode): every backticked path or identifier in the
  notes must exist in the repo; on a miss fix the note, or put a span that isn't code
  into `tools/dev/notes-lint.allow` with the reason.
- Git author is set repo-locally (Lukas Beierlieb). Commit messages end with a
  `Co-Authored-By:` line.
- The user builds and runs the game on the host from this same checkout (NixOS, Fanatec
  CSL DD wheel base).
- Respect "stop"/"wait" messages immediately.
- Keep the notes up to date when something worth knowing next session comes up: this
  file for what applies everywhere, the topic's note for the rest (see "Where the rest
  of the notes are"). Notes refer to sections by name (e.g. see "Helicopters").
- Notes say what is true now and what to watch out for (rules, invariants, where things
  live, gotchas, commands); no history or dates, git keeps those; no values of constants
  the code names, no measured numbers unless a rule depends on them. Mark deliberate
  choices that must not be reverted "(user's decision)".
- The README stays brief and general (what the game is, running it, a server, the map,
  attribution): no counts, lists of cars or shops, keys, options or how things work, so
  a feature doesn't make it wrong. Such detail goes in the notes (or the game's own help,
  the server's usage line, `nix/module.nix`).

## Cross-cutting rules (always apply)

- The server is in charge of every car (see "Server authority"): players send only their
  inputs and requests; the game predicts its own car and takes up the server's word.
  Anything gameplay changes about a car (moving it, filling it, fitting parts, tunes) is
  the server's, asked for by a message the server checks.
- The game never bakes engine maps (see "Engine model"): it uses maps shipped with it,
  cached, or sent by the server (asked for with `ToServer::Maps`, the dyno's
  `ToServer::BakeFor`); a car only looked at is `CarSetup::to_look_at`/`looked_at`. The
  bake is built only with the server's side (see "Apps", never for the web), and only
  the server's baking threads may bake (`maps::bakes_here`).
- After any edit to `cycle.rs`, `maps.rs`, `maps/bake.rs` or `ports.rs` (a reformat
  counts: their text is in the maps' fingerprint) or to a factory engine's cylinder
  side, re-bake the stock engine maps (command in "Sandbox workflow").
- After changing the icon's drawing (`src/icon.rs`), re-run the ignored `write_icon`
  test.
- Any new state field in the physics goes into its module's `snapshot!` list, or replays
  and the server drift.
- New maths beyond `+ - * /`, `sqrt` and the like (sines, exponentials, powers, logs)
  goes through `maths` (the `libm` crate), never `f32::sin` and the rest, or the web's
  prediction drifts from the server; clippy's `disallowed-methods` enforces it outside
  the cosmetic modules `lib.rs` allows (see "Server authority").
- Bump `PROTOCOL` (`protocol.rs`) whenever a message's content changes; a physics change
  needs client and server updated together.
- A command on an entity another system may despawn the same frame (cars above all):
  order the systems (despawning first, e.g. after `car::Placed`) or use `try_insert`,
  `try_remove`, `try_despawn`. Bevy panics on `insert` (and `with_children`, `queue`)
  for an entity gone by then, with no game file in the message. No global error handler
  that swallows them (it would hide real bugs). See "What others see and hear" in
  `src/net/CLAUDE.md`.
- Anything touching many entities a frame changes only what changed (`set_if_neq` or a
  comparison): never rewrite a Transform, Visibility or material handle of something
  that didn't change. A material asset changed (`Assets::get_mut`) marks every mesh using
  it changed, and bevy prepares them all again: a shared material that moves with time
  takes the time from the shader's `globals.time` and is written rarely (see "Trees in
  the wind" in the `visuals` skill). Frame costs are measured in a town with
  parked cars and traffic, by CPU span (the `screenshots` skill's "Measuring a drive").
- Predictable costs over fast paths (user's decision): no cache, hint or shortcut that
  is quick most of the time and falls back to more work sometimes, unless it saves a lot
  (a few percent isn't enough). An optimisation should make every case cheaper. Work
  gathered once and shared, done the same way every time (e.g. a wheel's roads gathered
  once a step for all its lookups, `Terrain::ground_near`), isn't such a shortcut: it
  can't miss, and it saves a lot every time.
- Any text whose size follows the camera goes through `menu::scene_text` (egui's font
  atlas otherwise flickers).
- Everything drawn from the simulation's steps is drawn at the frame's time, not the
  last step's: carried on from where the step left it by `car::Ahead` (the overstep in
  simulated time) at the step's own velocity and turn (`car::carried_on`): our car and
  its wheels' spin, the remote cars (traffic too) with their helicopters and rockets
  (`RemoteCar::shown_at`), the trains. Something new that moves by the steps does the
  same, or it shakes against our car; the physics, sound and force feedback stay on
  the steps. Shots draw as of the step unless `AHEAD=1` (the `screenshots` skill).
- Names of cars, shops, places in events: made up, never a real car, business or brand.
- No pedestrians, ever (user's decision): sidewalks, paths and front gardens stay empty.
- Never `pkill -f` anything matching your own command line, and never wait with
  `until ! pgrep -f …` (the pattern matches the loop itself): use `pgrep -x` or a PID.

## Where the rest of the notes are

Topic notes live next to the code and load when working in their folder. They hold what
one needs to change code there safely. Reference-only bulk (measurements, specs, tools,
the details behind a summary) sits in `src/<topic>/NOTES-reference.md`, read on demand:
each topic note's head says what's in it. Put new material of that kind there.
Screenshot recipes go in the `screenshots` skill's `recipes.md`.

Code flat in `src/` loads no note: before changing one of the files listed, read its
topic's note (and put new code of a topic in its folder where it has one). A listed file's
folder of the same name goes with it (`src/scenery/` with `scenery.rs`).

| Topic | Note | Flat `src/` files it covers |
|---|---|---|
| Server catalogue, Owning cars and parts | `src/catalogue/CLAUDE.md` | `items.rs`, `fitting.rs`, `owned.rs`, `saved.rs`, `db.rs`, `trade.rs`, `dealers.rs`, `trunk.rs`, `cargo.rs`, `body.rs`, `body/`, `mechanicals.rs`, `laptop.rs`, `chassis.rs`, `catalogue.rs`, `cluster.rs`, `swaps.rs` |
| Geometry and fit | `src/geometry/CLAUDE.md` | `geometry.rs`; `catalogue/geometry.rs`, `catalogue/files/geometry.rs`, `tools/models/space.py` |
| Cars | `src/physics/CLAUDE.md` | `car.rs`, `wheels.rs`, `obstacles.rs`, `rims.rs`, `springs.rs` |
| Engine model | `src/physics/engine/CLAUDE.md` | `spec.rs`, `tunes.rs`, `ecu_ui.rs`, `workshop.rs` |
| Handling | `src/sim/CLAUDE.md` | |
| Shops | `src/garage/CLAUDE.md` | `shops.rs`, `gas.rs`, `paint.rs`, `alignment.rs`, `scene.rs`, `dyno/` |
| Map editing, Map editor, Chunks | `src/editor/CLAUDE.md` | `terrain.rs`, `terrain/`, `relief.rs`, `markings.rs`, `lanes.rs`, `osm.rs`, `fences.rs`, `crops.rs`, `things.rs` |
| Server authority, Multiplayer | `src/net/CLAUDE.md` | `online.rs`, `snapshot.rs`, `watching.rs`, `chat.rs`, `name_tags.rs`, `storage.rs`, `looks.rs` ("What others see and hear") |
| Menus | `src/menu/CLAUDE.md` | `adjust.rs`, `ui.rs`, `camera.rs`, `map.rs` |
| Wheel support | `src/input/CLAUDE.md` | `wheel_base.rs`, `rumble.rs` |
| Events, Race editor | `src/events/CLAUDE.md` | `race_editor/` |
| Helicopters | `src/heli/CLAUDE.md` | |
| Quick travel (the rocket) | `src/travel/CLAUDE.md` | |
| Railway | `src/rail/CLAUDE.md` | |
| Traffic | `src/traffic/CLAUDE.md` | |
| The catalogue viewer | `src/viewer/CLAUDE.md` | |
| Weather, the forecast | `src/weather/CLAUDE.md` | |
| ECU logs | `src/logs/CLAUDE.md` | |
| Audio | `src/audio/CLAUDE.md` | |
| Car models (Blender) | `tools/models/CLAUDE.md`, the `car-modelling` skill | `cockpit.rs` |
| Apps | this file | `lib.rs`, `main.rs`, `bin/` |
| Beginner help | this file | `help.rs` |
| Screenshots | the `screenshots` skill | `shot.rs` |
| The Windows build, the icon | the `windows-build` skill | `icon.rs` |
| Graphics, day and night, water, crops, mirrors | the `visuals` skill | `graphics.rs`, `mirrors.rs`, `backdrop.rs`, `grade.rs`, `night.rs`, `sky.rs`, `spray.rs`, `tire_marks.rs`, `water.rs`, `wind.rs`, `wading.rs`, `wake.rs`, `blended.rs`, `buildings.rs`, `trees.rs`, `scenery.rs`, `delineators.rs`, `visuals.rs`, `lanterns.rs`, `shaders/` |

- No note of their own (their module docs say what they do): `debug.rs` (the gizmos),
  `local_time.rs` (the wall clock and time zone, no time zone crate; natively the C
  library's, on the web the browser's),
  `hud.rs`, `maths.rs` (see "Server authority" for the rule), `allocs.rs` (counting
  allocations).
- Lanes: the rules are in the headers of `src/lanes.rs` (the lane layout),
  `src/markings.rs` and `src/traffic/network.rs`; the lane tags are in "Road markings"
  (`src/editor/CLAUDE.md`).
- Skills (`.claude/skills/`, loaded on use): `visuals`, `screenshots` (`shot.sh`),
  `car-modelling` (making a car's body: `tools/models/look.sh`),
  `fake-wheel` (the virtual wheel), `windows-build`.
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

- the **game** (`src/main.rs`): the shared `CorePlugin` (`WorldPlugin` (terrain,
  obstacles, simulation, traffic: all the server has too), scenery, input, driving,
  visuals, camera, HUD, map, sound, egui), help, the car the server gives (its
  catalogue's start), gizmos, telemetry, the central menu (Esc), shops, events, watching
  another player (`watching::WatchingPlugin`). A pure client in every build (user's
  decision): no server and no map of its own; it starts on `Terrain::empty` and streams
  the server's map over HTTP (see "The server's map" in `src/net/CLAUDE.md`). Local play
  is a server on this machine (`tools/dev/run-local.sh`, see "Sandbox workflow").
- the **server** (`src/bin/server.rs`, native only, `server` feature, no window):
  `net::server_app` (`WorldPlugin`, traffic, `net::ServerPlugin`: players, accounts, the
  catalogue, shops and events). It and the editors read the whole map
  (`Terrain::load`: `assets/gerach.terrain` from the working directory or the source
  tree, or `--map`); only the tests have Gerach built in (`Terrain::baked`). The server
  and the race editor read the cars and parts from `catalogue/` ("The catalogue's files"
  in `src/catalogue/CLAUDE.md`).
- the map editor (`src/bin/editor.rs`) and the race editor (`src/bin/races.rs`), both
  native only (`editors` feature), have no `CorePlugin` (no cars):
  `editor::EditorPlugin` and `race_editor::RaceEditorPlugin` both stand on
  `editor::BasePlugin` (see "Race editor").
- the catalogue viewer (`src/bin/catalogue.rs`, native only, `editors` feature):
  `viewer::ViewerPlugin`, without a map or a car to drive. What there is, how it looks and
  what fits where; `--report` prints it (see `src/viewer/CLAUDE.md`).

Cargo features (user's decision): `server`, the server's side (the server app and all
only it runs: `net::server` and the rest, the accounts' database, the catalogue's
making from its files, the events' games, the engine maps' bake); `editors`, the two editors and the catalogue viewer (needs
`server`). Both are default (so the dev shell's game is built beside the server's side
it doesn't use): the dev shell, `check.sh`, the tests. The Nix game and Windows
packages are built without any (they only join servers, as the web build does), the
server package with `server` alone (`gameFeatures`, `serverFeatures` in `flake.nix`).

- `build.rs` makes the cfgs `server` and `editors` from the features, natively
  only: the web has none of them whatever the features. Code only the server runs is
  `cfg(any(test, server))` (tests on the web build it too), never just
  `not(target_arch = "wasm32")`, or the packaged game builds it again. Data the game
  ships with natively (the stock engine maps) stays
  `not(target_arch = "wasm32")`.
- `check.sh` lints the game as packaged (`--no-default-features --bin car-sim`); tests
  need the default features.
- The packages build with the `deploy` profile (`release` with our crate in 16 codegen
  units, `packageProfile` in `flake.nix`): quicker deploys for a few percent of run
  time; back to `release` once deploys are rare (user's decision). The dev shell's
  `release-dev` and the web's `wasm-release` are apart from it. `wasm-release` is for
  speed (user's decision); the web package gzips the wasm, and the page
  (`web/index.html`) fetches the `.gz` and unpacks it itself (`DecompressionStream`), so
  any static server serves it as a plain file (user's decision: no server-side
  compression, no brotli for now). A server must not add its own `Content-Encoding` to
  `.gz` files.
- Bevy's features are listed one by one in `Cargo.toml`, not its `3d` profile: no
  glTF, scenes, animation, morph targets, picking, bevy's own text, SMAA. Using one of
  those (e.g. bevy's `Text`, a `.gltf`) means adding its feature there (for the web's
  size).
- bevy_pbr is patched (`vendor/bevy_pbr`, `[patch.crates-io]`): on upgrading bevy, see
  "Bevy patched" in the `visuals` skill. So is libm (`vendor/libm`, the web's square
  roots): see "Server authority" in `src/net/CLAUDE.md`. No further patches of bevy or
  wgpu (user's decision), e.g. for their allocations a frame; the existing ones stay.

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
  `check.sh fix` formats).

## Beginner help

`help.rs` (`HelpPlugin`, the game only): the quick start panel (`QUICK_START`, only the
essentials) and the hints over the road (`Hint::ALL`).

- Made to be easy to pick up (user's decision).
- A car comes with its engine running (user's decision), in neutral with the parking
  brake on: joining, a new car, out of the garage and out of any shop (see "Shops"), an
  event's round. One that can't run (dead, `Drivetrain::dead`; a dry tank, `Fuel::dry`)
  comes switched off: `Car::start_engine` is the one way the server starts a car. The
  rescue and quick travel leave the engine as it was. The quick start keeps the
  ignition's line for stalls.
- The rev-limiter hint shows only in first gear (user's decision).
- R puts the car, as it is, on the nearest road for cars inside the map's edge
  barricades, never a path, carried there by the rescue helicopter (see "Helicopters" in
  `src/heli/CLAUDE.md`, "The map's edge"). No map teleport (user's decision): quick travel
  (the central menu) has a rocket fly the car to a village (see "Quick travel" in
  `src/travel/CLAUDE.md`).
- The drive spot (`Terrain::drive_spot_along`): the right-hand lane, some way along the
  road either way (`rescue::ALONG_ROAD`), so a car stuck on a road isn't put back into
  the trap. On a one-way road it faces the legal way: on the motorway's carriageways on
  the hard shoulder (`Layout::shoulder_place`), else in the through lane
  (`lanes::oneway_through`); `road_spawns` and `paved_road_near` face the legal way too.

## Profiling (Tracy)

The `profile` feature (native only) makes the game a Tracy client: bevy's spans (every
system, render graph nodes, the GPU's passes by timestamp queries where the driver has
them, a frame mark per presented frame) and ours (`profile_span!`, e.g. the parts of a
chunk's build, a car step, the prediction's replay). Without the feature the spans are
nothing, so add them freely in heavy code.

- The GUI must speak the client's protocol: `tracy-client-sys` is pinned in
  `Cargo.toml` to the release `nix/tracy.nix` builds (`nix run .#tracy`, with
  `tracy-capture` and `tracy-csvexport` in the package). Change both together (the
  sources the package needs are listed in that release's cmake/vendor.cmake).
- For the user: in the dev shell `cargo run --features profile` (the release-dev
  profile; on a server of one's own `FEATURES=profile bash tools/dev/run-local.sh`),
  and `nix run .#tracy` beside it, Connect (localhost), drive where it
  stutters, stop, then File, Save trace (a `.tracy` file to send). Headless:
  `tracy-capture -o out.tracy -s 20` while the game runs.
- In the sandbox: `FEATURES=shot,profile bash tools/dev/shot.sh …` with `tracy-capture`
  beside it (the recipe "Measuring a drive" in the `screenshots` skill);
  `tracy-csvexport -s $'\t'` gives each zone's count, mean and longest (`-e` self
  times, `-u` every one with its time, to line them up with long frames). Lavapipe's
  frames take hundreds of ms, so only the CPU spans mean anything.
- Never ship `profile`: it costs a little every frame and streams to whoever connects
  on Tracy's port.
- Allocations: `profile` brings `allocs` (`src/allocs.rs`, also alone and on the web): a
  counting global allocator, Tracy plots a frame, and "ALLOCS" warning lines (allocations
  and bytes a frame: mean, median, p99, most); `CAR_SIM_TRACY_ALLOCS=depth` gives Tracy every
  allocation with its call stack (slow).

## Sandbox workflow

- Commands here are run from the repo's root. Build inside the dev shell with
  `CARGO_TARGET_DIR=$PWD/target/sandbox`, the only target dir in use (never build into plain `target/`). Keep its `debug` and
  `wasm32-unknown-unknown` (clippy's), or the next check rebuilds them. In a git
  worktree, `check.sh`, `notes-lint.sh` and `shot.sh` work on that worktree and build
  into its own `target/sandbox` (a full first build).
- Tests run with `--profile release-dev` (the physics tests need the optimisation); one
  test: `nix develop -c bash -c 'CARGO_TARGET_DIR=$PWD/target/sandbox cargo test
  --profile release-dev <name>'`. All tests are in the library (the apps have
  `test = false`). `cargo run` in the dev shell is a wrapper for that profile; build it,
  not `dev`, before screenshots.
- **Playing locally** (also for the user): `bash tools/dev/run-local.sh [server
  options]` builds the game and the server (release-dev), splits the map for streaming
  once per map into `target/local-map`, starts the server (the repo's shops and events,
  `--alone`: the cars kept in `~/.local/share/car-sim/alone.db`) and a static file
  server for the map (`tools/dev/local-server.sh`, python's `http.server`, free ports of
  127.0.0.1), runs the game joined to it (`CAR_SIM_JOIN`, `CAR_SIM_INSECURE=1`) and stops
  both when the game ends. `cargo run` alone is the game without a server: its start
  menu joins servers, nothing to drive until then. Screenshots and the fake wheel start
  such a server the same way (the `screenshots` skill).
- Tests share what's expensive within the one test process, behind `cfg(test)`
  (`Terrain::baked`, `store::bake_once`, the net tests' `single_threaded` apps): keep
  new fixtures that way, and split a test of several long runs into a test each. Tests
  don't touch the game's own folders (a `storage::Folder` is in a temporary one).
- Memory: 16 cores, 15 GiB RAM, no swap; `/tmp` and home are in RAM (the sandbox's own
  notes say what persists), so big scratch files cost memory. One build, test run or
  shot at a time. Run `check.sh` and full test runs under `systemd-run --user --scope -q -p
  MemoryMax=13G …` (an OOM then kills only them, not the session: exit 143 and
  "oom-kill" in `journalctl --user`), a full test run by hand with
  `RUST_TEST_THREADS=8` as `check.sh` does. Subagents that build go one after another,
  in the repo itself, never side by side in worktrees of their own.
- Past sessions' scratch folders (`/tmp/claude-1000/<project>/<session>`) stay in that
  memory until the VM is powered off. When `df /` passes about 2 GB, ask the user
  before deleting them; full test runs get OOM-killed otherwise.
- No GPU: rendering is software (lavapipe). The passed-through integrated GPU can't be
  started (`amdgpu`: "Unable to locate a BIOS ROM", an APU's VBIOS isn't given to the
  VM), so there's no `/dev/dri`. It idles in D0 unless put to sleep by hand (`setpci -s
  00:0a.0 CAP_PM+4.w=0003:0003`, pciutils from nixpkgs; lost at reboot).
- Passwordless sudo works. No python or perl outside the dev shell:
  `nix develop -c python3 -I …`.
- Dependency sources (no `~/.cargo/registry`): tarballs in the store, e.g.
  `ls -d /nix/store/*cargo-src-egui-0.36*`; unpack into the scratchpad with `tar xzf`.
- Nix builds run on the host's daemon, with the host's memory: build the packages as
  deployed with `nix build` (e.g. `.#web`). Cargo here builds in the VM's memory: a
  `wasm-release` build (fat LTO) of the game runs out of it. If a `.#` build
  fails on space, `nix build "git+file://$PWD#…"` (only tracked files) still works. To
  look at nixpkgs, use the pinned rev from `flake.lock`
  (`nix build 'github:NixOS/nixpkgs/<rev>#…'`).
- Gerach is the only map in the repo (user's decision): other maps are baked and kept
  outside it; the repo, its tests and `check.sh` only check Gerach, and the bake code
  isn't guaranteed to keep other maps baking the same way. No backlog items or notes
  about checking other maps (user's decision).
- Terrain bake tool: `cd tools/bake; nix develop ../.. -c cargo build --release;
  ./target/release/bake …` (commands in the README, "The map and baking it"; a bake of
  Gerach needs some 4.5 GB). The server and the editors read `assets/gerach.terrain` at
  startup (the game streams the server's map, see "Apps"), so a re-bake needs a restarted
  server, no recompile; tests use the embedded copy (`Terrain::baked`). Commit the
  re-baked file.
- Stock engine maps: every factory engine of the built-in catalogue
  (its `block` files), plus the W20 (`EngineHardware::default`, which tests
  measure against) and the B16T (`EngineHardware::turbo`), are baked into
  `src/physics/engine/baked/<code>.maps`, listed in `engine/store.rs`'s `BAKED`. Re-bake
  all of them (the rule is in "Cross-cutting rules") with `nix develop -c bash -c
  'CARGO_TARGET_DIR=$PWD/target/sandbox cargo test --profile release-dev
  bake_stock_maps -- --ignored'`, or `stock_maps_are_current` fails. A new factory
  version needs an (empty) file there first, for `include_str!`, and a line in `BAKED`.
