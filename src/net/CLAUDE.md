# Notes: Networking

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/net/`; keep it up to date.

## Server authority (agreed with the user, 2026-11-24)

The server is in charge of every car's physics, Rocket League's way (not sim racing's
trust-the-client): clients send only their inputs, numbered by simulation step, and
requests; the server simulates every car once, forwards, never rewinding. Each client
predicts its own car ahead and, when the server's state for a step disagrees, takes it
and drives its stored inputs since again (physics snaps; the drawn car and the force
feedback smooth). Normal driving must never feel delayed; in collisions drift and snaps
are fine. Only our own car is predicted; other cars are dead reckoned. Small differences
(native vs wasm, libm by CPU) are tolerated, not eliminated; the `libm` crate is the
fallback if normal driving diverges. Cosmetics (FFB, sound, camera, smoke, lamps) stay
local. In the end the client is to know nothing of cars but generic code (the server
sends models, parameters, purchases).

- **Inputs**: `car::DriverInput` (axes, buttons pressed since the last step, `park`,
  `away`, the driver's aids; ~10 bytes); `DriverInput::take` passes it through its
  encoding so the game drives with exactly what the server gets. `Car::drive` applies it
  (shifting, ignition, parking brake, key steering, holds) in `FixedUpdate` before
  `simulate`; every step is exactly `sim::STEP`. `ToServer::Inputs { last, inputs }` (the
  steps since the last message plus 12 again, at most 64). `park` is the game pulling the
  parking brake at a shop's or event's marker (on if standing, here and on the server).
- `snapshot.rs`: `Snapshot` (save, load into a value of the same setup), the `snapshot!`
  macro listing a struct's state fields in its own module (a car ~1.1 kB; a loaded car
  drives on to the bit, `a_loaded_car_drives_on_as_the_saved_one`). Every saved state must
  load: λ on the fuel cut is infinite (an `unbounded` field), and `snapshot::load` leaves
  the value as it was when it fails.
- **One timeline** (`shadow.rs`): `shadow::Tick` counts the server's steps (`step_shadows`,
  `FixedUpdate`, 120 Hz). A player's step `tick + offset` is driven at `tick`; the offset
  is set when inputs first come (or come over 120 late / 240 early) so they come `MARGIN`
  (4) steps early. A late input moves the offset at once; spare margin goes back a quarter
  per second (`SHRINK`, after a `WINDOW` of 120 steps); `ToClient::Pace { early }` 4× a
  second, and the game's `pace` stretches its fixed timestep by up to 3 % on the least
  `early` of the last 2 s (`PACE_MEMORY`); each step still simulates `sim::STEP`. A missing
  input is guessed (the one before without presses; nobody at the wheel after `HOLD`, 120
  silent steps); presses in an input that came late are pressed in the next step. The
  game's frames may catch up 1 s of game time. Bursty wifi (2026-11-28, a friend's steps
  50–80 % guessed) is what shaped this: `over_bursty_wifi_the_server_waits_for_the_inputs`.
- **The server's car** (`Shadow`): built from the player's `CarSpec` (maps stock, from
  `BakedMaps`, or baked on a thread at the lowest priority), it waits until it can start:
  inputs reaching the step due, and somewhere to go (`anchor`: the join spot, where the
  car it replaces was, a garage's kerb). `start` puts it there at rest, in its waiting
  `Condition` (a saved car's, one changed at a shop), and tells the player as a move.
  `ToClient::Yours { step, time, moved, notice, state }` every 12th step (`YOURS_STEPS`) and
  at once on a move; `moved` counts the server's starts and moves, which the game takes up
  whatever it had. Logs every 10 s: steps, µs each (~178 here, a little less on the VPS), how
  many guessed, offset moves; and the server's (`Load`, see "AI drivers"). `step_cost`
  (ignored, `sim/handling.rs`) prints one car's cost.
- **Prediction** (`predict.rs`): each step's input and state kept (240); `reconcile`
  (Update after `receive`) takes up a differing state and drives the kept steps after it
  again, meeting the remote cars as of each step (`others_at`, `meet_again`; knocks
  restored). A move is taken up whatever step it's for (no kept step for it: every kept
  step after it is driven again) and isn't counted as a correction. Not while `away`
  (in a shop's scene the game pumps fuel, told when done), unless moved.
  `car::Correction`: a corrected car is drawn where it was and glides to where it is
  (0.1 s; past 4 m at once); the camera follows the drawn car.
- **The server alone changes a car** outside the simulation: it starts it, moves it
  (`Shadow::put`: joining, `events::start_spot` at a round's start (again when a time trial
  restarts), `events::marker_spot` when it's over), holds it (`Car::hold`, in the snapshot,
  set where it's put: the release is predicted exactly), rescues it (see "Helicopters"),
  fills it (`ToServer::Fill { grade, litres }`, taken only while `Shadow::refuel`: stopped
  at a gas station's marker; the forecourt tells it what was pumped once the pump stops),
  lends and gives back cars (`Shadow::lend`, `give_back`, `ToClient::YourCar`), builds what
  shops did (requests, see "Owning cars and parts"). The game never moves its car itself:
  the lobby (`events::lobby::arrive`) doesn't take a server move as driving off.
- `ToServer::Put { state }`: a whole state put on the car, only taken by a server with
  `Server::trust_placements` (`CAR_SIM_TRUST_PLACEMENTS=1`, set by `tools/dev/shot.sh`;
  the tests' server). Before the car started, it starts so. Screenshots and tests only.
- **Remote cars on our car's timeline** (protocol 28; the user found rear-ending traffic
  weird): our car runs a round trip plus the margin ahead of the server's states, so
  remote cars are carried to the server's time of our step (`Connection::step_time`,
  `meet_time`), not to `now`. Bodies are placed per step (`place_bodies`, before
  `push_off_remote_cars`) and drawn as of the last step. A push our car gives a remote car
  is a `Kick`, carried on until a state from then on comes. Tests over a 6-frame link
  (`Slow`): `other_cars_are_met_where_the_server_has_them_as_it_drives_our_step`,
  `a_car_rear_ended_is_met_in_the_same_step_here_and_on_the_server`.
- **Collisions** (`server::step_shadows`, after the cars' steps): players' cars push each
  other (same realm, neither a ghost, `Rounds::players_collide`), push themselves off
  traffic, and traffic reacts to the server's car (`Visitor`). Contacts between players'
  cars go to `server::Contacts`, which the car hunt's tag reads. The game still pushes its
  car off remote cars, as its prediction.
- **Ghosts** by the server's word (`server::haunt`, `Peer::ghost`): rescued, away, stopped
  on a shop's or event's marker until 9 m off it (in the normal world only: a round has no
  markers), in a lobby, and a ghost stays one while it overlaps a car. The game decides
  its own `Ghost` for its prediction (`client::haunt`, `WantsGhost`).
- **`Peer::state`** is the server's own car (filled in `run_shadows` each frame, stamped on
  the server's clock): what the events, the traffic (`Visitor`, `Transform`), the map and
  sending use. A player whose inputs stopped is driven as away and shown as it stands.
- **Without a car** (heists' milestone 4): a player let in whose `Shadow` has no spec
  (`Peer::carless`) has no car anywhere: `Shadow::take_car` via `Peer::lose_car`, nothing
  simulated, sent, mapped or collided; their `Inputs`, `Fill`, `Put` are ignored;
  `Peer::home` is the garage park they're at. The game drops its car, sends `Here` every
  second (it does anyway), and stays in the garage park's hall (see "Shops").
  `Stash::Drive` takes the garage's car out at `home`'s spot; `Stash::FreeCar` gives the
  start car when there's none at all. Joining with no car saved but cars owned is car-less
  too, in the garage park nearest the spawn.
- **AI drivers** (see "AI drivers" in `src/events/CLAUDE.md`): a race's AI driver is a
  `Peer` of its own (`Peer::bot`, `link::Nowhere`, `heard` infinite: never frozen, timed
  out, saved, told or listed, never host; left out of the server-full count and taken
  names), its car a `Shadow::direct()` (offset 0, no `Yours`) fed by `server::think`
  before `step_shadows` (`Shadow::drive_now`), which also hands each its `ai::Sense` (the
  other racers' cars of its realm near it, unless ghosts or not colliding (a race with AI
  drivers has no traffic); resets; rescued). Ids from `Server::next_player`, car numbers from `CarNumbers`. `--ai-cars`
  (NixOS `aiCars`, default `server::AI_CARS` 24, 0 none) caps those racing at once.
  Their racing lines are built when the events come on the map (`events::rounds::Lines`,
  `build_lines` in `ServerPlugin` before `run_rounds`), not at a race's start.
- **Load** (2026-11-29): `server::Load` logs every 10 s what the steps cost: cars (and
  how many), collisions, the AI drivers' thinking, traffic (`traffic::step` adds its
  time). `a_full_grid_costs` (ignored, `GRID_SECONDS`, 60 by default) races the RING
  with a 16-spot grid (`ring_with_grid`: single file every 7.5 m, the road is 5 m wide),
  collisions on, the players parked; traffic only in a race of players (a race with AI
  drivers has none, see "AI drivers" in `src/events/CLAUDE.md`); µs a step here (2026-11-29, after
  that change):

  | races | cars | collisions | think | traffic | sum | whole frame |
  |---|---|---|---|---|---|---|
  | 1 × (1 + 15 AI), no traffic | 2894 (16) | 5 | 50 | 0 | 2948 | 3190 (38 %) |
  | 2 × (1 + 12 AI), no traffic | 4703 (26) | 8 | 70 | 0 | 4780 | 5078 (61 %) |
  | 1 × (2 players), traffic | 277 (2) | 4 | 0 | 123 (20) | 404 | 554 (7 %) |

  A car step is ~180 µs (2.2 % of the thread); a think ~3 µs (the brain's, the server's
  list is nothing); collisions under 1 µs a car; a traffic car ~6 µs. Nothing scales
  badly yet, so no spatial cuts. The 24 of `--ai-cars` are ~55 % of the thread, ~61 % with
  their hosts, leaving room for about 15 more players driving (32 players alone would be
  ~73 %): kept.
- Not done: checking a client's inputs (rates; ranges are clamped by the encoding).

## Multiplayer (agreed with the user, 2026-11-19)

A multiplayer sandbox. Native offers **"Play alone"** and **"Join server"** (a start menu);
the web only asks for the name (and an account's password, none for a guest) and joins
the server the page came from. **Alone is joining a server of the game's own** (agreed
2026-11-24, so there's one way to play): `net::local::start` runs `net::server_app` on a
thread, joined over `Loopback`, with the repo's `assets/shops.cfg` and `events.cfg`
(embedded), traffic 20, chat off, one player, SQLite at `storage::data_dir()/alone.db`
as the default user; the `LocalLink` stops it when dropped (waiting up to 4 s for saves).
`online::Menu::alone` says it's the game's own (the central menu then offers "Join a
server" instead of the players). Players never simulate traffic (`traffic::TrafficPlugin`
is the server's; players have `NetworkPlugin`: the road network and `FactoryLooks`). No
hosting from the game: a dedicated server (`src/bin/server.rs`, headless: `MinimalPlugins`
+ `LogPlugin` + `WorldPlugin` at 60 updates/s, every schedule single-threaded; idle 0.6 %
of a core) runs on the user's VPS (its cores slightly faster than the sandbox's since 2026-11-29; the old one, ~4–5× slower, is gone;
the traffic's paths are cached for it). It links all of Bevy, so it needs the render and
audio libraries at runtime.

- **The code**: `wire.rs` (hand-written encoding, checked on reading: finite floats,
  catalogue indices, sane sizes; `Blob` for big ones), `protocol.rs` (`ToServer`,
  `ToClient`, `CarState` ~120 B, `PROTOCOL`), `link.rs` (`Link`/`Listener`, `Loopback`),
  `server.rs` (`Server` resource, `Peer` entities, the send loop), `shadow.rs`,
  `predict.rs`, `client.rs` (`Connection`, `RemoteCar`s with `Looks`/`Motion`),
  `quic.rs`, `web.rs`, `local.rs`, `accounts.rs`, `stash.rs`, `trading.rs`; `online.rs`
  (`OnlinePlugin`: start menu, players window, join spots, map hand-off); `chat.rs`,
  `name_tags.rs`. Tests in `net/mod.rs` step time by hand
  (`TimeUpdateStrategy::ManualDuration`); every test player is a full game (sim, inputs),
  started where the test puts it by a `Put`, moved by hand with `teleport`.
- **What others see and hear** of a car (`Looks`: chassis, paint, wheels, ride height,
  the body's parts, a sound description) the server works out from what the car is built
  of (`Looks::of`), sent again when that changes (by revision). `Motion` (arm angles,
  steer, spin, engine run) is sent with each state.
- **Every car from the server alike** (agreed 2026-11-21, so players can hide in traffic):
  one counter (`traffic::CarNumbers`, `CarId`) for traffic and players' cars, never tied
  to a `PlayerId` on the wire. `ToClient::Cars` (unreliable, 8 a message), `Looks`
  (reliable, by revision), `Tag { car, name }` (the name a car shows, if any), `Gone`.
  What a player was told of a car (`server::Told`) is forgotten when it leaves range.
  Every state is stamped on the server's clock; the game has one clock
  (`Connection::clock`, `ClockOffset`: the least our-clock-minus-theirs seen, rising at
  most 5 ms a second). Remote cars are dead reckoned (`predict`: the latest state carried
  on along its turn with the acceleration between the last two, stopping rather than
  reversing, up to 0.8 s; `Drawn` closes on it with a 0.1 s time constant, snapping past
  5 m), drawn as of the last simulation step's end (`net::stamp`). Looks and tags that
  come before a car's first state wait in `Connection::known` (30 s).
- **Shared traffic**: one traffic world on the server, spawned 260–550 m from the nearest
  player and out of everyone's view, removed past 700 m, density per area; sent like any
  car (see "Traffic" in `src/physics/CLAUDE.md`). **Interest management**: 128 m grid,
  ~600 m radius, rates falling with distance ~30/10/3 Hz (`RATES`). A player not heard
  from is frozen for others and dropped after 30 s.
- **Realms** (built for the events, see "Events"): `traffic::Realm` on peers and traffic;
  sending, the map, the chat, traffic density and collisions are per realm.
- **Transport**: WebTransport (QUIC, one UDP port, default 4433) with a real certificate;
  `wtransport` for the server and the native game (tokio runtime "network", streams
  framed by u32 length, datagrams ≤ 1200 B), the browser's WebTransport on the web
  (`web.rs`, hand-made wasm-bindgen bindings, not tried in a real browser yet).
  Datagrams for states, streams for the rest. The hello checks the protocol version and
  the terrain's fingerprint. Without a certificate the server makes a throwaway one and a
  native game can skip verification (`CAR_SIM_INSECURE=1`; browsers can't join). The
  server stats its certificate files every 60 s and reloads them (`Endpoint::reload_config`).
  Closing waits up to 2 s for the send stream to be acknowledged (`FINISH_TIMEOUT`), so a
  refusal arrives. "No answer" with the page loading over HTTPS means UDP is dropped
  before the server (seen on the user's IONOS VPS).
- **Updates**: the server checks only `PROTOCOL` and the map fingerprint. Bump `PROTOCOL`
  whenever a message's content changes. Anything that drives a car (physics, engine,
  tires, aids) needs client and server updated together; catalogue changes need only the
  server (it sends its catalogue); UI-only changes only the client. With `web.enable` the
  web build updates with the server (`nixos-rebuild` restarts it, dropping everyone). A
  browser left on an old page is refused with "Press Ctrl+F5…" (the server words it; it
  knows a browser by the `Origin` header).
- **Nix**: `packages.default` (`native`, the game alone: `--bin car-sim`), `packages.windows`
  (see the `windows-build` skill), `packages.server`, `packages.web`, `nixosModules.server`
  (`nix/module.nix`): `services.car-sim = { enable; domain; port; openFirewall; traffic;
  maxPlayers; mapPlayers; mapNear; spawn; chat; nameTags; aiCars; shops; events; telegram; database;
  databaseFile; guests; web.enable; }`, certificate via `security.acme`, hardened service as
  system user `car-sim` (not `DynamicUser`: systemd refuses one named like the existing
  `car-sim` certificate group); `car-sim-user` for accounts. `checks.nixos-module`
  evaluates both modes. Build flake outputs here with `nix build 'git+file:///repo#…'`.
- **Server settings for gameplay** (agreed 2026-11-21): command-line options plus a NixOS
  option each. Who's on the map (M): `--map-players self|near|all` (default near),
  `--map-near` (m, 200); the server sends `ToClient::Map` once a second, the game keeps
  each for 3 s and carries it on (`Connection::on_map`); `online.rs` hands them to the map
  as `map::MapCars`. **Spawn**: `--spawn "x z [heading]"` (default `Spawn::DEFAULT` in
  Gerach), in `Welcome`; players start on lane spots around it by player id
  (`online::join_spot`, the server's choice). **Chat** (`--chat on|off`, default on):
  `chat.rs` shows the last 8 bottom left, T writes; "Not so fast" past 5 lines in 10 s.
  **Name tags** (`--name-tags on|off`; no client toggle, the user's wish): `name_tags.rs`,
  rasterised once with ab_glyph into a camera-facing quad, constant size, within 150 m;
  systems that move the camera after `Update` go before `name_tags::PlaceTags`.
  **Ping**: QUIC round-trip time (`Link::rtt`), `ToClient::Pings` every 2 s.
  **Telegram**: `--telegram-token-file F --telegram-chat-file F` (systemd credentials in
  the module) sends "The server started" and who joined/left (`ureq`, a thread of its own).
- Timing logs: the server warns every 10 s when it didn't keep up; the game logs every
  10 s how far new states of near cars landed from their prediction, and how many of the
  server's states of our car it corrected or didn't compare.
- Checking a deployed server from outside: `CAR_SIM_SERVER=host cargo test --profile
  release-dev join_a_real_server -- --ignored --nocapture`.
- Not done: rate limits on what a player sends (chat has one), Safari, the browser path
  tried in a real browser.
