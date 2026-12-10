# Reference: events, races and the race editor

Reference for the notes in `src/events/CLAUDE.md`, read the section a task needs: the
ignored long test runs, the AI drivers' reference laps (to compare after a change), the
drag AI's times, and how a bot drives in detail (before changing `ai.rs`'s driving).

## The long runs (ignored tests)

Run one with `-- --ignored --nocapture` (the command in the root note's "Sandbox
workflow"). Everything else runs in the normal test run and is found by name.

- `every_car_laps_the_ring` (`ai.rs`, ~3.5 min): every factory car at the difficulties'
  skills round the RING, printing laps; the checks of every route test (no touch, the
  car's middle never off the road). The only run of the Merrow at skill 1 there.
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
pass is `a_fast_bot_passes_a_slow_one_without_touching_it`. How far a car strays from
the racing line and its top speed aren't measured anywhere.

## AI drivers: reference laps

Skill 1, flying laps, on the RING and three of the user's routes (no laps are recorded
here for the others):

| Route | Time |
|---|---|
| RING | Vireo B16 ~137 s, Merrow ~120 s (~119 s at skill 0.96 in the pass test) |
| Wasserhäusle Hillclimb (1064 m) | 55.8 s (Merrow) to ~65 s |
| Grubenholz-Schleife (1652 m) | 78.8–87.6 s |
| Geracher Dorfrunde (2239 m) | 106.1–121.1 s |

The car's side keeps 0.15–0.8 m inside the road's edge (the Hillclimb is a 2.8 m lane:
up to ~0.1 m over).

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

- **Speed** (`Profile`, made in `Brain::new` per bot): `sqrt(a_lat / k)` along the path,
  then a backward pass for braking and a forward one for pulling, each with what the
  bend leaves of the grip (a friction circle, at least `LEFT_OVER`). The grip is
  `Grip::of(setup)` × skill × a share: `LATERAL_SHARE` 78 % of the tires' peak sideways,
  `BRAKING_SHARE` 70 % braking. `Grip` is the same at every speed (no downforce). A PI
  loop holds the target speed.
- **Steering** (`Brain::think(car, sense)`): the path's own bend a little ahead
  (`FEED_LEAD`), plus pure pursuit at `LOOK_TIME` × speed + `LOOK_LEAST` (farther while
  the arc is tighter than the lock turns) less the arc it would take on the path
  (pursuit alone cut the inside of bends), yaw damping (`YAW_DAMPING`; half of it let
  the tall Bothy weave under braking) and Stanley's cross-track term.
- **Pedals and gears**: the throttle is eased by body slip and by yaw rate beyond what
  it steers for (`YAW_EASE`: the Merrow spun on the power); ABS and traction control
  on. `Brain::prepare(&mut car)` every step (the robot clutch; an automatic's lever in
  D; `Car::place` builds the car afresh after a rescue). Shift presses for the start and
  for backing out come from `Drivetrain::presses_to` (an automatic's lever goes N → R by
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
    (`EDGES_TIME`; narrower as the road narrows within `ROOM_AHEAD`) less the car and
    `SIDE_MARGIN`, within the obstacle limits (looked for `WALLS_TIME` farther), and
    shut towards the line through bends ahead (`BEND_SHUTS`) in proportion to speed; the
    line itself is always inside. No room beside the car ahead: it follows. The offset
    moves smoothly (`SIDEWAYS`, `SIDEWAYS_ACCEL`), never outside the room. Beside a car
    with every offset through it, the one behind drops back (`DROP_BACK`). The pursuit
    target is kept on the road (`road_at`).
  - **Round a car standing in the road**: once a car in its way has stood `STOOD`, a bot
    swings out slowly (`SWING_SPEED`) if two arcs `SWING` times as wide as its lock
    turns, from where it is and how it faces (`Brain::facing`), clear it. Nearer than
    that it backs off straight (`Recovery::Reverse::back_to`) as far as it takes and
    `SHORT_MORE` farther, keeping `BEHIND_GAP` from a car behind (any reversing stops
    short of one, `Brain::behind`). Past a standing car the offset and pursuit point may
    use the verge (`Brain::verge`, `VERGE` past the room, never past houses, trees,
    fences).
  - Tried and dropped (don't retry without a reason):
    - squeezing nearer roadside obstacles than the line's limits (0.4 m from a fence):
      bots backed into each other;
    - the room taken over the whole 20 m ahead, and a hard offset limit with it;
    - aiming where the offset will be;
    - crawling at hairpins and steering in earlier.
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
