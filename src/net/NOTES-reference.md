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
more players driving: kept. The idle server takes 0.6 % of a core.

## Tests

- Timeline: `over_bursty_wifi_the_server_waits_for_the_inputs`.
- Trial bakes: `the_server_bakes_a_trial_build_once_for_everyone` (prints the time),
  `the_server_bakes_two_trial_builds_at_a_time` (bakes finished by hand,
  `Trials::with_start`), `the_dyno_fits_a_cam_change_with_the_servers_maps`.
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
- **Telegram**: `--telegram-token-file F --telegram-chat-file F` (systemd credentials
  in the module) sends "The server started" and who joined/left (`ureq`, a thread of
  its own).
- "No answer" with the page loading over HTTPS means UDP is dropped before the server
  (seen on the user's IONOS VPS).
