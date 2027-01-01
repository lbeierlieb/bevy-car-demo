# Notes: Traffic

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/traffic/`; keep it up to date.
How each part works is in the files' headers (`mod.rs`, `network.rs`, `junctions.rs`, `lights.rs`, `overtaking.rs`, `motorway.rs`, `horns.rs`; the lane layout's in `src/lanes.rs`), and the tuned numbers are named constants there.
Reference in `src/traffic/NOTES-reference.md`: the reasons behind rules the headers don't give (giving way, lights, waiting lines at narrow parts, overtaking, slip lanes, indicators, MOBIL, engines and gears) and the tests that print measurements. Read the part you're about to change.

## Traffic

User's decisions: no real physics needed; following the roads matters; crashes at
junctions are fine (a few); the most cars around a player 0 to `MOST_CARS`,
`DEFAULT_CARS` by default (the server's `--traffic`; fewer where the roads want fewer,
see "How busy the roads are"); gridlock, or anyone waiting for good, is not fine.

### What's in which file

`temperament.rs` to `spawn.rs` start with `use super::*;` and `mod.rs` glob-imports
them, so their items are used as `mod.rs`' own (e.g. `super::turn_side`); what another
file needs of them is `pub(super)`.

- `mod.rs`: the tuned constants, the plugins and resources (`Traffic`, `Realm`,
  `CarNumbers`, `FactoryLooks`), the state every file works on (`TrafficCar`, `Driver`,
  `Yielding`, `Approach`, `Vehicle`, `Rng`), making and placing a car and its `Motion`,
  `step` (the system: `admit`, `give_way`, each driver, crashes), `tumble`.
- `temperament.rs`: `Temperament`. `path.rs`: `Path`, `signal`, `turn_side`, `choices`,
  `corner`. `driver.rs`: `Driver::plan`, `ahead`, `drive`. `yielding.rs`:
  `crossings_ahead`, `yielding`, `give_way`, `may_go`. `narrows.rs`: `approaching`,
  `admit`. `spawn.rs`: `Spawner`, `populate`. `density.rs`: `Busy`, `level`.
  `lorry.rs`: `TrafficCar::lorry`, `Temperament::lorry`, the lorry's figures and `Rig`.
  `tractor.rs`: the same for tractors, `may_drive`, `among_fields`. `railway.rs`:
  waiting at level crossings (`Driver::held_by_train`). `fields.rs`: field
  tractors (`Plot`, `plot`, `Work`, `work`, `due`). `breakdown.rs` (no glob): cars broken
  down on the motorway's shoulder (`due`, `may`, `place`, `ahead`). `parked.rs` (a `pub mod`, no glob):
  parked cars (`spots`, `cars`, `ParkedPlugin`, `ShowParkedPlugin`).
- `network.rs`, `junctions.rs`, `lights.rs`: the map's side, pure functions of it.
  `overtaking.rs`, `backing.rs` (out of a pass gone wrong), `motorway.rs`, `powertrain.rs`, `horns.rs`, `hazards.rs` (a driver's
  hazard lights).
- `tests/`: the drivers' tests by topic (`drivers.rs`, `lanes.rs`, `bridge.rs` the
  narrow part, `giving_way.rs` junctions, roundabouts and lights, `passing.rs`, `standoff.rs` backing
  out of a pass,
  `carriageways.rs` the motorway, `levels.rs` bridges over roads, `breakdowns.rs`, `lorries.rs`, `tractors.rs`,
  `density.rs` how busy the roads are, `rig_sound.rs` the rigs' diesel sound); helpers more than one of them uses
  are in `tests/mod.rs`. The files aren't named after the modules they test: a
  `tests::junctions` would hide `traffic::junctions` from the tests' `use super::*`.

### Rules for all of it

- **The network is a pure function of the map** (`Network`, with its junctions and
  lights): a game on a whole map builds the same one to draw the traffic lights, and
  nothing about it is sent. A streamed map (the client's, see "Streaming the map" in
  `src/editor/CLAUDE.md`) has no network: its layer carries the lights to draw
  (`lights::Signalling`, worked out by `Terrain::split`).
- A driver's random rolls that aren't its way through the map (`blind`, honking) are
  **hashes, never numbers taken from its `Rng`**: the `Rng` picks its ways, and tests
  rely on the ways seeded drivers take.
- Each driver keeps its path, rebuilt only when the route changes (rebuilding it every step
  costs several times the step: a small server can't keep up). Offsets (passing, the motorway's lanes)
  go on top of the path (`Driver::front`); the path isn't rebuilt for them.
- Any box contact with another car crashes a traffic car (a loose `RigidBody` from then
  on).
- Traffic gives way to players' cars whatever the rules and never counts on a player
  giving way or braking.
- **Who's on another level (on a bridge over the road, or under one) doesn't count**:
  every look at others along a road asks `Vehicle::on` with the height *that road* has
  where the other one is (`Path::height`, `Network::height`: the centreline's, kept by the
  network, no terrain lookup), never the looker's own height: on a hill the car ahead is
  metres higher. Where no road leads to the other one (a player's car heading for a
  junction, a field tractor's way), `Vehicle::may_reach`: not from another level near
  there. A new neighbour lookup does the same. Tests: `tests/levels.rs`.
- Following needs no lane ids: only what reaches into the driver's own path counts.
- No lane changes but into a turn lane, passing and on the motorway.
- German rules throughout are an assumption, not the user's; so are the numbers.

### How busy the roads are

`density.rs`, `spawn.rs`. User's decisions: the bigger the road the busier, the
motorway the most, village streets far less, so a lone country road has its own share
and not everyone's; rush hours in the morning and evening, the night quiet, by the
server's clock (`net::daytime::Daytime`). The numbers and the curve's shape are guesses.

- Each road wants cars per km and lane its way by its kind (`Busy::of`: the class, a
  carriageway apart from its ramps; `DENSITY`), times the day's `level` (`DAY_LEVELS`
  plus `RUSH` by the kind's `RUSH_SHARE`: the main roads' rush the most). Living
  streets, service roads and tracks want none: no car appears there (car parks among
  them), though drivers may still turn in.
- Round each player the cars wanted are those of the spots within `DESPAWN`
  (`wanted_around`), at most the realm's number (`Traffic::cars_in`; scaled down
  together). A new car appears on the kind of road lacking the most round the player
  lacking the most (drivers wander from main roads into streets; picking by kind keeps
  each kind near its share), at a spot picked by what it wants. Too many (past `SLACK`)
  and the farthest car goes, as at night.
- Without `Daytime` (tests without a server) the level is 1, the day's. Tests wanting a
  time insert a `Daytime`.

### Lorries

`lorry.rs` (its header). User's decisions: lorries spawn only on the motorway's
carriageways and never leave them (no exit; they go where the carriageways end, as any
route that ends: `Driver::ends_after`), slower than cars, keeping right; a model of their
own, made up, no brand (`tools/models/lorry.py`). The numbers are guesses (the backlog).

- A lorry is a `TrafficCar` with a `Rig` (no catalogue chassis): one rigid box the real
  size (16.5 m), so crashes and the drafting wake take it whole. Its reference point is
  the box's middle, with the front axle the steered one and the rear one as far behind
  (`place` puts the body midway between the axles, and following gaps take the box as
  centred there).
- Its route keeps to carriageways (`Driver::ways` by its `Kind`); it never turns back.
- `Temperament::lorry`: `LORRY_SPEED` at most (`Temperament::top`, also how fast it
  appears), gentle (`LORRY_ACCELERATION`, `LORRY_BRAKING`, `LORRY_GAP`), never moving
  left on the motorway (`Temperament::stays_right`), so it never passes. It honks and
  answers honks as traffic does, by its temperament (the calmest's chance), heard as a
  lorry's air horn. Cars pass it by MOBIL as any slower car.
- It appears on a carriageway spot (`Busy::Motorway`) while the lorries round the player
  are fewer than `LORRY_SHARE` of the motorway's cars wanted there.
- Its sound and gears: `Powertrain::lorry` (a made-up big diesel six) and
  `lorry::ENGINE` (a diesel: it clatters, see "Engine pulses" in `src/audio/CLAUDE.md`;
  the tractor's too).
- What others see: the server sends `ToClient::Rig` in `Looks`' place; see "What others
  see and hear" in `src/net/CLAUDE.md`.

### Tractors

`tractor.rs`, `fields.rs` (their headers). User's decisions: rare; slow on the roads,
other traffic overtaking them; now and then one works a field, slowly up and down in
strips, driving through the crops (fields and crops stay as they are), then leaves onto
the road; server-driven and solid as any traffic; a model of their own, made up, no
brand (`tools/models/tractor.py`). The numbers, shares and times are guesses (the
backlog).

- A tractor is a `TrafficCar` with a `Rig` and `Kind::Tractor`, as a lorry. Its route
  never goes onto the motorway or its ramps (`tractor::may_drive`); it turns back at a
  dead end. `Temperament::tractor`: `TRACTOR_SPEED` at most, gentle; it never honks nor
  answers (`Kind::honks`). Cars pass it as any slow driver (`overtaking.rs`).
- On the roads it appears instead of a car on a secondary, tertiary or unclassified
  road with fields or meadows beside it (`among_fields`), by `Spawner::tractor_share`
  (a hash, never the spawner's `Rng` numbers), while fewer than `ROAD_TRACTORS` are
  round the player.
- A field tractor (`TrafficCar::work`, no driver while it works) carries a cultivator
  (another model) and keeps it. It isn't counted in the roads' density. `populate` tries
  for one round a player every few seconds (`work_fields`) when `fields::due` (or
  `Spawner::fields_always`: tests, the screenshots' `TRACTORS`) and none works round
  them; plots are found once per spot (`Spawner::plots`), at most a few dozen a try, on
  the server's thread: what a plot checks must stay cheap (fences through
  `fields::FenceGrid`, never a scan of `terrain.fences`: tens of thousands, the gardens'
  among them; `finding_plots_costs`, ignored, measures it). Its plot, strips, turns and
  way out: `fields.rs`' header. Once on the lane it gets a driver (`drive_off`) and is
  a road tractor.
- Anything that checks whether a traffic car is driven looks at `work` too (`step`,
  `crash`, `populate`'s reach, the tests' `step_all`).

### Weather

`temperament.rs` (`Road`, `Temperament::within`). User's wish: traffic drives for the
conditions; how much is a guess (`WET_SLOWER`, `SIGHT_BRAKING`).

- Each step every driver drives for its realm's weather (`step`, `road_in`: the realm's
  timeline from `weather::Realms`, worked out once a step per realm; dry without the
  server's `Daytime`): its temperament as rolled (`Driver::rolled`) made into the one
  it drives with (`Driver::temper`, `TrafficCar::meet`). Anything about a driver reads
  `temper`; only `meet` writes it from `rolled`.
- The grip is the physics' own (`Surface::grip_in` on asphalt for a street tire at the
  roads' wetness, `Timeline::wetness`), never a second model: in the wet the bends'
  sideways grip and the comfortable braking take that share (slower bends, braking
  earlier), the time gap grows by it, the liked speed drops a little; in fog no faster
  than a driver stops within the visibility. `HARDEST_BRAKING` stays: traffic isn't the
  physics, and its anticipation is what keeps it from crashing.
- Lamps in rain and fog are the drawing's (see "Lamps and night lights" in the
  `visuals` skill).
- Tests: `a_busy_motorway_in_heavy_rain` (as healthy as the dry runs, slower),
  `traffic_in_the_rain_drives_slower_and_crashes_no_more` (the town's forty drivers).

### Parked cars

`parked.rs` (its header). User's decisions: on houses' drives (`Terrain::drives`, see
"Plots" in `src/editor/CLAUDE.md`) and in farm yards, off the road, solid (the server
knows them); never on parking lots (they stay empty for drifting and meeting), streets
or sidewalks. A plot without a car still has its drive. The shares, the static choice
and the looks are to confirm (the backlog).

- **Nothing is sent**: the spots are a pure function of the map (`spots`, against the
  map's obstacles), the cars of the spots and the catalogue (`cars`: chassis by
  `Chassis::traffic` among those fitting `SLOT_LENGTH` by `SLOT_WIDTH`, a factory paint,
  both by the spot's hash). The server and every game (`ParkedPlugin` in `WorldPlugin`)
  work them out alike; keep the decisions to `+ - * /`, square roots and comparisons
  (a native server and a web game must agree on every spot).
- They are static boxes in `Terrain::obstacles`, in a small grid of their own
  (`Obstacles::with_parked` makes only that, `Obstacles::parked`; `near` gives the map's
  boxes, then theirs, so contacts come in one order): everything that meets the map's
  obstacles meets them (players' cars on the server and in prediction, wrecks, AI racing
  lines, the rescue). `park` puts them back whenever the obstacles are built anew (a map
  switch, a test's `obstacles::build`) and changes them with the catalogue (none without
  one, e.g. after leaving).
- A spot is at a drive's end (before the garage, beside or in front of the house) or a
  little nearer the road; it keeps `ROAD_GAP` off every road, path, sidewalk and
  waterway (as the gardens' fences, for the AI drivers' lines), `LOT_GAP` off lots,
  clear of houses, fences, trunks and bushes, nearly level, well inside the barricades:
  drives too short, too steep or by a road have no car. Events' places, shops' markers, spawns and the rescue are all on roads, so
  they keep clear too.
- On a streamed map the spots are its layer's (`Overview::spots`, the whole map's) and
  the cars stand only where all their ground is here (each placement watched,
  `terrain::watch_missing`); only the spots a group came or went near are set down again
  (`terrain::stream::to_redo`), and the list and grid change only when a car did, in
  the spots' order whatever came when
  (`parked_cars_follow_the_groups_as_parked_all_at_once`); groups coming and going keep
  the parked cars' grid, and `terrain::stream::change_groups` runs `park` at once
  (`a_streamed_map_parks_the_whole_maps_cars_where_their_ground_is_here`).
- The game draws those within `SHOW` of the camera (`ShowParkedPlugin`) with a `Parked`
  marker (the spot's place, so a batch takes away only cars whose ground went; another
  map or catalogue draws all anew): never heard (`hear_others`), no spray or wading, lamps dark (`night::lamp_tag`'s
  parked bit).
- Tests: `parked_cars_keep_off_roads_lanes_and_lots`, `parked_cars_stand_on_drives`,
  `some_houses_in_gerach_have_a_car_parked`, `parked_cars_are_the_same_on_every_side`,
  `a_parked_car_stops_a_car_here_and_on_the_server`.

### Broken-down cars

`breakdown.rs` (its header). Wanted by the user (to make the world livelier); how often,
where and how traffic passes are guesses (the backlog).

- A `TrafficCar` with `broken` and no driver, standing on a carriageway's hard shoulder
  (`breakdown::place`, `Layout::shoulder_place`, only where no merge or exit lane takes
  the shoulder's place near: `breakdown::may`), hazards on, engine off. It's sent as any
  traffic car, so players meet it on the server and in prediction as any (a knock
  crashes it: a wreck from then on, `crash` clears `broken`). It's never `tumble`d while
  broken (`step`, the tests' `step_all`), so it doesn't settle or slide.
- `populate` tries every `breakdown::TRIES`; one breaks down in a due window
  (`breakdown::due`, a hash of the window: the spawner's `Rng` numbers stay as they
  were), one a window (`Spawner::broke`), round the first player with none round them and
  a carriageway spot in the ring cars appear in (`Around::break_down`). It goes as a
  driven car does (`DESPAWN`) and isn't counted in the roads' density.
  `Spawner::breakdowns_always` (tests, the screenshots' `BREAKDOWNS`) skips the windows.
- Passing: one in the right-hand lane seeing it ahead (`breakdown::ahead`) moves left by
  MOBIL with a bias (`breakdown::MOVE_OVER`, a lorry never) and doesn't move back right
  before it's past; one that stays right passes it no faster than `breakdown::PASS`.
- Tests: `traffic_keeps_clear_of_a_car_broken_down_on_the_shoulder`,
  `a_car_breaks_down_on_the_motorways_shoulder`.

### Level crossings

`railway.rs` (its header). User's decision: no barriers, traffic waits for the train (see
"Railway" in `src/rail/CLAUDE.md`).

- A crossing is closed while the train is on it or comes within `rail::WARN`
  (`Railway::closed`, by the server's `Daytime` at `net::stamp`, as the players see
  it). `step` works out the closed ones once per step and each driver whose path
  crosses one ahead is held with its front `STOP_BACK` before the rails' middle
  (`Driver::train`, one of `drive`'s lines), unless it's past the line or can't stop
  comfortably any more. Without `Daytime` (tests without a server) nothing closes.
- At every crossing, train or not, a driver doesn't go onto the rails without room past
  them (`Driver::no_room_past_rails`, another of `drive`'s lines): where it would stop
  for the car ahead (braking as hard as it can, `ROUND_GAP` behind one standing) or a
  line it's held at (not a stop's before it has stood), its back must be `STOP_BACK`
  past the rails' middle. Where the lanes cross rails is `Edge::rails` (the network's).
- A traffic car touching a train crashes and only it is moved, as by a player's car.
- Tests: `traffic_waits_at_a_level_crossing_while_the_train_passes`,
  `a_queue_past_a_level_crossing_keeps_off_the_rails`.

### Temperaments

User's decision: drivers from calm to keen and some aggressive ones (`Temperament`,
rolled at spawn, the share `AGGRESSIVE`): faster, closer, harder in bends, shorter gaps
at junctions, sometimes not looking at a give-way (`blind`), passing eagerly and with
less care. They may misjudge and crash: fine (user's decision).

### Right of way and giving way

- `yielding`, `give_way`, `may_go` run each step before the drivers, like `admit`. A
  held driver stops where it waits (`Entrance::wait`). Past its line (`COMMITTED`) its
  give state moves on to the next junction; others see it going by where it is.
- The no-gridlock rules; each prevents a deadlock or starvation the tests hit without
  it:
  - a held driver able to stop isn't coming;
  - "going" means past the line, or let go and unable to stop comfortably (one let go
    but standing in a queue, or still far, isn't going);
  - standing ones farther back than `STANDING_NEAR` don't count, nor one standing queued
    (`Driver::blocked`) short of the point, even past its line (a queue reaching back
    through a junction before a red light held a left turner there for good);
  - after `PATIENCE` those who can still stop let the waiting one in;
  - who's been held longer decides first.

### Roundabouts

User's wish: traffic behaves reasonably there (the details are assumptions). A ring is
the map's `junction=roundabout` or `circular` (`Road::roundabout`, `Edge::roundabout`),
one way along its drawing unless tagged otherwise (the bake).

- The ring's legs have priority and every other leg gives way, whatever the classes and
  lines. Ring edges aren't clustered: each node where a road meets the ring is a
  junction of its own.
- No indicator going in or round, the right one before the way out taken (`signal`).
- A ring of several lanes is driven in its outer (through) lane only.

### Traffic lights

`lights.rs` (its header has how junctions get phases and the cycle). User's wish:
reasonable behaviour; German lights, the numbers first guesses.

- **Nothing is sent**: where a junction is in its cycle is the clock plus a hash of its
  index. The server's traffic goes by `net::stamp`, the game's drawing by
  `Connection::server_time`.
- A signal counts for a junction when it's on a leg in within `lights::REACH` of its end
  (`near_end` looks back through nodes of two edges, since a short leg's signals are
  often on the road before it).
- In `may_go`: held on red and red-and-amber, and on amber unless it can't stop at
  `AMBER_BRAKING`, whatever else (blind or not; a stop line doesn't count there). Held
  by a light isn't waiting (`Yielding::waited` doesn't grow).
- Against gridlock: a driver doesn't go in while something stands in its way out past
  the junction (lights only: everywhere, it made the village crossing's test crash); a
  left turner first at the line that waited on green clears the junction on amber if
  nothing's coming.
- **Players aren't held** and may run a red (no penalty).
- Signals no junction uses (`lights::used`) stay green and get a pole each legal way, so
  a signal a junction missed shows as extra poles beside its lights. A crossing's
  signals for people on foot are such: there are no people (user's decision).
- Poles stand at the roadside, never where cars drive (`heads`): on the first ground
  right of the road as driven that's `lights::OFF_ROAD` clear of every road for cars
  and curbed corner (`Terrain::car_road_clearance`; the AI drivers' lines keep that far
  off obstacles), else left of a one-way road, within `SEEK` of the edge; a leg with
  no such place has no head (its drivers still stop). They aren't solid: the map's
  obstacles are made without the road network.
- Drawn by the game's `LightsPlugin` from a `lights::Signalling` (the heads, `heads`,
  and the signalled junctions' cycles; of the `Network`, or a streamed map's layer;
  lamps as in "Lamps and night lights" in the `visuals` skill), not on the map (M).

### Overtaking, indicators, honking

- Overtaking (`overtaking.rs`; user's decisions: every driver goes round something
  standing or crawling, a player's car or a wreck, so nothing holds traffic for good;
  calm ones only with a clear view and nothing coming). Only on two-way roads with a
  lane each way. A driver held up in a queue (`Driver::blocked`, sent as
  `Vehicle::queued`) isn't passed, so a queue behind a wreck goes round it one by one.
  On one-way and single-lane roads a wreck holds the queue until it despawns, its
  hazards blinking.
- A pass is a smooth lane change out and back, the body pointing where the car goes, and
  the driver floors it while out, round something standing too where the way is clear,
  then settles back to its own speed (user's decisions). **Every lane change (a pass, and
  every kind on the motorway) has that one shape** (`overtaking::ease`, a quintic level
  at both ends) **along the distance driven, never with time**: moved over with time,
  the body turned at the angle of the sideways speed, and turned sharper the slower the
  car went. Beside the path a car is off square to its smoothed direction
  (`Path::across`), not to its segments (it jumped at each kink). The yaw rate a traffic
  car tells (its body's angular velocity) is all it turned in the step, from its body's
  heading before (players' games carry it on with that between states; taken after the
  sideways move, it points the wrong way while changing lanes). Test:
  `MotorwayRun::check_lane_changes` (in the busy motorway runs). A pass's offset
  (`overtaking::Swerve`) moves on with the distance driven too: nothing moves a traffic car
  sideways while it stands, but squeezing out from closer than `ROUND_GAP` behind
  something standing (`CREEP`). Following while out goes along
  the offsets ahead (`Overtake::ahead`), not the offset now.
- **Standing out there with no way on** (face to face with one that came faster than the
  view allowed for, or a drop back in cut short), a driver gets out of it by itself
  (`backing.rs`, the only traffic that reverses): straight back as far as it must, then
  into its lane, forwards where there's room before the other one, else behind what it
  was passing or its queue. `back_up` drives it in `drive`'s place, every step checked
  against everyone's boxes, stopping for anyone behind and looking again. A driver
  facing it keeps `FACE_GAP` off instead of following it back. Too near what it passes
  to stop behind it, one no longer drops back (`DROP_BRAKING`): it stays out and stops.
  Whatever moves a passing car sideways goes through its `Swerve` (`Overtake::stay`), or
  the next step puts it back where that left off. Tests: `tests/standoff.rs`.
- Indicators (`signal`): decided once per junction and kept until through it. Traffic
  doesn't react to players' indicators (user's decision: not wanted, not a backlog
  item).
- Hazard lights (both indicators, `Lamps::HAZARDS`; nothing new on the wire): a wreck's
  until it goes, a broken-down car's (see "Broken-down cars"), and a driver's at the tail of a slowdown on the motorway (when, and the tests: the
  header of `hazards.rs`). They win over any indicator in `motion_with`.
- Honking (`horns.rs`; user's decisions: by temperament, the aggressive the most,
  sometimes when made to stop or slow down; answering honks nearby, a player's too, but
  no loop). The no-loop rules (keep all three): an answer is never answered; a driver
  honks at most once in `COOLDOWN` (answers too); a honk is answered by at most one car.
  Wrecks and tractors don't honk; AI racers and drag bots aren't traffic and never honk.
  A car's horn kind is its trim's (see "Horns" in `src/catalogue/CLAUDE.md`); a lorry's
  is its air horn (`audio/horns.rs`).

### Lanes, narrow parts and one-way roads

Where the lanes lie is `network.rs`' header.

- A driver takes a leg's turn lane where its route turns that way at the leg's end
  (`choices`, judged as `signal` does). `plan` plans past such legs, so **a leg's lane
  never changes once planned**.
- The server's join and event spots in the lanes are on through lanes
  (`net::spots::lane_spots`, `car_spots`), never on single-lane edges.
- Two-way single-lane roads are in the network up to `LONG`; longer stretches stay out
  (user's decision). Each chain of them is a narrow part (`Narrows`) with waiting lines,
  and `admit` decides who goes. User's decisions: first come first served, no side has
  priority, a group from one side goes until someone waits at the other end; players'
  cars and wrecks inside hold traffic at the line, but traffic doesn't hold back for a
  player driving in.
- Parking lots are for drifting and meeting, not traffic (user's decision): parking
  aisles (`Road::aisle`) and the service roads into a lot, however wide
  (`network::into_lots`), aren't in the network, and other roads end where their whole
  width is in a lot (`network::in_lot`); a road the lot's outline only reaches over
  stays. Test: `traffic_keeps_out_of_parking_lots`.
- One-way roads are driven their way only (user's decision): `Network::next` gives only
  legal legs, and spawns and join spots face the legal way (`Network::legal`). Where one
  ends with nothing legal on (the network ends `network::EDGE_IN` short of the map's
  edge barricades), the route ends and the car is removed there (`TrafficCar::gone`): no
  turning round on a one-way road (user's decision). A leg that only leads to such an end
  inside the map (the motorway's rest areas' branches, running into service roads) is
  stranded (`Network::stranded`): `next` never gives it and no one appears on it, so no
  car is taken off in sight (to confirm with the user).
- A slip lane drops the corner turn it replaces at a junction of the same two roads
  within `SLIP_REACH` (`Network::dropped`; user's decision), so right-turners take the
  slip lane.
- A turn from one slip road into another turning back more than `HAIRPIN` is dropped too
  (`network::hairpins`, where another way on is left): where an exit ends at the node a
  loop ramp back onto the same carriageway starts, drivers went off the motorway and
  straight back on at a walk.
- Traffic ignores the motorway's hard shoulder: a car or wreck standing on it holds no
  one (R sets cars down there; one set down in a merge or exit lane in its place holds
  that lane as any car standing in a path does). See "Beginner help" for R.

### The motorway

`motorway.rs`, `network.rs`. User's decisions: drivers merge from the merge lane, drive
their speed in the right lane, overtake a slower one in the lane to its left and go
back right. MOBIL and the rest are assumptions.

- On carriageways (`Edge::carriageway`) drivers aim at `network::MOTORWAY` × their
  share, appear at that speed, and judge bends over `LONG_CHORD` (the map's 1–2° kinks
  aren't sharp bends). Slip roads have no village or narrow road's limit (`RAMP`) and
  their bends are judged over `RAMP_CHORD`; up a ramp onto a merge lane a driver floors
  it as it does merging. The loop ramps' own bends still hold drivers near 30 km/h
  (`CORNERING`).
- One out of the merge or exit lane its path is in (`Lanes::lane` 0 or more) judges the
  bends of the through lane beside the path (`Path::kept`), not the path's: the path's
  moving over into or out of that lane (a merge lane's closing taper) would hold it far
  under the limit. Bends at a path's start (rebuilt at each leg, often mid-taper) are
  judged straight on beyond it along its direction over a metre (`Line::direction`):
  points there lie millimetres apart.
- The merge or exit lane is a carriageway leg's turn lane to the right (`Edge::turns`).
  `choices` takes it into a slip road and off one; merging needs the leg before the
  route (`Driver::came`). OSM's ramps meet the carriageway's middle:
  `network::join_ramps` bends the ramp's lane over to the exit lane's end or the merge
  lane's start. At a Y (a two-way road splitting into a ramp coming in and one leaving
  at one node) the roads themselves lie on that road's lanes (the bake's `junctions::split`),
  so the lanes need no shift: they run side by side, not as streams crossing that wait
  for each other (test `the_ramps_at_a_y_dont_meet`). Up a ramp onto a merge lane
  nobody waits for the through lanes (`a_driver_up_a_ramp_doesnt_stop_for_the_through_lanes`).
- Where a two-way road splits into one-way ones of several lanes (at (2445, 4334)), the
  one-way road starts on the two-way road's lane as at any Y, and its extra lanes open
  from there (`lanes.rs`' header); test
  `a_two_way_road_splitting_into_one_way_ones_keeps_its_lanes`.
- A driver's lane (`motorway::Lanes`) is an offset on top of its path, worked out from
  the lanes beside it at each point (`Path::beside`, `network::Across`). A change runs
  over `Temperament::change` at the speed it sets off at (`Lanes::span`, moved on by
  `Lanes::advance` with the distance driven; squeezing out while standing, `SQUEEZE`).
  While changing a driver keeps its distance along the line the change takes it
  (`Lanes::ahead`) and in the lane it leaves until `CLEAR` of it, and others count it
  in that lane until then too (counted out sooner, at `BAND`, one merging in just ahead had its
  follower brake hard). Followers count a car moving over into their way by where it
  moves to too (`Vehicle::changing`), as it takes seconds. Others are placed in lanes by
  where they are: behind, against the carriageway's lanes as far back as it looks (an
  arc guessed from the path ahead misplaces them by metres).
- No passing on the right above `V_CRIT` (`left_leader` in `drive`).
- Fast drivers look farther: deciding a change, as far as they go in `SEE_TIME`
  (`SEE_AHEAD` at least), and following, in `FOLLOW_TIME` (`FOLLOW_RANGE` at least; on
  carriageways only): looking a fixed way, one moving back right at motorway speed sees
  nothing of a slow car beyond, then closes on it and brakes hard.
- Merging: it floors it (`MERGE_ACCELERATION`, `Shifter::floored`), moves over once
  safe, and stops before the merge lane narrows if no gap comes. Its path stays in the
  merge lane only while that runs on into the next leg (`choices`): a right-hand lane
  opening further on is another one; taking it made the path weave in and out, and the
  bends of the weave held cars far under the limit. The same holds for a lane a route
  goes on in towards its turn or exit (`choices`). One bound for an exit merges too where
  its merge lane closes before the exit; only an exit lane, running on into the slip
  road, isn't merged out of (riding a closing lane put them among the through lane's
  cars). The longer it waits, the harder it lets the new follower brake, so nobody
  waits for good. Polite drivers move left for one merging (`COURTESY`).
- Once a driver sets off out of the merge lane its path is the through lane's
  (`Driver::merging_from`: `drive` rebuilds it there, where both lanes run side by side,
  and at every leg after): left on the merge lane's path, its offset turned with the
  path's kink where the lane closes, and over a short taper (a mapped bridge's end
  cutting it short) that throws it sideways and turns it in jumps. Where a taper
  shorter than `SHORT_TAPER` closes the lane, the change ends `MERGE_ROOM` before it
  (shortened down to `MERGE_CHANGE`, else it slows for the lane's end; one stood
  waiting squeezes out whatever).
- A ramp joining with no merge lane mapped (a rest area's way out): the driver gives way
  at a line before its path comes near the through lane (`motorway::join`,
  `join_line`), going once it would come in with no one braking harder than its
  `safe` (growing with waiting, as merging); no car appears past that line
  (`JOIN_SPAWN`), and one appearing on a slip road starts no faster than its bends and
  that line allow.
- Exits: a driver keeps right from `EXIT_REACH` before its exit and moves over at the
  last moment (`FORCE_EXIT`) whatever. It moves into the right-hand lane only where that
  runs on into the exit: a merge lane closing before it (another ramp's) would have it
  merge out again and stop at its end in the stream's way.
