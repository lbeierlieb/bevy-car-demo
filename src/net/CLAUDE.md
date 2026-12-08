# Notes: Networking

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/net/`; keep it up to date.
Reference in `src/net/NOTES-reference.md`: the server's measured load, the tests and the real-server check, deployment (Nix packages, the NixOS module, Telegram); read it when changing what the server steps, deploying, or looking for tests.

## Server authority

User's decision: the server is in charge of every car's physics, Rocket League's way (not
sim racing's trust-the-client). Clients send only their inputs, numbered by simulation
step, and requests; the server simulates every car once, forwards, never rewinding. Each
client predicts its own car ahead and, when the server's state for a step disagrees,
takes it and drives its stored inputs since again (physics snaps; the drawn car and the
force feedback smooth). Normal driving must never feel delayed; in collisions drift and
snaps are fine. Only our own car is predicted; other cars are dead reckoned (or, as a
graphics setting, the nearest driven on by the game as a view only: see "Other cars
driven on here"). Small
differences (native vs wasm, libm by CPU) are tolerated, not eliminated; the `libm` crate
is the fallback if normal driving diverges. Cosmetics (FFB, sound, camera, smoke, lamps)
stay local. Goal: the client knows nothing of cars but generic code (the server sends
models, parameters, purchases).

- **Inputs**: `car::DriverInput` (axes, buttons held, the press counters, `away`, the
  driver's aids, whether gas and brake are on keys (the car ramps them); 7 bytes on the
  keyboard, six more once anything was pressed, at most 20 with a wheel, clutch, lever and
  shifter: 64 of those no longer fit a datagram and go over the stream); `DriverInput::take` passes it through its
  encoding so the game drives with exactly what the server gets. `Car::drive` applies it
  (shifting, ignition, parking brake, key steering, holds) in `FixedUpdate` before
  `simulate`; every step is exactly `sim::STEP`. `ToServer::Inputs { last, inputs }` (the
  steps since the last message plus 12 again, at most 64).
- **Presses are counters, never plain flags** (rule): every `car::Button` (the
  indicators, the hazard switch, shift up and down, the handbrake button, ignition, R,
  and `Park`: the game pulling the parking brake at a shop's or event's marker) goes as
  a 5-bit counter in `DriverInput::presses` (`car::Counters`, never cleared; six bytes
  after the flags once any is non-zero). The car keeps those it took up
  (`Controls::counted`, in the snapshot) and counts only presses ahead (up to half the
  range; behind is an older input: nothing), taking them up even while `away` (where
  they count for nothing). So a step the server drives again when the offset moves back
  (`a_press_in_a_step_driven_again_counts_once`), a guessed input that came late, or a
  step the game drives again counts a press once (`presses_count_once`). A new button
  is a `Button` (and `BUTTONS`), not a bool. Whatever makes inputs for a car of its
  own (AI drivers, the dragster, tests) starts from `DriverInput::for_car` and adds
  presses with `pressing`/`shifting`; R is read before the car is driven with
  `Car::pressed` (it doesn't take them up). A new car counts from nought; a player's
  car the server starts (or builds afresh in `recover`) has none taken up and takes up
  the next input's as they are, pressing nothing; a car put somewhere (`Car::place`,
  built anew), rebuilt, or lent in its place keeps them (`Car::keep_settings`), and the
  own car given back takes the lent one's (`give_back`), or presses made meanwhile, far
  ahead, would look behind and count nothing. Effects outside the car's state that
  follow a press are only made where a step is first driven: `ReverseRefused` by the
  game's `drive` system (`reconcile` and the remote copies drop it); the server
  drives one step a tick whatever its number, so its per-step work (logs, drag clocks,
  contacts) never runs twice. The horn is held, not pressed (`DriverInput::horn`, a bit in
  the pedal byte): `Car::drive` sets `Controls::horn` (in the snapshot) while held with a
  horn fitted, and every game hears it from the car's `Motion` (`Lamps::horn`, bit 4 of
  `Lamps::bits`; the lamps' byte and the flat wheels' bits go as a `u16`); traffic's
  horn the same way, and a player's horn reaches traffic as `Visitor::horn` (it may answer:
  "Traffic"). Test `a_horn_held_is_heard_by_the_server_and_other_players`.
- `snapshot.rs`: `Snapshot` (save, load into a value of the same setup), the `snapshot!`
  macro listing a struct's state fields in its own module (a car ~1.1 kB; a loaded car
  drives on to the bit). Every saved state must
  load: λ on the fuel cut is infinite (an `unbounded` field), and `snapshot::load` leaves
  the value as it was when it fails.
- **One timeline** (`shadow.rs`): `shadow::Tick` counts the server's steps
  (`step_shadows`, `FixedUpdate`, 120 Hz). A player's step `tick + offset` is driven at
  `tick`; the offset is set when inputs first come (or come over 120 late / 240 early) so
  they come `MARGIN` (4) steps early. A late input moves the offset at once; spare margin
  goes back a quarter per second (`SHRINK`, after a `WINDOW` of 120 steps).
  `ToClient::Pace { early }` 4× a second; the game's `pace` stretches its fixed timestep
  by up to 3 % on the least `early` of the last 2 s (`PACE_MEMORY`); each step still
  simulates `sim::STEP`. A missing input is guessed (the one before, its press counters
  too; nobody at the wheel after `HOLD`, 120 silent steps); presses in an input that came
  late count in the next step (the next input's counters have them). The game's frames may catch up 1 s of game time. Shaped by
  bursty wifi.
- **The server's car** (`Shadow`): built from the player's `CarSpec` (maps stock, from
  `BakedMaps`, or baked on a thread at the lowest priority), it waits until it can start:
  inputs reaching the step due, and somewhere to go (`anchor`: the join spot, where the
  car it replaces was, a garage's kerb). `start` puts it there at rest, in its waiting
  `Condition` (a saved car's, one changed at a shop), and tells the player as a move.
  The game has no car until then (joining, out of the garage park without one): its
  inputs go up from the welcome on (the server starts the car when they come), and
  `take_your_car` builds the car in the server's first state of it
  (`Prediction::start`, driven on with the inputs since, like any move), never
  somewhere of its own choosing. A car replacing one we have is built where that was.
  `ToClient::Yours { step, time, moved, notice, state }` every 12th step
  (`YOURS_STEPS`) and at once on a move; `moved` counts the server's starts and moves,
  which the game takes up whatever it had. Logs every 10 s: steps, µs each (~178), how
  many guessed, offset moves, and `Load` (below).
- **Trial bakes** (`trials.rs`; the game never bakes, see "Engine model"): the dyno asks
  `ToServer::BakeFor { parts }` for the car's engine only set otherwise (cam timing,
  boost, a carburettor's knobs); anything else is refused with the reason
  (`ToClient::BakedFor { fingerprint, text, why }`), the header room is the car's. Maps
  shipped or in `BakedMaps` answer at once; otherwise the player's `Peer::trial` (one
  each, a newer replacing it) waits for a bake (`shadow::bake`), at most
  `trials::MOST_RUNNING` (2) over all players, the rest in the order asked; the maps go
  into `BakedMaps` for everyone. A wish isn't dropped when the player leaves the dyno.
  A cam change of the B16 takes ~0.8 s alone (the server's log: "Baking/Baked the maps of
  a trial build"). The game keeps the answer in `Connection::baked_for` and caches it.
- The web runs no server: `server`, `shadow`, `stash`, `trading`, `trials`, `logging`,
  `server_app`/`run_server` and the events' games (`events::rounds`, `views`, `hunt`,
  `race`, `drag`, the list; see "The game's side: the generic event view") are built
  natively (and in tests) only.
- **Prediction** (`predict.rs`): each step's input and state kept (240); `reconcile`
  (Update after `receive`) takes up a differing state and drives the kept steps after it
  again, meeting the remote cars as of each step (`others_at`, `meet_again`; knocks
  restored). A move is taken up whatever step it's for (every kept step after it is
  driven again) and isn't counted as a correction. Not while `away` (in a shop's scene),
  unless moved: on a dyno the server's states are the car's on the rollers, not driven
  on the road (ours stands), and a shop's preview (`shops::set`) is a car set otherwise
  than the server's until it's built so; all a server does to a car in a shop comes as
  a move. `car::Correction`: a corrected car
  is drawn where it was and glides to where it is (0.1 s; past 4 m at once); the camera
  follows the drawn car.
- **The server alone changes a car** outside the simulation: it starts it (engine off,
  user's decision: `Shadow::start` switches every player's car started off,
  `Drivetrain::stop`; joining,
  a new car, a shop's work, out of the garage; not AI drivers'), moves it
  (`Shadow::put`: joining, `events::start_spot` at a round's start and a time trial's
  restart (`Spot::start`: the engine started), `events::marker_spot` when it's over; a
  move leaves the engine as it was), switches its engine off while its driver is in a
  shop's scene (`Car::in_scene`, see "Shops"), holds it (`Car::hold`, in the
  snapshot, set where it's put: the release is predicted exactly), rescues it (see
  "Helicopters"), fills it (`ToServer::Fill { grade, litres }`, taken only while
  `Shadow::refuel`: stopped at a gas station's marker; a move. The game's pump asks as
  it lets fuel through and fills nothing itself), retunes it from its laptop
  (`ToServer::LaptopTune`, `stash::laptop_tune`: a laptop in the car, a programmable ECU
  of the same model, cylinders and displacement, not lent or waiting for maps, at most one
  every `RETUNE_GAP`; `Shadow::retune` swaps the ECU on the spec and the car as it drives,
  no rebuild; answered `ToClient::Retuned` with the ECU as it is now, which the game puts
  on its car, `take_retune`; see "Menus"), runs it on a dyno
  (`ToServer::Dyno`, taken only while `Shadow::at_dyno`; the car is stepped on the
  rollers instead of the road and comes off as a move; see "Dyno" in Shops), lends and
  gives back cars
  (`Shadow::lend`, `give_back`, `ToClient::YourCar`), builds what shops did (see "Owning
  cars and parts"), puts one whose simulation blew up back (`Shadow::recover`: a state
  that no longer loads, `snapshot::sound`, checked after each car's step and after the
  collisions, AI drivers' too; the car is as it was at the last check, at rest on the
  nearest road, a move. The game has no such guard: its own copy blown up takes the
  server's next state, which differs). The game never moves its car itself; the lobby
  (`events::lobby::arrive`) doesn't take a server move as driving off.
- `ToServer::Put { state }`: a whole state put on the car, only taken by a server with
  `Server::trust_placements` (`CAR_SIM_TRUST_PLACEMENTS=1`, set by `tools/dev/shot.sh`;
  the tests' server). Before the car started, it starts so. Screenshots and tests only.
- `ToServer::PutSpec { spec }`: the car built anew of a whole `CarSpec`, whatever a shop
  would say to it (`stash::drive`: built, baked and given like a bought car, the old one
  gone), under the same switch as `Put`. A dev tool for the screenshots (`TRIM`, `UNFIT`,
  `FITIDS`: the `screenshots` skill), never sent by the game itself.
- **Remote cars on our car's timeline** (rear-ending traffic otherwise looked wrong): our
  car runs a round trip plus the margin ahead of the server's states, so remote cars are
  carried to the server's time of our step (`Connection::step_time`, `meet_time`), not to
  `now`. Bodies are placed per step (`place_bodies`, before `push_off_remote_cars`) and
  drawn as of the last step. A push our car gives a remote car is a `Kick`, carried on
  until a state from then on comes (tested over a 6-frame link, `Slow`).
- **Collisions** (`server::step_shadows`, after the cars' steps): players' cars push each
  other (same realm, neither a ghost, `Rounds::players_collide`), push themselves off
  traffic, and traffic reacts to the server's car (`Visitor`). Contacts between players'
  cars go to `server::Contacts` (the car hunt's tag reads them). The game still pushes
  its car off remote cars, as its prediction.
- Engine states (user's decisions): don't change `Drivetrain::new` (it runs; tests and
  traffic count on it): a car is switched off where it's put afresh.
- **Ghosts** by the server's word (`server::haunt`, `Peer::ghost`): rescued (not held
  while watching another), away,
  stopped on a shop's or event's marker until 9 m off it (normal world only: a round has
  no markers), in a lobby; a ghost stays one while it overlaps a car. The game decides its
  own `Ghost` for its prediction (`client::haunt`, `WantsGhost`).
- **Watching another player** (`follow.rs` the server's side, `following.rs` and
  `src/watching.rs` the game's; user's decisions: only from the normal world, outside
  every round and lobby; any time, driving or not; players only; the watched player is
  told): `ToServer::Follow { player }`, answered `ToClient::Following { player, car,
  why }`; the watched get `ToClient::Watched { by, on }`. `follow::run` (after
  `run_rounds`) checks it every frame (gone, carless, the watcher in a round: over, told
  why). Meanwhile the server **holds** the watcher's car (`Shadow::hold`, `has_car`:
  driven as `away` with `park`, so it brakes to a stop and parks; unlike a rescue's
  `taken` it's no ghost, not scripted, R does nothing) and `send` centres the
  watcher's interest, realm and map on the watched car. The game takes it as the server
  having the car (`Yours::taken` is `Taken::Held`: `car::Spectating` with no notice),
  so it isn't predicted, and its car is drawn from the server's states. **Everything
  is shown late, never predicted**: `meet_time` gives `heard − delay` for every car
  while following, placed between two states (`RemoteCar::at` interpolates whenever
  the time is before the latest state); `Following::delay` (0.1–0.3 s) covers the
  watched car's state gap and the lateness seen (up 0.2 s/s, down 0.02 s/s). No cars
  driven on here meanwhile (`watch` asks for none); every car seated; our gauges hidden
  (`hud`, user's decision). Tests:
  `net/tests/watching.rs` (shown ~0.107 s behind at a 0.1 s delay, smooth to 1 mm).
- **`Peer::state`** is the server's own car (filled in `run_shadows` each frame and again by `send`, stamped
  on the server's clock): what the events, the traffic (`Visitor`, `Transform`), the map
  and sending use. A player whose inputs stopped is driven as away and shown as it
  stands.
- **Without a car**: a player let in whose `Shadow` has no spec (`Peer::carless`) has no
  car anywhere (nothing in the game takes a car away now; a feature that does must also
  clear `Peer::state`, `looks` and `told`), nothing simulated, sent, mapped or collided; their `Inputs`, `Fill`, `Put`, `PutSpec` are ignored; `Peer::home` is the garage park
  they're at. The game drops its car, sends `Here` every second, and stays in the garage
  park's hall (see "Without a car" in Shops). `Stash::Drive` takes the garage's car out at
  `home`'s spot; `Stash::FreeCar` gives the start car when there's none at all. Joining
  with no car saved but cars owned is car-less too, in the garage park nearest the spawn.
- **AI drivers** (see "AI drivers" in `src/events/CLAUDE.md`): a race's AI driver is a
  `Peer` of its own (`Peer::bot`, `link::Nowhere`, `heard` infinite: never frozen, timed
  out, saved or told, never host; left out of the server-full count and taken names;
  listed to everyone as an AI player while it's there, `list_bots`: `Joined`'s `ai`,
  `Connection::bots`, for its name on the map), its car a `Shadow::direct()` (offset 0, no `Yours`) fed by `server::think`
  before `step_shadows` (`Shadow::drive_now`), which also hands each its `ai::Sense` (the
  other racers' cars of its realm near it, unless ghosts or not colliding; resets;
  rescued). A race with AI drivers has no traffic. Ids from `Server::next_player`, car
  numbers from `CarNumbers`. `--ai-cars` (NixOS `aiCars`, default `server::AI_CARS` 24,
  0 none) caps those racing at once. Racing lines are built when the events come on the
  map (`events::rounds::Lines`, `build_lines` in `ServerPlugin` before `run_rounds`), not
  at a race's start.
- **Drag races' clocks** (see "Drag races" in `src/events/CLAUDE.md`): `Peer::timed`, set
  by `run_rounds` while the player is in a drag race under way, is stepped in
  `step_shadows` right after the car's step with the step's end stamp: the timing is the
  simulation steps', not the server's frames'. A drag race's AI opponent is a
  `Bot::Dragster` peer; `think` hands every bot the coming step's end time and the map.
- **Load**: `server::Load` logs every 10 s what the steps cost (cars, collisions, AI
  thinking, traffic). A car step is ~180 µs (2.2 % of the thread); nothing scales badly
  yet, so no spatial cuts (measurements and `a_full_grid_costs` in the reference).
- A client's inputs aren't checked beyond what the encoding clamps.
- **ECU logs** (see "ECU logs"): the server records them from its own car
  (`logging::step` in `step_shadows`, after the car's step), never the game; only a dyno
  run's log (recorded from the game's copy on the rollers, which shows the server's
  run) comes up from the game
  (`LogAsk::Upload`, checked on reading). Saved logs come down in pieces like the map.

## Multiplayer

A multiplayer sandbox. Native offers **"Play alone"** and **"Join server"** (a start
menu); the web only asks for the name (and an account's password, none for a guest) and
joins the server the page came from.

- **Alone is joining a server of the game's own** (user's decision: one way to play):
  `net::local::start` runs `net::server_app` on a thread, joined over `Loopback`, with
  the repo's `assets/shops.cfg` and `events.cfg` (embedded), traffic 20 (`local::TRAFFIC`;
  a screenshot may ask for another number), chat off, one
  player, SQLite at `storage::data_dir()/alone.db` as the default user; the `LocalLink`
  stops it when dropped (waiting up to 4 s for saves). `online::Menu::alone` says it's
  the game's own (the central menu then offers "Join a server" instead of the players).
- Players never simulate traffic (`traffic::TrafficPlugin` is the server's; players have
  `NetworkPlugin`: the road network and `FactoryLooks`).
- No hosting from the game: a dedicated server (`src/bin/server.rs`, headless:
  `MinimalPlugins` + `LogPlugin` + `WorldPlugin` at 60 updates/s, every schedule
  single-threaded) runs on the user's VPS (cores slightly faster than
  the sandbox's; the traffic's paths are cached for it). It links all of Bevy, so it
  needs the render and audio libraries at runtime.
- Tests in `net/tests/` (the harness in its `mod.rs`, the tests by area beside it) step time by hand (`TimeUpdateStrategy::ManualDuration`);
  every test player is a full game (sim, inputs) whose car the server gives like any
  (none for the first frames: `car(app)` needs a few `run` first), started where the
  test puts it by a `Put`, moved by hand with `teleport`. `CarState` is ~120 B on the wire; `wire.rs`
  checks everything on reading (finite floats, catalogue indices, sane sizes).
- **What others see and hear** of a car (`Looks`: chassis, paint, wheels, ride height,
  the body's parts, a sound description) the server works out from what the car is built
  of (`Looks::of`), sent again when that changes (by revision). `Motion` (arm angles,
  steer, spin, engine run, the brake and reverse lamps as a byte) is sent with each
  state.
- **Every car from the server alike** (user's decision, so players can hide in traffic):
  one counter (`traffic::CarNumbers`, `CarId`) for traffic and players' cars, never tied
  to a `PlayerId` on the wire. `ToClient::Cars` (unreliable, 8 a message), `Looks`
  (reliable, by revision), `Tag { car, name }` (the name a car shows, if any), `Gone`.
  What a player was told of a car (`server::Told`) is forgotten when it leaves range.
  - Every state is stamped on the server's clock; the game has one clock
    (`Connection::clock`, `ClockOffset`: the least our-clock-minus-theirs seen, rising at
    most 5 ms a second). A state's arrival is timed by `net::Arrival` (the moment it's
    read, on `Time<Real>`'s timeline), never by `Time<Real>` itself: natively, with
    pipelined rendering, that's when the render world last finished, beside the main
    world's frame before, so the frame after a long one reads it that far behind (a
    race's start: the scenery of the far start's whole view is built in one frame,
    ~0.5 s). States stamped meanwhile looked impossibly quick, the offset dropped by the
    hitch, and every car looked that old (dead reckoned up to 0.8 s on) for minutes.
    Anything new that feeds a clock offset needs the same. Time stepped by hand has no
    moment but the frame's start (`FrameAge` stands in:
    `a_long_frame_doesnt_make_states_look_late`). It's known from the first `Cars` state on, so never to a
    player who saw no other car (alone without traffic): `Connection::server_time` is
    none then, and an event view's times on the server's clock count on our car's
    timeline instead (`events::objects::clock_now`).
  - Remote cars are dead reckoned (`predict`: the latest state carried on along its turn
    with the acceleration between the last two, stopping rather than reversing, up to
    0.8 s; `Drawn` closes on it with a 0.1 s time constant, snapping past 5 m), drawn as
    of the last simulation step's end (`net::stamp`).
  - Only the way a car goes is carried on, never how its body moves on its springs
    (`client::turning`: the turn about its own upright axis; pitch and roll rates only
    past `SPRINGS`..`TUMBLING`, a car tumbling). Carried on, a squat or dive went on
    through the road and the velocity turned down with it (a car braking from 30 m/s
    267 ms past its state was drawn 29 cm into the road). What's drawn stands on the
    ground as the latest state did (`Drawn::stand`, `seat`: each tire's clearance over
    the ground under it in that state, `stance`, kept where the car is drawn, by a lift
    and a tilt, 2 µs; the wheels' travel and the clearances close on the state's with
    `STANCE_SMOOTHING`), within `SEAT_RANGE` of our car and while it stands on its wheels
    (`STANDING`, `UPRIGHT`: not in the air, on its roof, hanging from the helicopter).
    So the body leans, squats and dives late (by how far past the state it's drawn, 50 ms
    alone, plus the smoothing) but the tires stay on the road. `RemoteCar::body` (what
    our car runs into) isn't seated. A tire over a kerb its wheel hasn't met yet where
    the state is from lifts the body a little early (see the comment in `seat`). `ClientPlugin`'s `Update` chain is
    in `car::Placed` (where every car is drawn this frame, with `sync_transforms`):
    anything in `Update` that follows a car's `Transform` (the camera) goes after that
    set, not just after `sync_transforms`. Looks and tags that come before a
    car's first state wait in `Connection::known` (30 s).
  - Systems that insert on cars run after those that despawn them (the visuals chain
    and `cockpit`'s `add_interior` after `car::Placed`, `haunt` after `take_your_car`,
    `move_cars` before `remove_cars`): unordered, Bevy applies their commands in either
    order and an insert after the despawn panics. Within one `receive`, a car despawned
    (`Gone`) is still found by the query: it keeps those entities (`gone`) and skips
    them; a state after makes the car anew
    (`a_car_gone_and_back_in_one_frame_is_made_anew`). The server's `send` takes every
    car where it is now (`state_of`, not `Peer::state` from `run_shadows`): a round's
    end moves the cars in between, and a car sent where it was went and came back
    (`a_hunt_ending_far_away_in_one_slow_frame`, which reads two sends in one frame).
- **Other cars driven on here** (`remote.rs`; the graphics setting "Other cars'
  motion", `Graphics::other_cars`, default carried on: `remote::DrivenHere` 0): the game
  simulates the nearest `remote::NEAREST` (6) cars within `RANGE` (120 m) that show a
  name itself. `client::watch` asks for them (`ToServer::Watch`, at most twice a second,
  `MOST_WATCHED` 8 taken); the server (`send`) answers per watched car within
  `WHOLE_RANGE` (150 m) with `ToClient::Built` (its `CarSpec`, 9 kB, once and when it
  changes) and `ToClient::Whole` `WHOLE_RATE` (10) times a second: the car's snapshot
  (zlib-packed on the wire, ~1.16 kB: just a datagram, see the backlog) as of its
  `CarState`'s time, and the input it was last driven with (`Shadow::driven_with`).
  - Only cars with a `Tag` are sent whole (players' and AI drivers' with name tags on or
    in a round): a server without name tags sends none, so "Every car from the server
    alike" holds (traffic has no simulated car to send). Keep it that way.
  - The copy (`remote::Sim`, in `RemoteCar::sim`, not an entity with a `Car`): built
    with maps `workshop::at_hand` has, else asked of the server (`ask_maps`) and dead
    reckoned till they're cached; never baked here. A whole state is loaded unless the
    copy was within `AGREES` (3 cm, 0.2 m/s) of the car's state of that time and was
    loaded within `LOAD_EVERY` (0.5 s). It's driven with the input held (its presses
    count once, by the copy's own counters) to the time the
    car is drawn as of (`meet_time`), and each `CarState` nudges its place along the
    ground (`Sim::correct`; nudging its velocity too made it roll in a slalom).
  - It's a view only: `RemoteCar::body` (what our car runs into, `place_bodies`,
    `others_at`) stays dead reckoned, the copy runs into nothing. Drawn through `Drawn`
    as ever (`follow` with the copy's whole turning, then `Drawn::ride`: the wheels'
    travel and the tires' clearances move as the copy's and close on them where a load
    made them jump, seated like a dead-reckoned car), so switching between the two
    doesn't jump.
  - Falls back to dead reckoning per car: not watched, no name, no whole state within
    `MOST_AHEAD` (0.8 s), no maps yet, scripted (a rescue), the setting off.
  - Cost and worth (measured, see the reference): a step 51 µs on flat ground, ~165 µs
    on Gerach, 125–205 steps a second a car (the more the further from the server);
    alone the body is within 0.2–0.5° of the server's (dead reckoned 1–1.3° behind),
    100 ms each way no better than dead reckoning, its place a little worse where the
    driver changes what they do. Logged every 10 s (`remote::log`).
- **Shared traffic**: one traffic world on the server, spawned 260–550 m from the
  nearest player and out of everyone's view, removed past 700 m, density per area; sent
  like any car (see "Traffic" in `src/physics/CLAUDE.md`). **Interest management**: 128 m
  grid, ~600 m radius, rates falling with distance ~30/10/3 Hz (`RATES`). A player not
  heard from is frozen for others and dropped after 30 s.
- **Realms** (for the events, see "Events"): `traffic::Realm` on peers and traffic;
  sending, the map, the chat, traffic density and collisions are per realm.
- **Transport**: WebTransport (QUIC, one UDP port, default 4433) with a real
  certificate; `wtransport` for the server and the native game (tokio runtime
  "network", streams framed by u32 length, datagrams ≤ 1200 B), the browser's
  WebTransport on the web (`web.rs`, hand-made wasm-bindgen bindings). Datagrams for states, streams for the rest. The hello checks the protocol
  version and the map's fingerprint (see "The server's map").
  - Without a certificate the server makes a throwaway one and a native game can skip
    verification (`CAR_SIM_INSECURE=1`; browsers can't join). The server stats its
    certificate files every 60 s and reloads them (`Endpoint::reload_config`).
  - Closing waits up to 2 s for the send stream to be acknowledged (`FINISH_TIMEOUT`), so
    a refusal arrives.
  - "No answer" with the page loading over HTTPS: UDP dropped before the server.
- **Updates**: the server checks only `PROTOCOL` (and sends its map, see below). Bump
  `PROTOCOL` whenever a message's content changes. Anything that drives a car (physics,
  engine, tires, aids) needs client and server updated together; catalogue changes need
  only the server (it sends its catalogue); UI-only changes only the client. With
  `web.enable` the web build updates with the server (`nixos-rebuild` restarts it,
  dropping everyone). A browser left on an old page (an older `PROTOCOL`) is refused with
  "Press Ctrl+F5…" (the server words it; it knows a browser by the `Origin` header).
  `ToServer::Hello`'s layout must never change, or an old page's hello can't be read to
  be told that.
- **Encodings** (`net/wire.rs`): `fields!` (a struct's fields in order; a field `as` a
  wrapper of its own encoding, `: reader` a function reading it, `check |value|` on
  reading), `listed!` (by place in a list), `tagged!` (an enum: a tag byte, then the
  variant's fields). Hand-written only where the encoding is its own (`Whole`'s packing,
  clamps such as `EngineCharacter`, values built with the catalogue such as `CarBuild`).
  `net/wire_bytes.rs` holds every message's variants to the bytes recorded in
  `net/testdata/wire_bytes.txt`: a change needs a `PROTOCOL` bump and a re-record (the
  ignored `write_wire_bytes`, which refuses otherwise); samples made of the game's data
  (the catalogue, a factory car; recorded by hash past 2 kB) are re-recorded when that
  data changes. A new message or variant gets a sample there.
- **The server's map** (`map_file.rs`; user's decisions: the server sends its map, the
  native game starts on the built-in Gerach with no map choice, the web has no map built
  in): a hello on another map is answered with `ToClient::MapIs { fingerprint, size,
  piece }` (only by a server with `Server::with_map_file`; without, refused as "another
  map"), and the player waits, not counted present. The game (`fetch_map`, in
  `Connection::fetch`) looks for it (natively `Terrain::built_in`, then the cache),
  else asks `ToServer::MapPiece` by number, the next as soon as a piece comes (in
  `receive`), keeping `map_file::window` unanswered: enough to last the server at `RATE`
  over two of the game's longest recent frames plus a round trip, 4–16 (`WINDOW`,
  `MOST_WINDOW`), so a game at 2 frames a second still downloads at the server's rate
  (`a_map_downloads_at_the_servers_rate_at_a_few_frames_a_second`, 5 and 2 Hz). The
  server queues at most twice `MOST_WINDOW` a player (`Peer::map_asked`; more are
  dropped and the game would wait for good: keep the two in step) and `send_map` sends
  them, 256 KiB each (`PIECE`), at most `RATE` (4 MiB/s) all players together. Pieces
  must come in order and whole; the whole file's FNV hash (`terrain::fingerprint`) must
  be the fingerprint, else `DAMAGED` and nothing's cached. Natively a `map` thread checks, parses and builds
  the obstacles and `Network` (`load`, logs the times), then caches it (only a map that
  read); the web does it inline the frame after "Loading the map" shows. While
  fetching, the game says `Here` every second (the server drops a player silent for
  30 s, and reading a big map on a slow machine can take that long; the server's clock
  in tests runs a frame per update, so this hung a test under load). A map that can't be
  read ends the join with "The server's map couldn't be read: …" (`Status::Lost`) and a
  cached copy is deleted (`map_file::forget`). Then `switch` (exclusive, before there's a
  car): `Terrain`, `Network`, `Spawn::for_map`, `scenery::Reload`,
  `MapView::forget_map`, our car despawned (the server gives one), and the game says
  hello again on the new map (the password is kept in the `Connection` until welcomed).
  Anything new built once from `Terrain` on the client must be rebuilt in `switch`. The
  idle camera is keyed by the map's fingerprint. "Play alone" after a server on another map is
  the same path back (the local server sends `MapIs` for Gerach, found built in).
  - Caches (`MapSources`; tests put their own folder in): natively
    `~/.cache/car-sim/maps/<fingerprint>.terrain` (`map_file::cache`: written as `.part`,
    renamed; a file whose hash is wrong is deleted when read; touched when used; the
    `KEPT` (3) newest kept); on the web IndexedDB `car-sim-maps` (stores `maps`, `used`;
    `inline_js` in `map_file::web`, which `wasm-bindgen --target web` writes beside
    the page's script, in its snippets folder).
  - The web build starts on `Terrain::empty` (fingerprint 0, never a server's), so it
    always gets the map. `Terrain::parse` never panics, whatever the file (a server may
    send anything with a matching fingerprint; on the web a panic kills the page): the
    reader (`Bytes`) errs past the end, counts are checked against the bytes left, kinds
    and indices looked up, floats must be finite, points near the map, sizes within the
    `MOST_*` bounds (Gerach well inside). Anything new read from the file needs the same
    (fuzzed by `a_damaged_map_file_is_an_error`).
- **Nix**: packages `default`, `windows`, `server`, `web`; `nixosModules.server`
  (`nix/module.nix`, `services.car-sim`; system user `car-sim`, not `DynamicUser`: see
  the reference); details in the reference.
- **Server settings for gameplay** (user's decision): command-line options plus a NixOS
  option each.
  - Who's on the map (M): `--map-players self|near|all` (default near), `--map-near` (m,
    200); the server sends `ToClient::Map` once a second, the game keeps each for 3 s and
    carries it on (`Connection::on_map`); `online.rs` hands them to the map as
    `map::MapCars`.
  - **Map**: `--map FILE` (NixOS `map`), a baked map (default `Terrain::built_in`:
    Gerach), read in `Options::parse` and handed to `server_app` (which inserts it before
    `WorldPlugin`; `TerrainPlugin` then leaves it), its file to `Server::with_map_file`;
    events resolve and shops snap on it. Other maps (Dresden and others) live outside the
    repo (user's decision): tests stay on Gerach (`Terrain::baked`) or the flat test
    ground; the map-sending tests use `Terrain::tiny_file`.
  - **Spawn**: `--spawn "x z [heading]"` (default `Spawn::for_map`: `Spawn::DEFAULT` in
    Gerach, else the paved road nearest the map's centre), the server's alone (the game isn't
    told: its camera without a car looks down its own `Spawn::for_map`); players start
    on lane spots around it by player id (`online::join_spot`, the server's choice).
  - **Chat** (`--chat on|off`, default on): `chat.rs` shows the last 8 bottom left, T
    writes; "Not so fast" past 5 lines in 10 s.
  - **Name tags** (`--name-tags on|off`; no client toggle, user's decision):
    `name_tags.rs`, rasterised once with ab_glyph into a camera-facing quad, constant
    size, within 150 m; systems that move the camera after `Update` go before
    `name_tags::PlaceTags`.
  - **Ping**: QUIC round-trip time (`Link::rtt`), `ToClient::Pings` every 2 s.
  - **Telegram** (`--telegram-token-file`, `--telegram-chat-file`): see the reference.
- Timing logs: the server warns every 10 s when it didn't keep up; the game logs every
  10 s how far new states of near cars landed from their prediction (and from the copy
  of one driven on here), what driving cars on here cost, and how many of the server's
  states of our car it corrected or didn't compare.
- Checking a deployed server from outside: `join_a_real_server` (see the reference).
