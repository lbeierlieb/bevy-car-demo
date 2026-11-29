# Notes: Events, races, heists and the race editor

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/events/`; keep it up to date.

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
  `getaway.rs`, `bank.rs`.
- Test apps have no shops plugin, so `WantsGhost` stays set from the lobby unless a test
  clears it. Tests: `realms_see_only_themselves`, `a_car_hunt_runs_in_a_realm_of_its_own`,
  `a_hunt_lends_cars_and_gives_them_back`, `a_hunter_tags_the_hunted`, `rounds_come_through`,
  `the_list_reads`, `every_event_is_on_paved_ground`.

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
- Not done: a round's own chat lines (who caught whom).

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

- `events::resolve_route` (the server at startup, `Terrain::load`; the race editor live)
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
- Tests: `a_race_runs_from_the_grid_to_the_results`,
  `a_time_trial_puts_its_lap_on_the_best_times`,
  `a_race_on_a_set_trim_lends_it_and_gives_the_own_cars_back`,
  `the_races_routes_are_found_along_the_roads`, `race::tests`, and the AI tests below.
- Not done: saving best times, rolling starts, a minimap.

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
- **The brain** (`ai.rs`): `Brain::new` per bot (`Profile`: `sqrt(a_lat / k)` with a
  backward braking and forward pulling pass with what the bend leaves of the grip
  (friction circle, at least `LEFT_OVER` 30 %), from `Grip::of(setup)` × skill: 78 % of
  the tires' peak sideways, 70 % braking). `Brain::prepare(&mut car)` every step
  (automatic gearbox; `Car::place` builds the car afresh after a rescue).
  `think(car, sense)`: the path's own bend (`FEED_LEAD` 0.1 s ahead) plus pure pursuit at
  `0.5 s × v + 3 m` (farther while the arc is tighter than the lock turns) less the arc
  it would take on the path (pursuit alone cut the inside of bends), yaw damping (0.12;
  0.06 let the tall Bothy weave under braking), Stanley's cross-track term; a PI loop on
  the target speed; throttle eased by body slip and by yaw rate beyond what it steers
  for (`YAW_EASE`: the Merrow spun on the power); ABS and traction control; in gear in
  the countdown's last 2 s, off a reaction time after the green; restarts a stalled
  engine. Skill (`ai::skill`) 0.78/0.88/0.96 ± 3 %, reaction 0.5/0.38/0.27 s less up to
  0.12 s, hashed from the start time, event and slot.
- **Racecraft**: `ai::Sense { others, resets, taken }` from `server::think` (the other
  racers of its realm within `SEE` 130 m, unless ghosts or not colliding). Others are
  placed along the path (`see`); `plan` weighs nine offsets across the room (slower car
  ahead in that band within 40 m, off the racing line (offsets are from the path), a car
  alongside, through one: 1000, the verge past a car slower than 5 m/s); following at
  2 m + 0.4 s.
  - **Passing is conservative** (user's decision, after overtaking on narrow routes put
    cars on the grass): the room (`Brain::room`) is the road's `edges` (over 0.8 s
    ahead, `EDGES_TIME`; narrower as the road narrows 20 m ahead) less the car and
    `SIDE_MARGIN`, within the obstacle limits (looked for `WALLS_TIME` 1.5 s farther),
    shut towards the line through bends within 30 m (`BEND_SHUTS` from 1/50 m, to the line
    at 1/17 m) in proportion to speed up to 10 m/s, the line itself always inside. No
    room beside the car ahead: it follows. The offset moves smoothly (`SIDEWAYS_ACCEL`
    4 m/s², at most 2.5 m/s), never outside the room; beside a car with every offset
    through it the one behind drops back (`DROP_BACK` 3 m/s); the pursuit target is kept
    on the road (`road_at`).
  - **Round a car standing in the road**: once a car in its way has stood `STOOD` (1 s),
    a bot swings out at up to `SWING_SPEED` (3 m/s) while two arcs `SWING` (1.5) times
    as wide as its lock turns, from where it is and how it faces (`Brain::facing`),
    clear it; nearer than that it backs off straight (`Recovery::Reverse::back_to`) as
    far as it takes and `SHORT_MORE` farther, keeping `BEHIND_GAP` from a car behind (any
    reversing stops short of one, `Brain::behind`). Past a standing car the offset and
    pursuit point may use the verge (`Brain::verge`; `VERGE` 1.5 m past the room, never
    past houses, trees, fences). It never squeezes nearer roadside obstacles than the
    line's limits (tried 0.4 m from a fence: bots backed into each other).
  - Tried and dropped: the room over the whole 20 m, a hard offset limit with it, aiming
    where the offset will be, crawling at hairpins and steering in earlier.
- **Recovery** (`Recovery`): stuck (under 1 m/s with throttle 3 s, half the road + 6 m
  off 5 s, facing over 110° off 3 s, or not 5 m on in 20 s) → R if the race allows
  (`Reset`; no helicopter within 1 s: backing out, no R for 10 s), else backing out
  (`Reverse` at opposite lock, longer each try; off the road again and again it aims
  farther along). Standing behind a car in its way it backs off and goes round, or backs
  off straight and waits 4 s. Facing back along the road it turns round slowly
  (`TURN_SPEED` 3 m/s) in as many goes as it takes: facing over `TURN_BACK` against the
  path, it backs up at opposite lock when its nose comes within `TURN_EDGE` (0.3 m plus
  its braking distance) of the edge, forwards again when its tail does (at full lock
  only, the nose ran up the bank and the light front wheel spun on the open diff).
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
- Reference laps (skill 1, flying): RING Vireo B16 ~138.5 s, Merrow ~120 s; Hillclimb
  (1064 m) 55.8 s (Merrow) to ~65 s; Grubenholz-Schleife (1652 m) 78.8–87.6 s; Geracher
  Dorfrunde (2239 m) 106.1–121.1 s. The car's side keeps 0.15–0.8 m inside the road's
  edge (the Hillclimb is a 2.8 m lane: up to ~0.1 m over).
- Tests (`ai.rs`; those that drive need `terrain.obstacles` built, `with_obstacles`:
  `Terrain::baked` has none): `an_ai_driver_laps_the_ring` (`…_in_the_roadster`),
  `every_car_laps_the_ring` (ignored, ~3.5 min: every factory car at three skills, never
  touching a house), `the_racing_line_cuts_the_corners_within_the_road`,
  `a_bot_put_off_the_road_or_the_wrong_way_gets_back_into_the_race`,
  `a_fast_bot_passes_a_slow_one_without_touching_it`,
  `bots_get_round_a_car_standing_on_the_rings_pole` and `…_hillclimbs_pole`, the ignored
  `passing_and_getting_back_hold_up` (~3 min: passes, recoveries, standing cars on the
  RING and every user route, all must hold), `thinking_costs_little_with_a_full_grid_around`;
  the user's routes: `ai_drivers_climb_the_wasserhaeusle_hillclimb`,
  `…_lap_the_grubenholz_schleife`, `…_lap_the_geracher_dorfrunde` (`drive_route` prints
  laps, edge distance, off-road steps, touches, stuck/rescues, contacts) and the ignored
  `every_car_drives_the_users_routes` (~4.5 min, all clean); in `net/mod.rs`
  `ai_drivers_race_from_the_grid_to_the_results`, `a_race_has_ai_drivers_or_traffic`,
  `ai_drivers_are_limited_by_the_grid_and_the_server`, `a_full_grid_costs`.
- **A problem of the user's route** (tell the user; the file is theirs): the
  Grubenholz-Schleife turns back 150° at the junction near (−3291, −1511), from the
  westbound road onto the 2.8 m lane north-east (just before its checkpoint at
  (−3286.3, −1519.8)): tighter than any car's lock turns within the lane, so every car
  runs 1.5–4.7 m wide onto the grass (the test allows it, "at hairpins"), and a car
  coming in slowly behind another once stuck on the bank and needed R. Moving that
  checkpoint, or routing the loop the other way there, would fix it.
- Not done: on the loops' grids (Grubenholz-Schleife, Geracher Dorfrunde) fences and
  houses leave no room beside a car standing on pole (within `KEEP_OFF`), so the bots
  wait behind it (R before the first gate puts them back on their grid spots); off a
  3.5 m embankment without resets a bot never gets back; offsets are assumed constant
  along the path (rough in junction turns); grip shares not retuned.
- Shots (the server runs on real time while a shot renders slowly: shoot a few frames
  after the start; the marker waits for choose, so `Enter@194;` comes first in `TAPS`;
  the lobby opens with the focus on "Leave"):
  - the Hillclimb: `PLACE_EXACT=1 PLACE="-73,2290,150"`, `CAMAT="-2467,-2412,22,14"`
    over the first corner, `TAPS="Enter@194;ArrowDown@200;Enter@204;ArrowDown@216;ArrowDown@220;Enter@224;Enter@228;ArrowDown@232;ArrowRight@234;ArrowDown@236;ArrowDown@238;ArrowDown@240;ArrowDown@242;ArrowDown@244;ArrowDown@246;ArrowLeft@250"`
    then `ArrowUp` every 2 frames 252–270 and `Enter@274` (two AI drivers, hard, collide
    off, start), 348 frames.
  - the RING (with the RING race added to `assets/events.cfg`, not committed):
    `PLACE_EXACT=1 PLACE="-62,2280,150" CARCAM="-7,4,6,-8"
    TAPS="Enter@194;ArrowDown@200;Enter@204;ArrowDown@216;ArrowDown@220;Enter@224;Enter@228;ArrowDown@232;ArrowDown@234;ArrowRight@236;ArrowDown@240;ArrowRight@242;ArrowRight@244;ArrowRight@246;ArrowUp@250;ArrowUp@252;ArrowUp@254;ArrowUp@256;Enter@258"`,
    266 frames: two AI drivers at hard on the grid behind the player;
    `CARCAM="-5,6,-12,2"`, 360 frames: one goes by the player's car on pole.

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
- **Police** (`src/traffic/police.rs`): `Traffic::police` per realm (a `traffic::Force`
  set from the heat), `traffic::Wanted` on the robber's peer (`Peer::wanted`, until the
  escort has them).
  - `dispatch` (after `populate`, which leaves police out) keeps `Force::cars` driving,
    spawned on the roads 300–500 m from the target and no nearer anyone in the realm,
    gone past `DESPAWN` from target and players or when the realm wants none; each knows
    its target (the server's car, `Visitor`, else the peer's `Transform`).
  - A `Pursuit` beside the traffic `Driver`: `plan` (A* by the stretches' times at their
    limits over `Lanes`, lane samples every 5 m, every `REPLAN` 1 s; a U-turn on the spot
    when the way round is over `TURN_COST` 6 s quicker); on the lanes `drive` at
    `Force::keen` × the limit (`KEEN` 1.3 by default), bends at 5 m/s², braking planned
    at 5, pulling 3.5; passing a slower car within 45 m on the other lane while it's
    clear 90 m ahead (`shift`). Within `AIM_RANGE` 40 m of the target (or at the route's
    end) off the lanes (`drive_loose`, a bicycle steered no tighter than the grip
    allows): even-numbered ones aim at the car (shoving at +1.5 m/s once there),
    `Pursuit::cuts_off` ones (one in `Force::cut_off_every`) 9 m ahead of it; back to the
    roads past 70 m; a house or tree in the way stops it and it backs away 1.5 s, back to
    the roads after three such stops lately.
  - `police::knock`: past `KNOCK_OUT` (6 m/s Δv) the drive ends, else it's slowed.
  - Drawn by `src/livery.rs` (`LiveryPlugin` in `CorePlugin`, `Looks::police`): a
    flashing blue light bar (`lit`), brighter in the dark, a blue band with "POLICE"
    (Ubuntu Medium through ab_glyph).
  - Not done: traffic pulling over, police tuned by playing.
- **Heat**: `heist::LEVELS` (`Level`: cars 2/3/5/7/10, join 25/20/15/10/5 s, over the
  limit +20/35/50/70/90 %, one in 2 cutting off (heat 5: one in 3), roadblocks from heat
  3, the helicopter from heat 4), `heist::force(heat, escape)` makes the `Force`
  (`Force::join`: `dispatch` and `roadblocks` wait that long from when the realm first
  wants police). Lost police (crashed out, or 700 m from everyone) are replaced
  `REPLACE` (20 s) after, once the force was whole. Without the helicopter
  (`Force::informed`) a police car farther than `KNOW_RANGE` (400 m) from the robber aims
  at where they were `LAG` (5 s) ago (`Dispatch::trails`).
  - **Roadblocks** (`police::roadblocks`, after `dispatch`; `Force::roadblocks` = the
    escape point): one at a time, `BLOCK_AHEAD` (380 m) along the quickest way
    (`police::way`, to the traffic lane nearest the escape point) if that's 250 m from
    the robber and anyone in the realm in a straight line and 150 m short of the end;
    two cars across the road (three from 7 m wide), skewed 20°, lights flashing, parked
    (`Pursuit::post`: `step` leaves them, zeroing what a knock gave them; a knock over
    `KNOCK_OUT` makes them crashed police); cleared once the robber came within 30 m and
    is 120 m off again (or 620 m off), the next `BLOCK_GAP` (15 s) after. A roadblock's
    car busts like any. Not shot yet.
  - **The police helicopter** (heat 4 on, from the join): `Live::police_heli`, a `Chase`
    over the robber, `ToClient::PoliceHeli` 15/s to the round (see "Helicopters"), gone
    once the escort has them.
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
- Tests: `a_heist_runs_in_a_realm_of_its_own_and_pays_the_loot` (also the chat line,
  robbing again refused), `heist::tests`, `a_heist_gets_away_by_helicopter_to_the_garage_park`,
  `an_escort_carries_the_car_a_long_way`, `traffic::police::tests`
  (`at_heat_one_a_steady_drive_gets_away`, `at_heat_five_stopping_halfway_is_busted`
  (prints the cost: ~0.29 ms a 1/30 s frame with ten police),
  `roadblocks_stand_on_the_way_ahead`), `a_hot_heist_has_the_police_helicopter_over_the_robber`,
  `a_busted_robber_loses_the_car_and_drives_out_of_the_garage` (cornered by a
  `TrafficCar::police_standing`; giving up: impounded, empty garage).
- Shots: `PLACE_EXACT=1 PLACE="-1294,-869,150"`, 240 frames, is the bank scene
  (`Enter@190` opens it); `TAPS="Enter@190;ArrowDown@200;Enter@204"` robs it (the bar).
  `ArrowRight@191` … `@198` before those taps is heat 5 / 250 000 € (always the south
  escape).
  - Getaway at heat 5: `PLACE="-1294,-869,150;-299,1669,240"`; lifted at frame 275
    (`HELICAM="-30,10,-25"`), in the garage park's hall by 420.
  - Police: rob it and wait at the bank, `POLICE=1 TRAFFICCAM="9,2.5,0"` (the traffic
    camera on police only), 700 frames. Heat 5 with `HELICAM="-70,8,-70"`, 290 frames:
    police and the helicopter. Heat 5 with `TAPS="…;KeyM@250"`, 262 frames: police on
    the map.
  - Busted: rob it and wait at the bank; the bust comes ~40 s in on the server's real
    clock (frame 340 already shows the hall without a car).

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
- Shots: `BIN=races` (the `shot` feature adds `EditorShotPlugin`; keys `KeyG`/`KeyC` in
  `EDITKEYS`); a road at a village: `EDITCAM="-2965,-1972,28,-153,-62"` runs up the
  screen through x 600–660 (`CLICK="600,520,30;600,380,40"` places a spot facing up it).
  Never tried with a real mouse.
