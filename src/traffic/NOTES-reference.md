# Reference: traffic

Reference for the notes in `src/traffic/CLAUDE.md`: the details behind its summary (the
network, drivers on rails, crashes and spawning, engines and gears), with their numbers.
Read it before changing traffic.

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
  or 30 under 5.5 m wide.
- Drivers: front axle on rails along the path (lanes joined by quadratic corners),
  rear axle dragged, body set on the ground under the axles. Speed: intelligent driver
  model towards the lowest of limit × keenness (0.88–1.1) and bend speeds (2.5 m/s²
  sideways) ahead, braking at 2 m/s² for them; leaders are anything reaching into the
  lane ahead (oncoming cars only with their middle within 1 m). Random way at
  junctions (wide roads likelier), U-turn at dead ends (not on one-way roads: there
  the route ends and the car is removed at the end).
- One-way roads: on Gerach 49 one-way edges (23 of the carriageways, 14 slip-road
  ones), all motorway carriageways along their points with the other way on their left
  (`one_way_roads_are_driven_one_way`). Two one-way dead ends, the carriageways
  leaving the map (42 and 61 m inside its edge); no other node is left with no legal
  way on. On a one-way road both ways' lane is the legal way's through lane (3-lane
  motorway stretches with an exit or merge lane: the middle lane, 2-lane ones the
  right), smoothed (`SMOOTH`) like roads with a layout; a wider road's lanes merge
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
  in `traffic/mod.rs` `a_driver_crosses_the_baunach_bridge`,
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
- Any box contact with another car crashes it: a loose `RigidBody` on its box with
  ground and obstacle contacts, asleep once still. Spawn 260–550 m from the player
  (50 m at the start), despawn past 700 m (crashed 350 m).
- Each driver keeps its path, rebuilt only when the route changes (rebuilding every
  step cost 4× and a small server couldn't keep up).
- **Engines and gears** (`traffic/powertrain.rs`: proper sound and accelerations,
  cheaply): per chassis its factory gears, final drive, driven wheels and the base
  engine's full-throttle torque curve (`Powertrain`, every 500 rpm, made when first
  needed); per driver a `Shifter` (keenness sets shift points, launch rpm and how much
  torque it uses, 45–80 %, but enough for 0.6 m/s² if the car has it): kickdown,
  clutch slip pulling away, load = torque for the wheel force over the curve, 0.4 s
  without pull per shift, turbos spool with rpm and load. The IDM's acceleration is
  capped by `most_acceleration`.
  Only the server's `Motion` changes.
