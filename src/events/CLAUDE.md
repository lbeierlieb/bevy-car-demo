# Notes: Events, races, drag races, heists and the race editor

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/events/`; keep it up to date.
Screenshot recipes (cars, parts, shops, races, heists, the rescue): the `screenshots` skill's `recipes.md`.
Reference in `src/events/NOTES-reference.md` (read the section a task needs): tests per area, the AI drivers' reference laps, how a bot drives (every step and constant), the police and heat in detail.

## Events

Like shops, places on the map that the server lists (`server --events FILE`,
`services.car-sim.events`; repo list `assets/events.cfg`, lines `kind x z name`, names
made up). Unlike a shop's, an event's marker is exactly at its point, not moved to a road
(user's decision: the hunt is in the middle of a parking lot; the server checks "near the
marker" against the point too).

- **Parallel worlds**: each round runs in a world of its own (`traffic::Realm` component,
  none = `Realm::NORMAL`, on peers and traffic cars): its players see no cars, traffic or
  shops of the normal world and vice versa; traffic, if on, is simulated for that world
  alone (`Traffic::realms` overrides the density per realm; `populate` and `step` work
  per realm); the server's send loop, map and chat only within a realm; in any realm but
  the normal one name tags are on and the map shows everyone. Another group can start an
  independent round at the same marker while one runs. The players list says who's in
  which event. Shops and event markers are hidden in a running round
  (`Connection::in_running_round`).
- Every game runs on the same frame (`round.rs`: `Round { event, players, host, game,
  phase, best }`, lobby → running → result; `Game`, `Play`, `Outcome` are enums per
  game). Times are on the server's clock (`Connection::server_time`).
- Going in: stopped on an event's marker, "Press Enter to …" (the shops' prompt,
  `shops::Offer`; user's decision: windows opening by themselves kept the brakes from
  working); choose goes in, parking brake on. Leaving (back, "Leave", driving 8 m off) is
  back to the prompt at once; a move by the server isn't driving off.
- Afterwards everyone is back in the normal world at the marker, in the lobby menu (the
  next round's lobby there, if any). Fuel, tires and wear of a player's own car carry
  over. A lent car leaves no trace; players get their own car back as it was.
- `src/events/`: `mod.rs` (list, `parse`, markers, map marks: `MapMarks`/`MapLegend`
  keyed by owner), `hunt.rs`, `round.rs` (`Round`, `Phase`, `Action`), `rounds.rs`
  (server: `Rounds`, `run_rounds` in `ServerPlugin` between `receive` and `send`; gives
  and takes only the realms it manages; one lobby per event, a round over merges into the
  waiting one), `lobby.rs` (client: `arrive`, `follow` follows the round's clock, `Held`
  and `car::ResetRule`; the server puts cars at `online::lane_spots` near the marker by
  slot, holds them, and sends a lent car and our own back as `YourCar`; `window`: lobby
  window and the top bar), `race.rs`, `racing.rs`, `routes.rs`, `ai.rs`, `heist.rs`,
  `getaway.rs`, `bank.rs`, `drag.rs`, `dragster.rs`, `strip.rs`.
- Test apps have no shops plugin, so `WantsGhost` stays set from the lobby unless a test
  clears it.

### Car Hunt

"Car Hunt Baunach", in the middle of a parking lot in Baunach (−87, 2286).
- The first one in the lobby is the hunted, later ones hunters. The hunted can make
  someone else the hunted, sets the options and starts (at least one hunter). No late
  joining. If the hunted leaves, the round ends.
- Options: head start (10 s), time until the hunted wins (10 min), traffic (on),
  "hunters can reset" (on; R calls the rescue helicopter, whose time is the penalty; the
  hunted can never reset), cars ("player cars" or "factory cars": everyone is lent the
  start car, factory-built, full, fresh tires), how hunters win (`Catch`: "Tag them"
  (default) or "Stop them"; user: with one or two hunters stopping is near impossible).
- Everyone starts near the marker; hunters are held for the head start.
- Hunters win when the hunted's car is under 10 km/h for 10 s anywhere (after the head
  start), or with "Tag them" the moment a hunter's and the hunted's cars touch: the
  server's own contacts (`net::server::Contacts`) end the round (`Ending::Tagged { by }`)
  past the head start. Ghosts touch nothing, so cars that waited overlapping in the lobby
  tag only once apart. The hunted wins when the time runs out.
- The hunted sees the nearest hunter's distance in the bar (from `Connection::on_map`,
  1 Hz, carried on at speed; rounded to 5/10 m, yellow under 200 m, red under 50 m).

### Races and time trials

A `race` event (blue marker) has routes under it in the events file, made in the race
editor (grids and gates by hand, user's decision): `route loop|sprint NAME`, then
`grid x z heading` lines (compass degrees; up to 16; pole = nearest the first
checkpoint, `race::order_grid`) and `x z` lines, its checkpoints, **each a gate**
(several routes per event; needn't start at the marker; `events::read_routes` reads an
export without a race line). The user's routes are in `assets/events.cfg`: "Races"
(−73, 2290) with the sprint "Wasserhäusle Hillclimb" and the loops
"Grubenholz-Schleife" and "Geracher Dorfrunde". The `RING` test route (2.38 km) is in
`events/mod.rs`.

- `events::resolve_route` (the server at startup, on its map (`--map`, else
  `Terrain::load`); the race editor live)
  finds the way along every road but streams (`routes.rs`: a graph of stretches between
  junctions like `traffic::network`, Dijkstra between consecutive checkpoints, unpaved ×3
  and under 3.5 m ×1.5 per metre), refusing a checkpoint over 30 m from a road, a route
  turning back at one (way out against way in, cosine < −0.7 over 15 m), shorter than
  500 m, or without a grid. The line (simplified to 0.3 m, checkpoints kept), widths and
  `marks` (each checkpoint's index in the line) go out with `ToClient::Events`.
- On the marker, choose asks: time trial (`Action::Trial`, a private round of one,
  `Game::Trial`, never merged or joined) or race (`Action::Enter`: the lobby there, the
  first in hosts; at most the route's grid spots; starts with 2+ (AI drivers count)).
- Settings (`race::Settings`): route, laps (loops, 1–20, default 3; no reverse: a reverse
  race is a route of its own), traffic (off; not with AI drivers), cars collide (on;
  off: `net::GhostPlayers`, the client treats remote cars with a name tag as ghosts,
  traffic still collides), racers can reset (on; R: `ResetRule::Spot`, the rescue
  helicopter to the last gate passed, right half of the road; time trials never reset,
  "Start again" (`Action::Restart`) instead), cars (`race::Cars`: "Their own cars" or one
  trim lent to every player, as a hunt's factory cars; time trials in one's own), AI
  drivers.
- Running (`race.rs`: `Course` = a route with laps): each racer on their grid spot by
  slot (R before any gate goes back there), held (`Car::hold`) for `COUNTDOWN` (5 s),
  parking brake off, in neutral (put in gear during the countdown; user's decision); the
  clock runs from the green.
- Gates (`race::checkpoint_gates`): at each checkpoint's mark, facing the line's way in
  and out over 10 m averaged; a sprint's are all checkpoints (the last the finish); a
  loop's lap is the second on, then the first (passing the first from the grid is the
  start; lap 1 includes the way there). The server judges them from the cars' states
  (`Gate::crossed`: forwards, within road half-width + 6 m, not a jump over 60 m), in
  order. "Wrong way!" only within 30 m of the line (not on the way from the grid).
- Standing (`Racer`) goes out with the round on every gate. First one through: the rest
  have `FINISH_GRACE` (60 s); results (`race::Results`) in the lobby. Leaving mid-race
  lists you as "Left".
- Best times: per (event, route, traffic), time trials only, a loop's laps or a sprint's
  whole way, top 10, one per name, for the session (`Rounds::best`, `Round::best`).
- Client (`racing.rs`): the chooser, lobby window, bar (countdown, lap, place, clock, lap
  times, gap to the one ahead from `EventState::gate_times`, a painted arrow (the font
  has no arrow glyphs) and distance to the next gate, "Wrong way!"), gates on the road
  (next green, the two after white, the finish yellow), the route on the map
  (`map::MapLines`).

### AI drivers

User's decisions: races only; the same physics as players (a full `Car` the server steps,
judged at the gates like anyone's); the host decides everything: adds and removes them,
each one's car (any trim, stock, full, fresh tires; a new one gets the players' trim if
set, else the start car) and one difficulty for the lobby (easy/medium/hard, a little
spread per driver, **no rubber banding**); players + AI within the grid's spots, a race
starts with one player and one AI driver, a player joining a full lobby takes the last AI
driver's spot; made-up names (`ai::NAMES`), marked "(AI)"; they obey the race's settings
(collisions, resets); nothing saved; at most `--ai-cars` racing at once (see "Server
authority").

**AI drivers or traffic** (user's decision): in a race they're either-or; races with
players only can have traffic; time trials, hunts and heists keep theirs.
`Settings::clamp_ai` turns traffic off while AI drivers are in (the server's word). Why:
racing through traffic broke (a bot turning across a junction met traffic pulling out,
the wreck blocked the road); with races either-or, the racing line is built for an empty
road and may use both lanes.

- **The racing line** (`ai::Path`, server only, no network; tests drive it as the server
  does): built once per route when the events come on the map (`rounds::Lines`,
  `build_lines` before `run_rounds`, again when `Server::events_version` changes;
  5–17 ms a route) for the catalogue's widest stock car (`ai::widest`). The course's
  line resampled every 2 m.
  - A sprint's path begins on the road its grid stands on (`run_in`, from behind the
    last spot; metres along count from the start, negative before it: otherwise every car
    on a side-road grid is "at the start" and they rear-end) and goes on 120 m past the
    finish (`run_out`, both by `Terrain::road_from`; otherwise cars run straight into a
    field after finishing).
  - `racing_line`: a reference line (the centre smoothed), its normals, the room along
    each (`road_room`: within the road less the widest car and `LINE_MARGIN` 0.5 m of the
    centre line's nearby segments, so a sharp corner gets its full room), offsets solved
    for least curvature (`least_curvature`: squared second differences, over-relaxed
    Gauss-Seidel, 400 sweeps at 1.9, clamped; loops wrap, sprints keep their ends), then
    `clear` narrows the room by each house, tree or fence (`terrain.obstacles` at road
    height) nearer than `KEEP_OFF` 1.8 m (also halfway between points), on the side with
    room, and it's solved again; with no room either side it may use the margin
    (`WIDE_MARGIN` 0). Per point the path also keeps the road's `edges` (bare half
    widths, the union of nearby segments, so a junction's corner counts) and the
    obstacle limits.
  - Tried and dropped (don't retry without reason): push-and-smooth `clear` after the
    line (smoothing undid the gain, pushes kinked it), margin 0.8, `KEEP_OFF` 2.0, grip
    shares 0.82/0.74 (touches): kept 78 %/70 %.
- **The brain, racecraft, recovery** (`ai.rs`; every step and constant in the
  reference's "AI drivers: how a bot drives": read it before changing how bots drive):
  a speed profile from the path's bends on a friction circle of `Grip::of(setup)` ×
  skill (78 % of the tires' peak sideways, 70 % braking); steering is the path's own bend
  plus pure pursuit less the arc it would take on the path (pursuit alone cut the inside
  of bends), yaw damping (0.12; 0.06 let the tall Bothy weave under braking) and
  Stanley's cross-track term; throttle eased by body slip and yaw rate (`YAW_EASE`: the
  Merrow spun on the power); ABS and traction control. Skill per difficulty
  (`ai::skill`) 0.78/0.88/0.96 ± 3 %. `ai::Sense` comes from `server::think`; `plan`
  weighs nine offsets across the room.
  - **Passing is conservative** (user's decision, after overtaking on narrow routes put
    cars on the grass): no room beside the car ahead, it follows; the offset never
    leaves the room; it never squeezes nearer roadside obstacles than the line's limits
    (tried 0.4 m from a fence: bots backed into each other).
  - A car standing in its way: after `STOOD` it swings round it or backs off straight;
    stuck, R if the race allows, else backing out; facing back, it turns round in as
    many goes as it takes (at full lock only, the nose ran up the bank).
  - Tried and dropped: the room over the whole 20 m, a hard offset limit with it, aiming
    where the offset will be, crawling at hairpins and steering in earlier.

- **Server** (`rounds.rs`): `race::Settings::ai` (`AiDriver { trim }`), `ai_skill`,
  `cars` (`Cars::Own | Trim`: lent with `Shadow::lend`, given back by `give_back`); the
  lobby's `preparing` bakes any non-stock engine's maps first; `Action::Start` spawns
  each as a `Peer::bot` appended to `Round::players` (`Live::bots`), despawned once the
  round isn't running. Only running races' AI drivers count against `--ai-cars`:
  `Round::ai_room` is how many the server takes for a lobby now; "Add AI driver" greys
  out at it, and a lobby with more can't start (the host is told).
- **Lobby** (`racing.rs`): "Cars" ("Players drive": own cars or a trim) and "AI drivers"
  ("Add AI driver" greyed with the reason: grid full, server taking no more, or "Not
  with traffic."; "Difficulty"; per driver a trim chooser and "Remove"), the host's;
  read-only for others. "Traffic" is greyed ("Not with AI drivers.") while there are
  any. The AI rows are in a scope of their own (`settings_rows`), so their reason coming
  and going doesn't change later rows' ids and the focus stays on "Traffic"
  (`racing::tests`).
- AI tests that drive need `terrain.obstacles` built (`with_obstacles`: `Terrain::baked`
  has none). Reference laps per route and car: the reference.
- The Grubenholz-Schleife's hairpin near (−3291, −1511) is too tight for any car in its
  lane: every bot runs wide onto the grass there, and the route test allows it ("at
  hairpins"). The route file is the user's: see the backlog.

### Drag races

A `drag` event (yellow-green marker, "Drag strip") has `strip x z heading` under it: the start
line's middle on a road and the compass heading down it. The repo's: "Drag Strip
Baunach", marker (−222.8, 2086.7), start line (−229.5, 2062.5) heading 350° on the road
north out of Baunach towards Reckenneusig (user's wish: where the roadside fences and
the bend out of town end): 6.5 m wide, straight to under 1° for the quarter mile, rising
2 m; the finish near (−300.5, 1668), by the heist's south escape point (another realm).

- `Strip::resolve` (the server at startup, `events::resolve`) follows the road
  (`Terrain::road_from`) for `QUARTER` (402.336 m) + `SHUTDOWN` (350 m) and refuses a
  start over 5 m from a road, under 300 m of road past the finish, under 5.5 m wide, or
  a timed part turning over 3°. The line (simplified to 0.1 m) and width go out with the
  event (`Event::strip`, beside `Event::start` as listed).
- **Lobby** (`Game::Drag`, `drag::Settings`: `cars`, `ai`, `ai_skill`): two players at
  most, host = lane 0 (left), the other lane 1. Alone, the host runs solo or sets one AI
  opponent (a trim, a difficulty); a second player takes the AI's place (the server
  drops `ai`, and keeps it off while there are two); a third `Enter` opens another lobby
  (one lobby per event doesn't hold here: lobbies merge only while they fit in two).
  `cars` lends a trim as races do.
- **Staging** (user left it open; chosen: placed staged): at `Action::Start` each car is
  put with its front axle `ROLLOUT` (0.3 m) before the start beam in its lane
  (`Strip::stage`, by the car's own `front_z`: a lent car is put again once it's built),
  parking brake on, in neutral, held (`Car::hold`) only for `SETTLE` (1 s). **Nothing
  holds a car at the tree** (so a clutch launch works, an engine isn't stalled against
  the brakes, and a jump start is real): the parking brake comes off with any gas, as
  ever. No R (`ResetRule::Never`), no traffic in the realm, cars collide.
- **Tree** (`drag::green`, `Tree::at`): the first amber 3–4.5 s after the start
  (hashed from the start time), three ambers 0.5 s apart, green 0.5 s after the last
  (sportsman). The game shows it on **our car's timeline** (`strip::since_green`: when
  the server drives the step our game is at, `Connection::step_time`), not the server's
  clock as it comes, so the round trip isn't part of the reaction. Keep it so.
- **Timing is the server's, per simulation step** (`drag::Clock` in `Peer::timed`,
  stepped in `server::step_shadows` after the car's step; `run_rounds` copies the slips
  into `Play::Drag`'s `Run`): the front axle's metres along the strip (`Strip::front`), a
  beam crossed within a step timed where between its ends it was. Reaction = leaving
  the start beam − green (negative: red light, shown at once); 60 ft, 330 ft, 1/8 mile,
  1000 ft, 1/4 mile from leaving the beam (`MARKS`), speeds at the 1/8 and the finish.
- **Winner** (`drag::judge`, `Verdict`): a red light loses (both: the one who left
  first); else the least reaction + elapsed time (first over the line); a lane that
  didn't finish or left loses. Solo: no winner.
- **Over** `SHUTDOWN_TIME` (8 s) after the last car crossed the line, `FINISH_GRACE`
  (20 s) after the first if the other hasn't, `LONGEST` (60 s) after the green at the
  latest (`Run::closes`); then everyone's back by the marker in the lobby with the
  `Outcome::Drag` timeslip. Leaving mid-run marks the lane `left`; the other runs on.
- **The AI opponent** (`dragster::Driver`, a `Bot::Dragster` peer in the other lane, in
  its trim's stock car; counts against `--ai-cars` while it runs; `ai::Sense` hands it
  the step's end time and the map). Not the racing brain. Staged: clutch down, handbrake
  lever, first gear, revs held at its launch speed. While it waits it drives a copy of
  its car through a practice launch, a step per step (`Practice`), to learn how long the
  car takes out of the beam, and lets go that long before the reaction it's after: on
  the slip within ~15 ms of it for every factory car. Launch: the clutch passes more the
  higher the revs, none while the driven wheels spin, the car's traction control off
  (it shut the throttle and cost 0.3 s to 60 ft), locked once the road speed matches;
  shifts with the clutch down near the redline; steers to its lane's middle; brakes at
  70 % past the line. Automatics: D, foot on the brake, then flat. Per difficulty
  (`LEVELS`): reaction 0.45–0.75 / 0.2–0.4 / 0.05–0.17 s, launch revs 30/45/55 % of the
  way from idle to the redline, shifts 900/450/150 rpm under it in 0.5/0.32/0.2 s, easy
  at 75 % throttle in first. **Hard red-lights one run in 20** (chosen; the user
  allowed "rarely on hard"); easy and medium never. Times: the reference.
- Client (`strip.rs`, `StripPlugin`): the lobby window (start row, the last timeslip as
  a grid, racers and lanes, "AI opponent" toggle with difficulty and car, "Cars"), the
  bar (the tree lying on its side per lane, what to do, reaction, the latest mark, the
  clock, who won), the beeps (`Call::Count` per amber, `Call::Go`), the strip on the map
  (`MapLines` key `drag`), and the strip's things in the world only while our run is on, so
  only in its realm (`decor`, built at the start, taken away when the round closes, rebuilt if the map's
  fingerprint changes): paint on the road (`paint`: start line, 1/8 line, finish line,
  dashes between the lanes; a `FlatMesh` following the ground, `LIFT` above it), the
  finish's banner (`racing::spawn_gate`), and the tree between the lanes 12 m past the
  start line (a column of lamps per lane, `Lamp`; lit materials unlit and emissive, so
  they show by day and night; `lamps` lights them for the round we're in). The tree is
  only drawn: cars pass through it.

### Heists

A `heist` event (gold marker, "Bank") has `escape x z` lines under it (`Event::escapes`,
sent with the events; `resolve` refuses one over 30 m from a paved road, or whose
nearest traffic lane (within 1 km) can't be driven to from the bank's,
`police::reachable`). The repo's: "Kreditkasse Reckendorf" (−1294, −869); escape points
(−1270, −2445) 1.6 km north, (−3649, −1761) 2.5 km west (both narrow asphalt lanes),
(−299, 1669) 2.7 km south towards Baunach.

- Choosing on the marker sends `Action::Enter`; for a heist that always opens a private
  round of one (`Live::open` false, as for a time trial).
- `heist.rs`: `Settings { loot }` (whole €, one of `LOOT`, 2 000 to 250 000; `clamped`
  takes the nearest step), `heat` (1 up to 10 000 €, 2 to 30 000, 3 to 70 000, 4 to
  150 000, 5 above), `pick_escape` (escapes ordered by distance from the bank, the
  heat's share of the way along picks one of two neighbours by the server's roll),
  `Outcome { robber, loot, ending: Escaped(s) | Busted { after, gave_up } }`.
  `Game::Heist`, `Play::Heist { escape, escorted, cornered }`; `Round::escape(events)`.
- Running: in a realm of its own, always with traffic, the car by the bank
  (`start_spot` = `marker_spot`), not held, never R. The robber arrives when within
  `ESCAPE_RANGE` (8 m) of the escape point and under 10 km/h; the escort flies them to
  the garage park, where the loot is paid (`Server::reward`: `Peer::pay` with the
  account, `stash::tell`). Giving up (Esc, "Give up", the central menu's "Give up the
  heist", leaving the server) is a bust, nothing paid.
- **Cooldown**: one heist per player every `heist::COOLDOWN` (10 min) from its start, by
  name, for the session (`Rounds::robbed`); `Settings::ready` (server's clock, the
  server's word) tells the window, which shows the wait and greys out "Rob the bank";
  `Action::Start` is refused before then.
- **The chat line**: `end_heist` puts `heist::Outcome::news` ("Anna got away with
  70 000 €", "… was busted with …", "… gave up a heist") on `Live::news`, sent to everyone
  in every world from `SERVER` (with the server's chat on), taken before a round left
  empty goes.
- Client (`getaway.rs`): the window on the marker (the loot steps; the heat in colours
  yellow to red; "Rob the bank" = `Action::Start`; Leave; the wallet), the bar while it
  runs (loot, clock, heat, arrow and distance to the escape point, "Stop here!" within
  8 m, "Give up"; `racing::Line` shared), the escape point as a green marker on the road
  and on the map ("Escape", `MapMarks` key `heist`). Police on the map
  (`getaway::show_police`): while our heist runs (not escorted), every remote car with
  `Looks::police` is a blue mark (key `police`, legend "Police"). Sirens: see
  `src/audio/CLAUDE.md`.
- **The bank scene** (`bank.rs`, `BankPlugin`): up while we're in a heist's lobby
  (`waiting`) with a driven car, so the window sits on it; "Rob the bank" or leaving
  closes it; `Away` and the engine hushed meanwhile, like the shops' scenes. A hall 280 m
  under the marker (the camera looks along +z from the front corner at +x, so x < 0 is
  screen right), the vault open, an alarm light (`Beacon`, `BEACON_TURN`), a sign
  (egui-painted, `sign`). The bags on the trolley follow the loot (`BAGS` by `LOOT`'s
  step: 1 to 16, `ON_TROLLEY` 12, the rest on the floor). Drag swings the camera
  (±0.9 rad), the wheel zooms.
- **The getaway**: the escort helicopter (`Live::heli`, a `heli::Chase` over the escape
  point, sent as `ToClient::Heli` and drawn by `follow_the_hunt`) waits there. Stopped on
  it, the server sets `Play::Heist { escorted: true }` (`Round::escorted`; the bar hides,
  notice "Got away!"; no giving up: the server ignores `Leave`, the menu and
  `lobby::leave` offer none) and `Shadow::escort` has the car (`Rescue::escort`, see
  "Helicopters"), carrying it to the nearest garage park's marker (`shops::kerb` of its
  point; at most `LONGEST_CARRY`). Set down (or `ESCORT_GRACE` after, had it never been
  taken: then put there at once), the loot is paid, the heist ends `Escaped`, the robber
  is out of the round where they are (`Rounds::started` dropped; the game skips its move
  back too) and told `ToClient::IntoShop { shop, said }` (generic):
  `Connection::into_shop`, taken by `shops::arrive` once the car is ours again and
  stopped on that marker (`INTO_SHOP_WAIT` 10 s), in with `AtShop::said` and
  `straight_in`. Without a garage park the loot is paid at once, back at the bank.
  Leaving the server mid-carry loses the loot.
- **Police** (`src/traffic/police.rs`; how they're dispatched, plan, drive, cut off and
  set up roadblocks, with every constant, in the reference's "Heists: police and heat":
  read it before changing them): `Traffic::police` per realm (a `traffic::Force` set from
  the heat by `heist::force(heat, escape)` out of `heist::LEVELS`), `traffic::Wanted` on
  the robber's peer (`Peer::wanted`, until the escort has them). `dispatch` runs after
  `populate` (which leaves police out); a `Pursuit` beside the traffic `Driver` plans by
  A* over `Lanes` and drives off the lanes near the target; `police::knock` past
  `KNOCK_OUT` ends a drive. Roadblocks from heat 3 (`police::roadblocks`, parked cars
  `Pursuit::post`), the police helicopter from heat 4 (`Live::police_heli`, a `Chase`
  over the robber, `ToClient::PoliceHeli`, see "Helicopters"). Drawn by `src/livery.rs`
  (`LiveryPlugin` in `CorePlugin`, `Looks::police`): a flashing light bar and a band
  with "POLICE", on the four-door most common in traffic in the whitest paint
  (`police::livery`, by data: the Aldine in the built-in catalogue).

- **Busted**: the robber's car (the server's) slower than `BUST_SPEED` (10 km/h) with a
  police car of the realm within `BUST_RANGE` (12 m; not one knocked out:
  `TrafficCar::crashed`, set by `traffic::crash`) is cornered (`Play::Heist::cornered`,
  server's clock; `Round::cornered`), the bar showing a blue meter filling to
  `BUST_TIME` (5 s; "Police! Get moving"); held that long, `Ending::Busted { after,
  gave_up: false }`. A wrecked or stalled car is slow like any other. `Server::bust`:
  `stash::impound` (the car and its trunk into `Owned::impounded`, saved at once with an
  account), then `Peer::send_home`, the garage park nearest where they were:
  `ToClient::Carless { garage, said }`. Out of the round where they are. A robber gone
  from the server mid-heist (`Peer::wanted`) is impounded in `receive` before their
  belongings are saved. Without a garage park nothing is impounded: back at the bank.
  The game: see "Without a car" (net and Shops notes); `lobby::follow` doesn't move a
  car-less or escorted robber's car back.

## Race editor

`src/race_editor/`, `src/bin/races.rs`, `cargo run --bin races [FILE]` (user's
decision: routes are placed by hand, not recorded while driving). The map editor's fly
camera (`editor::camera`, 3× as fast: `SpeedScale`) and ground hit
(`editor::overlay::ground_hit`), no cars.
- `mod.rs`: `Draft` (the `Plan`: looped, grid in placement order, checkpoints; undo/redo
  of whole plans, `touch` while dragging/turning and `commit` at the end, `change_merged`
  for wheel notches; the route found again at most every 0.1 s by `resolve_route` on a
  `RoadGraph` built at startup; `text` = the export: comment, commented `race` line at
  pole, `Route::text`).
- `edit.rs`: G grid tool (click places a box of the biggest car's body box,
  `show::CarBox`, turning to face the pointer until the next click, Esc calls it off;
  click on a spot turns it again; Shift+wheel 1°); C checkpoint tool (click appends,
  Ctrl+click inserts into the nearest leg of the found line (straight legs while none),
  a click on the first checkpoint's disc loops; discs drag (4 px makes a drag)); Delete
  removes what's under the pointer; Ctrl+Z/Y.
- `show.rs`: boxes red where they overlap, gates via `racing::spawn_gate`, the line as
  gizmos, red straight lines while not found, labels, map lines and marks.
- `panel.rs`: Open and Export dialogs asking a file name in the working directory,
  `.cfg` added, asking before overwriting.
