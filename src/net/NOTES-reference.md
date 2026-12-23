# Reference: networking

Reference for the notes in `src/net/CLAUDE.md`, read when a task needs it: what the
server's steps cost and how to measure it (when changing what the server steps, or
deciding whether something needs spatial cuts), the ignored tests and tools, deployment
(Nix packages, running a server, Telegram). Section names match the notes'.

## Server authority: load

`server::Load` logs what the steps cost: cars (and how many), collisions, AI thinking,
traffic. To measure: `a_full_grid_costs` (ignored; `GRID_SECONDS` sets how long) races a
full grid of AI drivers with collisions on; `step_cost` (ignored, `sim/handling.rs`)
prints one car's cost.

Measured: a car step ~180 µs (2.2 % of the server's thread), an AI driver's think ~3 µs,
collisions under 1 µs a car, a traffic car ~6 µs. 1 player + 15 AI ≈ 38 % of the thread;
2 players with traffic ≈ 7 %. Nothing scales badly, so no spatial cuts. The default
`--ai-cars` take ~55 % of the thread, leaving room for ~15 more players driving: kept.
The blow-up guard (`Shadow::recover`) costs under 2 % of a car's step, so it checks the
whole snapshot every step.

## Tests

The tests are in `net/tests/` by area (grep their names). Ignored runs and tools:

- `how_far_off_a_watched_car_is_drawn` (`-- --ignored --nocapture`; `BOUNCE_TRACE=1`
  prints every frame): the table of how far a remote car is drawn from the server's
  (height, pitch, roll, the tires over the ground) by manoeuvre and link. As measured,
  the tires stay within a few centimetres of the ground; pitch and roll come late (up to
  3.5° behind at 100 ms each way) and don't overshoot.
- `a_full_grid_costs`: see the load above.
- `write_wire_bytes`: re-records the messages' bytes (see "Encodings").
- `what_the_states_cost` (`-- --ignored --nocapture`): a car's bytes in `Cars`, a
  message's header, 16 cars' messages, what they cost a player at `RATES`' nearest rate
  and ten such players, and the largest `Yours` of the factory cars. As measured: 76 B a
  car, 10 B a message; 16 cars 1236 B in two datagrams, 37 KB/s a player, 371 KB/s of
  the server's upload for ten. `Yours` is 1354 B, over `MAX_DATAGRAM`, so it goes on
  the stream (the backlog).
- Corrections against remote cars, printed by the net tests (`-- --nocapture`): the
  drafting tests (`draft`: how many states corrected, the farthest), the rear-end and
  meeting tests in `authority.rs`, `how_far_off_a_watched_car_is_drawn`. Compare them
  before and after anything that changes what a game has of other cars.
- Checking a deployed server from outside: `CAR_SIM_SERVER=host cargo test --profile
  release-dev join_a_real_server -- --ignored --nocapture`.
- Trial bakes in tests are finished by hand with blank maps (`bakes_by_hand`,
  `BakedMaps::started_by`); the one real bake on the server, end to end, is
  `the_engine_shop_bakes_a_rebored_engine_while_the_old_one_runs`.

## Multiplayer: deployment

- **Nix**: `packages.default` (the game alone, which only joins servers: no playing
  alone in it, see "Apps" in the root note), `packages.windows` (see the
  `windows-build` skill), `packages.server`, `packages.web`, `nixosModules.server`
  (`nix/module.nix`, `services.car-sim`; certificate via `security.acme`). The system
  user is `car-sim`, not `DynamicUser`: systemd refuses one named like the existing
  `car-sim` certificate group. `checks.nixos-module` evaluates the module with and
  without the web build. Building flake outputs here: see "Sandbox workflow".
- **Running a server**: the options are described in `src/bin/server.rs` (its header;
  a bad argument prints `USAGE`) and, as NixOS options, in `nix/module.nix`. Worth
  knowing beside them:
  - Without `--database` everyone plays by the name given and nothing is kept. Several
    servers may share a MySQL or PostgreSQL database (a player is on one at a time).
    Accounts are made by the admin: `server --database URL user add|password|remove
    NAME`, `user list` (with the module: `sudo car-sim-user …`).
  - Without `--shops` and `--events` there are none (`assets/shops.cfg` and
    `assets/events.cfg` explain their lines). Another map (`--map`) comes with its own
    shops, events and spawn, kept outside the repo.
  - Browsers need a real certificate (WebTransport); the module gets one from Let's
    Encrypt, and the server takes up renewals without dropping anyone.
  - With the module's `web.enable` the web build updates with the server
    (`nixos-rebuild` restarts it, dropping everyone).
- **The map's files** (see "The server's map" in the notes): `server [--map F] split DIR`
  writes `DIR/<fingerprint>-<version>/` (the layer and a file per group); any static web server
  serves `DIR` as it is, and the server is told where with `--map-url` (absolute, or a
  path on its own host: `/map` is `https://<the host joined>/map` natively, the page's
  origin on the web). The names are the map's fingerprint, so the files never change
  under a name: `Cache-Control: public, max-age=31536000, immutable`. A page on another
  origin needs CORS (`Access-Control-Allow-Origin`); the native game doesn't.
  - The module does it all with `web.enable`: `mapFiles` (a derivation running `server
    split` on `map`, else the package's Gerach, at build time: some 52 MiB, a quarter of a
    minute) served by nginx under `/map/` with those headers, and `mapUrl` defaulting
    to `/map` (`--map-url`). Without `web.enable`, `mapUrl` is null and the server
    refuses every game (none has its map: "no map URL").
  - Checking a deployed server's files from outside:
    `curl -sI https://<domain>/map/<fingerprint>-<version>/layer.bin` (200, the cache header).
- **Telegram**: `--telegram-token-file F --telegram-chat-file F` (systemd credentials
  in the module) sends "The server started" and who joined and left, from a thread of
  its own.
- "No answer" with the page loading over HTTPS means UDP is dropped before the server.
