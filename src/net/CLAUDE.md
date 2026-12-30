# Notes: Networking

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/net/`; keep it up to date.
Reference in `src/net/NOTES-reference.md`: the server's measured load and the tools that
measure it, the ignored tests and the real-server check, deployment (Nix packages, running
a server, Telegram); read it when changing what the server steps or when deploying.

## Server authority

User's decision: the server is in charge of every car's physics, Rocket League's way (not
sim racing's trust-the-client). Clients send only their inputs, numbered by simulation
step, and requests; the server simulates every car once and never rewinds. Each client
predicts its own car ahead and, when the server's state for a step disagrees, takes it and
drives its stored inputs since again (the physics snaps; the drawn car and the force
feedback smooth). Normal driving must never feel delayed; in collisions drift and snaps
are fine. Only our own car is predicted; other cars are dead reckoned (the one way:
simulating the nearest here was tried and removed, user's decision). Cosmetics (FFB,
sound, camera, smoke, lamps) stay local.

- **The same bits everywhere**: the physics gives the same bits natively and on the web,
  so the web's prediction agrees with the native server and replays only after a real
  difference (a collision, a late input). The standard library's sines, exponentials,
  powers and logarithms differ in the last bit between platforms (the C library natively,
  a musl port on the web), so all such maths outside drawing, sound, editing and input
  goes through `maths` (the `libm` crate), and glam's and bevy's own through bevy's
  `libm` feature. Glam is built with `scalar-math` (`Cargo.toml`): its SIMD types
  (`Quat`, `Vec3A`, `Mat4`) natively summed in SSE2's order, other bits than the web's
  plain floats. The guard: `clippy.toml` disallows the standard library's (`f32::sin`
  and the rest), allowed only on the cosmetic modules `lib.rs` marks. The proof:
  `sim::same_bits` drives the default car over Gerach and checks a hash of every step's
  saved state against one constant, natively and built for `wasm32-unknown-unknown` under
  node (`wasm-bindgen-test-runner`; `check.sh` runs the native one, `check.sh web` the other). A change to the physics that
  moves the hash updates the constant; one where the two platforms disagree is a bug.
- **libm patched** (`vendor/libm`, `[patch.crates-io]`; changes marked "car-sim's
  patch"): upstream uses the wasm instructions for `sqrtf`, `floorf` and the other exact
  ones only on nightly, so on the web every glam `length`, `normalize` and the rest was
  a soft square root (a sixth of a car step in the browser). The patch reaches them
  through std's methods on stable; exact, so the same bits (natively it was SSE2's
  already). On upgrading libm, take the new crate's source (the store's
  `cargo-src-libm-<version>` tarball) and apply it again, or drop it once upstream does
  this on stable. A change to it redoes every Nix package's dependency build.

Goal: the client knows nothing of cars but generic code (the server sends models,
parameters, purchases).

- **Inputs**: `car::DriverInput`, made by the game's filter (`input::filter`: keys are
  ramped there, not in the physics). `DriverInput::take` passes it through its encoding,
  so the game drives with exactly what the server gets. `Car::drive` applies it in
  `FixedUpdate` before `simulate`. `ToServer::Inputs` repeats recent steps, so a lost
  message loses nothing. A client's inputs aren't checked beyond what the encoding clamps.
- **Presses are counters, never plain flags** (rule): every `car::Button` travels as a
  counter in `DriverInput::presses` (`car::Counters`, never cleared), and the car keeps
  what it took up (`Controls::counted`, in the snapshot). So a step driven again (by the
  server when the offset moves back, by the game's `reconcile`) or an input that came late
  counts a press once.
  - A new button is a `Button` (and `BUTTONS`), not a bool. Held things are flags (the
    horn: `DriverInput::horn`, `Controls::horn`, heard by everyone from `Lamps::horn`).
  - Whatever makes inputs for a car of its own (AI drivers, the dragster, tests) starts
    from `DriverInput::for_car` and adds presses with `pressing`/`shifting`. To read a
    press before the car is driven (R), use `Car::pressed`.
  - A car put somewhere, rebuilt or swapped for a lent one must keep the counters
    (`Car::keep_settings`), or later presses look old and count for nothing.
  - Effects outside the car's state that follow a press are made only where a step is
    first driven: `ReverseRefused` by the game's `drive` system, not by `reconcile` or the
    remote copies. The server's per-step work (logs, drag clocks, contacts) runs once a
    tick, after that tick's steps of the car (one; `CATCH_UP` more while catching up), so
    it never runs twice for a step driven again.
- `snapshot.rs`: the `snapshot!` macro lists a struct's state fields in its own module.
  Every saved state must load (an infinite value needs an `unbounded` field);
  `snapshot::load` leaves the value as it was when it fails.
- **One timeline** (`shadow.rs`, whose constants carry the tuning): the server drives one
  step of every car per `shadow::Tick`, each exactly `sim::STEP`; a player's step
  `tick + offset` is driven at `tick`, the offset set so inputs come `MARGIN` steps early.
  A late input moves the offset at once; spare margin goes back slowly. A missing input
  is guessed (the one before; nobody at the wheel after `HOLD`). The game's `pace`
  stretches its fixed timestep a little on `ToClient::Pace`; a step still simulates
  `sim::STEP`. Rules (breaking one pulls the player's car back metres):
  - The server's time never drops steps: its `Time<Virtual>` makes up for stalls up to
    `MOST_BEHIND` (`server::intake` sets it; Bevy's default quarter second drops the
    rest, and the numbering falls behind the players' for good). Anything lost is warned
    about.
  - Inputs are read before the steps (`server::intake`, `PreUpdate`; the rest of what
    players send waits in `Peer::inbox` for `receive`), so the steps a stall makes up
    for are driven with the inputs that came meanwhile, not guessed.
  - The offset follows the way to the player, never the server: inputs read after a
    stall (`STALLED`) are only kept. How early they came counts against the step the
    server reaches that frame.
  - Steps the offset moves on past (spare margin) are driven, `CATCH_UP` more a tick,
    never skipped (`Shadow::step`): a skipped step leaves the car behind its numbering.
    Moved back (inputs late), a step is driven again and the player's car is corrected
    forward.
  - `a_server_that_stalled_catches_up_with_our_inputs` and
    `a_way_getting_quicker_moves_the_offset_without_pulling_our_car_back` hold these.
- **The server's car** (`Shadow`): built from the player's `CarSpec` (maps stock, from
  `BakedMaps`, or baked on a low-priority thread), it waits until inputs reach the step
  due and it has somewhere to go (`anchor`). `start` puts it there at rest and tells the
  player as a move. The game has no car until then: it sends inputs from the welcome on,
  and `take_your_car` builds the car in the server's first state of it
  (`Prediction::start`), never somewhere of its own choosing. `ToClient::Yours` comes
  every `YOURS_STEPS` and at once on a move; its `moved` counts the server's starts and
  moves, which the game takes up whatever it had.
  - **What a player's own car is** (saved, parked, traded in, worked on) is `Shadow::whole`,
    never `spec` with the driving car's condition: a change waiting for its maps
    (`Shadow::pending`) is the player's already, paid for and its parts moved, so `whole`
    has the car changed, with what the one driving has worn and burnt since on the parts it
    still has (`saved::wear_on`). It outlasts a lent car (`Own`). Another car taken over while the old
    one drives on (`set_another`) keeps its own condition. `net/tests/pending.rs` holds this.
- **Trial bakes** (`trials.rs`; the game never bakes): the dyno asks `ToServer::BakeFor`
  for the car's own engine set otherwise (cam timing, boost, a carburettor's knobs);
  anything else is refused with the reason (`ToClient::BakedFor`). Maps at hand answer at
  once; otherwise the player's one wish (`Peer::trial`, a newer replaces it) waits for a
  bake (below). A wish isn't dropped when the player leaves the dyno. The
  game keeps the answer in `Connection::baked_for` and caches it.
- **One queue for all bakes** (`bakes.rs`, user's decision: a limit for the whole server, one waiting a
  player, so many a day): the players' cars', their trials', the AI drivers'. Whoever wants maps keeps a
  `Ticket`; without one left the bake is dropped, a running one stopped. A player's day is counted by
  account (`Peer::counted`; a guest by the connection), and works past it are refused as they're asked
  for (`stash`), never a car already built. The player is told how many come before theirs. Maps go into
  `BakedMaps` for everyone, and with `--maps-dir` into files within a size limit, found again after a
  restart (`run-local.sh` and the Nix module give one).
- The game runs no server (in no build): `server`, `shadow`, `spots`, `stash`,
  `trading`, `trials`, `bakes`, `laying`, `logging`, `server_app`/`run_server`, `db` and the events' games
  are built only with the `server` feature, natively (and in tests): `cfg(any(test,
  server))` (see "Apps" in the root note).
- **Prediction** (`predict.rs`): `reconcile` (Update, after `receive`) takes up a
  differing state and drives the kept steps after it again, meeting the remote cars as of
  each step (`others_at`, `meet_again`), and in the wakes the server has for the step
  (`wakes_at`; see "Drafting").
  A move is taken up whatever step it's for and
  isn't a correction. No reconciling while `away` (a shop's scene) unless moved: there
  the game's car may differ from the server's on purpose (the dyno's rollers, a shop's
  preview), so all a server does to a car in a shop comes as a move. A corrected car
  glides to where it is (`car::Correction`), and the camera follows the drawn car. On a
  streamed map the car holds where the map round it isn't here (see "The fetcher"). What
  follows how a car moves rather than where it's drawn (tire smoke) reads
  `looks::Moving`, so a glide doesn't count as sliding.
  - **No catch-up spiral** (user's decision: caps, never a frame stalled): a frame runs
    at most `client::MOST_FRAME` of fixed steps (the time past it is dropped; our inputs
    come late, the server drives the steps again and corrects our car), and a
    correction drives at most `predict::MOST_REPLAYED` steps again (past it the server's
    state is taken as it is, the steps since forgotten; also for `Prediction::start` and
    driving on after holding). The replay's cap stays above what a slow way or a wifi
    stall needs (their docs say why): the frame's cap is what keeps a slow frame from
    making the next slower. `a_slow_frame_catches_up_a_tenth_of_a_second_and_the_server_corrects_our_car`,
    `a_correction_too_long_to_drive_again_is_taken_as_it_is`.
- **The server alone changes a car** outside the simulation; the game never moves its car
  itself, and a new way to change a car is a request the server checks. What it does
  (each in its topic's note):
  - starts it, engine running unless it can't (user's decision: `Shadow::start`, the
    condition applied first, then `Car::start_engine`, the one way the server starts a
    car), in neutral with the parking brake on: joining, a new car, out of the garage and
    out of any shop (see "Shops"), an event's round. One that can't run (dead,
    `Drivetrain::dead`; a dry tank, `Fuel::dry`) comes switched off. The rescue and quick
    travel leave the engine as it was. Don't change `Drivetrain::new` (it runs; tests and traffic count on it,
    user's decision).
  - moves it (`Shadow::put`: joining, a round's start and end; the engine stays as it
    was), holds it (`Car::hold`, in the snapshot, so the release is predicted exactly),
    rescues it and flies it to a travel point (see "Helicopters"; "Quick travel" in
    `src/travel/CLAUDE.md`), and puts one whose simulation blew up back on the nearest
    road (`Shadow::recover`; the game has no such guard, it takes the server's
    next state).
  - sets it down, rescued, at the **drive spot** (`Terrain::drive_spot_along`): the
    right-hand lane, some way along the road either way (`rescue::ALONG_ROAD`), so a car
    stuck on a road isn't put back into the trap. On a one-way road it faces the legal
    way: on the motorway's carriageways on the hard shoulder (`Layout::shoulder_place`),
    else in the through lane (`lanes::oneway_through`); `road_spawns` and
    `paved_road_near` face the legal way too.
  - switches the engine off in a shop's scene and starts it coming out
    (`Car::in_scene`, `Car::scene` in the snapshot so the game predicts it), fills it
    (`ToServer::Fill`, only while `Shadow::refuel`), runs it on a dyno (`ToServer::Dyno`,
    only while `Shadow::at_dyno`), retunes it from its laptop (`ToServer::LaptopTune`,
    `stash::laptop_tune`, `Shadow::retune`: no rebuild), sets its
    seat and mirrors (`ToServer::Adjust`, `stash::adjust`, `Shadow::adjust`: likewise), builds what shops did (see
    "Owning cars and parts"), lends and gives back cars (`Shadow::lend`, `give_back`).
  - keeps it in its realm's weather (`Shadow::climate`, set every step from the
    server's `Daytime` and `weather::Realms`): the car carries it in its state
    (`Car::climate`), so the game predicts the weather's effect to the bit and never
    looks the weather up for the physics itself (see "Weather in the physics" in
    `src/physics/CLAUDE.md`). Set afresh when a car starts, again only when it strays
    (into or out of a round with a weather of its own, its clock off), as a move
    (`Shadow::keep_weather`), so the prediction takes it up from that step and never
    corrects for it (`a_round_in_fixed_rain_on_a_dry_day`).
  - The lobby (`events::lobby::arrive`) doesn't take a server move as driving off.
  - A refusal comes with its reason; UIs show it through `Connection::refusal`.
- **Placement trust**: `Server::trust_placements` is the one switch (a field, never a
  global; read from `CAR_SIM_TRUST_PLACEMENTS` in `Server::new`, which
  `tools/dev/shot.sh` sets; the tests' server sets it) for `ToServer::Put` (a whole state
  put on the car), `ToServer::PutSpec` (the car built anew of any `CarSpec`,
  `stash::drive`) and buying a car away from a dealer (`stash::buy`). Screenshots and
  tests only (the tests never send `Put`); the game itself never sends `Put` or `PutSpec`.
- **Remote cars on our car's timeline**: our car runs ahead of the server's states, so
  remote cars are carried to the server's time of our step (`Connection::step_time`,
  `meet_time`), not to `now`. How far that is past what's heard (`Connection::lead`)
  follows the server's word at most `SLEW` faster or slower than real time, once a frame
  (`follow_timeline`, `slew_lead`; within `AHEAD`), and jumps only when `LEAD_SNAP` off
  (a hiccup of the network): the server moves our offset in steps and takes spare
  margin back over seconds, which drawn as told made the cars stand still and lurch.
  `place_bodies`, the replays (`others_at`) and `move_cars` all read it through
  `meet_time`. `traffic_drawn_after_a_hiccup` holds the link 0.6 s and 1.5 s and
  prints how the traffic is drawn after. Bodies are placed per step (`place_bodies`,
  before `push_off_remote_cars`). A push our car gives a remote car is a `Kick`, carried on
  until a state from then on comes.
- **Collisions** (`server::step_shadows`, after the cars' steps): players' cars push each
  other (same realm, neither a ghost, `Rounds::players_collide`) and push themselves off
  traffic and the trains (in every realm; see "Railway" in `src/rail/CLAUDE.md`); traffic reacts to the server's car (`Visitor`).
  A hard crash switches the engine off on both sides alike ("Collisions" in
  `src/physics/CLAUDE.md`). Contacts between players go to
  `server::Contacts` (the car hunt reads them). The game still pushes its car off remote
  cars, as its prediction.
- **Drafting** (see "Slipstream" in `src/sim/CLAUDE.md`) is worked out on both sides
  from data both have to the bit (`drafting.rs`), never sent as a factor (that would lag
  a round trip): a player's step `step` meets the wakes of the other cars' states the
  server sent that player `drafting::DELAY` steps before, carried on straight to the
  step. Each `ToClient::Cars` says which step of the player's it's as of
  (`Shadow::done`); the server keeps what it sent each player as the game reads it
  (`Peer::wakes`, `CarState::as_sent`, with the box of the looks sent), the game what
  came (`Connection::wakes`, with the box it was told); `step_shadows` and the game
  (`find_wakes`, `reconcile`'s replays) both ask `Wakes::at`. Whether a car leaves a
  wake is the server's word in its state (`CarState::wake`: not a ghost, driven, players'
  cars only where they collide); our own car meets none while a ghost or away, as on the
  server. Rules:
  - Never dead reckoning, the remote cars' clock or anything else only one side has in
    the wakes: any difference is a correction every state while a car is in range.
  - `DELAY` covers the way there and back, the inputs' margin and a frame (its doc); a
    state that comes later, or not at all (the last kept within `drafting::STALE`
    stands in), costs a correction when the server's word for that step comes.
  - AI drivers' cars (nobody predicts them) meet the other cars as the step starts.
  - `draft` in `net/tests/authority.rs` holds no correction behind or beside a car over
    a 100 ms way.
- **Ghosts** by the server's word (`server::haunt`, `Peer::ghost`): rescued, away,
  stopped on a shop's or event's marker until off it (normal world only), in a lobby; a
  ghost stays one while it overlaps a car. The game decides its own `Ghost` for its
  prediction (`client::haunt`, `WantsGhost`). **Every system writing `WantsGhost` is in
  `client::Wishing`** (the shops' `arrive` clears it, the lobby's may set it again):
  `haunt` runs after the set; read between them, the car flickered between a ghost and
  not, frame by frame as the threads went (`leaving_a_race_by_a_parking_lot_puts_the_car_back_on_it_and_it_settles`
  checks no system reads it unordered).
- **Watching another player** (`follow.rs` the server's side, `following.rs` and
  `src/watching.rs` the game's). User's decisions: only from the normal world, outside
  every round and lobby; any time, driving or not; players only; the watched player is
  told. The server holds the watcher's car (`Shadow::hold`: it brakes to a stop and
  parks; no ghost, R does nothing) and centres the watcher's interest, realm and map on
  the watched car; `follow::run` ends it (gone, carless, in a round) and says why. The
  game takes the car as the server's (`Taken::Held`, `car::Spectating`), not predicted.
  **Everything is shown late, never predicted** while following: `meet_time` is a time
  already heard of, placed between two states (`Following::delay`). Our gauges are
  hidden (user's decision).
- **`Peer::state`** is the server's own car, stamped on the server's clock: what events,
  traffic, the map and sending use. A player whose inputs stopped is driven as away.
- **Without a car**: a player whose `Shadow` has no spec (`Peer::carless`) has no car
  anywhere: nothing simulated, sent, mapped or collided, and their `Inputs`, `Fill`,
  `Put`, `PutSpec` are ignored. `Peer::home` is the garage park they're at; the game
  drops its car, sends `Here` and stays in that hall (see "Without a car" in Shops).
  `Stash::Drive` takes a car out at `home`'s spot; `Stash::FreeCar` gives the start car
  when there's none at all. Nothing takes a car away from a player on the road now; a
  feature that does must also clear `Peer::state`, `looks` and `told`.
- **AI drivers** (see "AI drivers" in `src/events/CLAUDE.md`): each is a `Peer` of its
  own (`Peer::bot`, `link::Nowhere`: never timed out, saved, told or counted as a
  player; listed to everyone, `list_bots`), its car a `Shadow::direct()` fed by
  `server::think` before `step_shadows`. A race with AI drivers has no traffic.
  `--ai-cars` caps those racing at once (`server::AI_CARS`). Racing lines are built when
  the events come on the map (`build_lines`), not at a race's start.
- **Drag races' clocks** (see "Drag races" in `src/events/CLAUDE.md`): `Peer::timed` is
  stepped in `step_shadows` right after the car's step, so the timing is the simulation
  steps', not the server's frames'.
- **ECU logs** (see "ECU logs"): the server records them from its own car
  (`logging::step`, after the car's step), never the game. Only a dyno run's log comes
  up from the game (`LogAsk::Upload`, checked on reading).
- **Load**: `server::Load` logs what the steps cost. Nothing scales badly yet, so there
  are no spatial cuts (the measurements and their tools are in the reference).
  - Nothing heavy on the server's thread per ask or per frame (the VPS has one vCPU; a
    long frame is a stall every player waits through): answers are prepared once
    (`models::packed`, `store::packed`), map lookups go through a grid
    (`fields::FenceGrid`), one-off heavy work goes to a thread of its own (baking,
    `pack_ahead`). No threads in the server's schedules.
  - A frame over `SLOW_FRAME` is warned about (`frame_ends`, at most every
    `SLOW_EVERY`), naming the parts of `Costs` that took the time: a new heavy job adds
    its time to `Costs` so the warning names it.

## Multiplayer

A multiplayer game, and the game only ever joins servers (user's decision: a pure client
in every build, the dev shell's too; no server, no map of its own). Native offers "Join
server" (a start menu); the web only asks for the name (and an account's password) and
joins the server its page came from. Joining streams the server's map (see "The
server's map").

- **Local play is a server on this machine** (user's decision; bundles shipping the
  server, a small web server and a launcher are in the backlog): see "Playing locally"
  in the root note's "Sandbox workflow". The net side of it: `tools/dev/local-server.sh`
  runs the server with `--map-url http://127.0.0.1:<port>/map` and `--alone` (one
  player, the SQLite file's default user); `CAR_SIM_JOIN=host:port` makes the game join
  at once (`online.rs`), the throwaway certificate needing `CAR_SIM_INSECURE=1`; the
  scripts stop both by PID, after letting the server save a player who just left.
- **Names**: every player's is checked (`accounts::clean_name`). With accounts one in use is
  refused; without, it's numbered (`told_apart`) and the player told so in the chat, so
  friends with the same name, or a game come back before its old link closed, just join.
- **Leaving** (user's decision: the central menu's Quit goes back to the start menu with
  the server selection, natively and on the web; natively the start menu's "Quit game"
  closes the game). Every way off a server is `client::leave`, which runs the
  `client::Leave` schedule at the start of the next frame (its sets, `Leaving`, are
  described in `client.rs`). **A plugin with state of a session adds its reset to
  `Leave`** (`client::reset::<T>`). Never despawn there what a system keeps the entity
  of (`events::objects`' `Shown` despawns its own). To see what a leave left behind:
  `shot`'s `LEAVE` and `CENSUS` (`client::census`).
- Players never simulate traffic (`traffic::TrafficPlugin` is the server's; players have
  `NetworkPlugin`: the road network and `FactoryLooks`).
- No hosting from the game: a dedicated server (`src/bin/server.rs`, headless, every
  schedule single-threaded) runs on the user's VPS. It links all of Bevy, so it needs the
  render and audio libraries at runtime.
- Tests in `net/tests/` (the harness in its `mod.rs`) step time by hand. Every test
  player is a full game whose car the server gives like any (none for the first frames:
  `car(app)` needs a few `run` first). A test places cars from the server's side, as the
  server moves them (user's decision): its `Placing` (where the car starts, and the
  changes `teleport` asks) is done on the server's car (`Shadow::put`,
  `Shadow::change`) by `run`, so the player's game has it only a frame or two later,
  taken up as a move. The tests' server holds clear weather (`Server::first_weather`;
  a test wanting other weather sets it), so nothing in them hangs on a random seed.
  `wire.rs` checks everything on reading (finite floats, catalogue
  indices, sane sizes).
- **What others see and hear** of a car: `Looks` (chassis, paint, wheels, ride height,
  body parts, a sound description), which the server works out from what the car is
  built of (`Looks::of`) and sends again when that changes; `Motion` (arms, steer, spin,
  engine, lamps) goes with each state. A vehicle that isn't a catalogue car (traffic's
  lorries and tractors) is sent a `looks::Rig` in `Looks`' place (`ToClient::Rig`: its body model,
  asked for as a chassis' is, paint, axles, sound, box); the game draws it
  (`visuals::add_rig_meshes`) and hears it. What our car runs into of a remote car is
  its `looks::Bulk` (box, mass, inertia), put on with its `Looks` or `Rig`: code about
  colliding with remote cars reads that, never `Looks`.
- Our car is spawned with its `Visibility` (`client::take_your_car`): its cockpit and
  lights are its children from the same frame, and bevy warns (B0004) for a child of a
  parent without it. Any entity given mesh children is spawned visible likewise.
- **Every car from the server alike** (user's decision, so players can hide in traffic):
  one counter (`traffic::CarNumbers`, `CarId`) for traffic and players' cars, never tied
  to a `PlayerId` on the wire. `ToClient::Cars` is unreliable; `Looks`, `Tag` (the name a
  car shows, if any, and its colour: white unless a round says otherwise,
  `Rounds::tag_color`), `Tint` (a colour a round mixes into a car's paint,
  `Rounds::tint`: told for every car near, and for our own car wherever it is, so a
  `Gone` doesn't drop ours; `Connection::tints`, shown by `client::tint_cars`) and
  `Gone` are reliable. What a player was told of a car
  (`server::Told`) is forgotten when it leaves range.
  - Clock: every state is stamped on the server's clock, and the game has one clock
    offset (`Connection::clock`, `ClockOffset`). Anything that feeds a clock offset times
    arrivals with `net::Arrival`, never `Time<Real>` (its doc says why). The offset is
    known only from the first `Cars` on, so `Connection::server_time` is none for a
    player who saw no other car (alone without traffic); an event view's times then
    count on our car's timeline (`events::objects::clock_now`).
  - Remote cars are dead reckoned (`predict`, `Drawn` closing on it) to the last
    simulation step's end (`net::stamp`, `meet_time`), then drawn carried on from there
    to the frame's time at the velocity and turn they're carried on with
    (`car::carried_on`, `car::Ahead`), as our car is: one carried on and not the other,
    a car keeping pace with ours shakes by its speed times the overstep
    (`a_car_alongside_is_drawn_beside_ours_at_every_frames_time`). Only the drawing
    (`Transform`, the wheels' spin, `RemoteCar::shown_at` for its helicopter and rocket):
    `RemoteCar::body` and the time it's met at stay the step's. A car is carried on turning about its
    upright axis, moving sideways and speeding up as it did over its last few states
    (`yaw_between`, `sideways_between`, `TURN_SPAN`), not at its latest's sent rates:
    traffic sends one step's turn, a pulse at each corner of its lane's line (its centre
    swinging sideways with it), which carried on swung it from side to side, the more the
    further it's carried on. The price: a car steered sharply is carried on a little late
    (`traffic_is_dead_reckoned_along_its_bend` prints both). Only the way a car goes is carried on,
    never how its body moves on its springs (`client::turning`), or a squat or dive would
    go on through the road. What's drawn stands on the ground as the latest state did
    (`Drawn::stand`, `seat`), near our car, while the car is on its wheels and where a
    view saw it last frame (`visuals::Sighted`; a car coming into view is seated from its
    second frame): the body leans late, the tires stay on the road. `RemoteCar::body`
    (what our car runs into) isn't seated.
  - `ClientPlugin`'s `Update` chain is in `car::Placed`: anything in `Update` that
    follows a car's `Transform` (the camera) goes after that set, not just after
    `sync_transforms`.
  - Looks and tags that come before a car's first state wait in `Connection::known`.
  - Despawns (the root note's rule on ordering applies): inserts on cars run after the
    systems that despawn them (`haunt` after `take_your_car`, `move_cars` before
    `remove_cars`, the visuals after `car::Placed`). Within one `receive`, a car
    despawned by `Gone` is still found by the query: `receive` skips those entities, and
    a state after makes the car anew. The server's `send` takes every car where it is
    now (`state_of`), not `Peer::state` from `run_shadows`: a round's end moves cars in
    between.
- **Shared traffic**: one traffic world on the server, spawned out of everyone's view,
  sent like any car (see "Traffic" in `src/traffic/CLAUDE.md`). **Interest management**:
  a grid, with rates falling by distance (`RATES`). A player not heard from is frozen for
  the others (`FROZEN`). They're dropped when their link closes (the game gone, or the
  network: QUIC's idle timeout), but kept while it's open, up to `TIMEOUT` (user's
  decision): a hidden window, a background tab or a locked screen stops the game's frames
  (and its `Here`), not the connection's keep-alives; coming back it drives on
  (`a_game_that_stopped_for_minutes_is_still_there_when_it_comes_back`).
- **Realms** (for the events, see "Events"): `traffic::Realm` on peers and traffic;
  sending, the map, the chat, traffic density and collisions are per realm.
- **Transport**: WebTransport (QUIC, one UDP port) with a real certificate: `wtransport`
  for the server and the native game, the browser's own on the web (`web.rs`, hand-made
  wasm-bindgen bindings). Datagrams carry states, streams the rest. The hello checks the
  protocol version and the map's fingerprint (see "The server's map").
  - Without a certificate the server makes a throwaway one, which only a native game
    with `CAR_SIM_INSECURE=1` joins. The server reloads changed certificate files
    without dropping anyone.
  - Closing waits for the send stream to be acknowledged (`FINISH_TIMEOUT`), so a
    refusal arrives.
  - Web code (here and anywhere): a wasm-bindgen `Closure` handed to JavaScript per call
    (per message, per write) is made once and kept (a `thread_local`, as `web.rs`'s
    `IGNORE`), never made and `forget()`-ed or `once_into_js`-ed each time: those are
    never freed (a `once_into_js` one only if called).
- **Updates**: the server checks only `PROTOCOL` (bump it as the root note says) and
  says where its map is. What drives a car (physics, engine, tires, aids) needs client and server
  updated together; catalogue changes only the server (it sends its catalogue); UI-only
  changes only the client. A browser left on an old page is refused with "Press
  Ctrl+F5…" (the server knows a browser by the `Origin` header). **`ToServer::Hello`'s
  layout must never change**, or an old page's hello can't be read to be told that.
- **Encodings** (`net/wire.rs`): `fields!`, `listed!` and `tagged!`; hand-written only
  where the encoding is its own. `net/wire_bytes.rs` holds every message's variants to
  the bytes recorded in `net/testdata/wire_bytes.txt`: a change needs a `PROTOCOL` bump
  and a re-record (the ignored `write_wire_bytes`, which refuses without the bump).
  Samples made of the game's data (the catalogue, a factory car) are re-recorded when
  that data changes. A new message or variant gets a sample there.
  - **Other cars' states are packed** (`CarState`'s encoding in `protocol.rs`, the
    resolution of each field at its `*_STEP` constant, the rotation's at
    `wire::put_rotation`): only the wire copy; the server's own states (`Peer::state`,
    events, traffic) stay exact. Positions stay `f32`. A `Cars` message carries one time
    for all its states (their helicopters' too) and is made by `ToClient::cars` (split
    by time and to `CARS_BYTES`, so it stays a datagram). A remote wheel's `spin` comes
    modulo `looks::SPIN_PERIOD`: how far it turned between two states or frames is
    `WheelMotion::turned`, never a plain difference. A new field picks a resolution well
    below what's seen or heard and, if our prediction meets it, keeps the corrections
    the tests print (the reference's "Tests") as they were.
- **The server's map** (`map_file.rs`, `map_stream.rs`). User's decisions: the server
  keeps the whole map (read into its groups, all here: see "Streaming the map") and stays
  authoritative; the game streams it over HTTP in every
  build (see "Streaming the map" in `src/editor/CLAUDE.md`) and starts on
  `Terrain::empty` (`TerrainPlugin`; the server and the editors put theirs in first). The
  server never serves files itself (a web server does: nginx deployed, python's locally).
  A hello on another map is answered with `ToClient::MapIs` (its fingerprint and the URL
  of its split files, `with_map_url`); a server without a URL refuses it
  (`server::NO_MAP_URL`). The game always says hello on no map (0: `Connection::join`,
  for "Join server", the web's "Join", `CAR_SIM_JOIN` and the shots), so the server says
  which; only the tests' players say the whole map they're on (`Connection::new`,
  `login`, test-only; a streamed one never counts).
  - The game fetches the layer (`URL/<fingerprint>-<version>/layer.bin`), switches to it
    (`map_file::switch`, no road network), says hello again, then streams the groups (see
    "The fetcher" below). A path (`/map`) is on the joined server's host over HTTPS
    natively, the page's origin on the web (`map_stream::origin`, `resolve`); the local
    servers give an absolute `http://` URL.
  - Anything new built once from `Terrain` on the client must be rebuilt in `switch`;
    what's made of the chunks here follows `Terrain::revision` (see "Streaming the map").
    Off the server the map stays as it was until the next join switches.
  - `Terrain::parse` never panics, whatever the file (a damaged map, or one that can't be
    put into groups, must be an error):
    counts are checked against the bytes left, kinds and indices looked up, floats
    finite, sizes within the `MOST_*` bounds. Anything new read from the file needs the
    same checks (fuzzed by `a_damaged_map_file_is_an_error`); the layer and groups the
    same (their reading's header in `terrain/stream/read.rs`).
  - Other maps live outside the repo (user's decision): tests stay on Gerach
    (`Terrain::baked`, built into the tests only) or the flat test ground and tiny maps
    (`Terrain::tiny_file`).
- **The fetcher** (`map_stream.rs`, one module for the web and native; its header has
  the rules): a `Source` gets a file under the map's URL (natively `ureq` on a thread per
  file, on the web the browser's `fetch`, in tests a closure put in as `MapFiles`; the
  rest is the same everywhere, so the native tests cover the web's logic). Groups within
  `Rings::load` of the focus (the watched car, else ours, else where the server's latest
  state has ours: `Prediction::told_at`) are asked for nearest first, then those round
  the `Lookouts` (the shots' places and cameras, and a quick travel's point,
  `Connection::trip`; kept from eviction too), `IN_FLIGHT` at a
  time; those beyond `Rings::evict` go. What came goes into a clone of the map a few of
  `stream::Changing`'s steps a frame, on the main thread on every platform (user's
  decision: one path, so every native run and test takes the web's; no thread):
  `STEP_BUDGET` a frame, an all-at-once step after the first only if the longest of its
  kind so far ends within `MOST_STEPPED` (natively;
  `a_streamed_player_drives_across_groups_as_one_on_the_whole_map` prints the longest
  frame's, `Stats::stepped`, `Stats::over`). While our car waits for the map (held, or
  not placed yet) the budget grows each frame up to `BEHIND_BUDGET` (`GROWS`;
  `Stats::behind`), so streaming that fell behind catches up while the car stands. One
  batch at a time, then put in place
  the frame after (`stream::put_changed`, which puts the parked cars back): at once
  while our car waits for it, else at most every `BATCH_EVERY`. The builder of the chunk
  meshes (`scenery::worker::Builders`: natively a thread, on the web the Worker) gets the
  layer as soon as it comes (so both read it at the same time: the join waits for both)
  and each batch put in place, the batch with the map's revision it made
  (`ToWorker::Layer`, `ToWorker::Groups`): the fetching stays here, as where the map is wanted is the main
  thread's to know. A file that doesn't come
  or read is logged and asked for again after a growing wait (`backoff`); a damaged group
  in a batch is found by handing the batch's groups over one by one; the layer is given
  up after `LAYER_TRIES` (the join ends saying so). Nothing panics.
  - **The car waits for the map**: `take_your_car` places it only where the map within
    `Rings::hold` of the server's state is `settled`, and `predict::reconcile` holds it
    (`Prediction::holding`: `ServerDriven` by `spectate`, so not driven, simulated or kept
    as history; the server's states loaded as they come, our inputs still sent) while the
    map round it or round the server's latest state isn't. Once it is, the server's
    latest state is driven on with our inputs since (as `Prediction::start`). The joining
    panel says "Loading the map around you" meanwhile (`Progress::Ground`).
  - **Collision boxes only near our car** (user's decision): the map's obstacles on the
    client are for our car's prediction alone (other cars and traffic are dead
    reckoned; the rescue, AI drivers, traffic's wrecks and the parked cars' spots are
    the server's or the layer's), so the fetcher's groups go into the map without them
    (`stream::Changing::elsewhere`) and `keep_boxes` asks the chunks' builder for the
    groups' within `BOXES_ROUND` of the focus, those `settled` will want along our
    car's velocity for `BOXES_AHEAD`, and those it wants round the server's state and
    the lookouts (`ToWorker::Boxes`, taken before chunk builds, the builder's parts made
    again only before its next build; the replies sorted apart, `Builders::reply`); it
    puts what comes in (`put_boxes`, not seen as a change of `Terrain`) and drops a
    group's beyond `BOXES_KEEP` (the constants' docs say why). `Terrain::settled` asks
    for the boxes, so the car is placed and driven only where they're here (a join
    waits for the builder to have read the layer too). Without a builder
    (the web without a Worker) they're made in the frame. The gizmos (1) show only
    those here. The server keeps every group's. Tests that stream the map give the
    player a builder (`Builders::on_thread`).
  - What follows the groups every frame (`Stream::groups`, `keep_boxes`) fills lists kept
    in the `Stream` (its `Scratch`, the lookups of `Terrain` that fill a list, such as
    `groups_near_into`) and a kept query for our car: a frame allocates none of them.
    A batch's message to the builder is written straight from the files
    (`ToWorker::write_groups`), none copied first.
  - The server warns of no far move (a round's start, the end of a rescue, watching
    another player): the car holds there until its groups come (a rescue's flight is
    followed: our car's body follows the server's copy). Telling the place first would
    let the game prefetch (the backlog); a quick travel's point the game knows itself.
  - Tests: `a_streamed_player_drives_across_groups_as_one_on_the_whole_map`,
    `the_car_holds_where_the_map_isnt_here_and_drives_on_once_it_is`,
    `files_that_dont_come_or_read_are_fetched_again`, `a_player_fetches_the_map_over_http`
    (a little HTTP server in the test).
- **Web storage** (`storage.rs`): the settings (`Folder` without `cache`, the wheel's
  too) in the browser's local storage, which holds only about 5 MB an origin; the cache
  (models, engine maps: what the server sent, `cache`) in IndexedDB (`storage/web.rs`),
  packed, under a fixed size with the least recently used dropped (`storage/kept.rs`),
  read whole into memory at the start (`storage::open_cache`, from `main`). Never put
  the cache back in local storage: the models alone half fill it and the settings stop
  saving. A cache file asked for before that read is done is missing and asked of the
  server again. Failed cache writes are logged once. The bookkeeping is tested natively;
  the IndexedDB part by `files_kept_across_starts_beside_the_settings` in headless
  Chromium, by hand (under node it passes at once): `WASM_BINDGEN_USE_BROWSER=1`,
  `CHROMEDRIVER` (nixpkgs' `chromedriver`) and `WASM_BINDGEN_TEST_WEBDRIVER_JSON` (a file
  giving chromium's `binary` and the args `--no-sandbox --headless=new`) with the runner
  as for `sim::same_bits` and the test's name.
- **Server settings for gameplay** (user's decision): a command-line option plus a NixOS
  option each. The options are in `src/bin/server.rs` (its header and `USAGE`) and
  `nix/module.nix`; running and deploying a server is in the reference.
  - Who's on the map (`--map-players`): the server sends `ToClient::Map`, the game
    carries each car on (`Connection::on_map`), and `online.rs` hands them to the map as
    `map::MapCars`.
  - The spawn (`--spawn`, default `Spawn::for_map`) is the server's alone; the game
    isn't told. Players start on spots around it by player id (`net::spots::join_spot`):
    in the lanes or on a parking lot, whichever are nearest it (`car_spots`), clear of
    every shop's and event's marker (`MARKER_CLEAR`, `Server::marker_points`). An event
    puts its players back by its marker the same way (`events::marker_spot`). R stays
    road-only (see "Beginner help" in the root note).
  - The shops' and events' lists (`--shops`, `--events`) give each marker's point and
    heading exactly (user's decision: nothing snaps them to a road, on either side); the
    server reads them at startup and refuses a malformed line, a missing heading
    included, naming its line. `ToClient::Shops` and `ToClient::Events` carry both. The
    travel points' list (`--travel`, `ToClient::Travel`) likewise (see "Quick travel" in
    `src/travel/CLAUDE.md`).
  - Name tags (`--name-tags`; no client toggle, user's decision): `name_tags.rs`.
    Systems that move the camera after `Update` go before `name_tags::PlaceTags`.
  - Chat (`--chat`) is `chat.rs`; ping is QUIC's round-trip time (`Link::rtt`,
    `ToClient::Pings`).
  - **The game clock** (`--day-minutes`, `--day-start`; `daytime.rs`; user's decision:
    one time of day per server, faster than real time): `GameClock` is the start and the
    server's elapsed time alone, so nothing of it is stepped or saved (a restart starts
    the day again). The server keeps it as the resource `daytime::Daytime` (read it, as
    of the frame's start, for anything that goes by the time of day: traffic, a
    timetable) and tells each player its `Reading` (`ToClient::Clock`) once let in and
    every `TELL_EVERY` after (`Peer::clock_told`); the game keeps it on its own
    `Time<Real>` (`Connection::daytime`, none before it's told) and runs it on itself. The
    sky and the sun always follow it ("Server time" and "The sun and the moon" in the `visuals` skill); the church bells don't (the
    wall clock's, see "Ambience"). A `Reading` carries the server's time it was read at, so the game
    also has the clock on the server's timeline (`Connection::server_clock`), for the
    trains (see "Railway" in `src/rail/CLAUDE.md`). The weather is told with it (see
    "Weather" in `src/weather/CLAUDE.md`). A local server runs the defaults
    unless given `--day-start` (`run-local.sh` passes its options on).
- Timing logs: the server warns when it didn't keep up (a slow frame, steps lost); the game logs how far new
  states of near cars landed from their prediction and how many of the server's states
  of our car it corrected.
