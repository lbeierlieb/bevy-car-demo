# Reference: events, races and the race editor

Reference for the notes in `src/events/CLAUDE.md`, read the section a task needs: the
ignored long test runs, which of them print laps and times to compare before and after a
change, and how a bot drives in detail (before changing `ai.rs`'s driving).

## The long runs (ignored tests)

Run one with `-- --ignored --nocapture` (the command in the root note's "Sandbox
workflow"). Everything else runs in the normal test run and is found by name.

- `measure_routes` (`ai.rs`): chosen cars (`AI_CARS`, chassis names) at a skill
  (`AI_SKILL`) alone on chosen routes (`AI_ROUTES`, parts of names; `RING` for the test
  ring), printing each line's build time, a reference car's time on it and on the line
  kept on the road, and how each car went; asserts nothing. `AI_CUT=0` drives the line
  kept on the road, `AI_TOGETHER=1` races the cars against each other; the test's
  comment has the rest. All routes with two cars: ~3 min.
- `every_car_laps_the_ring` (`ai.rs`, ~8 min): every trim at three skills of its own
  (written in the test, not the difficulties') round the RING, printing laps; the checks of
  every route test (every lap, no touch, never stuck or rescued, the car's middle never
  past the ground the line may use), all runs made before it names those that failed. The
  only run of the Merrow at skill 1 there.
- `every_car_drives_the_users_routes` (`ai.rs`): the same checks on each of the user's
  routes in `assets/events.cfg`, for every chassis with each of its engines, not every
  trim. Over an hour: `measure_routes` in several processes side by side is quicker.
- `passing_and_getting_back_hold_up` (`ai.rs`, ~3 min): the pass, the recoveries and the
  standing cars again and again with skills and spots varied; prints how many held, and
  fails if any didn't: some don't (the backlog).
- `thinking_costs_little_with_a_full_grid_around` (`ai.rs`): what a bot's step costs; a
  wall-clock bound, so run it alone on an idle machine.
- `measure_tours` (`ai/roam/tests.rs`, ~2 min with six seeds): roaming cars from place to place, near (a
  village) and far, printing how many places were reached, which trips weren't clean and why, and
  the time taken against the time reckoned. `ROAM_CARS`, `ROAM_SEEDS`, `ROAM_SEED`; `ROAM_DUMP=1`
  prints how the car came to each touch and each time it got stuck.
- `measure_odd_starts` (same file): starts on lots, in gardens, against walls, in dead ends, across
  lanes.
- `measure_seven` (same file): seven at once with goals that keep changing, on threads
  (`ROAM_THREADS`, 0: inline), what their steps cost; `ROAM_VILLAGE=1` inside Infected's fence.
- `measure_against_racers` (same file): a race's route given as the way, against a race's driver
  alone on it, and against the time reckoned. `ROAM_ROUTES`, `ROAM_CARS`, `ROAM_RAIN=1`.
- `measure_infected` (`ai/infected/tests.rs`, ~6 min with the defaults): whole rounds of Infected from the
  lot with 2, 4 and 8 different AI cars, printing when each was caught, the clean's wins, how often
  cars were stuck, called the helicopter, had their engine cut, touched something, and for how
  long chasers drove close behind each other. `TAG_ROUNDS`, `TAG_CARS`, `TAG_SEED` (one round);
  `TAG_TRACE=60` prints what every car does so often (steps); `TAG_THREADS=1` has the desk on
  threads, for what a step costs.
- `measure_chases` (same file): one chaser after one car, equal, quicker and slower, and three after
  one, from anywhere in the area.
- `measure_hunts` (`ai/hunt/tests.rs`, the whole matrix over half an hour): hunts from parking lots
  all over the map (the repo's first) by both rules with 1, 3 and 7 hunters after one that flees
  as an AI car does, one that drives from place to place, and (by "Tag them", without the ten seconds'
  rule) one that stands (on a road, beside it, out of reach), with equal, quicker and slower cars. It prints when each was caught, how far off the
  nearest hunter was on average, how often hunters were stuck, called the helicopter, lost their engine
  or touched something, and what a step's thinking costs. `HUNT_CARS`, `HUNT_PREY`, `HUNT_RULE`, `HUNT_PACE`, `HUNT_PLACE` narrow
  it, `HUNT_ROUNDS` sets how many of each, `HUNT_LINES=1` prints a line each; `TAG_TRACE` as in `measure_infected`.
- `measure_hunted` (`ai/hunted/tests.rs`, the whole matrix over half an hour): hunts after an AI car
  that gets away as in the game, from the lot as the server starts them: how it was caught (tagged, boxed
  in, slow by itself), how long it was slow, its cuts and touches. `HUNT_CARS`, `HUNT_RULE`, `HUNT_PACE`,
  `HUNT_PLACE`, `HUNT_ROUNDS` and `HUNT_LINES` as above; `HUNT_BY=ai|player`: AI hunters or ones that just follow it, as a
  person might; `HUNT_SIMPLE=1`: the simple way to flee, to compare; `HUNT_WHY=1` with `TAG_TRACE`
  prints what it thinks of its ways.
- Any of the hunts' and Infected's runs with `TAG_TRAFFIC=30` has so much traffic round each car
  (`traffic::bench`, the server's own systems, repeatable) and adds to each round's line the hits into
  traffic, those that cut an engine (wrecks), the longest wait behind some (queue) and the longest a
  traffic car stood because of an AI car (holding); `TAG_HITS=1` prints each hit with what the car did in the seconds
  before, each traffic car held for long and each rescue.
- `measure_time_among_traffic` (`ai/traffic/tests.rs`): the same ways with and without traffic
  (`WAYS`, `CARS`): how much longer they take, and doing what the time goes.
- `look_at_a_drive` (`ai/roam/tests.rs`): one drive (`ROAM_FROM`, `ROAM_TO`, `ROAM_CAR`), with
  `ROAM_TRACE` a line of what it does four times a second.
- `a_full_grid_costs` (`net/tests/race.rs`): prints what a server step costs with full
  grids racing (`GRID_SECONDS` sets how long).
- `every_car_runs_the_quarter_mile` (`dragster.rs`, ~35 s): every trim at three
  difficulties down the repo's strip, printing the slips.

In the normal run, the per-route tests print what `drive_route` measures:
`an_ai_driver_laps_the_ring`, `ai_drivers_climb_the_wasserhaeusle_hillclimb`,
`ai_drivers_lap_the_grubenholz_schleife`, `ai_drivers_lap_the_geracher_dorfrunde`; the
pass is `a_fast_bot_passes_a_slow_one_without_touching_it`;
`the_racing_line_leaves_the_road_where_that_is_quicker` prints every line's build time
and how far it leaves the road. How far a car strays from its line over 20 m/s is the last
column of `measure_routes`; top speed isn't measured (`AI_TRACE` prints chosen cars').

## Laps and times to compare

No tables are kept: run the printing test before and after a change and compare.

- The AI's laps: `measure_routes` with `AI_CARS` for the cars, `AI_CUT=0` for the line kept
  on the road (slower by a few percent on the loops, little on the sprints and the
  motorways), `AI_TOGETHER=1` for a full grid (no more cars than the route's grid has
  spots, as in the game: the RING's three).
- The drag AI's times: `every_car_runs_the_quarter_mile`. An automatic's only difference
  between the difficulties is the reaction.
- The lines' build: `the_racing_line_leaves_the_road_where_that_is_quicker`; a bot's step:
  `thinking_costs_little_with_a_full_grid_around`; a server step with a grid racing:
  `a_full_grid_costs`.

## AI drivers: how a bot drives

All of it is `ai.rs`; the constants named here are at its top and before `Recovery`.

- **Speed** (`Profile`, made in `Brain::new` per bot; `speeds`): `sqrt(a_lat / k)` along
  the path, then a backward pass for braking and a forward one for pulling, each with
  what the bend leaves of the grip (a friction circle, at least `LEFT_OVER`). The grip is
  `Grip::of(setup)` × skill × a share (`LATERAL_SHARE` of the tires' peak sideways,
  `BRAKING_SHARE` braking) × what the ground under the line gives of asphalt's
  (`Going::hold`: a gravel or dirt road's own, grass where the line cuts a corner).
  Distances are those between the line's points as they are (nearer each other inside
  a cut), pulling away is less what soft ground takes (`Going::drag`), and off the road
  the ground's humps cap the speed (`Going::most`). `Grip` is the same at every speed
  (no downforce). A PI loop holds the target speed; the brain's own limits (the turn
  back to the line, the corners ahead at an offset) count the ground's grip too.
- **Steering** (`Brain::think(car, sense)`): the path's own bend a little ahead
  (`FEED_LEAD`), plus pure pursuit at `LOOK_TIME` × speed + `LOOK_LEAST` (farther while
  the arc is tighter than the lock turns) less the arc it would take on the path
  (pursuit alone cut the inside of bends), yaw damping (`YAW_DAMPING`; half of it let
  the tall Bothy weave under braking) and Stanley's cross-track term, counted where the
  car will be `DRIFT_LEAD` ahead at the speed it moves across the path less the
  offset's (without it, moving out to pass, the Bothy ran on a metre past its offset
  into a fence). What that term adds up to over `TRIM_TIME` stays in the wheel
  (`Brain::trim`): in a motorway's long bends the tires' slip kept a car up to a metre and a
  half outside its offset, into the fence beside it. Only at motorway speeds (`TRIM_FROM`) and not
  while the offset moves: slower, a car braking into a bend with that wheel held spun.
- **Pedals and gears**: the throttle is eased by body slip and by yaw rate beyond what
  it steers for (`YAW_EASE`: the Merrow spun on the power); ABS and traction control
  on. `Brain::prepare(&mut car)` every step (the robot clutch; an automatic's lever in
  D; `Car::place` builds the car afresh after a rescue). Shift presses for the start and
  for backing out come from `Drivetrain::presses_to_race` and `presses_to` (a dual-clutch
  gearbox races in S (user's decision), a converter automatic in D; the lever goes N → R by
  shifting up). In gear in the countdown's last `IN_GEAR_BEFORE`, off a reaction time
  after the green; it restarts a stalled engine.
- **Skill and reaction** (`ai::skill`, `DIFFICULTY`): with a small spread,
  hashed from the start time, event and slot.
- **Racecraft**: `ai::Sense { others, resets, taken }` comes from `server::think` (the
  other racers of its realm within `SEE`, unless ghosts or not colliding). Others are
  placed along the path (`see`); `plan` weighs `OFFSETS` offsets across the room by cost
  (a slower car ahead in that band, being off the racing line, a car alongside, going
  through one, the verge past a slow car); it follows at `FOLLOW_GAP` + `FOLLOW_TIME`.
  - **Passing is conservative** (user's decision, after overtaking on narrow routes put
    cars on the grass). The room (`Brain::room`) is the road's `edges` a little ahead
    (`EDGES_TIME`) less the car and `SIDE_MARGIN`; where they close in farther ahead
    (within `NARROWS_TIME`), no farther out than the offset can come back from by then
    (`across`, the car following it `FOLLOWS_LATE`: a room that shut only 20 m ahead
    snapped the offsets of cars two abreast onto the line and they collided); within the
    obstacle limits (looked for `ROOM_AHEAD` and `WALLS_TIME` farther), and
    shut towards the line through bends ahead (`BEND_SHUTS`) in proportion to speed; the
    line itself is always inside. No room beside the car ahead: it follows. The offset
    moves smoothly (`SIDEWAYS`, `SIDEWAYS_ACCEL`), never outside the room. Beside a car
    with every offset through it, the one behind drops back (`DROP_BACK`); so it does
    at speed (from `CLEARANCE_SPEED`) where the road within `MERGE_TIME` has no room for
    both (`Room::narrowest`: the merge into a lane; not slower, or cars side by side on
    a grid wait for each other and back off). The pursuit
    target is kept on the road (`road_at`).
  - **Round a car standing in the road**: once a car in its way has stood `STOOD`, a bot
    swings out slowly (`SWING_SPEED`) if two arcs `SWING` times as wide as its lock
    turns, from where it is and how it faces (`Brain::facing`), clear it (or would, but
    for `SHORT_LEAST`: standing there it waited, then backed out at lock into a house).
    Nearer than that it backs off straight (`Recovery::Reverse::back_to`) as far as it takes and
    `SHORT_MORE` farther, keeping `BEHIND_GAP` from a car behind (any reversing stops
    short of one, `Brain::behind`), until `NO_PROGRESS` counts it stuck. A car rolling back
    slowly (out of gear on a slope, as on the Rattelsdorf grid) counts as standing
    (`Seen::stands`). Past a standing car the offset and pursuit point may
    use the verge (`Brain::verge`, `VERGE` past the room, never past houses, trees,
    fences).
  - Tried and dropped (don't retry without a reason):
    - squeezing nearer roadside obstacles than the line's limits (0.4 m from a fence):
      bots backed into each other;
    - the room taken over the whole 20 m ahead, and a hard offset limit with it;
    - aiming where the offset will be;
    - crawling at hairpins and steering in earlier;
    - seeking the tow: on a straight (the profile no lower for 4–8 s at its speed), the
      nearest car ahead within 40 m going about as fast lined up behind (out of its wake
      costing 1, followed at 0.15–0.25 s instead of `FOLLOW_TIME`), pulling out to pass
      when within 3 m of that gap, easing off or with the straight running out: eight
      cars on Autobahn Kurz were no quicker (most 1–4 s slower), passed no more often,
      and touched each other where they hadn't (and the Merrow a fence, once). The
      tow is worth only a few percent of drag at the gaps they follow at.
- **Recovery** (`Recovery`): stuck means slow with throttle for `SLOW_TIME`, far off the
  road for `OFF_TIME`, facing back for `WRONG_TIME`, or no `PROGRESS` in `NO_PROGRESS`.
  Then R if the race allows (`Reset`; if no helicopter comes within `RESET_WAIT` it
  backs out and doesn't ask again for `NO_RESET`), else backing out (`Reverse` at
  opposite lock, longer each try; off the road again and again it aims farther along).
  Standing behind a car in its way it backs off and goes round, or backs off straight
  and waits `BLOCKED_WAIT`. Facing back along the road (over `TURN_BACK` against the
  path) it turns round slowly (`TURN_SPEED`) in as many goes as it takes: it backs up at
  opposite lock when its nose comes within `TURN_EDGE` plus its braking distance of the
  edge, and goes forwards again when its tail does (at full lock only, the nose ran up
  the bank and the light front wheel spun on the open diff).

## AI drivers on their way at will: how it drives

`ai/roam.rs`, with `ai/net.rs` (roads, times), `ai/manoeuvre.rs` (slow moves), `ai/lock.rs`.

- **The way** (`Ask::way`): from where the kept part of its line ends, leg by leg by
  `ToPlace::next`, for as long as it takes to stop and some more. Turning round in the road is
  one of the choices, where it saves enough.
- **The line** (`Ask::line`): the first points are the old line's (`Begin`), as far as the car
  will have driven by the time it takes it up, and farther where the way is unchanged; then the
  racing line of the new stretch. It's made anew every `AGAIN` steps, and `SOON` after a new want.
  A line that would ask for harder braking than the car has is thrown away with the turn that asks
  for it, and the next way tried (`TRIES`).
- **Loose ground**: on gas its driven wheels spin on dirt and grass; the gas comes in from hardly any
  and lets go when a wheel spins (`Foot`), for moves always, on a line once it has dug in.
- **Moves** (`plan`): a hybrid search over the ground within `REACH` of the car, its box
  against what stands there, slopes and twisted ground costed by what the driven wheels can pull.
  It ends on a road facing a way on, straight and with room ahead. The search is capped
  (places looked at), so its cost is bounded.
- Tight turns between narrow tracks count as turning round (`TIGHTEST`, `TURN_ROUND`), so ways
  over the roads are preferred.
- Tried and dropped: planning within a step (up to half a second); a fixed gas for moves
  (spins on grass or doesn't move on a slope); ruling out ways that turn round soon after the start
  (starts by a motorway's ramp had none left: it costs `LATER` instead).
