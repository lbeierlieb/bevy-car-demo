# Reference: cars, handling and the engine model

Reference for the notes in `src/physics/CLAUDE.md`, read the section a task needs: the
test printers and tools for measuring cars and engines (when tuning or checking a
change's effect), measured numbers, the R-series V10's specs, and the details behind the
notes' summaries (traffic, collisions, damage, lambda sensors, tire heat, relaxation).
Section names match the notes'.

## Measuring tools (ignored tests that print)

- Every car: `cornering_temperatures` (tires), `roll_stiffness` (roll and load transfer),
  `consumption` (at 100 and 150 km/h), `traffic_shifts_through_the_gears` (traffic's
  powertrains), `power_slides` (with and without traction control),
  `tire_temperatures` (near the limit on a 40 m circle), `steering_feel` (see "Wheel
  support").
- `trace_power_slide` prints one power slide step by step (`SLIDE_CAR=chassis,engine
  SLIDE_TRACE=1`; also `SLIDE_GEAR`, `SLIDE_TC`).
- Cams: `maps::tests::full_load_ve_by_cam` prints full-load VE per profile across the
  revs (`VE_ENGINE`, `VE_HEADERS`, `VE_MADE`, `VE_CAMS`, `VE_FLOW`, `VE_RPM`);
  `engine::tests::factory_engines_on_their_manifolds` prints every factory engine's peaks
  on each of its family's manifolds (`MEASURE=B16,K20R`).
- Checks that hold the cars to their design: `tires_are_sized_for_their_cars` (the cars
  at 70 % grip), `factory_pressures_suit_the_tires`, `tires_hold_a_parked_car` (a parked
  car pushed 0.15 g sideways and along), `abs_keeps_the_wheels_turning`,
  `drivers_follow_the_roads` (30 traffic cars for a minute), `sim::all_wheel_drive`,
  `the_pushrod_v10_pulls_low_and_broad`, `every_factory_engine_idles_and_pulls` (its NA
  torque range starts at 75 N·m/l for the V10).

## Measured

- Traffic: the network is ~151 km, built in ~5 ms; 30 cars cost ~0.21 ms per step for
  all.
- Tires: a 3 s spin at 12 m/s flashes the surface over 100 °C and back within seconds;
  near the limit on a 40 m circle outside cores reach ~50 °C in 30 s and 80 °C in 2 min
  on street tires.
- Bakes: ~1 ms per converged operating point; a whole build ~5 s on one core; with an
  intake phaser ~2 s, both phasers 6 s, with the switching cam 13 s on 4 cores.

## The R-series V10

R80 "8.0 V10" (the Merrow's), 90°, two valves on pushrods, 101.6 × 98.6, CR 9.1, runners
400 mm, headers 500, flow 0.95, a 276° cam on a 130° lobe separation, springs made for
6000 (float 6380 rpm), flywheel 0.35; 545 N·m at 1500, ~637 N·m at 3900, peak 305 kW at
5100, idle 850. 0.86 × 0.78 × 0.60 m, 300 kg (long block item `r80`, 210 kg).

## Traffic: details

  - Network: roads 4 m and wider (not water) split into edges at shared OSM points, a
    lane each way a quarter of the width right of the centreline (1.05–2.6 m). Speed limits every 20 m, German defaults from what the map has: open
    road 100 (6 m+), 80 (4.5 m+), 60; unpaved ≤ 50; 8 houses within 90 m = built-up, 50,
    or 30 under 5.5 m wide.
  - Drivers: front axle on rails along the path (lanes joined by quadratic corners),
    rear axle dragged, body set on the ground under the axles. Speed: intelligent driver
    model towards the lowest of limit × keenness (0.88–1.1) and bend speeds (2.5 m/s²
    sideways) ahead, braking at 2 m/s² for them; leaders are anything reaching into the
    lane ahead (oncoming cars only with their middle within 1 m). Random way at
    junctions (wide roads likelier), U-turn at dead ends.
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
  above 75 % of strength, `load^40` per cycle; broken = wrecked). Engine-wide: head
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
