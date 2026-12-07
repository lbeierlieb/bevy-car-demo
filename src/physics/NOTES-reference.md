# Reference: cars, handling and the engine model

Reference for the notes in `src/physics/CLAUDE.md`, read the section a task needs: the
test printers and tools for measuring cars and engines (when tuning or checking a
change's effect), measured numbers, the R-series V10's specs, and the details behind the
notes' summaries (traffic, collisions, damage, lambda sensors, injectors and knock, tire heat, relaxation).
Section names match the notes'.

## Measuring tools (ignored tests that print)

- Every car: `cornering_temperatures` (tires), `roll_stiffness` (roll and load transfer),
  `consumption` (at 100 and 150 km/h), `traffic_shifts_through_the_gears` (traffic's
  powertrains), `power_slides` (with and without traction control),
  `tire_temperatures` (near the limit on a 40 m circle), `automatic_numbers` (the
  Harlow automatics: stall, creep, 0–100, shift points), `steering_feel` (see "Wheel
  support"), `supercharged_cars_through_the_gears` (`sim::blown`: every manual trim
  stock and with each supercharger on its own ECU and clutch, with a clutch pedal and
  with the automatic clutch: times to 100/150/200 km/h, the clutch's slip, the engine's
  torque against the clutch's, how often the revs swung from step to step).
- `trace_power_slide` prints one power slide step by step (`SLIDE_CAR=chassis,engine
  SLIDE_TRACE=1`; also `SLIDE_GEAR`, `SLIDE_TC`).
- Cams: `maps::tests::full_load_ve_by_cam` prints full-load VE per profile across the
  revs (`VE_ENGINE`, `VE_HEADERS`, `VE_MADE`, `VE_CAMS`, `VE_FLOW`, `VE_RPM`);
  `engine::tests::factory_engines_on_their_manifolds` prints every factory engine's peaks
  on each of its family's manifolds (`MEASURE=B16,K20R`).
- Heads: `cycle::tests::head_flow_bench` (every factory head and the race-ported K20R's
  and N16's: the mean intake flow coefficient per cam profile, flow-bench flow at 0.1,
  0.2 and 0.3 × the valve's diameter of lift, the 10–90 % burn and MBT spark flat out at
  1500, 3000 and 6000 rpm); `built_k20r_peaks`, `built_n16_peaks` (the shops' builds).
- Knock: `engine::tests::factory_power_and_knock` (every factory engine's peaks, its knock
  settled at three throttles with and without the mixture's shift, the shift flat out),
  `factory_tip_in_knock` (knock in tip-ins, with and without it, and λ against what the
  ECU means), `trace_tip_in` (one tip-in step by step: `TIP_ENGINE`, `TIP_RPM`, …).
- Checks that hold the cars to their design: `tires_are_sized_for_their_cars` (the cars
  at 70 % grip), `factory_pressures_suit_the_tires`, `tires_hold_a_parked_car` (a parked
  car pushed 0.15 g sideways and along), `abs_keeps_the_wheels_turning`,
  `drivers_follow_the_roads` (30 traffic cars for a minute), `sim::all_wheel_drive`,
  `the_pushrod_v10_pulls_low_and_broad`, `every_factory_engine_pulls` (its NA
  torque range starts at 70 N·m/l for the sixties V8), `every_factory_engine_starts_on_the_starter`
  (and idles within 100 rpm of its ECU's idle).

## Measured

- Traffic: the network is ~151 km, built in ~5 ms; 30 cars cost ~0.21 ms per step for
  all.
- Tires: a 3 s spin at 12 m/s flashes the surface over 100 °C and back within seconds;
  near the limit on a 40 m circle outside cores reach ~50 °C in 30 s and 80 °C in 2 min
  on street tires.
- Bakes: ~1 ms per converged operating point; a whole build ~5 s on one core; with an
  intake phaser ~2 s, both phasers 6 s, with the switching cam 13 s on 4 cores.

## Automatic gearbox: measured

The Harlow's 10-speed (`sim::automatic`; the ignored `automatic_numbers` prints all of
it), on flat ground, warm tires, traction control:

- Stall (full throttle, wheels held): H50 2580 rpm, D23T 1740 (off boost: one converter
  for both; the targets were 2600 and 2400). The V8's rear brakes alone don't hold its
  stall torque (the rears spin with the brake floored), so the test holds the wheels.
- Creep at idle (850 rpm): 7.3 km/h (2.3T) and 7.5 (5.0) in D, 7.1 / 7.2 backwards in R.
- 0–100 km/h: 2.3T D 7.6 s, S 5.6, manual (the bot) 6.6; 5.0 D 6.0, S 4.8, manual 5.6.
  S beats the bot's manual: the converter's multiplication launches better than the
  bot's clutch, which bogs (the manuals' times are ~1 s slower than the real cars').
- D flat out: up at ~3300 turbine rpm (engine at most 3390 / 3460 rpm), into 2nd at
  27 km/h, 3rd 42, 4th 59, 5th 71, 6th 85, 7th 101, 8th 130, 9th 153 (both trims alike).
- S flat out: up 300 under the redline (6200 / 7200), the 2.3T at 51, 80, 113, 136 km/h,
  the 5.0 at 58, 91, 132, 160.
- At 60 km/h on a light pedal: D in 8th; floored it kicks down to 5th; at 60 % it holds.
  S cruises in 4th, at 60 % goes to 3rd, floored to 2nd.
- A steady pedal (10–50 %) from standing for a minute: at most one more shift up after
  30 s, never back down, in D or S.
- P holds a 15 % slope both ways (moves under 5 cm); the S drift (`handling::drift`, 30°)
  holds second.

## The R-series V10

R80 "8.0 V10" (the Merrow's), 90°, two valves on pushrods, 101.6 × 98.6, CR 9.1, runners
400 mm, headers 500, pushrod ports shrouded 0.12, a 276° cam on a 130° lobe separation,
springs made for 6000 (float 6380 rpm), flywheel 0.35; 546 N·m at 1500, 639 N·m at
4000, peak 303 kW at 5000, idle 850. 0.86 × 0.78 × 0.60 m, 300 kg (long block item `r80`, 210 kg).

## Traffic: details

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

## Collisions: details

- **Collisions** (`physics/collision.rs`, `obstacles.rs`): a car's body is one box
  (`CarSetup::hull`, from the body's outline, widened to open wheels); 26 points on it
  push against the ground. Houses (`buildings::Shell`, up to the ridge) and tree trunks
  (`trees::Tree::trunk`; bushes none) are `Upright` boxes in a CSR grid of 8 m cells in
  `Terrain::obstacles` (610k, ~17 MB, built by a startup system in ~0.15 s; **empty in
  tests unless set**). Box against box by separating axes (edge axes need a 5 % better
  overlap to win), the contact point by projecting back and forth between the boxes.
  Impulses (sequential, accumulated, with friction, restitution above 1 m/s, 40 % of the
  overlap pushed out per step) between `RigidBody::integrate_velocity` and
  `integrate_position`. Car against car is `sim::collide_cars`, over all pairs in
  `simulate` after the steps (on the server between players' cars in `step_shadows`;
  traffic has its own). Crashes feed `Car::knocks` (crash sounds, rumble). No body
  damage or wheel collisions; a crash at speed just stops the body (wheel spin left as
  it was).

## Damage: details

- **Damage** (`damage.rs`; user's decision: interference engine, engine and turbo only):
  wear 0..1 per part. Per cylinder (a fixed spread so they fail one by one; up to 12,
  `damage::MAX_CYLINDERS`): pistons (knock ÷ `piston_toughness`; holed = dead cylinder),
  valves (float past 6 %: they meet the pistons; bent = dead cylinder), rods (fatigue
  above 75 % of strength, `load^40` per cycle; broken = wrecked), scuffing (`scuff`: mean
  piston speed past `BottomEnd::piston_speed`, `Strain::piston_speed`; 0.003/s × (overshoot
  / 5 %)⁴: ~5 min 5 % past, ~4 s 15 % past, at once from 30 %; seized = dead cylinder;
  scuffed rings cost efficiency as knocked ones do, the larger of the two counts; the
  "Piston n" line shows the larger). Engine-wide: head
  gasket (coolant overheating, peak pressure with knock spikes; blown = less efficiency,
  coolant heated), bearings (oil overheating; spun = wrecked), turbo (over 520 m/s tip
  speed, bursting 12 % past it; turbine inlet over 1150 °C; failed = no boost).
  - Rod loads: pull m·r·ω²·(1+r/l) at TDC, push from the baked peak pressure (raised by
    spark advance, saturating at +35 %; knock spikes only for the gasket) against 2.5×
    the strength in buckling; peak pressure averaged over 0.1 s.
  - Valve float speed from spring force at full lift, moving mass, lift and duration
    (`ValveTrain::float_rpm`); floating loses VE.
  - The factory tune is knock-limited at boost and stays safe; greedy spark on race fuel
    with big boost breaks stock rods. Factory tunes richen where the turbine inlet would
    come within `TURBINE_MARGIN` (40 K) of its limit (otherwise a turbo engine lost its
    turbo in ~10 min of hard driving). Repairs are new parts.

## Lambda sensors: details

- **Lambda sensors and closed loop**: the engine slot "Lambda sensor" (narrowband stock,
  wideband: `EngineHardware::wideband`, live, not in the fingerprint). `Sensors::lambda`
  is the last step's exhaust λ (`Engine::exhaust_lambda`); the ECU's sensor follows it
  (`SENSOR_LAG` 80 ms). The loop closes only below `PART_THROTTLE` (80 %; user's
  decision), never at full throttle. Narrowband: only where the target is λ = 1
  (±0.005), the trim jumping 2 % at each switch and ramping 8 %/s, so λ hunts round 1 by
  a percent or two; wideband (with an ECU model with `wideband`): integral to any target
  (`WIDEBAND_GAIN`); otherwise the trim lets go (`TRIM_RELEASE`). `Ecu::trim_limit` (±25 %
  factory, tune setting "Closed loop trims up to"). No long-term trims.
  `Actuators::lambda_sensor`, `trim`; the tuning shows them by the true λ, the telemetry
  (2) only the sensor.

## Injectors and knock: details

- **Factory injectors** (`catalogue::parts::FACTORY_INJECTORS`, dead time 0.9 ms), sized
  so the factory engine flat out holds them open 80 % where it burns the most fuel; most
  duty flat out (`factory_engines_have_injectors_to_spare`): B16 138 cc/min 79.8 %, B20
  166 79.9 %, B16R 261 79.4 %, R80 284 78.7 %, K20 242 80.1 %, K20R 311 80.4 %, K24 259
  79.7 %, D23T 625 80.3 %, H50 345 80.1 %. Shops' sets: 240 (0.90 ms), 310 (0.95), 440
  (1.00), 550 (1.05), 750 (1.10), 1000 (1.15), 1300 (1.20).
- Measured: the B16T on the B16's 138s (ECU told) at 5000 rpm flat out: duty 130 %,
  λ 1.07, 188 N·m, 1173 °C; on 310s λ 0.82, 203 N·m, 1078 °C. The K20 on 440s with its
  stock ECU: flat out at 4000 λ 0.49 (0.88 on its own); at part throttle (10 %, 3000 rpm)
  the trim at −25 %, λ 0.77; on 310s trimmed out (λ 1.01); a programmable ECU told
  440 cc/min: λ 0.880, as the factory's. The D23T on 310s (told) at 6000 rpm: λ 1.15,
  knock 1.2° (none on its own 625s, and none without the mixture's shift).
- **Mixture and knock**, measured (`factory_power_and_knock`, `factory_tip_in_knock`):
  peaks unchanged (B16 66.24 kW … H50 345.73); settled at a third, two thirds and full
  throttle no factory engine knocks (the D23T 0.48° at 6000 rpm two thirds without the
  mixture's shift, none with it); flat out the mixture moves the limit +1.7–1.8° (NA,
  λ ≈ 0.88), D23T +1.9–4.4°, F47 +2.1–2.3°.
- **Tip-ins** (`factory_tip_in_knock`: from 0, 10, 30, 60 % to 40, 70, 100 % at 1500,
  2500, 3500, 5000 rpm, the first second; `trace_tip_in` prints one step by step).
  Before transient fuelling the ECU fuelled and fired for the manifold of the step
  before: the B16 from 5 % to flat out at 2000 rpm ran λ 5.0 with the spark 30.5° on a
  19.3° limit (11° of knock) in the first step, λ 0.935 (0.88 meant) in the second; out
  of the overrun cut λ up to ~60 × what was meant. Every injected factory engine knocked
  in its tip-ins (°·s summed over the 48: B16 0.649, B20 0.70, B16R 1.05, R80 0.13, K20
  0.87, K20R 1.59, K24 1.02, D23T 0.43, H50 2.12; up to 22–31° in one step), 2–2.5 %
  more with the mixture's shift than without. With it (`Ecu::manifold_ahead`): none
  knocks at all (0 °·s, 0° in any step), the K20's sensor hears nothing; λ within 0.93–1.02
  of what the ECU means at the manifold's pressure for the NA engines (B series and R80
  0.99–1.01, K20 0.93 at 5000 rpm from 30 % flat out), the D23T 0.85–1.08 (its model
  fills the ducts ahead of the throttle faster than the real compressor side does: two
  steps a little rich). Peaks (`factory_power_and_knock`) and cruising consumption
  (`consumption`) unchanged (H50 at 100 km/h 10.5 → 10.4 L/100 km, rounding). The
  carburettor's F47 is as before (0.026 °·s).
- **Knock control**, measured (`knock_control_pulls_the_spark_back_until_it_stops`, K20
  stock ECU, spark 12° past its map, 2000 rpm from a light throttle to flat out): knock
  7.6° in the tip-in step, 5.4° at 0.1 s (3° back), 2.1° at 0.2 s (6°), none from 0.3 s
  (9°); given back 0.5° every 0.5 s to 7° at 2.3 s, light knock (0.37°, unheard) until
  0.9° at 2.8 s pulls it to 9.5°, and so on. Without the sensor 12° knock on. Sensitivity
  200 %: from ~4800 rpm the noise counts (at 6400 rpm 10° back without knock).

## Tire heat: details

  - Heat: surface per rib (sliding heat, the road's share growing with √slide speed;
    cools into the core, the air, and the road only while sliding), core per rib (0.7 of
    the flex power × (load + grip force)), carcass and air (0.3 of the flex; sets the
    pressure by the gas law from `inflation`, the cold pressure). Pressure also sets
    vertical stiffness ((p + 0.6)/(2.5 + 0.6)), the peak slip angle and rolling
    resistance. A spin flashes the surface hot and back within seconds; cores heat over
    minutes (measured in the reference).

## Relaxation: details

- Relaxation: `Corner::slips` are the slip ratio and the slip angle's tangent the tire
  acts on, lagging the patch (`TireParams::relax`, exact exponential over the substep;
  standing, they integrate the creep, so the carcass is a spring). Lengths
  (`TireParams::relaxation`): 0.5 m across on the reference tire (`RELAXATION`,
  × sidewall height^0.4, × √(load/design), ÷ pressure stiffness), 0.15 of that along;
  shortened by the Magic Formula's local slope (to 0.1 at saturation), since the
  first-order model otherwise winds up a huge deflection in a slide. Low-speed damping
  below 4 m/s (0.01 s along, 0.03 s across) against the **unshortened** lengths (against
  the shortened one it blew up on locked wheels). No slip floor (only the steady `force`
  for tests). `tires_hold_a_parked_car` pushes a parked car 0.15 g sideways and along.

## The live axle: measured

The Corwin (`a_live_axle_keeps_its_wheels_square_to_the_road`,
`the_leaves_wind_up_under_the_drive`, ignored `axle_tramp`): round a 60 m circle at 0.5 g
its body rolls 2.1° (5.0°/g with the 20 mm front bar at 550 N·m/°, no rear bar; load
moved 66 % front on 60 %) while its rear wheels lean only 0.32° against the road, both
alike (the outside tire squashed more); the Harlow's wishbone rear leans with its body
(outside −0.24°, inside −2.13° from −1° static). Pulling hard in first a housing winds
0.060 rad for 739 N·m. Launches (clutch dumps at 4000 and 5500 rpm, floored on the
automatic clutch, the automatic) show no tramp: the rear loads swing 30–50 N rms at 2–7
Hz on dumps, ~400–470 N at 3–6 Hz pulling away (the body's pitch), with the leaves' damping
at 36 or at 8. The geometry: `a_live_axle_tilts_both_wheels_together` (roll centre ~0.29 m).

## Heads with a port-flow multiplier: measured

The heads as they were with a port-flow multiplier (one number on the valves' whole area and the
runner's and header's), for comparing the geometry's heads against. `head_flow_bench`:

| Head | mean Cf (per cam) | bench 0.1 / 0.2 / 0.3 d (cfm) | 10–90 % burn, MBT at 1500 / 3000 / 6000 rpm |
|---|---|---|---|
| B16 | 0.283 | 53 / 86 / 104 | 24.5° 12.9°, 27.2° 19.5°, 34.8° 29.3° |
| B20 | 0.288 | 63 / 102 / 123 | 25.4° 14.5°, 28.1° 20.9°, 36.3° 31.2° |
| B16R | 0.257 / 0.399 | 131 / 215 / 259 | 25.1° 12.2°, 28.7° 19.8°, 31.8° 25.9° (cam 1 at 6000: 30.7° 25.0°) |
| R80 | 0.304 | 100 / 163 / 196 | 27.6° 19.1°, 30.5° 25.0°, 36.8° 33.2° |
| K20 | 0.385 | 93 / 152 / 183 | 25.6° 14.1°, 28.6° 20.8°, 31.9° 26.8° |
| K20R | 0.418 / 0.488 | 154 / 251 / 302 | 25.3° 12.5°, 27.8° 19.1°, 30.6° 24.8° |
| K24 | 0.385 | 95 / 156 / 188 | 25.7° 15.0°, 28.5° 21.3°, 32.5° 27.7° |
| D23T | 0.401 | 101 / 165 / 198 | 26.0° 15.2°, 28.8° 21.6°, 31.9° 27.2° |
| H50 | 0.403 | 163 / 266 / 321 | 26.5° 14.2°, 29.2° 20.8°, 31.5° 26.0° |
| F47 | 0.181 | 54 / 89 / 107 | 26.9° 17.3°, 29.7° 23.4°, 42.3° 38.0° |
| N16 | 0.350 | 70 / 114 / 137 | 24.6° 14.1°, 27.7° 20.7°, 30.9° 26.4° |
| K20R race-ported | 0.502 / 0.585 | 184 / 301 / 363 | as the K20R |
| N16 race-ported | 0.420 | 83 / 137 / 164 | as the N16 |

(The K20S is the K20R's head.) Peaks then (`factory_engines_on_their_manifolds`): B16
153 N·m, 66 kW at 5000; B20 188, 79 at 4500; B16R 171, 129 at 8000; R80 633, 303 at
5000; K20 211, 119 at 6500; K20R 225, 160 at 7500; K24 242, 122 at 5500; K20S 285, 231
at 8500; D23T 374, 217 at 6000; H50 558, 345 at 7000; F47 352, 137 at 4500; N16 138, 86
at 6500; W20 206, 115 at 6500; B16T 229, 106 at 5000. The built K20R 229 N·m, 221 kW at
10,000 (limit 10,100); the built N16 197 N·m, 139 kW at 7000 (limit 7900).

## Heads from their geometry: measured

`head_flow_bench` with the heads' ports (`ports.rs`) and the burn from the charge's
motion (10–90 % burn, MBT and the charge's speed in the intake ports, flat out; idling
850 rpm at 30 kPa):

| Head | mean Cf (per cam) | bench 0.1 / 0.2 / 0.3 d (cfm) | 1500 / 3000 / 6000 rpm | idling |
|---|---|---|---|---|
| B16 | 0.284 | 54 / 86 / 104 | 24.3° 12.7° 30 m/s, 21.6° 13.9° 58, 32.5° 27.1° 80 | 38.7° 20.4° |
| B20 | 0.286 | 63 / 101 / 122 | 24.7° 13.8°, 22.1° 15.0°, 34.0° 29.0° | 40.1° 22.6° |
| B16R | 0.267 / 0.387 | 105 / 171 / 208 | 36.4° 22.8° 20 m/s, 32.4° 23.4° 41, 31.5° 25.6° 76 | 51.9° 30.6° |
| R80 | 0.302 | 99 / 162 / 197 | 26.5° 18.1°, 24.5° 19.2°, 35.2° 31.6° | 43.3° 29.1° |
| K20 | 0.373 | 91 / 147 / 178 | 30.9° 19.2° 25 m/s, 26.2° 18.5° 52, 29.5° 24.4° 85 | 47.2° 28.2° |
| K20R | 0.350 / 0.403 | 118 / 193 / 235 | 34.5° 21.2° 22 m/s, 29.9° 21.1° 45, 28.0° 22.3° 86 | 48.9° 28.1° |
| K24 | 0.373 | 93 / 150 / 182 | 27.6° 16.8°, 23.4° 16.4°, 27.5° 22.8° | 43.2° 25.7° |
| D23T | 0.392 | 95 / 155 / 189 | 29.2° 18.3°, 24.7° 17.6°, 27.5° 22.9° | 46.2° 28.3° |
| H50 | 0.382 | 139 / 227 / 278 | 38.0° 25.1°, 32.8° 24.2°, 34.0° 28.4° | 55.6° 34.7° |
| F47 | 0.198 | 53 / 90 / 115 | 25.8° 16.3°, 27.1° 20.9°, 51.6° 47.0° | 41.7° 26.3° |
| N16 | 0.358 | 74 / 116 / 139 | 27.2° 16.6°, 23.5° 16.6°, 26.5° 22.1° | 41.3° 24.5° |
| K20R race-ported | 0.353 / 0.414 | 133 / 222 / 277 | 41.7° 27.9° 17 m/s, 37.5° 28.2° 35, 34.7° 28.8° 70 (4000: 35.1°) | 55.6° 34.0° |
| N16 race-ported | 0.370 | 83 / 135 / 165 | 33.4° 22.5°, 29.3° 22.2°, 30.7° 26.2° (4000: 28.5°) | 48.3° 30.9° |

Peaks (`factory_engines_on_their_manifolds`): B16 155 N·m, 67 kW at 4500; B20 192, 79 at
4500; B16R 171, 127 at 8000; R80 639, 303 at 5000; K20 211, 117 at 6500; K20R 216, 153 at
7500; K24 244, 121 at 5500; K20S 278, 219 at 8000; D23T 393, 225 at 6000 (233 at 6250);
H50 549, 340 at 7000; F47 351, 134 at 4500; N16 137, 87 at 6500; W20 205, 117 at 6500;
B16T 236, 106 at 5000. Built K20R 216 N·m, 190 kW at 9000 (limit 10,100); built N16 191,
137 at 7500 (7900). With the insides as parts made per engine (no long rods: the rods'
length from the crank; race pistons forged): built K20R unchanged (216 N·m, 190 kW at
9000, limit 10,100: its short-stroke crank's rods come out 1.02× long instead of the
long rods' 1.05×, and the pistons still hold it); built N16 191 N·m, 136 kW at 7500,
limit 7900 (was 137 kW: its stroker's rods are now 0.98× instead of 1.05×). Race porting on the K20 (programmable ECU): less torque at 2000, 124
against 117 kW. Calibration: `FLAME_TRAVEL` sets the factory four-valve heads' 10–90 %
burn at 3000 rpm to 23–33° (B16R and H50 slowest); `MOTION_DECAY` shorter slows the low
revs (race-ported 1500 > 4000 rpm) but took the low-rpm and idle tests with it (W20
pulling away, the F47's idle, the wheel's hands-off settling): 40 ms holds both.

