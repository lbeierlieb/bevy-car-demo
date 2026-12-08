# Reference: networking

Reference for the notes in `src/net/CLAUDE.md`, read when a task needs it: measured
costs on the server (when changing what the server steps, or deciding whether something
needs spatial cuts), the tests and tools for timing and real servers, deployment (Nix
packages, the NixOS module, Telegram). Section names match the notes'.

## Server authority: load

`server::Load` logs every 10 s what the steps cost: cars (and how many), collisions, AI
thinking, traffic (`traffic::step` adds its time). `a_full_grid_costs` (ignored,
`GRID_SECONDS`, default 60) races the RING with a 16-spot grid (`ring_with_grid`: single
file every 7.5 m, the road 5 m wide), collisions on, players parked. `step_cost`
(ignored, `sim/handling.rs`) prints one car's cost.

Measured: a car step ~180 µs (2.2 % of the thread), a think ~3 µs, collisions under 1 µs
a car, a traffic car ~6 µs; 1 player + 15 AI ≈ 38 % of the thread, 2 × (1 + 12 AI) ≈
61 %, 2 players with traffic ≈ 7 %. Nothing scales badly yet, so no spatial cuts. The 24
of `--ai-cars` are ~55 % of the thread (~61 % with their hosts), leaving room for ~15
more players driving: kept. The idle server takes 0.6 % of a core. The blow-up guard
(`Shadow::recover`: the car's snapshot saved and loaded, twice a step) costs ~1–1.3 µs a
check, 2–2.6 µs a step: under 2 % of a car's step (one timed alone on Gerach: ~130 µs),
so it checks the whole snapshot every time.

## Tests

- Timeline: `over_bursty_wifi_the_server_waits_for_the_inputs`.
- Trial bakes: `the_server_bakes_a_trial_build_once_for_everyone`,
  `the_server_bakes_two_trial_builds_at_a_time`,
  `the_dyno_fits_a_cam_change_with_the_servers_maps` (all three with bakes finished by
  hand with blank maps, `bakes_by_hand`, `Trials::with_start`); the one real bake on the
  server, end to end, is `the_engine_shop_bakes_a_rebored_engine_while_the_old_one_runs`.
- The dyno: `a_dyno_run_is_the_servers` (refused away from a dyno; a run with a tune
  changed in the room; wear and fuel on the server's car, the copy's and the driven
  car's the same; a hold ended by leaving).
- A simulation blown up: `the_server_puts_a_car_whose_simulation_blew_up_back`,
  `a_car_whose_simulation_blew_up_is_put_back_on_the_road`.
- Snapshots: `a_loaded_car_drives_on_as_the_saved_one`.
- Remote cars on our timeline, over a 6-frame link (`Slow`):
  `other_cars_are_met_where_the_server_has_them_as_it_drives_our_step`,
  `a_car_rear_ended_is_met_in_the_same_step_here_and_on_the_server`.
- How a watched car is drawn against the server's (`watched`, `Bounce`: height, pitch,
  roll, the tires' height and clearance over the ground, drawn minus true at the time
  it's drawn as of): `a_watched_car_doesnt_bounce` (flat, 100 ms each way),
  `a_watched_car_is_drawn_on_the_ground_it_drives_over` (a road of Gerach), and the
  whole table (launch and braking, braking from 30 m/s, slalom, Gerach; local, 50 and
  100 ms each way, bad wifi) with `cargo test how_far_off_a_watched_car_is_drawn --
  --ignored --nocapture` (`BOUNCE_TRACE=1` prints every frame). Measured, tires drawn
  minus true: local (50 ms past the state) ±0.4 cm flat, ±2.4 cm on Gerach; 100 ms each
  way (267 ms past) ±1 cm flat, −2.4..+4.6 cm on Gerach (along the road's slope: their
  clearance is the true car's to 2 cm). Pitch and roll are up to 1.3° (local) and 3.5°
  (100 ms each way) behind: the body's lean comes late, it doesn't overshoot.
- Checking a deployed server from outside: `CAR_SIM_SERVER=host cargo test --profile
  release-dev join_a_real_server -- --ignored --nocapture`.

## Multiplayer: deployment

- **Nix**: `packages.default` (the game alone: `--bin car-sim`), `packages.windows`
  (see the `windows-build` skill), `packages.server`, `packages.web`,
  `nixosModules.server` (`nix/module.nix`, `services.car-sim`; certificate via
  `security.acme`; system user `car-sim`, not `DynamicUser`: systemd refuses one named
  like the existing `car-sim` certificate group); `car-sim-user` for accounts.
  `checks.nixos-module` evaluates both modes. Building flake outputs here: see "Sandbox
  workflow".
- **Running a server** (the options: `server` with a bad argument prints its usage;
  the NixOS options are described in `nix/module.nix`):
  - `--database`: an SQLite file (`cars.db` or `sqlite:///var/lib/car-sim/car-sim.db`),
    `mysql://user:password@host/db` or `postgres://user:password@host/db`; tables made
    and migrated at start; `--database-file` reads the URL from a file. Several servers
    may share a MySQL/PostgreSQL database (a player is on one at a time). Without it
    everyone plays by the name given and nothing is kept; `--guests on` lets in names
    that aren't accounts. Accounts: `server --database URL user add|password|remove
    NAME`, `user list` (the module: `sudo car-sim-user …`).
  - `--shops`, `--events`: lists of points (`assets/shops.cfg`, `assets/events.cfg`
    explain their lines); without them, none. `--spawn "x z [heading]"`: the paved road
    nearest that point. Another map (`--map`) comes with its own shops, events and
    spawn, kept outside the repo.
  - Browsers need a real certificate (WebTransport); the module gets one from Let's
    Encrypt and takes up renewals without dropping anyone.
- **Telegram**: `--telegram-token-file F --telegram-chat-file F` (systemd credentials
  in the module) sends "The server started" and who joined/left (`ureq`, a thread of
  its own).
- "No answer" with the page loading over HTTPS means UDP is dropped before the server
  (seen on the user's IONOS VPS).
