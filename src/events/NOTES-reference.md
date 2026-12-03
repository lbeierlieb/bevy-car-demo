# Reference: events, races, heists and the race editor

Reference for the notes in `src/events/CLAUDE.md`, read the section a task needs: the
tests per area, the AI drivers' reference laps (to compare after a change), how a bot
drives in detail (before changing `ai.rs`'s driving) and the police and heat in detail
(before changing `src/traffic/police.rs` or `heist::LEVELS`). Section names match the
notes'.

## Tests per area

- Events: `realms_see_only_themselves`, `a_car_hunt_runs_in_a_realm_of_its_own`,
  `a_hunt_lends_cars_and_gives_them_back`, `a_hunter_tags_the_hunted`,
  `rounds_come_through`, `the_list_reads`, `every_event_is_on_paved_ground`.
- Races and time trials: `a_race_runs_from_the_grid_to_the_results`,
  `a_time_trial_puts_its_lap_on_the_best_times`,
  `a_race_on_a_set_trim_lends_it_and_gives_the_own_cars_back`,
  `the_races_routes_are_found_along_the_roads`, `race::tests`, and the AI tests below.
- AI drivers (`ai.rs`): `an_ai_driver_laps_the_ring` (the Vireo at skill 1, through
  `drive_route` as every route test: never touching a house or its middle off the road,
  over 45 km/h on the flying lap), `every_car_laps_the_ring` (ignored, ~3.5 min: every
  factory car at three skills, the same checks; the only run of the Merrow at skill 1
  round the RING), `the_racing_line_cuts_the_corners_within_the_road`,
  `a_bot_put_off_the_road_gets_back_into_the_race_by_r` (`…_by_itself`, and the same
  facing the wrong way and nose to a wall: six tests over `put_back_on_the_ring`),
  `a_fast_bot_passes_a_slow_one_without_touching_it` (also the Merrow's two laps at
  0.96: its pace, no touches, never off the road; how far a car strays from the racing
  line and its top speed aren't measured any more),
  `bots_get_round_a_car_standing_on_the_rings_pole` and `…_hillclimbs_pole`, the ignored
  `passing_and_getting_back_hold_up` (~3 min: passes, recoveries, standing cars on the
  RING and every user route, all must hold) and
  `thinking_costs_little_with_a_full_grid_around` (a wall-clock bound, for an idle machine);
  the user's routes: `ai_drivers_climb_the_wasserhaeusle_hillclimb`,
  `…_lap_the_grubenholz_schleife`, `…_lap_the_geracher_dorfrunde` (`drive_route` prints
  laps, edge distance, off-road steps, touches, stuck/rescues, contacts) and the ignored
  `every_car_drives_the_users_routes` (~4.5 min, all clean); in `net/tests/race.rs`
  `ai_drivers_race_from_the_grid_to_the_results` (a short sprint, `CLIMB`),
  `a_race_has_ai_drivers_or_traffic`,
  `ai_drivers_are_limited_by_the_grid_and_the_server`, `a_full_grid_costs`;
  `racing::tests` (the lobby's focus).
- Drag races: `drag::tests` (`line_crossings_are_timed_within_the_step`,
  `the_first_over_the_line_wins_unless_they_left_early` (red light, both red, a
  holeshot), `the_tree_counts_three_ambers_down_to_the_green`,
  `the_repos_strip_is_straight_and_wide_enough`), `dragster::tests`
  (`the_ai_runs_the_quarter_mile_in_its_lane` prints each difficulty's slip,
  `only_hard_red_lights_and_rarely`, the ignored `every_car_runs_the_quarter_mile`,
  ~35 s: every trim at three difficulties), `strip::tests` (lamps, slip rows, the bar's
  lines); in `net/tests/drag.rs` `a_drag_race_alone_runs_from_the_tree_to_the_timeslip` (the
  player's own game drives it; then a red light), `a_drag_race_against_the_ai_runs_from_the_lobby_to_the_timeslip`,
  `a_second_player_takes_the_ai_opponents_place`,
  `leaving_a_drag_race_mid_run_gives_it_to_the_other` (about 1.6 s together; the test
  games hold Enter, so one out of a round is in a new lobby at once).
- Heists: `a_heist_runs_in_a_realm_of_its_own_and_pays_the_loot` (also the chat line,
  robbing again refused), `heist::tests`, `a_heist_gets_away_by_helicopter_to_the_garage_park`,
  `an_escort_carries_the_car_a_long_way`, `traffic::police::tests`
  (`at_heat_one_a_steady_drive_gets_away`, `at_heat_five_stopping_halfway_is_busted`
  (prints the cost: ~0.29 ms a 1/30 s frame with ten police),
  `roadblocks_stand_on_the_way_ahead`), `a_hot_heist_has_the_police_helicopter_over_the_robber`,
  `a_busted_robber_loses_the_car_and_drives_out_of_the_garage` (cornered by a
  `TrafficCar::police_standing`; giving up: impounded, empty garage).

## AI drivers: reference laps

Skill 1, flying: RING Vireo B16 ~137 s, Merrow ~120 s (~119 s at 0.96 in the pass); Hillclimb (1064 m) 55.8 s
(Merrow) to ~65 s; Grubenholz-Schleife (1652 m) 78.8–87.6 s; Geracher Dorfrunde (2239 m)
106.1–121.1 s. The car's side keeps 0.15–0.8 m inside the road's edge (the Hillclimb is
a 2.8 m lane: up to ~0.1 m over).

## Drag races: the AI's times

On the repo's strip (0.5 % uphill), stock cars, the elapsed time without the reaction
(`every_car_runs_the_quarter_mile`): Vireo 1.6 easy 17.9 s at 129 km/h (60 ft 2.83 s),
medium 17.3–17.4, hard 17.1–17.2 at 130 (60 ft 2.70); Vireo 2.0 17.0/16.5/16.3; Vireo
1.6R 16.1/15.2/15.0; Merrow R80 12.7/12.3/12.0 at 200 km/h (stops 197 m past the line,
the farthest); Tessel 2.0 15.8/15.2/15.0; Aldine 2.0 16.3/15.6/15.4; Bothy 2.4 AWD
16.6/15.7/15.3 (60 ft 2.10); Harlow 5.0 13.4/12.9/12.6, its automatic 14.4 at every
difficulty (an automatic's only difference is the reaction). A player's own Vireo 1.6
by keys (automatic clutch, shifting at the redline) on flat ground: 17.2 s at 131 km/h,
60 ft 2.61 s.

## AI drivers: how a bot drives

- **The brain** (`ai.rs`): `Brain::new` per bot (`Profile`: `sqrt(a_lat / k)` with a
  backward braking and forward pulling pass with what the bend leaves of the grip
  (friction circle, at least `LEFT_OVER` 30 %), from `Grip::of(setup)` × skill: 78 % of
  the tires' peak sideways, 70 % braking). `Brain::prepare(&mut car)` every step
  (the robot clutch; with an automatic gearbox it puts the lever in D; `Car::place`
  builds the car afresh after a rescue). Shift presses for the start and for backing out
  come from `Drivetrain::presses_to` (an automatic's lever goes N → R by shifting up).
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

## Heists: police and heat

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
    car busts like any.
  - **The police helicopter** (heat 4 on, from the join): `Live::police_heli`, a `Chase`
    over the robber, `ToClient::PoliceHeli` 15/s to the round (see "Helicopters"), gone
    once the escort has them.
