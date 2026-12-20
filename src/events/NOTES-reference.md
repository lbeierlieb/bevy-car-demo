# Reference: events, races and the race editor

Reference for the notes in `src/events/CLAUDE.md`, read the section a task needs: the
ignored long test runs, the AI drivers' reference laps (to compare after a change), the
drag AI's times, and how a bot drives in detail (before changing `ai.rs`'s driving).

## The long runs (ignored tests)

Run one with `-- --ignored --nocapture` (the command in the root note's "Sandbox
workflow"). Everything else runs in the normal test run and is found by name.

- `measure_routes` (`ai.rs`): chosen cars (`AI_CARS`, chassis names) at a skill
  (`AI_SKILL`) alone on chosen routes (`AI_ROUTES`, parts of names; `RING` for the test
  ring), printing each line's build time, a reference car's time on it and on the line
  kept on the road, and how each car went; asserts nothing. `AI_CUT=0` drives the line
  kept on the road, `AI_TOGETHER=1` races the cars against each other; the test's
  comment has the rest. All routes with two cars: ~3 min.
- `every_car_laps_the_ring` (`ai.rs`, ~3.5 min): every factory car at three skills of its
  own (written in the test, not the difficulties') round the RING, printing laps; the checks of every route test (every lap, no
  touch, never stuck or rescued, the car's middle never past the ground the line may
  use). The only run of the Merrow at skill 1 there.
- `every_car_drives_the_users_routes` (`ai.rs`, ~4.5 min): the same on each of the user's
  routes in `assets/events.cfg`.
- `passing_and_getting_back_hold_up` (`ai.rs`, ~3 min): the pass, the recoveries and the
  standing cars again and again with skills and spots varied; prints how many held, and
  all must.
- `thinking_costs_little_with_a_full_grid_around` (`ai.rs`): what a bot's step costs; a
  wall-clock bound, so run it alone on an idle machine.
- `a_full_grid_costs` (`net/tests/race.rs`): prints what a server step costs with full
  grids racing (`GRID_SECONDS` sets how long).
- `every_car_runs_the_quarter_mile` (`dragster.rs`, ~35 s): every trim at three
  difficulties down the repo's strip, printing the slips (the drag times below).

In the normal run, the per-route tests print what `drive_route` measures:
`an_ai_driver_laps_the_ring`, `ai_drivers_climb_the_wasserhaeusle_hillclimb`,
`ai_drivers_lap_the_grubenholz_schleife`, `ai_drivers_lap_the_geracher_dorfrunde`; the
pass is `a_fast_bot_passes_a_slow_one_without_touching_it`;
`the_racing_line_leaves_the_road_where_that_is_quicker` prints every line's build time
and how far it leaves the road. How far a car strays from the racing line and its top
speed aren't measured anywhere (`measure_routes` with `AI_TRACE` prints one car's).

## AI drivers: reference laps

Skill 0.96 (hard), each car alone, flying laps (a sprint's whole run), from
`measure_routes`; every run clean (every lap, no touch, never stuck or rescued) but as
said. The same runs on the line kept on the road (`AI_CUT=0`) are up to 1.5 % slower on the
short sprints and the Hillclimb, 2–5 % on the loops (the Grubenholz-Schleife 5–10 %);
the reference car's lap on the motorways about 1 %.

| Route | Vireo B16 | Merrow | the other six cars |
|---|---|---|---|
| RING (2382 m) | 133.6 s | 115.8 s | 124.8 (Harlow) to 136.6 s (Corwin) |
| Wasserhäusle Hillclimb (1064 m) | 65.5 s | 55.8 s | 61.2 to 65.8 s |
| Grubenholz-Schleife (1652 m) | 84.9 s | 73.0 s | 78.9 to 86.8 s |
| Geracher Dorfrunde (2239 m) | 118.3 s | 104.1 s | 111.2 to 121.4 s |
| Geracher Waldrunde (4895 m) | 277.2 s | 251.6 s | 267.8 to 293.3 s |
| Rattelsdorfer Runde (3153 m) | 158.3 s | 136.8 s | 147.5 to 161.5 s |
| Güßbach-Mitte-Nord-Schleife (3795 m) | 148.7 s | 124.5 s | 133.2 to 147.6 s |
| Gerach-Rattelsdorf-Sprint (12199 m) | 388.7 s | 325.8 s | 350.1 to 386.6 s |
| Rattelsdorf-Ebing-Sprint (2258 m) | 100.3 s | 83.1 s | 90.4 to 100.1 s |
| Autobahn Kurz (4997 m) | 112.7 s | 78.4 s | 86.8 to 109.6 s |
| Autobahn Lang (19686 m) | 399.6 s | 281.1 s | 304.2 to 393.9 s |

On Autobahn Lang's last bends (hard braking through an S) a fast car may graze a fence
for a step or two now and then (none in these runs; the backlog). The Skerry: the
backlog.

Eight cars racing each other (`AI_TOGETHER=1`,
`AI_CARS=Corwin,Vireo,Aldine,Tessel,Bothy,Linnet,Harlow,Merrow`, the slower drivers in
front): clean on the Hillclimb, the Grubenholz-Schleife, the Dorfrunde, the Waldrunde,
the Rattelsdorfer Runde and the Rattelsdorf-Ebing-Sprint; on the Güßbach loop but for
a bump off its grid (its fourth checkpoint is where a wide junction's mouth narrows
into a one-lane road at 120 km/h: the merge below). Off the grids on the narrow
on-ramp of the Güßbach loop and Autobahn Kurz they bump, now and then one into the
fence: the backlog. The RING's grid isn't made for eight (they tangle right after the
start).

The lines' build, all eleven together: ~1.5 s (`the_racing_line_leaves_the_road_where_that_is_quicker`
prints each: 40 ms the Grubenholz-Schleife, 460 ms Autobahn Lang). A bot's step
(`thinking_costs_little_with_a_full_grid_around`): 3.3 µs with 15 cars around, 0.6 µs
alone; 15 bots' thinking is ~50 µs of a server step of 3.6 ms (`a_full_grid_costs`).

## Drag races: the AI's times

On the repo's strip (0.5 % uphill), stock cars, the elapsed time without the reaction,
easy/medium/hard (`every_car_runs_the_quarter_mile`):

- Vireo 1.6: 17.9 s at 129 km/h (60 ft 2.83 s) / 17.3–17.4 / 17.1–17.2 at 130 (60 ft
  2.70)
- Vireo 2.0: 17.0 / 16.5 / 16.3; Vireo 1.6R: 16.1 / 15.2 / 15.0
- Merrow R80: 12.7 / 12.3 / 12.0 at 200 km/h (stops 197 m past the line, the farthest)
- Tessel 2.0: 15.8 / 15.2 / 15.0; Aldine 2.0: 16.3 / 15.6 / 15.4
- Bothy 2.4 AWD: 16.6 / 15.7 / 15.3 (60 ft 2.10)
- Harlow 5.0: 13.4 / 12.9 / 12.6; its automatic 14.4 at every difficulty (an automatic's
  only difference is the reaction)

A player's own Vireo 1.6 by keys (automatic clutch, shifting at the redline) on flat
ground: 17.2 s at 131 km/h, 60 ft 2.61 s.

## AI drivers: how a bot drives

All of it is `ai.rs`; the constants named here are at its top and before `Recovery`.

- **Speed** (`Profile`, made in `Brain::new` per bot; `speeds`): `sqrt(a_lat / k)` along
  the path, then a backward pass for braking and a forward one for pulling, each with
  what the bend leaves of the grip (a friction circle, at least `LEFT_OVER`). The grip is
  `Grip::of(setup)` × skill × a share (`LATERAL_SHARE` 78 % of the tires' peak sideways,
  `BRAKING_SHARE` 70 % braking) × what the ground under the line gives of asphalt's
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
  into a fence).
- **Pedals and gears**: the throttle is eased by body slip and by yaw rate beyond what
  it steers for (`YAW_EASE`: the Merrow spun on the power); ABS and traction control
  on. `Brain::prepare(&mut car)` every step (the robot clutch; an automatic's lever in
  D; `Car::place` builds the car afresh after a rescue). Shift presses for the start and
  for backing out come from `Drivetrain::presses_to_race` and `presses_to` (a dual-clutch
  gearbox races in S (user's decision), a converter automatic in D; the lever goes N → R by
  shifting up). In gear in the countdown's last `IN_GEAR_BEFORE`, off a reaction time
  after the green; it restarts a stalled engine.
- **Skill and reaction** (`ai::skill`, `DIFFICULTY`): 0.78/0.88/0.96 with a small spread,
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
    short of one, `Brain::behind`). Past a standing car the offset and pursuit point may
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
