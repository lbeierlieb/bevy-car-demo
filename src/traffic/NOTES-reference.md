# Reference: traffic

Reference for the notes in `src/traffic/CLAUDE.md`: the reasons and details behind its
rules that the files' headers don't give. The numbers are the named constants in the
code (most at the top of `mod.rs`; each file's own at its top), not repeated here. Read
the part you're about to change.

## Tests that print measurements

Ignored: `motorway_runs_over_seeds` (below), `finding_plots_costs` (what finding field
plots costs, see "Tractors" in the notes), `write_rig_wavs` (the lorry's and the
tractor's engines written as WAV files, for listening) and
`draw_the_network_round_a_point` (`network.rs`: an SVG of the junctions round `NETWORK_AT="x,z,radius,out.svg"`). The tests of `tests/`
and of `network.rs`, `junctions.rs`,
`lights.rs` and `horns.rs` print what they measure (run one with `-- --nocapture`), so
counts and times for Gerach come from them, not from the notes:

- `narrow_roads_and_the_dead_ends_they_leave` (`network.rs`): every single-lane stretch
  and every dead end of the network where a car road goes on.
- `junctions_have_rules_and_conflicts`: the junctions' census (rules, ways, conflicts).
- `traffic_lights_take_turns`: the signalled junctions and their legs.
- `giving_way_makes_fewer_junction_crashes`: crashes, distance and step time with and
  without giving way; `drivers_follow_the_roads`: the step's cost.
- `a_busy_motorway_southbound` and `…_northbound`: three minutes on each carriageway,
  full from the start (`motorway_run`): its health, the flow past cordons along it, the
  trips between them, the lanes' speeds and use, merges and exits, the cost per car;
  `MotorwayRun::check` says what each holds to. Their bounds come from
  `motorway_runs_over_seeds` (ignored, about a minute): each measure's mean, spread and
  range over many seeds each way (`MOTORWAY_SEEDS`).
- `the_roads_around_a_player_decide_how_busy`: the cars per km by kind of road round
  a village and round a lone country road after a minute at midday.
- `cars_up_every_ramp_get_up_to_speed`: how soon after coming on a lone driver up each
  ramp is up to speed.

## The network

- Lanes at joints are apart only by the bend there (no mitre at edge ends;
  `lanes_run_on_across_joints_by_turn_lanes`).
- Through drivers at a taper stay near the lane's middle without braking (that's what
  `SMOOTH` is for); turners are in the turn lane's middle for the last metres.

## Junctions and giving way

- A stop or give-way line counts on a leg in when it lies on it within `LINE_REACH` of
  its end, nearer that end than the other, and not on the node itself (there it would
  be on every leg of its road).
- Where a driver waits (`Entrance::wait`): before its lane's end by the crossed road's
  half width and a little, and before where its way first meets another's, within
  `LEAST_WAIT` and `MOST_WAIT`; then farther back (`WAIT_STEP`s) until the front corners
  of one waiting in any of the leg's lanes keep `BESIDE` from every other leg in's lanes
  (legs meeting at a sharp angle, a turn lane running up beside another leg): at Gerach's
  busiest signalled junction one waiting in a turn lane stood in the way of the leg
  beside it, and with a queue reaching back through the unsignalled junction next to it
  that was a gridlock.
- Deciding (`give_way`, `may_go`): one giving way needs to be through each point (its
  back `CLEAR_BEHIND` past) its temperament's gap (more where ways merge, `MERGE_TIME`)
  before anyone with priority gets there. Those faster than `MOVING` are taken at their
  speed, slower ones as speeding up from where they are. One with priority waits for
  one already going if it would get there less than `LET_THROUGH` after that one's
  through.
- A stop at a stop line is standing still within `STOPPED_AT` of it. Players' cars count
  when heading within `PLAYER_MISS` of a point.

## Traffic lights

- The queue rule (one standing queued isn't coming): without it a left turner at an
  unsignalled junction next to a signalled one waited for good for a car queued through
  it.
- The room rule (no going in while something stands in the way out): without it cars
  stood in the box when the cross traffic's green came and some never got through.
- Left turners waiting for an oncoming queue clear on amber (as people do) rather than
  wait a whole cycle more.
- `traffic_lights_hold_drivers_on_red` is at the busiest junction because it has another
  signalled junction and an unsignalled one close by: both rules came from it, and the
  wait beside another leg.

## Overtaking

What `overtaking.rs` checks, in order; its header gives the idea, this the conditions:

- Whom: a leader near enough, slower by the temperament's share (or crawling), not
  queued (`Driver::blocked`: following within its gap + `QUEUED`, or held at a line) nor
  passing, followed for the temperament's patience (`STANDING_PATIENCE` for one
  standing). Looked at again every `LOOK_AGAIN`, not for `REST` after a pass, never out
  longer than `LONGEST`.
- The distance needed: the time to gain the gap, both lengths and the room to pull back
  in (`BACK_GAP`, `BACK_TIME`), speeding up at `COUNT_ON` of what its car gives flooring
  it (`Shifter::floored_acceleration`) up to `PASS_SHARE` of the limit and no faster than
  the path's bends there allow (`Path::bends`; at a walk: its temperament's acceleration
  up to `PASS_SLOW`), plus `PULL_TIME`; and the way it goes meanwhile. Where the bends
  don't let it go `FASTER` than what it passes, no pass.
- The road: two-way that far and a little more, no junction within it (nor one it's
  still in), no narrow part near. The road ahead as it lies (`RoadAhead`, up to
  `SEE_FAR`: its lane, on at each node along the straightest way within `STRAIGHT_ON`,
  whatever the route): no junction, level crossing (`Edge::rails`) or end within the
  distance.
- Nothing in the way: anything near the road ahead's oncoming lane (`IN_THE_WAY`, past
  the distance `SEE_WIDE`) standing or going its way within the distance, or coming and
  there before it's back with its care to spare, stops it (looked at again every step
  while out: it drops back).
- Sight (only to start): the road ahead must be seen (`RoadAhead::sight`) for the
  distance plus how far one coming at `SPEEDING` the road ahead's highest limit goes in
  the time it's out plus its care, so nobody unseen can meet it. A point is seen when
  every road point before it lies under the line from `EYE` to `SEE_OVER` above it, and
  where that line leaves the road by more than `SIGHT_WIDTH` (across a bend) the ground
  under it is lower and open land (fields, meadows, water, paved; not houses, gardens,
  yards, scrub, woods). A dead end ahead is seen past. At a walk round something
  standing the distance plus its care at that speed does (one coming sees it and
  stops). Measured: `cars_get_past_tractors_on_country_roads` (the tractor test, with
  cars coming the other way) prints how long cars stay behind tractors; most of the
  rest is hills, woods and villages in the view, and junctions.
- Out: the other way's lane (`network::lanes_apart`), flooring it (`PASS_ACCELERATION`,
  the engine limits it) up to `PASS_SHARE` of the limit; after, `Driver::boost` eases off
  at `SETTLE`. Something standing is passed so where that's clear (and its far side plus
  `ROOM` is within the other lane), else at a walk (`PASS_SLOW`) only as far out as its
  far side plus `ROOM`, which needs a far shorter clear way.
- Moving over: a quintic in the distance driven (`Swerve`, level at both ends, starting
  from the slope and bend it has, so dropping back mid-move has no kink) over
  `SWERVE_TIME` at the speed it'll have halfway (`DROP_TIME` dropping back); round
  something standing short enough to be out far enough before it, not under
  `TIGHTEST`. While moving over it goes no faster than its temperament takes a bend as
  sharp as the move's sharpest left (`CORNERING`): from standing behind something it
  pulls out at a walk, then floors it.
- Behind something standing that isn't queued nor passing, where it might go round it
  (`may_go_round`: two-way road, no narrow part, no junction within `ROUND_JUNCTION`
  past it), a driver stops `ROUND_GAP` back instead of `STANDSTILL_GAP`: room to pull
  out. Closer (a car stopping right in front of it), the move goes on at `CREEP` while it
  stands: it turns out on the spot.

## One-way roads and slip lanes

- Slip lanes (`slip_turns`): a one-way single-lane chain from a junction on road A to
  one on road B. At another junction reached from A's within `SLIP_REACH` (the shortest
  way, not through B's) and leading to B's within it (not through A's), the turns on the
  slip lane's side (judged as `turn_side`) are dropped, unless that leaves no way on.
- The motorway's ramps themselves meet no such junction.
- Drivers don't signal into slip lanes (they leave under `SIGNAL_TURN`).

## Narrow parts

- Waiting lines (`network::Narrows`): on each wider leg leading in, where its two ways'
  lanes are still `WAIT_APART` apart (in the merge), at least `WAIT_BEFORE` before. The
  exceptions:
  - at a junction end, where lanes don't merge, the line is `WAIT_BEFORE` before it;
  - where a junction cuts the merge short (the west end of Baunach's bridge in
    `Terrain::baked_with_narrow_bridge`), the lines go on the legs into that junction,
    before it;
  - where the wider road's lanes never get `WAIT_APART` apart (the long single-lane
    bridge), the lines are where they're widest.
- No spawn spots between a part and its lines.
- `admit` (each step before the drivers, per realm and part with someone coming): a
  driver tracks the next part on its route (`Driver::narrow`, an `Approach`) once the
  line is within its stopping gap plus `DECIDE`. It's let go unless someone inside
  comes the other way (traffic by its route, players' cars (`Visitor`) and wrecks by
  their middle within the road's width of the centreline) or someone at the other end
  has been held longer (ties: the lower id).
- Held, it stops with its bumper at the line. Let in, it counts as going in (blocking
  the other end). Past the line by `COMMITTED` it goes on whatever; before that, a
  player's car inside takes back the go.
- One let in behind a held one lets that one in too (no deadlock behind).
- Saturated, the sides alternate car by car.
- Server-side only: not in a snapshot or message.
- Two cars passing at a crawl in a sharp junction corner may touch (east of the Baunach
  bridge), so the bridge tests take drivers off 3 s after they're out of the part.

## Indicators

- Decided once, when the corner's end (`Path::seam`) is within `SIGNAL_TIME` at the
  speed then (at least `SIGNAL_LEAD`), and kept until past it: slowing for the turn
  would otherwise switch them off again.
- On where it could have gone another way (`Network::next` gives more than one) and the
  way out of the corner turns more than `SIGNAL_TURN` from the car's heading then. The
  way out is judged over `SIGNAL_CHORD` past the seam, not into the next corner, but
  past a stub (a leg with almost no straight part) by where that leads: Gerach has many
  stubs (dual junctions).
- A dead end's U-turn signals left. A wreck shows its hazards (`Lamps::HAZARDS`) until
  it despawns.

## The motorway

- `Across` holds, per point of a carriageway's lane, the lanes to its left (up to
  `MOST_LEFT`) and the merge or exit lane's path offset and how open it is.
- MOBIL's parameters are the temperament's (`Temperament::politeness`, `safe`,
  `threshold`, `keep`, `change`). Others in a MOBIL sum drive as a middling driver
  (`Temperament::keen(1.0)`).
- A change needs a gap either side (`LEAST_GAP`) and the lane to go on (`LANE_AHEAD`).
- A change's length: `Temperament::change` × the speed it sets off at (at least
  `CHANGE_SPEED`). Measured (`MotorwayRun::check_lane_changes`, a busy run each way):
  at most 1.8–2.4 m/s across at the set-off speed (2.4 where a merge or exit lane opens
  beside: the lanes' own geometry), heading 3–6° off the lanes (the larger merging
  from a ramp at 60–70 km/h), slip under 1.5° (2.2 once on a merge lane's taper), the
  told yaw rate within 1.5°/s. Moved over with time (smoothstep, 2.5–4 s) it was 2.3–3.7
  m/s and the told yaw rate 50–60°/s off. Following only the line ahead (not the lane
  left) a car standing behind something in a lane ending squeezed past and clipped it;
  not counting a car moving over by where it moves to, two crashed in 32 runs of
  `motorway_runs_over_seeds` (none with either).
- Merging and exits are a must (a gain of `MUST`). Merging, it waits where the merge
  lane is under `OPEN` open, and its safe braking grows with every `MERGE_PATIENCE`
  waited. Before an exit the safe braking is doubled near the end (`LATE_EXIT`) and the
  change forced at `FORCE_EXIT`.
- Ramps' lanes bend over within `RAMP_JOIN` of the carriageway. Without the bend-over a
  driver joined at 22 km/h instead of 32–36 (a corner onto the carriageway's middle).
- Drivers still come off Gerach's ramps at 40–60 km/h: the ramps' own last bends (loops
  of 20–30 m radius at `CORNERING`) just before the join, then the merge lane to speed
  up in.

## Crashes and spawning

A crashed car is a loose `RigidBody` on its box with ground and obstacle contacts,
asleep once still. Cars spawn in a ring round each player (`SPAWN_NEAR` to `SPAWN_FAR`;
`SPAWN_FIRST` at the start) and despawn past `DESPAWN` (`DESPAWN_CRASHED` for wrecks).
How many and on which roads is "How busy the roads are" in the notes; the spots are
kept in cells (`spawn::CELL`) so a player's are found without going through all.

## Honking

`horns.rs`' header has the occasions, the answers and the no-loop rules.

- Braking hard for a car ahead is an occasion whoever had the right of way: there's no
  separate check.
- A wait behind a standing car is one occasion (it ends when the driver moves again).
- An answer goes to a honk begun this step that isn't itself an answer (traffic's, or a
  player's `Visitor::horn` turning on), within its realm.

## Engines and gears

`powertrain.rs`: proper sound and accelerations, cheaply.

- Per chassis (`Powertrain`, made when first needed): its factory gears, final drive,
  driven wheels and the base engine's full-throttle torque curve.
- Per driver a `Shifter`: keenness sets shift points, launch revs and how much of the
  torque it uses (but enough for a least pull if the car has it).
- The IDM's acceleration is capped by `most_acceleration`.
- It only fills the server's `Motion` (its `engine`), which players get as any car's.
