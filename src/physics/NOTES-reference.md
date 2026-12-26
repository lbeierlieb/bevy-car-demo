# Reference: cars

Reference for `src/physics/CLAUDE.md` and `src/sim/CLAUDE.md`: the ignored tests that
print cars and engines (run one before and after a change to see its effect) and a few
measured numbers. The tires' heat and relaxation are documented in `tire.rs`, collisions
in `collision.rs`. The engine's reference is `src/physics/engine/NOTES-reference.md`,
traffic's `src/traffic/NOTES-reference.md`.

## Measuring tools (ignored tests that print)

Run with `cargo test --profile release-dev <name> -- --ignored --nocapture` (see "Sandbox
workflow"); each one's doc comment lists its environment variables.

- Every car (`sim/handling.rs`): `zero_to_hundred`, `consumption` (at 100 and 150 km/h),
  `roll_stiffness` (roll and load transfer), `cornering_temperatures` and
  `tire_temperatures` (tires near the limit), `power_slides` (with and without traction
  control), `trace_power_slide` (one slide step by step: `SLIDE_CAR=chassis,engine`,
  `SLIDE_TRACE=1`, `SLIDE_GEAR`, `SLIDE_TC`), `step_cost` (what simulating one car
  costs), `road_car_balance` (every trim's understeer gradient in steady turns and its
  yaw and tail on lifting, a little and full throttle mid-turn; `TRIMS=id,id`),
  `anti_geometry` (`sim/anti.rs`: every trim's anti-dive, anti-lift and anti-squat as
  its side view has them and as measured, and its pitch braking and pulling with and
  without; `TRIMS=id,id`).
- Drivetrain: `automatic_numbers` (stall, creep, 0–100, shift points),
  `shaft_torques_of_the_stock_cars` (each car's shafts' most torque against what they
  take), `supercharged_cars_through_the_gears` (`sim::blown`: every manual trim stock and
  with each supercharger, clutch slip and times), `axle_tramp` (the Corwin's launches),
  `dual_clutch_launch` (the Shrike 3.6's dual-clutch pulling away flat out, every 0.1 s),
  `clutch_drives` (`sim/dual_clutch.rs`: the Shrikes' clutches' heat and wear over some drives; `TRACE=1`).
- Steering and input: `steering_feel` and `wheel_in_the_loop` (see "Wheel support"),
  `key_runs`, `stick_runs`, `knuckle_drifts`, `keys_and_pads_with_knuckles`.
- Others: `kerb_hits` (`sim/kerbs.rs`: a few cars over the kerb, the body's jolt, the
  most a tire carried and a wheel travelled; with the bump rubbers no car reaches the
  hard bump stop at `TRAVEL_LIMIT` (the Corwin at 50 km/h hangs its wheels on the droop
  stop in the air), the worst jolt about 65 m/s² (the Harlow 5.0 Drift at 30 km/h, 20°,
  barely on its rubber: not a stop's)), `hard_crashes_report` (`sim/crashes.rs`), `formula_car_numbers` (the formula
  car's aero), `formula_car_balance` (its balance in turns and on the throttle),
  `ground_in_a_car_step` (`sim/handling.rs`: the ground lookups' share of a car step in
  the Baunach drive; see "Roads" in `src/editor/CLAUDE.md`).
- Engines (`engine/mod.rs` unless said): `factory_engines_on_their_manifolds` (every
  factory engine's peaks on each of its family's manifolds; `MEASURE=B16,K20R`),
  `factory_power_and_knock` (peaks and settled knock), `factory_tip_in_knock` and
  `trace_tip_in` (knock and λ in tip-ins; `TIP_ENGINE`, `TIP_RPM`, …), `built_k20r_peaks`,
  `built_n16_peaks` (the shops' builds), `pony_engine_curves`, `triple_engine_curves`,
  `roadster_engine_curves`,
  `classic_engine_curves`, `flat_six_engine_curves` (the S series on 98 RON), `turbo_layouts`; `full_load_ve_by_cam` (`maps/bake.rs`:
  full-load VE per cam profile; `VE_ENGINE`, `VE_CAMS`, …); `head_flow_bench`
  (`cycle.rs`: every head's flow coefficient, bench flow and burn).
- Fuel: `direct_injection_figures` (`sim/direct.rs`: the cars with it flat out over their revs, with the
  limits they come near; `MEASURE`, `BOOST`, `RODS`, …), `port_injection_gains` (there too: a built
  engine with and without port injection over the boost), `fuel_drives` (`sim/fuels.rs`: what
  cars go through on petrol, E40 and E85; `MEASURE`), `the_wrong_fuel` (there too: the flex fuel
  car without its sensor).

## Measured

- Traffic: 30 cars cost about 0.2 ms per step for all.
- Tires: a 3 s spin flashes the surface over 100 °C and back within seconds; near the
  limit on a 40 m circle the outside cores reach about 50 °C in 30 s and 80 °C in 2 min
  on street tires.
- Crashes: a body's roll inertia is the sprung box's alone, far smaller than about the
  other axes, so a hit at a roof or floor edge spins a car fast. Tumbling, the
  suspension's arms trade a few per cent of energy with the body back and forth, with no
  net gain.

## Automatic gearbox: measured

`automatic_numbers` prints all of it for the Harlow's 10-speed (tests: `sim::automatic`).
Two things it shows that aren't faults: the V8's rear brakes alone don't
hold its stall torque (the test holds the wheels), and S beats the bot's manual 0–100
(the converter launches better than the bot's clutch, which bogs).

## The live axle: measured

`axle_tramp` prints the Corwin's launches: no tramp (the
rear loads only swing with the body's pitch). The geometry and the wind-up are held by
`a_live_axle_keeps_its_wheels_square_to_the_road`,
`a_live_axle_tilts_both_wheels_together` and `the_leaves_wind_up_under_the_drive`.
