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
- `measure_restless` (same file, ~2 min with 24 seeds): cars that want elsewhere every few seconds, outside
  and inside the fence, over many places: how many went without trouble, and each trouble. For any
  change to the slow moves: `it_goes_elsewhere_at_any_moment` looks at a few places only. `ROAM_CARS`,
  `ROAM_SEEDS`, `ROAM_SEED`, `ROAM_VILLAGE=1` or `0`.
- `measure_turning_back` (same file, ~1 min): at speed along a road, what it's after is suddenly behind it
  and moves: how long until it's back. `ROAM_CARS`, `ROAM_SEEDS`.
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
- `measure_attack` (`ai/chase/tests/attack.rs`, ~8 min): the last metres alone, in many short scenes: a chaser
  behind, beside, head-on, crossing and on a lot, the other driving on or dodging in one of several ways: how
  often and how soon it's touched, how often the chaser crashes, leaves the road or falls behind. The dodge most like
  a person's is `Away` (out of its way, only as far as it takes, watching it to the last moment). `ATTACK_PLACES`,
  `ATTACK_PLACE`, `ATTACK_SCENE`, `ATTACK_DODGE`, `ATTACK_LINES=1`, `ATTACK_TRACE=1`.
  `measure_seven_near_one` (same file): what a step costs with seven chasers close to one car (`HUNT_RULE=stop`: by "Stop them").
- `measure_stopping` (`ai/chase/tests/stop.rs`, ~10 min with `STOP_PLACES=8`): "Stop them" alone, in many short
  scenes: one to five hunters near a car that drives, dodges or also pushes its way out, on narrow, wide, fast, walled and open
  roads and in villages: how often and how soon it's stopped and caught, how long it's held, how it gets out, what it costs the
  hunters. `STOP_PLACE`, `STOP_WHERE`, `STOP_DOES`, `STOP_CARS`, `STOP_LINES=1`, `STOP_TRACE=12`.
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
  `HUNT_PLACE`, `HUNT_ROUNDS` and `HUNT_LINES` as above; `HUNT_BY=ai|player|rival|person`: AI hunters, ones that just follow it, the test opponent, or one that drives as
  that does and close by goes flat out straight at it, what it sees a quarter of a second old; `HUNT_SIMPLE=1`: the simple way to flee, to compare; `HUNT_WHY=1` with `TAG_TRACE`
  prints what it thinks of its ways.
  Its second line (`ai/hunt/tests/near.rs`) is where the time goes: when a hunter is first within 150, 60 and 25 m,
  for how much of the round, how each coming near ends (caught, passed head-on, crossed, fell behind) and each
  place gone to for cutting it off. `HUNT_NEAR=1` prints each of them as it ends, `HUNT_LOOK=steps` where each car is, how
  many seconds behind it and where it goes: with `HUNT_PLACE=k`, to look at one round. `HUNT_COULD=1` adds how often a
  hunter could have met it had it known its way (slow), `HUNT_LASTS=seconds` ends the rounds sooner.
- `measure_fleeing` (`ai/hunted/tests/scenes.rs`, ~6 min): `measure_attack` the other way round: short scenes in which the AI car
  flees from an AI hunter, the test opponent and a `Person`: how often and how soon it's touched, how often it's rid of them, its
  own crashes, how long it was slow and dodged. `FLEE_PLACES`, `FLEE_PLACE`, `FLEE_SCENE`, `FLEE_BY=Ai|Rival|Person`, `FLEE_STOP=1`, `FLEE_LINES=1`,
  `FLEE_TRACE=1`.
- `measure_leaving` (`ai/hunt/tests/lot.rs`, ~2 min): when each of 1, 3 and 7 hunters is out of the lot, what each did till
  then, and how often they touched something or each other. `LOT_LOTS`, `LOT_SEEDS`, `LOT_LOT`, `LOT_SEED`, `HUNT_CARS`,
  `LOT_LINES=1`, `LOT_TRACE=steps`.
- `measure_from_the_front` (`ai/chase/tests/front.rs`): short scenes with one or two hunters that come from the front
  (`FRONT_FROM="Two false"`: which, and whether a touch is enough; `FRONT_DODGE`, `FRONT_PLACES`, `FRONT_PLACE`,
  `FRONT_TRACE=steps`, `FRONT_LINES=1`).
- `PARALLEL=n`: that many of a measuring run's rounds at once (8 without it).
- Any of the hunts' and Infected's runs with `TAG_TRAFFIC=30` has so much traffic round each car
  (`traffic::bench`, the server's own systems, repeatable) and adds to each round's line the hits into
  traffic, those that cut an engine (wrecks), the longest wait behind some (queue) and the longest a
  traffic car stood because of an AI car (holding); `TAG_HITS=1` prints each hit with what the car did in the seconds
  before, each traffic car held for long and each rescue.
- The same runs' lines count how often those that flee drove into a road that leads nowhere with a chaser near
  (counted after `IN_IT` in there; the test opponent's too, when it's the hunted) and were caught there, and how often cars left the road and
  their line, by why (`WHY_OFF`). `TAG_DEAD=1` prints each such dead end with its way, `TAG_OFF=1` each leaving
  of the road, with its last two seconds where nobody and no slow move had a part in it.
- `measure_links` (`ai/roam/tests/open.rs`): the ways over open ground there are and why others
  aren't, and driving some of them after somebody and not (`LINKS=n`, `LINK=k`, `ROAM_CARS`).
  `measure_back_on_the_autobahn` (same file): what it's after suddenly behind it on a one-way road (`ROAM_CARS`,
  `ROAM_SEEDS`); `measure_back_against_the_traffic` (`ai/traffic/tests.rs`): the same from standing, in
  traffic (`WAYS`, `CARS`, `TAG_HITS=1`).
- `measure_time_among_traffic` (`ai/traffic/tests.rs`): the same ways with and without traffic
  (`WAYS`, `CARS`): how much longer they take, and doing what the time goes.
  `ONE=k` one way, `TRACE=1` what it does five times a second.
- `measure_against_the_best` (`ai/roam/tests/yardstick.rs`): the AI car on a clear road against the
  same car at its best, found by learning for each piece of the way how much of the tires it can ask
  without running wide, sliding or touching; where the time goes (setting off, bends, braking, gas). `WAYS`,
  `WAY=k`; `YARD_BENDS=1` prints what each bend held, `YARD_EVEN=1` tries the same share everywhere.
  `trace_a_way` (`WAY=k`) prints what the driver does on one.
- The test opponent (`ai/hunted/tests/rival.rs`; `HUNT_PREY=rival`, or `dodges`: it also steers out of the
  hunters' way late, which is what the last metres are judged by, or `pushes`: and out of a box as the AI hunted does; `HUNT_BY=rival` of
  `measure_hunted`): a hunted that turns off late, brakes and swerves as they come near, or a hunter at that
  pace. AI against AI alone was misleading. `rival::PACE` is on top of `PUSH`. It drives with the same
  `Driver`, so what makes that better makes both better: a hunt tells little about the driving
  itself. Rounds differ widely by chance: with 32 of a kind, up to 6 more or fewer mean nothing.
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

## The racing line

`ai::Path`, `racing_line` (`ai.rs`, `src/events/ai/verge.rs`).

- How it's built:
  - On the road first: the centre line smoothed, the room either side (`road_room`: the
    road less the widest car and `LINE_MARGIN`), offsets solved for least curvature
    (`least_curvature`), then `clear` narrows the room by each house, tree or fence
    nearer than `KEEP_OFF` and it's solved again. Only what stands at the road's own
    height counts, the race's barriers too (cars moving over beside the line drove into
    one), at the line's level (`levels`: followed along it, so a bridge's railings over the
    road don't; on the highest surface they shut the room under every overpass, the
    motorways' too).
  - **Off the road where that's quicker**: `verge::beside` (`src/events/ai/verge.rs`)
    walks out from the road's edge at each point over `Terrain::ground` and says how far
    a car can drive there. It stops at water, woods, a kerb (a step onto paving: no
    sidewalks), a bank, a ditch, a hump; the few centimetres' step where the land meets
    a road's edge is driven over. Two more lines are tried with that room, one cutting
    the inside of bends (`insides`), one using both sides, each clear of what stands
    there and of the race's barriers (farther off than on the road, `VERGE_KEEP_OFF`)
    and solved with the bending put where the grip is (`settle`). Where such a line
    differs from the one so far, the stretch is driven on whichever a reference car is
    quicker on by enough (`quicker`, `SAVED`; the same speed model as the bots',
    `speeds`). Only the points near room that grew are solved again (`NEAR_A_CUT`).
  - Limits of a cut, all in the line's build: only where the reference car is slow on
    the road's line (`CUT_SPEEDS`; faster, a wheel on the grass spun the roadster on the
    power); no farther out than the walk's `REACH`, which is under the gates' reach past
    the road, so **a line on the verge still goes through every gate**
    (`the_racing_line_leaves_the_road_where_that_is_quicker` checks each); no deeper
    into a bend than `FOLD` of the reference line's radius.
  - **The ground under the line** (`Going`, per point of the path): the share of
    asphalt's grip (what the wheels either side stand on: a track's gravel or dirt
    counts too, not only grass), what soft ground takes off pulling away, and off the
    road a top speed by the ground's humps (`HEAVE`). The speed profile and the brain's
    own speed limits go by it.
  - Grass has under half of asphalt's grip (`Surface::grip`), so a cut pays only where
    it widens a tight bend a lot: the lines leave the road by a metre or two at sharp
    corners, never straight across a field.
  - A route's line as resolved would fold back on itself at a checkpoint the roads'
    graph reaches only from a junction past it (up, back and up again over the same
    metres): `unfolded` leaves such stretches out of the path, a safety net (`routes.rs`
    refuses such a route). A loop's path would then begin a little after the
    course's start, so metres along the path wouldn't be metres along the course there.
  - Per point the path also keeps the road's `edges`, the obstacle limits and the
    `ground` it may use.
- A sprint's path begins on the road its grid stands on (`run_in`, round corners to its
  last spot; metres along are negative before the start, otherwise every car on the grid is
  "at the start", blind to the others) and goes on past the finish (`run_out`) for
  `RUN_OUT`, or to just short of the road's end or the map's edge barricade: the profile
  stops there. Towards its end cars take the lane that's free farthest (`PULLS_UP`), so
  they pull up abreast and the next ones still get over the line. **A sprint's finish needs
  road behind it for its whole grid** (some 3 m of a two-lane road each).
- `routes.rs` puts no barrier across the road on from a sprint's finish (its own
  `run_out`).
- Tried and dropped for the line (don't retry without a reason):
  - a push-and-smooth `clear` after the line: smoothing undid the gain, pushes kinked it;
  - a line margin of 0.8 m and a `KEEP_OFF` of 2.0 m: not kept (no reason recorded);
  - higher grip shares (82 % sideways, 74 % braking): cars touched things;
  - verges only where the ground is nearly as even as the road (a few cm of step at the
    road's edge shut most of them out): hardly any room left; the cars take the edge's
    step and the land's creases at the speeds cuts are driven at;
  - verges at any speed: quicker, but a wheel on the grass at speed on the power spun
    the roadster;
  - a walk farther out than `REACH`, a deeper `FOLD`, the grip counted to other powers
    in `settle`: the same lines;
  - the inside wheels' grip counted for less (the load is on the outside ones): no
    quicker;
  - a third line with part of the verge: hardly a stretch chosen, a fifth more to build;
  - taking a cut for any saving at all, and keeping only `KEEP_OFF` from what stands on
    the verges: a stretch a hundredth quicker moved the line to a fence's limit through
    a quick S-bend, where cars weave up to a metre under braking, and they touched it;
  - asking more of a cut than `SAVED` does: the many small ones were a second a lap;
  - keeping still farther off on the verges, or that far in the road's own room too
    wherever a verge line is taken: no cleaner, and most of the gain gone;
  - kerbs counted as drivable (the cars take a sidewalk's kerb at these speeds): bots
    cutting village corners over the sidewalks.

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
