# Notes: Events, races, heists and the race editor

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/events/`; keep it up to date.

## Events (agreed with the user, 2026-11-22; built the same day)

Like shops, places on the map that the server lists (`server --events FILE`,
`services.car-sim.events`; repo list `assets/events.cfg`, lines `kind x z name`, names
made up). Unlike a shop's, an event's marker is exactly at its point, not moved to a road
(the user wanted the hunt in the middle of a parking lot, 2026-11-22; the server checks
"near the marker" against the point too). Each round of an event runs in a **world of its own** (see "Parallel worlds"):
its players see no cars, traffic or shops of the normal world and the normal world sees
none of theirs; traffic, if on, is simulated for that world alone; the chat is per world.
Another group can start an independent round at the same marker while one runs. The
players list says who's in which event. Every game runs on the same frame
(`round.rs`: `Round { event, players, host, game, phase, best }`, lobby → running →
result; `Game`, `Play`, `Outcome` are enums per game; the host is the hunt's hunted or
whoever opened a race's lobby).

**Car Hunt** (first event, "Car Hunt Baunach" in the middle of the Rewe's parking lot in
Baunach, (−87, 2286), the `amenity=parking` area's centroid):

- Stopped on an event's marker, "Press Enter to …" (the shops' prompt, `shops::Offer`;
  since 2026-11-29, the user's wish: windows opening by themselves kept the brakes from
  working, and the car rolled off); choose goes in, the parking brake on. Leaving (back,
  "Leave", driving 8 m off) is back to the prompt at once.
- Choosing on the marker joins the lobby forming there (or opens one). The first one in
  is the hunted, all later ones hunters. The hunted can click another name to make them
  the hunted, sets the options and starts (at least one hunter). No late joining.
- Options (the hunted's): head start (10 s), time until the hunted wins (10 min),
  traffic (on), "hunters can reset" (on; R calls the rescue
  helicopter, whose time is the penalty for crashing; "to the start" was dropped at the
  user's wish, 2026-11-22; the hunted can never reset), cars ("player cars" (default) or "factory
  cars": everyone is lent the start car, factory-built, full and on fresh tires (was
  "muscle vs rally" until the other chassis went, 2026-11-26); a lent car leaves no
  trace, players get their own car back afterwards as it was), how the hunters win
  (`Catch`: "Tag them" (default) or "Stop them"; added 2026-11-22, the user: tagging is
  the objective, with one or two hunters stopping the hunted is near impossible).
- Everyone starts near the marker; hunters are held for the head start. Name tags on and
  everyone in the round on the map, whatever the server's settings.
- Hunters win when the hunted's car is under 10 km/h for 10 s, anywhere (after the head
  start), or, with "Tag them", the moment a hunter's car touches the hunted's (or the
  other way round); the hunted wins when the time runs out. As built: the server's own
  collisions between players' cars (`net::server::Contacts`, from `step_shadows`) end the
  round (`Ending::Tagged { by }`) when they're the hunted and a hunter, past the head start
  (since 2026-11-28, protocol 86; the hunter's game reported its touches before). Ghosts
  touch nothing, so cars that waited overlapping in the lobby tag only once apart.
- The hunted sees the nearest hunter's distance in the bar (from `Connection::on_map`,
  1 Hz, carried on at speed; rounded to 5/10 m, yellow under 200 m, red under 50 m). If the hunted leaves, the round ends.
- Afterwards everyone is back in the normal world at the marker, in the lobby menu (the
  next round's lobby there, if any). Fuel, tires and wear of a player's own car carry over.

As built: `traffic::Realm` (component; none = `Realm::NORMAL`) on peers and traffic cars;
`Traffic::realms` overrides the density per realm; `populate` and `step` work per realm;
the server's send loop, map and chat only within a realm, and in any realm but the normal
one tags are on and the map shows everyone. `src/events/`: `mod.rs` (list, `parse`,
markers, map marks: `MapMarks`/`MapLegend` are keyed by owner now), `hunt.rs` (rules,
`Settings`, `Outcome`, their wire), `round.rs` (`Round`, `Phase`, `Action`), `rounds.rs` (server:
`Rounds`, `run_rounds` in `ServerPlugin` between `receive` and `send`; gives and takes
only the realms it manages; one lobby per event, a round over merges into the waiting
one), `lobby.rs` (client: `arrive` asks to enter when stopped on a marker and choose is pressed, drive 8 m or
Esc leaves (a move by the server isn't driving off); `follow` follows the round's clock,
`Held` and `car::ResetRule` (the server puts the car at `online::lane_spots` near the
marker by slot, holds it, and sends a lent car and our own back as `YourCar`); `window`: lobby window and the bar at the top). Protocol 7:
`ToClient::Events`, `Round(Option<Round>)`, `Busy`, `ToServer::Event(Action)`; protocol 8
added `Settings::catch`, `Ending::Tagged`. Times are
on the server's clock (`Connection::server_time`). Shops and event markers are hidden
in a running round (`Connection::in_running_round`). Tests: `realms_see_only_themselves`,
`a_car_hunt_runs_in_a_realm_of_its_own`, `a_hunt_lends_cars_and_gives_them_back`,
`a_hunter_tags_the_hunted` (test apps have no shops plugin, so `WantsGhost` stays set
from the lobby unless a test clears it).
Not done: a round's own chat lines (who caught whom) for the server's chat.

**Races and time trials** (asked for by the user, 2026-11-22; built the same day;
grid and gates by hand since 2026-11-24, the user: the automatic gates in Baunach
weren't great): a `race` event (blue marker) has routes listed under it in the events
file, made in the race editor: `route loop|sprint NAME`, then `grid x z heading` lines
(compass degrees; up to 16; pole = nearest the first checkpoint, `race::order_grid`)
and `x z` lines, its checkpoints, **each a gate** (several routes per event; needn't
start at the marker; `events::read_routes` reads an export without a race line).
`events::resolve_route` (the server at startup, `Terrain::load`; the race editor live)
finds the way along **every** road but streams (`routes.rs`: a graph of stretches
between junctions like `traffic::network`, Dijkstra between consecutive checkpoints,
unpaved ×3 and under 3.5 m ×1.5 per metre), refusing a checkpoint over 30 m from a
road, a route turning back at one (way out against way in, cosine < −0.7 over 15 m),
shorter than 500 m, or without a grid; the line (simplified to 0.3 m, the checkpoints'
points kept), widths and `marks` (each checkpoint's index in the line) go out with
`ToClient::Events` (protocol 16). The repo's Baunach routes were removed (2026-11-24;
"Races Baunach" with them, as a race needs a route). The user's own are in `assets/events.cfg`: "Races" (−73, 2290) with the sprint "Wasserhäusle Hillclimb" and the loops "Grubenholz-Schleife" and "Geracher Dorfrunde" (2026-11-24). The old
"Baunacher Ring" points are the `RING` test route in `events/mod.rs`. Agreed with the
user:
- On the marker, choose opens a window asking: time trial (`Action::Trial`, a private round of one,
  `Game::Trial`, never merged or joined) or race (`Action::Enter`: the lobby there, the
  first in hosts and sets things; at most the route's grid spots; starts with 2+ (AI drivers count), not
  with more racers than the picked route's spots).
- Settings (`race::Settings`): route, laps (loops, 1–20, default 3; no reverse since
  the grid is by hand: a reverse race is a route of its own),
  traffic (off; not with AI drivers, below), cars collide (on; off: `net::GhostPlayers`, the client treats remote
  cars with a name tag (in a realm, players' cars) as ghosts, traffic still collides),
  racers can reset (on; R: `ResetRule::Spot`, the rescue helicopter to the last gate
  passed, right half of the road; time trials never reset, "Start again"
  (`Action::Restart`) instead), cars (`race::Cars`: "Their own cars" (default) or one
  trim of the catalogue lent to every player, as a hunt's factory cars: stock, full,
  fresh tires, their own back afterwards as it was; time trials in one's own), AI drivers
  (below).
- Running (`race.rs`: `Course` = a route with laps): each racer on their grid spot by
  slot (R before any gate goes back there), held (`Car::hold`) for `COUNTDOWN` (5 s),
  the parking brake off, in neutral (put in gear during the countdown; agreed with the
  user, 2026-11-22); the clock runs from the green light. Gates
  (`race::checkpoint_gates`): at each checkpoint's mark, facing the line's way in and
  out over 10 m averaged; a sprint's are all checkpoints (the last the finish), a loop's
  lap is the second on, then the first (passing the first from the grid is the start,
  not a gate; lap 1 includes the way there); the server judges them from the cars'
  states (`Gate::crossed`: forwards, within road half-width + 6 m, not a jump over 60 m),
  in order. "Wrong way!" only within 30 m of the line (not on the way from the grid). Standing (`Racer`:
  gates, last gate's time, laps, finished, left) goes out with the round on every gate.
  First one through: the rest have `FINISH_GRACE` (60 s); over when all are through or
  gone; results (`race::Results`) in the lobby. Leaving mid-race lists you as "Left".
- Best times: per (event, route, traffic), time trials only, a loop's laps or
  a sprint's whole way, top 10, one per name, for the session (`Rounds::best`, sent as
  `Round::best`).
- Client (`racing.rs`): the chooser, the race lobby window, the bar (countdown, lap,
  place, clock, lap times, gap to the one ahead from `EventState::gate_times`, a painted
  arrow and distance to the next gate (the font has no arrow glyphs), "Wrong way!"),
  gates on the road (two posts and a banner: next green, the two after white, the finish
  yellow), the route on the map (`map::MapLines`) and the next gate as a mark.
Tests: `a_race_runs_from_the_grid_to_the_results`, `a_time_trial_puts_its_lap_on_the_best_times`,
`ai_drivers_race_from_the_grid_to_the_results`, `a_race_has_ai_drivers_or_traffic`, `ai_drivers_are_limited_by_the_grid_and_the_server`,
`a_race_on_a_set_trim_lends_it_and_gives_the_own_cars_back`,
`the_races_routes_are_found_along_the_roads`, `race::tests`.
Not done: saving best times, rolling starts, a minimap.
**AI drivers** (agreed with the user, 2026-11-29; built the same day, the plan was
`docs/ai-drivers.md`, in git history). Agreed: races only; the same physics as players
(a full `Car` the server steps, judged at the gates like anyone's); the host decides
everything: adds and removes them, each one's car (any trim of the catalogue, stock,
full, fresh tires; a new one gets the players' trim if set, else the start car) and one
difficulty for the lobby (easy/medium/hard, a little spread per driver, no rubber
banding); players + AI within the grid's spots, a race starts with one player and one
AI driver, a player joining a full lobby takes the last AI driver's spot; made-up names
(`ai::NAMES`), marked "(AI)"; they obey the race's settings (collisions, resets);
nothing saved; at most `--ai-cars` racing at once on the server (see "Server authority").
**AI drivers or traffic** (agreed with the user, 2026-11-29; the plan for this and the
racing line was `docs/ai-line.md`, in git history): in a race they're either-or; races with players only can have traffic,
time trials, hunts and heists keep theirs. The server's word: `Settings::clamp_ai` turns
traffic off when AI drivers are left (they stay), so a lobby with them starts without
traffic in its world; the lobby greys out each (below). No protocol change (only which
values the server takes). Why: the racing line, tried in the AI drivers' first plan, was
2–3 % quicker but broke racing through traffic (a bot turning across a junction met
traffic pulling out, the wreck blocked the 5 m road, R put it back behind it); with
races either-or, the line is built for an empty road and may use both lanes.
- **The brain** (`ai.rs`, server only, no network: tests drive it as the server does).
  **The racing line** (`ai::Path`, 2026-11-29): built
  once per route by the server when its events come on the map (`rounds::Lines`,
  `build_lines` before `run_rounds`, again when `Server::events_version` changes; the
  ring ~17 ms, the user's three routes 5/11/15 ms), for the current catalogue's widest
  stock car (`ai::widest`, 0.96 m). The course's line resampled every 2 m; a sprint's
  path begins on the road its grid stands on (`run_in`: from behind the last spot to the
  start, if the grid isn't on the course; metres along count from the start, negative
  before it: the Hillclimb's grid is on a side road, and with the path starting at the
  first checkpoint every car there was "at the start" and the second rear-ended the
  first) and goes on 120 m along the road past the finish (`run_out`, both by
  `Terrain::road_from`; straight on into a field, the Merrow hit something after
  finishing); `racing_line`: a reference line (the centre smoothed, `smooth`), its
  normals, the room along each (`road_room`: within the road less the widest car and
  `LINE_MARGIN` 0.5 m of the centre line's nearby segments, so a sharp corner gets its
  full room; on the centre's own normals it got too little), offsets solved for least
  curvature (`least_curvature`: squared second differences, over-relaxed Gauss-Seidel,
  400 sweeps at 1.9, clamped; loops wrap, sprints keep their ends), then `clear` narrows
  the room by each house, tree or fence (`terrain.obstacles` at road height) nearer than
  `KEEP_OFF` 1.8 m (also halfway between points: a house's corner reached in between),
  on the side with room (the line's own if both), and it's solved again; with no room
  either side (a house's corner in the road at (510, 2786)) it may use the margin
  (`WIDE_MARGIN` 0). Per point the path also keeps the road's edges across the line
  (`edges`: `road_room` with the bare half widths, the union of the road's segments near
  it, so a junction's corner counts) and how far the houses, trees and fences leave room
  (`clear`: `clear`'s limits, those beyond the line's room too). Tried and dropped: the old push-and-smooth `clear` after the line
  (its smoothing undid much of the gain, its pushes kinked the line), margin 0.8 (more
  touches at that house, the line pinned harder), `KEEP_OFF` 2.0 (a tight kink round
  that house, the long Aldine cut into it), grip shares 0.82/0.74 (the Bothy at skill 1
  touched a fence at (60, 3159)): kept 78 %/70 %.
  `Brain::new` per bot (`Profile`: `sqrt(a_lat / k)` with a backward braking and forward
  pulling pass with what the bend leaves of the grip (friction circle, at least
  `LEFT_OVER` 30 %), from `Grip::of(setup)` × skill: 78 % of the tires' peak sideways,
  70 % braking). `Brain::prepare(&mut car)` every step (automatic gearbox; `Car::place`
  builds the car afresh after a rescue). `think(car, sense)`: the path's own bend
  (`FEED_LEAD` 0.1 s ahead) plus pure pursuit at `0.5 s × v + 3 m` (farther while the
  arc is tighter than the lock turns) less the arc it would take on the path (pursuit
  alone turned in early and cut the inside of the line's bends), yaw damping (0.12; at
  0.06 the tall Bothy weaved under braking), Stanley's cross-track term; a PI loop on the
  target speed (the turn-back limit counts only what's beyond the path's bend); throttle
  eased by body slip and by yaw rate beyond what it steers for (`YAW_EASE`: the Merrow
  spun on the power out of bends); ABS and traction control; in gear in the countdown's
  last 2 s, off a reaction time after the green; restarts a stalled engine. Skill
  (`ai::skill`) 0.78/0.88/0.96 ± 3 %, reaction 0.5/0.38/0.27 s less up to 0.12 s, hashed
  from the start time, event and slot.
- **Racecraft**: `ai::Sense { others, resets, taken }` from `server::think` (the other
  racers of its realm within `SEE` 130 m, unless ghosts or not colliding).
  Others are placed along the path (`see`); `plan` weighs nine offsets across the room
  (slower car ahead in that band within 40 m, off the racing line (offsets are from
  the path, so passing leaves the line and comes back to it), a car alongside, through
  one: 1000, the verge past a car slower than 5 m/s); following at 2 m + 0.4 s.
  **Passing is conservative** (the user's choice, 2026-11-29, after overtaking on the
  narrow routes put the Merrow on the grass): the room (`Brain::room`)
  is the road's `edges` (over 0.8 s ahead, `EDGES_TIME`; narrower as the road narrows
  20 m ahead) less the car and `SIDE_MARGIN`, within the `clear` limits (looked for
  `WALLS_TIME` 1.5 s farther at speed; the verge no farther), shut towards the line
  through bends within 30 m (`BEND_SHUTS` from 1/50 m, to the line at 1/17 m) in
  proportion to its speed up to 10 m/s (slowly round a car standing before a bend it
  opens again), the line itself always inside. Where that leaves no room beside the car
  ahead it follows. The offset moves smoothly (`SIDEWAYS_ACCEL` 4 m/s², at most
  2.5 m/s), never outside the room; beside a car with every offset through it the one
  behind holds its place and drops back (`DROP_BACK` 3 m/s); the pursuit target is kept
  on the road there (`road_at`).
  **Round a car standing in the road** (a player on pole in neutral held the bots for
  good, 2026-11-29): once a car in its way has stood `STOOD` (1 s: on the grid the one
  ahead is only pulling away), a bot that means to go round it swings out at up to
  `SWING_SPEED` (3 m/s) while two arcs `SWING` (1.5) times as wide as its lock turns,
  from where it is and how it faces (`Brain::facing`), clear it; nearer than that it
  stands and backs off straight (`Recovery::Reverse::back_to`) as far as it takes and
  `SHORT_MORE` farther, keeping `BEHIND_GAP` from a car behind (any reversing stops short
  of one, `Brain::behind`). Past a standing car the offset and the pursuit point may use
  the verge (`Brain::verge`; `VERGE` 1.5 m past the room, never past the houses, trees
  and fences), not only the plan. A conservative choice kept: it never squeezes nearer
  what stands by the road than the line's limits (tried with 0.4 m from a fence: the
  Grubenholz grid's bots got by only sometimes, backing into each other). Tried and
  dropped: the room over the whole 20 m (the
  RING pass never came), a hard limit on the offset with it (swerved into the car
  alongside), aiming where the offset will be (worse), slowing to a crawl at hairpins
  and steering in earlier (worse at the Grubenholz hairpin).
- **Recovery** (`Recovery`): stuck (under 1 m/s with throttle 3 s, half the road + 6 m
  off 5 s, facing over 110° off 3 s, or not 5 m on in 20 s) → R if the race allows
  (`Reset`; no helicopter within 1 s: backing out, no R for 10 s), else backing out
  (`Reverse` at opposite lock, longer each try; off the road again and again it aims
  farther along). Standing behind a car in its way it backs off and goes round, or backs
  off straight and waits 4 s (for a car that waits for it to make way). Facing back
  along the road (put there or spun) it turns round slowly (`TURN_SPEED` 3 m/s) in as
  many goes as it takes: facing over `TURN_BACK` against the path, it backs up at
  opposite lock when its nose comes within `TURN_EDGE` (0.3 m and its braking distance)
  of the edge, forwards again when its tail does (driving on at full lock it ran the nose
  up the bank, the light front wheel spinning on the open differential: stuck for good
  without resets).
- **Server** (`rounds.rs`, see also "Server authority"): `race::Settings::ai`
  (`AiDriver { trim }`), `ai_skill`, `cars` (`Cars::Own | Trim`: lent to the players at
  the start with `Shadow::lend`, given back by `give_back` as a hunt's factory cars); the
  lobby's `preparing` bakes any non-stock engine's maps first; `Action::Start` spawns
  each as a `Peer::bot` appended to `Round::players` (`Live::bots`), despawned once the
  round isn't running. Only running races' AI drivers count against `--ai-cars`:
  `Round::ai_room` is how many the server takes for a lobby now (the limit less those
  racing elsewhere); "Add AI driver" greys out at it, and a lobby with more can't start
  (the host is told; protocol 90).
- **Lobby** (`racing.rs`): "Cars" ("Players drive": their own cars or a trim) and "AI
  drivers" ("Add AI driver" first, greyed with the reason: the grid full, the server
  taking no more, or "Not with traffic."; "Difficulty"; per driver a trim chooser and a
  "Remove" row), the host's; read-only for the others. "Traffic" is greyed out ("Not
  with AI drivers.") while there are any. The AI rows are in a scope of their own
  (`settings_rows`), so their reason coming and going doesn't change the ids of the rows
  after it and the focus stays on "Traffic" (`racing::tests`).
- Laps of the 2.38 km RING with obstacles, flying, skill 0.78/0.88/1 (centre line before
  → racing line): Vireo B16 157.7/152.4/146.0 → 148.3/142.7/138.5 s (64 km/h at 1),
  Merrow 134.1/129.1/125.5 → 129.9/125.1/120.4 s, the rest 131–148 s (were 140–159).
  The car's side keeps 0.33–0.79 m inside the road's edge; it strays up to ~1 m off the
  line (the Merrow 2 m, at a hairpin's exit).
- Tests (`ai.rs`; those that drive need `terrain.obstacles` built, `with_obstacles`:
  `Terrain::baked` has none): `an_ai_driver_laps_the_ring` (`…_in_the_roadster`),
  `every_car_laps_the_ring` (ignored, ~3.5 min: every factory car at three skills, never
  touching a house; prints where it first touched, the closest to the edge and the most
  off the line), `the_racing_line_cuts_the_corners_within_the_road` (cost, within its
  room, clear, converged), `a_bot_put_off_the_road_or_the_wrong_way_gets_back_into_the_race`
  (`put_back`), `a_fast_bot_passes_a_slow_one_without_touching_it` (`pass`),
  `bots_get_round_a_car_standing_on_the_rings_pole` and `…_hillclimbs_pole`
  (`round_a_standing_car`, a `Racer` with `parked`: the Vireo B16 and the Merrow at 0.96
  10 m past it in 10.7 / 12.6 s on the RING, 3.9 / 8.9 s at the Hillclimb, before never;
  no contacts), the ignored `passing_and_getting_back_hold_up` (~3 min: the pass at hatch
  skills 0.55–0.65 against 0.9–1, the recoveries at four spots round the RING and three
  skills, with and without resets, and the standing car (Merrow, Bothy, Vireo on pole,
  other pairs behind) on the RING and every user route: 53 of 53 hold, 2026-11-29; the
  RING 9–19 s, the Hillclimb 4–10 s; before the turn on the road 2 of 32 recoveries never
  got back),
  `thinking_costs_little_with_a_full_grid_around` (1.8 µs a think with the 15 others
  of a full grid around);
  in `net/mod.rs` the race tests above and `a_full_grid_costs` (see "Server authority").
- Shot of the user's Hillclimb (`PLACE_EXACT=1 PLACE="-73,2290,150"`, the "Races"
  marker; since 2026-11-29 the `TAPS` below need `Enter@194;` first, the marker waiting
  for choose; "Cars collide" off, as when it was taken the player on pole blocked the bots;
  with it on they now get round in the test, not shot yet),
  `CAMAT="-2467,-2412,22,14"` over the first corner (the side road into the lane),
  `TAPS="ArrowDown@200;Enter@204;ArrowDown@216;ArrowDown@220;Enter@224;Enter@228;ArrowDown@232;ArrowRight@234;ArrowDown@236;ArrowDown@238;ArrowDown@240;ArrowDown@242;ArrowDown@244;ArrowDown@246;ArrowLeft@250"`
  then `ArrowUp` every 2 frames 252–270 and `Enter@274` (two AI drivers, hard, collide
  off, start), 348 frames: the two (see-through) turning into the lane across the
  junction's paving. The lobby opens with the focus on "Leave".
- Shot (`assets/events.cfg` with the RING race added, not committed; `Enter@194;` first
  since 2026-11-29):
  `PLACE_EXACT=1 PLACE="-62,2280,150" CARCAM="-7,4,6,-8"
  TAPS="ArrowDown@200;Enter@204;ArrowDown@220;Enter@224;Enter@228;ArrowDown@232;ArrowDown@234;ArrowRight@236;ArrowDown@240;ArrowRight@242;ArrowRight@244;ArrowRight@246;ArrowUp@250;ArrowUp@252;ArrowUp@254;Enter@258"`
  with `ArrowDown@216` and `ArrowUp@256` added (the Cars row), 266 frames: two AI
  drivers at hard on the grid behind the player; `CARCAM="-5,6,-12,2"`, 360 frames: one
  goes by the player's car on pole. The server runs on real time while a shot renders
  slowly (180 frames were 46 s): shoot a few frames after the start.
- **The user's routes** (2026-11-29): tests
  `ai_drivers_climb_the_wasserhaeusle_hillclimb`, `…_lap_the_grubenholz_schleife`,
  `…_lap_the_geracher_dorfrunde` (the Vireo B16 and the Merrow R80 at 0.96 from the grid
  of the embedded list, raced as the server does, resets and collisions on, the
  Hillclimb to the finish, the loops two laps; `drive_route` prints laps, the side's
  closest to the road's edge, steps with the middle off the road's surface (junction
  paving counts as road), touches, stuck/rescues, contacts; none touch anything or
  leave the road but at hairpins tighter than the lock turns) and the ignored
  `every_car_drives_the_users_routes` (every factory car at 0.78/0.88/1 alone, ~4.5 min,
  all 81 clean: no touches, nothing stuck). Times at skill 1: Hillclimb (1064 m) 55.8 s
  (Merrow) to 64.9 s (Bothy, Vireo B16 64.7); Grubenholz-Schleife (1652 m) flying laps
  78.8 s (Merrow) to 87.6 (Aldine K20), Vireo B16 87.2; Geracher Dorfrunde (2239 m)
  106.1 s (Merrow) to 121.1 (Vireo B16). The Hillclimb is a 2.8 m lane: the side runs
  up to ~0.1 m over the edge; elsewhere 0.15–0.6 m inside. RING unchanged (Vireo
  138.4 s, Merrow 119.9 s flying; every car still 0 touches).
- **A problem of the user's route** (tell the user; the file is theirs): the
  Grubenholz-Schleife turns back 150° at the junction near (−3291, −1511), from the
  westbound road onto the 2.8 m lane north-east (just before its checkpoint at
  (−3286.3, −1519.8)): tighter than any car's lock turns within the lane, so every car
  runs 1.5–4.7 m wide onto the grass there (the test keeps it apart, "at hairpins"),
  and the Merrow coming in slowly behind another car once stuck on the bank and needed
  R. Moving that checkpoint, or routing the loop the other way there, would fix it.
- Not done: on the loops' grids (Grubenholz-Schleife, Geracher Dorfrunde) the fences and
  houses leave no room beside a car standing on pole (within the line's `KEEP_OFF`), so
  the bots wait behind it, and R before the first gate puts them back on their grid
  spots: they wait until it moves; off a 3.5 m embankment without resets it
  never gets back; offsets are assumed
  constant along the path (rough in junction turns); grip shares not retuned (kept
  0.78/0.70).

**Heists** (asked for by the user, 2026-11-28; the plan was `docs/heist.md`, in git
history). Milestones 1–7 and 4b (all of it) (the parents' free car, see "Without a car" in `src/garage/CLAUDE.md`) built: a `heist` event (gold marker, "Bank") has `escape x z` lines under it (`Event::escapes`,
sent with the events, protocol 74; `resolve` refuses one over 30 m from a paved road).
The repo's: "Kreditkasse Reckendorf" (−1294, −869), in the street in front of the real
Raiffeisen bank's building (OSM: "VR Bank Bamberg eG", centroid (−1297, −878)); escape
points (−1270, −2445) 1.6 km north, (−3649, −1761) 2.5 km west (both on narrow asphalt
lanes), (−299, 1669) 2.7 km south on the road towards Baunach (until 2026-11-28 (1340,
955) south-east, whose roads milestone 5 found cut off from the bank's); `resolve` also
refuses an escape point whose nearest traffic lane (within 1 km, as a roadblock's way
ends) can't be driven to from the bank's (`police::reachable`).
- Choosing on the marker sends `Action::Enter` like a hunt's; for a heist that always
  opens a private round of one (`Live::open` is false, as for a time trial). No
  `Action::Heist` of its own (the plan had one; Enter was enough).
- `heist.rs`: `Settings { loot }` (whole €, one of `LOOT`, 2 000 to 250 000; `clamped`
  takes the nearest step), `heat` (1 up to 10 000 €, 2 to 30 000, 3 to 70 000, 4 to
  150 000, 5 above), `pick_escape` (escapes ordered by distance from the bank, the
  heat's share of the way along picks one of two neighbours by the server's roll),
  `Outcome { robber, loot, ending: Escaped(s) | Left }`. `Game::Heist`, `Play::Heist {
  escape, escorted }` (index among the event's), `Outcome::Heist`; `Round::escape(events)`.
- Running: in a realm of its own with traffic (always), the car by the bank
  (`start_spot` = `marker_spot`), not held, R never. The robber gets there when their
  car is within `ESCAPE_RANGE` (8 m) of the escape point and slower than 10 km/h; the
  escort flies them to the garage park (below), where the loot is paid
  (`Server::reward`: `Peer::pay` with the account, and `stash::tell`). Leaving (Esc, "Give up", the central menu's "Give up the heist", or
  leaving the server) is a bust (below), nothing paid. **Cooldown** (milestone 7): one
  heist per player every `heist::COOLDOWN` (10 min) from its start, by name, for the
  session (`Rounds::robbed`); `Settings::ready` (the server's clock, whole s; the
  server's word, kept whatever the robber sends) tells the window, which shows the wait
  and greys out "Rob the bank"; `Action::Start` is refused before then (protocol 81).
  **The chat line** (milestone 7): `end_heist` puts `heist::Outcome::news` ("Anna got
  away with 70 000 €", "… was busted with …", "… gave up a heist") on `Live::news`,
  sent to everyone in every world from `SERVER` (with the server's chat on), taken
  before a round left empty goes. **Police on the map** (milestone 7,
  `getaway::show_police`): while our heist runs (not escorted), every remote car with
  `Looks::police` (the server sends them like any car, ~600 m) is a blue mark
  (`MapMarks` key `police`, legend "Police"). Sirens: see `src/audio/CLAUDE.md`. Tests:
  the heist test (the chat line, robbing again refused), `a_siren_wails_in_two_tones`.
  Shots: heat 5 robbed (below) with `TAPS="…;KeyM@250"`, 262 frames: the police closing
  in on the map.
- Client (`getaway.rs`): the window on the marker (Take: the loot steps; the heat, in
  colours from yellow to red; "Rob the bank" = `Action::Start`; Leave; the wallet), the
  bar while it runs (loot, clock, heat, arrow and distance to the escape point, "Stop
  here!" within 8 m, "Give up"; `racing::Line` shared), the escape point as a green
  marker on the road and on the map ("Escape", `MapMarks` key `heist`).
- **The bank scene** (milestone 6, `bank.rs`, `BankPlugin`): up while we're in a heist's
  lobby (`waiting`: our round a heist, `Phase::Lobby`) with a driven car, so the
  window above sits on it and "Rob the bank" (the round running) or leaving closes it;
  `Away` and the engine hushed meanwhile, like the shops' scenes. 280 m under the
  marker: a hall 16 × 14 m in two shades of stone tiles, counters with glass screens,
  tellers' screens and chairs along the left wall (x < 0; the camera looks along +z
  from the front corner at +x, so that's on screen right), papers behind them, the
  vault's doorway at the back in a steel ring, its round door swung open on its hinge
  (bolts, wheel), the vault behind (deposit boxes on three walls, a fifth pulled out and
  empty, a rack with a few bundles left), the alarm light over the doorway (a red dome,
  `Beacon`: two red spot lights turning at `BEACON_TURN`), a burst bag by the vault, 260
  banknotes (five colours) from the vault to the trolley, a customer's chair knocked
  over, benches, two pillars, the bank's name on a sign (egui-painted, `sign`). The bags
  on the trolley follow the loot (`BAGS` by `LOOT`'s step: 1 to 16, `ON_TROLLEY` 12, the
  rest on the floor; rebuilt when it changes). Drag swings the camera (±0.9 rad), the
  wheel zooms. Shots: `PLACE_EXACT=1 PLACE="-1294,-869,150"`, 240 frames, is the scene
  (`ArrowRight@191` … `@198` before 250 for the most bags); robbing it as below.
- Tests: `a_heist_runs_in_a_realm_of_its_own_and_pays_the_loot`, `heist::tests`,
  `rounds_come_through`, `the_list_reads`, `every_event_is_on_paved_ground` (also
  resolves the repo's list: the escape points by roads).
- **The getaway** (milestone 2): the escort helicopter (`Live::heli`, a `heli::Chase`
  over the escape point, sent as `ToClient::Heli` like the hunt's and drawn by
  `follow_the_hunt`, seen from anywhere) waits there. Stopped on it, the server sets
  `Play::Heist { escorted: true }` (`Round::escorted`; the bar hides, the server's
  notice says "Got away!"; no giving up, the server ignores `Leave` then and the menu
  and `lobby::leave` offer none) and `Shadow::escort` has the car: `Rescue::escort`
  comes down from where the escort hovered (no fly-in speed), holds on whoever's at the
  wheel (`driver_away`), carries it to the nearest garage park's marker (`shops::kerb`
  of its point; the special rescue's carry, at most `LONGEST_CARRY`). Set down (the
  server no longer has the car; or `ESCORT_GRACE` after, had it never been taken: then
  put there at once), the loot is paid, the heist ends `Escaped` (timed to the escape
  point), the robber is out of the round where they are (`Rounds::started` dropped, so
  not moved back to the bank; the game skips its move back too) and told
  `ToClient::IntoShop { shop, said }` (protocol 75, generic): `Connection::into_shop`,
  taken by `shops::arrive` once the car is ours again and stopped on that marker
  (`INTO_SHOP_WAIT` 10 s), in with `AtShop::said` (top of the shop's window and the
  hall's) and `straight_in` (the garage park goes into the hall). Without a garage park
  the loot is paid at once, back at the bank, as in milestone 1. Leaving the server
  mid-carry loses the loot. Tests: `a_heist_gets_away_by_helicopter_to_the_garage_park`,
  `an_escort_carries_the_car_a_long_way`.
- **Police** (milestone 3): `Traffic::police` per realm (a `traffic::Force`, heat's since
  milestone 5, below), `traffic::Wanted` on the robber's peer
  entity (`Peer::wanted`, until the escort has them). `src/traffic/police.rs`:
  `dispatch` (after `populate`, which leaves police out) keeps `Force::cars` driving, spawned on
  the roads 300–500 m from the target and no nearer anyone in the realm, gone past
  `DESPAWN` from target and players or when the realm wants none; each knows its target
  (the server's car, `Visitor`, else the peer's `Transform`). A `Pursuit` beside the
  traffic `Driver`: `plan` (A* by the stretches' times at their limits over `Lanes`, a
  grid of lane samples every 5 m, every `REPLAN` 1 s; a U-turn on the spot when the way
  round is over `TURN_COST` 6 s quicker), on the lanes `drive` with `Force::keen` × the
  limit (`KEEN` 1.3 by default), bends at 5 m/s², braking planned at 5, pulling 3.5, slowing for the route's end,
  passing a slower car within 45 m on the other lane while it's clear 90 m ahead
  (`shift`); within `AIM_RANGE` 40 m of the target (or at the route's end) off the lanes
  (`drive_loose`, a bicycle steered no tighter than the grip allows): even-numbered
  ones aim at the car (shoving at +1.5 m/s once there), `Pursuit::cuts_off` ones (one in `Force::cut_off_every`) 9 m ahead of it; back
  to the roads past 70 m; a house or tree in the way stops it and it backs away 1.5 s,
  back to the roads after three such stops lately. `police::knock`: past
  `KNOCK_OUT` (6 m/s Δv) the drive ends, else it's slowed. Drawn by `src/livery.rs`
  (`LiveryPlugin` in `CorePlugin`, `Looks::police`, protocol 76): a light bar on the
  roof flashing blue, two flashes a side in turn (`lit`), brighter in the dark, and a
  blue band over the doors with "POLICE" (Ubuntu Medium through ab_glyph). Tests:
  `traffic::police::tests` (a car parked 1 km away reached in 86 s, police only in the
  realm that wants them, a light knock taken, a hard one not), the heist test (the
  realm's police and `Wanted`, gone once it's over). Shots: rob it (below) and wait at
  the bank, `POLICE=1 TRAFFICCAM="9,2.5,0"` (the shot tool's traffic camera on police
  only), 700 frames. Not done: traffic pulling over, police tuned by playing.
- **Heat** (milestone 5): `heist::LEVELS` (`Level`: cars 2/3/5/7/10, join 25/20/15/10/5 s,
  over the limit +20/35/50/70/90 %, one in 2 cutting off (heat 5: one in 3), roadblocks
  from heat 3, the helicopter from heat 4), `heist::force(heat, escape)` makes the
  `Force` set at the start (`Force::join`: `dispatch` and `roadblocks` wait that long
  from when the realm first wants police). Lost police (crashed out, or 700 m from
  everyone) are replaced `REPLACE` (20 s) after once the force was whole. Without the
  helicopter (`Force::informed`) a police car farther than `KNOW_RANGE` (400 m) from the
  robber aims at where they were `LAG` (5 s) ago (`Dispatch::trails`). **Roadblocks**
  (`police::roadblocks`, after `dispatch`; `Force::roadblocks` = the escape point): one
  at a time, `BLOCK_AHEAD` (380 m) along the quickest way (`police::way`: to the traffic
  lane nearest the escape point within 1 km, which the server checks is joined to the
  bank's) if that's 250 m from the robber and anyone
  in the realm in a straight line and 150 m short of the end; two cars across the road
  (three from 7 m wide), skewed 20°, lights flashing, parked (`Pursuit::post`: `step`
  leaves them, zeroing what a knock gave them; a knock over `KNOCK_OUT` makes them
  crashed police); cleared once the robber came within 30 m and is 120 m off again (or
  620 m off), the next `BLOCK_GAP` (15 s) after. A roadblock's car busts like any.
  **The police helicopter** (heat 4 on, from the join): `Live::police_heli`, a `Chase`
  over the robber's state, sent as `ToClient::PoliceHeli` (protocol 80) 15/s to the
  round, drawn by `follow_the_hunt` (`Overhead::Police`, `Heli::police`: white with a
  blue stripe, blue beacons), gone once the escort has them. Tests:
  `traffic::police::tests` (`at_heat_one_a_steady_drive_gets_away`,
  `at_heat_five_stopping_halfway_is_busted` (busted 7 s after stopping; prints the cost:
  ~0.29 ms a 1/30 s frame with ten police), `roadblocks_stand_on_the_way_ahead`: the
  robber a `Visitor` moved along the way from the repo's bank at 60 km/h, busted as the
  server does), `a_hot_heist_has_the_police_helicopter_over_the_robber`. Shots: heat 5
  (`ArrowRight@191` … `@198`, then rob it) and `HELICAM="-70,8,-70"`, 290 frames: a police
  car by the bank, the helicopter (behind the bar there). Not shot yet: a roadblock.
- **Busted** (milestone 4): the robber's car (as `present` has it: the server's)
  slower than `BUST_SPEED` (10 km/h) with a police car of the realm within `BUST_RANGE`
  (12 m; not one knocked out: `TrafficCar::crashed`, set by `traffic::crash`) is
  cornered, `Play::Heist::cornered` (the server's clock, protocol 78; `Round::cornered`),
  the bar showing a blue meter filling to `BUST_TIME` (5 s; "Police! Get moving"); held
  that long, `Ending::Busted { after, gave_up: false }` (`Left` is gone: giving up,
  leaving the round or the server is `Busted { gave_up: true }`). A wrecked or stalled
  car is slow like any other. `Server::bust`: `stash::impound` (the car and its trunk
  into `Owned::impounded`, saved at once with an account), then `Peer::send_home`, the
  garage park nearest where they were: `ToClient::Carless { garage, said }` (the
  outcome). Out of the round where they are (not moved back to the bank). A robber
  gone from the server mid-heist (`Peer::wanted`) is impounded in `receive` before
  their belongings are saved. Without a garage park nothing is impounded (there's
  nowhere to be without a car): back at the bank as before. The game: see "Without a
  car" in `src/net/CLAUDE.md` and the hall in `src/garage/CLAUDE.md`; `lobby::follow`
  doesn't move a car-less (or escorted) robber's car back. Test:
  `a_busted_robber_loses_the_car_and_drives_out_of_the_garage` (cornered by a
  `TrafficCar::police_standing`, busted, impounded, still there after 35 s, back from
  the database without a car, out in the garage's car at the garage park; Ben gives up:
  impounded, empty garage). Shots: rob it and wait at the bank (`TAPS` above): the
  police bust the car about 40 s into the heist on the server's real clock (frame 340
  already shows the hall without a car; the meter wasn't caught in a shot yet).
- Shots: `PLACE_EXACT=1 PLACE="-1294,-869,150"` (`Enter@190` opens the window, 220 frames),
  then `TAPS="Enter@190;ArrowDown@200;Enter@204"` robs it (the bar). The getaway at heat 5 (always
  the south one): `ArrowRight@191` … `@198` (eight steps to 250 000 €)
  before those taps, `PLACE="-1294,-869,150;-299,1669,240"`; lifted at frame 275
  (`HELICAM="-30,10,-25"`), in the garage park's hall by 420.

**Race editor** (asked for by the user, 2026-11-24, instead of recording a route while
driving; `src/race_editor/`, `src/bin/races.rs`, `cargo run --bin races [FILE]`): the
map editor's fly camera (`editor::camera`, 3× as fast: `SpeedScale`; Shift+wheel no longer sets its speed) and
ground hit (`editor::overlay::ground_hit`), no cars. `mod.rs`: `Draft` (the `Plan`:
looped, grid in placement order, checkpoints; undo/redo of whole plans, `touch` while
dragging/turning and `commit` at the end, `change_merged` for wheel notches; the route
found again at most every 0.1 s by `resolve_route` on a `RoadGraph` built at startup;
`text` = the export: comment, commented `race` line at pole, `Route::text`). `edit.rs`
(G grid tool: click places a box of the biggest car's body box, `show::CarBox`, turning
to face the pointer until the next click, Esc calls it off; click on a spot's disc or
box turns it again; Shift+wheel 1°; C checkpoint tool: click appends, Ctrl+click
inserts into the nearest leg of the found line (straight legs while none), a click on
the first checkpoint's disc loops; discs drag (4 px makes a drag); Delete removes what's
under the pointer; Ctrl+Z/Y). `show.rs` (boxes red where they overlap, arrows, discs,
gates via `racing::spawn_gate` (start green, finish yellow), the line as gizmos, red
straight lines while not found, egui labels, map lines and marks). `panel.rs` (window;
Open and Export dialogs asking a file name in the working directory, `.cfg` added,
asking before overwriting). Shots: `BIN=races` (unstrip hooks `EditorShotPlugin`; keys
`KeyG`/`KeyC` in `EDITKEYS`); a road at a village: `EDITCAM="-2965,-1972,28,-153,-62"`
runs up the screen through x 600–660 (`CLICK="600,520,30;600,380,40"` places a spot
facing up it). Nothing of it tried with a real mouse yet.
