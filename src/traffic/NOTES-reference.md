# Reference: traffic

Reference for the notes in `src/traffic/CLAUDE.md`: the details behind its summary (the
network, drivers on rails, temperaments, junctions and giving way, overtaking, the
motorway, crashes and spawning, engines and gears), with their numbers and tests. Read it before changing
traffic.

## Traffic

- Network: roads 4 m and wider (not water), two-way single-lane roads (narrower,
  residential and up, stretches up to 200 m, `LONG`; on Gerach 12 edges, 323 m: the
  Baunach bridge, Itzgrundstraße in Daschendorf…; the 246 m lane stays out) and one-way
  single-lane ones (slip roads, any length; 14 edges) split into edges at shared OSM points and
  road ends (an edge is part of one road: `Edge::road`, `along`), a lane each way a
  quarter of the width right of the centreline (1.05–2.6 m), on single-lane roads the
  centreline both ways (`Edge::single`; wider roads' lanes run into it over 50 m,
  `MERGE`, a smoothstep; no spawns or join spots there); on two-way roads with
  more lanes or a borrowed one in their lane layout, the through lane's middle,
  averaged over 30 m either way (`SMOOTH`, also on roads within 30 m along joints),
  plus turn lanes (on Gerach 64 legs with a left one, 3 with a right one; through drivers at a B 279
  taper ≤ 0.35 m off the middle, no braking; turners in the turn lane's middle the
  last 20 m). Lanes at joints apart only by the bend there (no mitre at edge ends,
  `lanes_run_on_across_joints_by_turn_lanes`). Speed limits every 20 m, German defaults from what the map has: open
  road 100 (6 m+), 80 (4.5 m+), 60; unpaved ≤ 50; 8 houses within 90 m = built-up, 50,
  or 30 under 5.5 m wide; the motorway's carriageways none, 130 advised (`MOTORWAY`; its
  ramps by their width, 60).
- Drivers: front axle on rails along the path (lanes joined by quadratic corners),
  rear axle dragged, body set on the ground under the axles. Speed: intelligent driver
  model towards the lowest of limit × keenness (0.88–1.1) and bend speeds (2.5 m/s²
  sideways) ahead, braking at 2 m/s² for them; leaders are anything reaching into the
  lane ahead (oncoming cars only with their middle within 1 m). Random way at
  junctions (wide roads likelier), U-turn at dead ends (not on one-way roads: there
  the route ends and the car is removed at the end).
- Temperaments (`Temperament`, `Temperament::roll`): 88 % calm to keen, liking 0.88–1.1 ×
  the limit (`KEEN`), all with the same intelligent driver model (1.4 s time gap, 1.4 m/s²,
  2 m/s² comfortable braking, 2.5 m/s² in bends), keenness (0–1) setting the shifter,
  a junction gap of 1.5–1.0 s, overtaking a leader slower by 25–15 % after 8–4 s with a
  care of 3–1.5 s. 12 % aggressive (`AGGRESSIVE`): 1.15–1.35 × the limit, 0.8 s time gap,
  2.8 m/s², 3 m/s² braking, 3.5–4 m/s² in bends (`Temperament::bend` scales the path's
  bend speeds by the square root), shifter eagerness 1.6 (`MOST_EAGER`: shifting up at
  0.59 of the band, launching at idle + 1460 rpm, all the engine), 0.5 s junction gap,
  15 % going through without looking, overtaking a leader 8 % slower after 2 s with a care
  of −1 to 1 s. Alone from a standstill on a 100 km/h straight a calm driver makes 66 km/h,
  62 m in 10 s, an aggressive one 105 km/h, 123 m (`aggressive_drivers_go_faster`).
- Junctions (`junctions.rs`): on Gerach 869 (45 of several nodes: nodes of three or more
  edges joined by edges up to 12 m, `CLUSTER`, not along a roundabout's ring), legs in:
  1596 right before left, 642 priority, 340 give way, 15 stop; 5496 ways through, 12003
  conflicts (3548 merging, 1165 with nobody giving way: mostly near passes and two left
  turns). Roundabouts: 4 rings (6 OSM ways), 14 junctions on them
  (`roads_into_a_roundabout_give_way_to_its_ring`). A stop or give-way line
  counts on the leg in when it lies on it within 30 m of its end (`LINE_REACH`), nearer
  that end than the other and not on the node itself (then it would be on every leg of
  its road). Through: a leg in going on within 35° (`THROUGH`) into a leg of its class.
  Turn sides by 30° (`TURNING`). Ways are the lanes over 15 m either side (`REACH`); a
  near pass is under 1.9 m centre to centre inside (`NEAR_PASS`). Drivers wait the road
  crossed's half width + 1 m before their lane's end, at least 3 m and 3 m before where
  their way first meets another's, at most 15 m (`Entrance::wait`). Building them adds
  ~40 ms to `Network::new`. Tests: `junctions_have_rules_and_conflicts`,
  `a_side_road_with_a_give_way_line_gives_way` (49.98886, 10.84716),
  `a_village_crossing_is_right_before_left` (49.98381, 10.85183),
  `a_split_junction_is_one` (50.01801, 10.88660).
- Giving way (`give_way`, `may_go`): drivers look 150 m ahead for junctions (`SEE`) and
  decide from `DECIDE` + the IDM gap to a car standing where they'd wait. One giving way
  needs to be through each point (its back 1 m past, `CLEAR_BEHIND`) its gap (+1 s where
  ways merge, `MERGE_TIME`) before anyone with priority gets there: faster than 3 m/s
  (`MOVING`) at their speed, slower speeding up at their acceleration from where they
  are. One with priority waits for one going if it would get there less than 1 s
  (`LET_THROUGH`, +1 s merging) after that one's through. A driver counts as standing
  under 1 m/s (`CRAWLING`); standing ones count only within 8 m (`STANDING_NEAR`); after
  15 s (`PATIENCE`) not those who can stop (their braking distance + 1 s, `REACTION`, + 1
  m). A stop: standing still within 3 m of the line (`STOPPED_AT`). Players' cars count
  when heading within 4 m of a point (`PLAYER_MISS`). Forty drivers near the spawn for
  three minutes: 0 crashes giving way against 4 without, 64 km driven against 52, ~276 µs
  a step against ~290 (`giving_way_makes_fewer_junction_crashes`). A village crossing
  fed a car every 8–20 s from each side for three minutes: 54 drivers, 44 waited, the
  longest 25 s, none crashed (`nobody_waits_for_good_at_a_busy_junction`). Also
  `a_side_road_waits_for_a_passing_stream`, `a_left_turner_waits_for_oncoming_traffic`.
- Roundabouts: four drivers on the ring 2.5 s apart and one coming in: it waited, all
  four went first, none on the ring waited (`coming_into_a_roundabout_gives_way_to_the_ring`);
  one alone into a ring, past a way out and out at the next: no indicator going in or
  round, right on the ring's last leg, 16–24 km/h on the ring
  (`a_driver_goes_round_a_roundabout_signalling_its_way_out`).
- Traffic lights (`lights.rs`): on Gerach 21 signalled junctions, 65 legs in; 45 of the
  map's 47 signals are theirs (the rest, which no junction uses, always green). Every junction's
  phases take turns, each leg green its share (`traffic_lights_take_turns`). The busiest
  (4 legs, 2 phases of 20 s, a 50 s cycle; another signalled junction 25 m off one leg,
  an unsignalled one 30 m off another) fed a driver every 6 s from each leg for a
  minute, turning every way: 40 drivers, 29 held, none crossed on red (but in the all
  red), none crashed, the longest from 60 m before to through 88 s
  (`traffic_lights_hold_drivers_on_red`). Without the queue rule (one standing queued
  isn't coming) a left turner at the unsignalled junction waited for good for one queued
  through it; without the room rule cars stood in the box when the cross traffic's green
  came and some never got through. Left turners waiting for an oncoming queue clear on
  amber (as people do) rather than wait a whole cycle more.
- Overtaking (`overtaking.rs`): a leader within 1.5 × the wanted gap + 10 m, slower by
  the temperament's share (or under 1 m/s), not queued (`Driver::blocked`: following
  within the wanted gap + 10 m, `QUEUED`, or held at a line) nor passing, followed for the
  temperament's patience (standing: at most 3 s, `STANDING_PATIENCE`); looked at again
  every 0.5 s (`LOOK_AGAIN`), not for 5 s after a pass (`REST`), none out over 30 s
  (`LONGEST`). Distance needed: at its own speed, the gap + both lengths + 4 m + 0.6 s of
  the leader's speed back in (`BACK_GAP`, `BACK_TIME`) gained at the speed difference,
  + 2 s pulling out and in (`PULL_TIME`); standing: that + 10 m. The two-way road must
  go on that far + 10 m, no junction within it (nor one it's in, up to 20 m past), no
  narrow part near; sight: the path within 6 m of straight ahead (`SIGHT_WIDTH`) for that
  + care × 1.1 × the limit; cars seen along the path, beyond it straight ahead up to 400 m
  (8 m wide) if the path runs straight to its end; anything within 2.5 m of the oncoming
  line (`IN_THE_WAY`) standing or going its way within the distance + 10 m, or coming
  that gets there before it's back with its care to spare, stops it. Out: the other way's
  lane (`network::lanes_apart`, at least 2 m), or for something standing its far side +
  half the car + 0.6 m (`ROOM`); sideways at 0.15 × the speed, at least 0.4 m/s; past
  standing things at 6 m/s (`PASS_SLOW`) from 5 m before (`SLOW_BEFORE`). On Gerach's
  100 km/h straights (the longest 625 m within one edge) a keen driver passed one at 45 %
  of the limit in 13 s (`a_driver_passes_a_slow_driver_on_a_straight`); with one coming
  from 400 m a calm driver waited until it had gone by, an aggressive one pulled out at
  once and got past (`aggressive_drivers_pass_where_calm_ones_dont`); three drivers got
  past a player's car standing in their lane in 36 s
  (`a_queue_gets_past_a_players_car_standing_in_the_lane`); on the two winding legs over
  1 km (no 200 m straight) drivers pulled out 3 times, each with 150 m of straight lane
  ahead (`nobody_passes_into_a_bend`). Overtaking costs ~0.8 µs a driver a step.
- One-way roads: on Gerach 49 one-way edges (23 of the carriageways, 14 slip-road
  ones), all motorway carriageways along their points with the other way on their left
  (`one_way_roads_are_driven_one_way`). Two one-way dead ends, the carriageways
  leaving the map (42 and 61 m inside its edge); no other node is left with no legal
  way on. On a one-way road both ways' lane is the legal way's through lane (3-lane
  motorway stretches with an exit or merge lane: the middle lane, 2-lane ones the
  right; the exit or merge lane its turn lane to the right), smoothed (`SMOOTH`) like roads with a layout; a wider road's lanes merge
  into a slip road at joints of two (`MERGE`). Slip lanes (`slip_turns`): a one-way
  single-lane chain from a junction on A to one on B; at another junction reached
  from A's within `SLIP_REACH` (150 m, the shortest way, not through B's) and leading
  to B's within it (not through A's), the turns on the slip lane's side (judged as
  `turn_side`) are dropped unless that leaves no way on. On Gerach 6: Reckendorf 2
  (B 279 right into either side road), Laimbach 1, B 4/BA 32 1, and the motorway's
  B-road junction 2 (the B road right into the two-way link to the motorway, the
  link right into the secondary: slip lanes there too); the ramps themselves meet no
  such junction. Drivers don't signal into the slip lanes (they leave under
  `SIGNAL_TURN`). Tests: `motorway_drivers_keep_to_their_carriageway`,
  `a_driver_takes_a_motorway_ramp`, `right_turners_take_the_slip_lane_at_reckendorf`,
  `a_driver_at_a_one_way_dead_end_goes`.
- Narrow parts (`network::Narrows`; on Gerach 9 parts of the 12 single-lane edges, 21
  waiting lines): a chain of single-lane edges through joints of two; a waiting line on
  each wider leg leading in where its two ways' lanes are 2.4 m apart (`WAIT_APART`,
  ~33 m before at a joint, in the merge), at least 5 m before (`WAIT_BEFORE`; at
  junction ends, where lanes don't merge, it's 5 m); where a junction cuts the merge
  short (the Baunach bridge's west end, the 16 m leg at part 2) lines go on the legs into
  that junction, 5 m before it; on the 92 m single-lane bridge (part 0) the wider road's
  lanes are never more than 2.2 m apart, its lines are where they're widest (~46 m
  before). No spawn spots between a part and its lines. A driver tracks the next part
  on its route (`Driver::narrow`, an `Approach`) once the line is within its IDM gap to
  a car standing there plus 10 m (`DECIDE`); `admit` (each step before the drivers, per
  realm and part with someone coming) lets it go unless someone inside comes the other
  way (traffic by `route[0]`, players' cars (`Visitor`) and wrecks by their middle
  inside the road's width of the centreline) or someone at the other end has been held
  longer (ties: lower id); held, it stops with its bumper at the line (an IDM leader
  standing there); let in, it counts as going in (blocking the other end); more than
  0.5 m past the line (`COMMITTED`) it goes on whatever; before it, a player's car
  inside takes back the go. One let in behind a held one lets that one in too (no
  deadlock behind). Server-side only, not in a snapshot or message. Saturated (cars
  queued at both ends) the sides alternate car by car: at the Baunach bridge ~15 s a
  car (7.5 s across, 7–8 s from standing 33 m before), about 4 a minute. Two cars
  passing at a crawl in a sharp junction corner may touch (east of the Baunach bridge),
  so the tests take drivers off 3 s after they're out. Tests:
  `narrow_roads_and_the_dead_ends_they_leave` (prints the network's dead ends where a
  car road goes on and every single-lane stretch), `narrow_parts_have_waiting_lines`;
  in `traffic/tests/bridge.rs` `a_driver_crosses_the_baunach_bridge`,
  `two_drivers_take_turns_at_the_baunach_bridge`,
  `a_convoy_follows_in_at_the_baunach_bridge`, `the_sides_take_turns_at_the_baunach_bridge`,
  `a_players_car_on_the_baunach_bridge_holds_traffic_at_the_line`,
  `nobody_waits_for_good_at_the_baunach_bridge`; R: `a_rescue_on_a_one_way_road_faces_the_legal_way`.
- Indicators: decided once when the corner's end (`Path::seam`) is within 3 s at the
  speed then, at least 30 m (`SIGNAL_TIME`, `SIGNAL_LEAD`), kept until past it
  (slowing for the turn would otherwise switch them off again). On where it could have
  gone another way (`Network::next` gives more than one) and the way out of the corner
  (the path over `SIGNAL_CHORD` 10 m past the seam, not into the next corner, but past
  a stub, a leg whose straight part is under 5 m: where it leads) turns more than 30°
  (`SIGNAL_TURN`) from the car's heading then: the side it turns to; a dead end's
  U-turn signals left. Gerach has many stubs (dual junctions): over 14 drivers' minutes
  about half the corners (`traffic_signals_its_turns`). A wreck shows its hazards
  (`Lamps::HAZARDS`) until it despawns.
- The motorway (`motorway.rs`): lanes beside the through lane per point of a
  carriageway's lane (`Across`: up to `MOST_LEFT` lanes to the left, their middles'
  offsets; the swap lane's path offset and how open; Gerach: the left lane 4.0 m left
  of the right one, the strip counted in its width). MOBIL per temperament
  (`Temperament`): politeness 0.5 → 0.3 calm to keen, aggressive 0.05; the braking it
  lets the new follower need at most (`safe`) 2 → 3 m/s², aggressive 3 to 6 (4.5 −
  1.5 × its overtaking care); threshold 0.2 → 0.1, aggressive 0.05; keep right 0.3
  (`KEEP_RIGHT`), aggressive 0.2; moving over 4 → 3.5 s, aggressive 2.5 s (eased, at
  full pace from 8 m/s, a tenth of it standing). Others in MOBIL drive as a middling
  driver (`Temperament::keen(1.0)`). Looks every 0.5 s (`LOOK`), 3 s after a change
  (`SETTLE`); cars in a lane within 2.2 m of its middle (`BAND`), 150 m ahead, 120 m
  behind; at least 2 m gap either side; the lane must go on 4 s ahead. Merging and
  exits are a must (+2 m/s², `MUST`); merging it speeds up at 2.5 m/s² at least with
  all the engine, waits where the merge lane is under 95 % open (`OPEN`), its safe
  braking up by its own value every 10 s waited (`MERGE_PATIENCE`); courtesy for
  politeness 0.4 and up, someone merging up to 80 m ahead and 40 m to the right, as a
  gain of 0.6 m/s²; exits from 1 km, safe braking doubled in the last 150 m, forced in
  the last 40 m. Ramps' lanes bend over within 60 m of the carriageway (`RAMP_JOIN`,
  points every 3 m; Gerach's ramps leave at 11–13°, the exit lane's middle 4 m right of
  their start). Tests (Gerach): `a_driver_takes_a_motorway_ramp` (in the exit lane
  within 0.07 m, 36 km/h on the ramp at the slowest: its own bends);
  `a_driver_joins_the_motorway_in_the_merge_lane` (both ramps: in the merge lane's
  middle, later the through lane's within 0.1 m; 32 and 36 km/h at the join, the ramps'
  last bends; 22 km/h without the bend-over); `motorway_drivers_settle_at_their_speeds`
  (114–176 km/h, kept within 2 %, the wildest's car regains 175 slowly after a bend);
  `a_fast_driver_passes_a_slow_one_on_the_left` (143 behind 91 km/h: out, back, never
  below 128); `nobody_passes_on_the_right` (behind a player's car at 100 km/h in the
  left lane, at least 54 m behind it); `a_calm_driver_doesnt_cut_in_front_of_a_faster_one`
  (out 19 m behind the aggressive one gone by, which braked at most 0.4 m/s²);
  `drivers_go_round_a_car_standing_on_the_motorway` (three past in 25 s);
  `a_driver_merges_into_a_stream_with_gaps` (one every 5.4 s at 120 km/h: in without
  waiting, the stream braking at most 0.7 m/s²); `a_driver_waits_at_the_merge_lanes_end_for_a_gap`
  (one every 1.6 s: waits 1.5 s below 3 m/s at the end, in behind all eight, braking
  at most 1.4 m/s²); `a_polite_driver_moves_over_for_one_merging`; `a_driver_leaves_at_its_exit`
  (from the left lane 400 m before: right lane 524 m before the exit, exit lane 203 m
  before); `a_long_run_on_the_motorway` (five minutes, a car every 3–9 s at each
  carriageway's end, every 15–45 s up each ramp, temperaments rolled: 114 came, none
  crashed, nobody stood; right lane 121 km/h for 6580 car-seconds, left lane 129 for
  1652, merge and exit lanes 69 for 116; 8.2 µs a car a step). Off the motorway the
  lane machinery costs ~5 % (`drivers_follow_the_roads` 190 → 200 µs a step for 30
  cars).
- Any box contact with another car crashes it: a loose `RigidBody` on its box with
  ground and obstacle contacts, asleep once still. Spawn 260–550 m from the player
  (50 m at the start), despawn past 700 m (crashed 350 m).
- Each driver keeps its path, rebuilt only when the route changes (rebuilding every
  step cost 4× and a small server couldn't keep up).
- Honking (`horns.rs`): occasions: braking harder than 4 m/s² (`HARD_BRAKING`; over
  once it eases under 2) for a car ahead (a player's or traffic's, not a line or a bend,
  so also one that pulled out in front: no separate right-of-way check); standing
  (under `STANDING`) `WAIT` 6 s behind a car standing (under `CRAWLING`) that isn't
  queued itself (a player's, a wreck), once per wait (a wait ends moving over
  `CRAWLING`); held at a give-way line past `PATIENCE`, once. Chance per occasion
  (`chance`): calm 5 % to keen 20 % (by `eager`), aggressive 60 %. A toot 0.2–0.4 s;
  aggressive ones 30 % a long one (1 s), 30 % two toots 0.15 s apart. `COOLDOWN` 20 s
  between honks. Answers: a honk begun this step that isn't an answer (traffic's, or a
  player's `Visitor::horn` turning on) is heard by traffic within `ANSWER_RANGE` 40 m in
  its realm, the nearest first; the first that rolls under half its chance answers after
  0.5–1.5 s (`ANSWER_DELAY`), the rest don't. Tests:
  `traffic_honks_on_occasions_at_its_temperaments_rate` (4000 seeds: 0.051, 0.202,
  0.600), `a_wait_is_one_occasion_once_long_enough`,
  `traffic_honks_no_more_often_than_the_cooldown`, `a_crowd_answers_a_honk_once` (30
  aggressive drivers within 30 m, a player honking 20 times: 20 answers, one each, none
  answered), `traffic_honking_at_each_other_never_loops` (60 aggressive drivers 9 m
  apart, occasions about every 40 s each for 10 minutes: 395 honks, 395 answers, each
  0.5–1.5 s after a honk within 40 m, quiet once the occasions stop),
  `traffic_honks_at_a_car_standing_in_its_way` (11 of 20 aggressive drivers coming up
  to a wreck honk, braking or standing; the wreck never).
- **Engines and gears** (`traffic/powertrain.rs`: proper sound and accelerations,
  cheaply): per chassis its factory gears, final drive, driven wheels and the base
  engine's full-throttle torque curve (`Powertrain`, every 500 rpm, made when first
  needed); per driver a `Shifter` (keenness sets shift points, launch rpm and how much
  torque it uses, 45–80 %, but enough for 0.6 m/s² if the car has it): kickdown,
  clutch slip pulling away, load = torque for the wheel force over the curve, 0.4 s
  without pull per shift, turbos spool with rpm and load. The IDM's acceleration is
  capped by `most_acceleration`.
  Only the server's `Motion` changes.
