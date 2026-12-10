# Reference: cars

Reference for the notes in `src/physics/CLAUDE.md` (and `src/sim/CLAUDE.md`), read the
section a task needs: the test printers and tools for measuring cars and engines (when
tuning or checking a change's effect), measured numbers, and the details behind the notes'
summaries (collisions, tire heat, relaxation). Section names match the notes'. Traffic's
reference is in `src/traffic/NOTES-reference.md`, the engine's in
`src/physics/engine/NOTES-reference.md`.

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

## Collisions: details

- **Collisions** (`physics/collision.rs`, `obstacles.rs`): a car's body is one box
  (`CarSetup::hull`, from the body's outline, widened to open wheels); 26 points on it
  push against the ground. Houses (`buildings::Shell`, up to the ridge) and tree trunks
  (`trees::Tree::trunk`; bushes none), fences, bridge parapets, foot bridges' piers and
  the edge barricades (`obstacles::build`) are `Upright` boxes in a CSR grid of 8 m cells in
  `Terrain::obstacles` (610k, ~17 MB, built by a startup system in ~0.15 s; **empty in
  tests unless set**). Box against box by separating axes (edge axes need a 5 % better
  overlap to win), the contact point by projecting back and forth between the boxes.
  Impulses (sequential, accumulated, with friction, restitution above 1 m/s, 40 % of the
  overlap pushed out per step by moving the bodies) between `RigidBody::integrate_velocity` and
  `integrate_position`. Car against car is the server's: `sim::collide_cars` over the
  pairs of players' cars after their steps (`server::step_shadows`; traffic has its own);
  the game pushes its own car off the others as the server has them (`sim::push_off`).
  Crashes feed `Car::knocks` (crash sounds, rumble). No body
  damage or wheel collisions; a crash at speed just stops the body (wheel spin left as
  it was).
- **Hard crashes** (`sim/crashes.rs`; the ignored `hard_crashes_report` prints them):
  a car into a house at 150 km/h, head-ons at a combined 250 km/h, on its roof against a
  wall, wedged between two others, 200 random throws at a house. Where the energy came
  from: the explicit gyroscopic term (a throw into the house at 38 m/s came off rolling
  at 29 rad/s about the car's length and gained 66 kJ in 0.6 s in the air; the throws
  reached 2e18 rad/s; free at 29 rad/s it went to NaN in 3 s, implicitly it keeps 83 %),
  and the push left as speed (wedged from rest +990 J in a step, 7.8 times what the cars
  had; rammed from both sides at 25 m/s +727 J; the house +184 J). Now no contact gains
  more than rounding (under 1 J). The energy net never acts in these; the spin hold does
  (the house leaves at 12.5 rad/s, not 15.4; the throws' fastest, before a hard hit,
  27 rad/s, was 38).
  - Why hits spin cars fast: the body's roll inertia is the sprung box's alone (the
    hatch 192 kg·m² about its length, against ~1300 about the others), so a hit at a
    roof or floor edge trips it fast. The suspension's arms aren't in the body's energy:
    tumbling, they trade ±5–10 % with it back and forth (the throws: up to 40 kJ), no
    net gain over seconds.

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
