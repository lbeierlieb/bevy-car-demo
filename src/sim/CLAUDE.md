# Notes: Handling

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/sim/` (the step that runs a car: steering, shifting, aero, kerbs, the automatic); keep it up to date.
The cars' physics and parts are in `src/physics/CLAUDE.md` ("Cars"); the printers for measuring a car in `src/physics/NOTES-reference.md`. The tire model (ribs, heat, pressure, relaxation, flats) is described in `tire.rs`'s header and constants, the compounds in `catalogue/tire/`.

## Handling

The user drives with the wheel and found slides hard to catch on the power.
`handling.rs` has a power-slide test on flat ground (`Terrain::flat`, tests only) with a
bot that floors it in a circle and catches the slide.

- What makes slides catchable: the progressive throttle linkage (`drivetrain::LINKAGE`;
  the biggest single factor: a linear plate gave nearly all the torque in the first third
  of the pedal), the caster's mechanical trail (`steering.rs`), and the tires' load
  sensitivity (`TireParams::load_sensitivity`), which makes axle balance matter.
- With the bot, mid- and rear-engined cars spin without traction control (plausible);
  `a_power_slide_can_be_caught` asserts the Merrow is caught with it (see "The cars and engines").
- **Balance** (every trim's: the printer `road_car_balance`, with `circling` and
  `throttle_step` from `sim/aero.rs`): a road car understeers at neutral and slight
  throttle (its understeer gradient clearly positive). The levers that move it are the
  tires (a wider rear: the Harlow 2.3T's stagger) and the pressures; the anti-roll bars
  and static camber barely do, nor does the side view (anti-dive, anti-squat; a touch
  more understeer); bump steer (`Chassis::bump_toe`) adds roll understeer; the
  bushings' compliance steer (`Chassis::compliance_steer`) moves it most after the tires
  (front toe-out and rear toe-in under the side force: compliance understeer; it also
  takes depth from a handbrake slide, `a_handbrake_slide_is_caught`); the dampers'
  valving doesn't move the steady balance (half grip within a hundredth or two). **Check it
  at the limit and at speed too**
  (`balance_by_speed`: 0.95 of the grip, lifting off, up to 200 km/h): a car can
  understeer at half its grip and still spin there. The weight's balance moves it most
  (the Shrike, rear-engined, spun at a third on the front and is stable at 39 %), and a
  splitter's ground effect, growing as the nose dips lifting off, takes grip from the
  rear's share at speed.
- **Spins as a person meets them** (`sim/spins.rs`): drivers on keys, a stick and the
  wheel through the real filter (`input::filter`), cold tires as well as warm, the
  automatic in D, no traction control: turning in off the gas (`coast_turn_ins`),
  lifting and braking in a steady bend with the wheel held (`pedal_steps`), and roads
  followed with a reaction delay (`roads`: the motorway's fast bends and lane changes, a
  time trial's slower bends). The steady balance and the bot above miss what these find:
  a tail-heavy car whose rears run out before its fronts spins there though its
  understeer gradient is fine. **Check a rear-engined car or a new trim of one with them.**
  `the_wide_shrikes_forgive_a_person_as_the_3_6_does` holds the Shrike R and TT against
  the 3.6. What moved it: the tires' stagger most; the brakes' balance and an all-wheel
  drive's centre coupling braking in a bend (a coupling that pulls the axles together
  brakes the driven rears with the fronts); not the engine braking (the dual-clutch in D
  coasts in a high gear), the anti-roll bars nor the camber. A softer front bar or a
  lower centre of mass made it worse.
- Relaxation (`TireParams::relax`, `Corner::slips`): the low-speed damping works against
  the **unshortened** relaxation lengths; against the shortened ones it blows up on
  locked wheels. There is no slip floor (the steady `force` is for tests only).
  `Corner::step` tries the force at several spins a substep: it goes through
  `TireParams::rolling` (all but the slip ratio's part, once) and `rolled`, which give
  `relax` and `relaxed_force`'s bits; all four share their pieces (`relaxed`,
  `force_at`), so a change to the model goes into those.
- **Caster** is real geometry (see "Cars" in `src/physics/CLAUDE.md`): it cambers the
  steered wheels and moves the load through the axis. A front-drive car's steering then
  damps itself less on centre; the rack's own damping (`steering::RACK_DAMPING`) keeps the
  Vireo's wheel settling hands off (`the_wheel_settles_hands_off_with_the_bases_damper`).
- **Steering lock** is the front knuckles' (`CarSetup::max_steer`; see
  "Parts with physics"). The steering wheel's range stays the full lock, so more lock is
  a quicker ratio (user's decision; nothing on the input side changes). `max_steer` and
  `Controls::steer` are the steering's own angle (a bicycle's front wheel's, which sets
  the turning circle, as the AI and the tests reckon it), split between the front wheels
  by the Ackermann (see "Cars"); a test measuring the steering takes that, not a
  corner's `steer`. The modified knuckles steer parallel, so the fronts scrub in tight
  circles (`modified_knuckles_turn_tighter`).
- **Drifts** (`handling.rs`'s `drift`, a driver holding a set body slip angle round a
  circle, its `RADIUS`): `modified_knuckles_hold_a_deeper_drift`,
  `the_harlow_drift_holds_a_deep_drift_and_understeers_on_the_road`, the ignored
  `knuckle_drifts` and `drift_setups` (the 5.0 on modified knuckles with other tires,
  kits, camber plates, caster and toe: depth, steadiness, the kick, the outside front's
  camber, the road balance). The 5.0 Drift's front camber on its plates is what stands
  the loaded outside front about upright 40° into the drift; more caster drifts no
  deeper. The power slide's catching bot isn't the tool for comparing locks or
  setups (it spins them all). In that circle the lock limits the depth, not the front's
  grip, so camber and toe barely show; the tires do.
- Keys and pads with modified knuckles are not tuned for (user's decision: drifting is
  for wheels); the ignored `keys_and_pads_with_knuckles` only prints what happens. How
  keys steer: "Keys and buttons" (`src/input/CLAUDE.md`).
- **Tires** (`tire.rs`; user's decisions: grip from the surface, a spin must not cook the
  tire, temperatures across the width, pressure, adjustable camber, no permanent
  overheating damage). Ribs run inside to outside everywhere (`RIBS`; HUD and telemetry
  too).
  - Cars start on cold tires; tests about other things call `Car::warm_tires`. A car's
    tire state survives an engine swap.
  - `CarBuild` has `camber` and `pressure` per axle (factory: `Chassis::camber`,
    `Chassis::pressure`, held by `factory_pressures_suit_the_tires`), within what the chassis'
    adjusters allow (`Chassis::cambers`, `toes`), camber
    plates more at the front (`CarBuild::plates`, `camber_range`) and the
    front's caster (`CarBuild::caster`, `caster_range`). Set at alignment shops with
    `toe` and, with a valve, `brake_balance`; not sent to others; applied live by
    `Car::rebuilt`.
  - The heat, wear, camber and pressure numbers aren't tuned by driving yet.
- **Tires that pop** (user's wish: too much pressure, or worn out; numbers picked by
  Claude, to tune by driving; tests in `sim/pops.rs`): `Tread::cords` (state, and in the
  saved car) at 1 is popped (`Tread::popped`), for good until a tire shop replaces it.
  - It pops when the hot pressure passes `tire::BURST` (`TireParams::bursts`), reachable
    only near the highest cold pressure on hot tires, or when the cords wear through
    after a rib's tread is gone.
  - **Far past its speed index** (`TireParams::limit`, `wheels::Rating`: less for an overloaded
    one) the carcass heats by a standing wave (`tire::STANDING_WAVE`) and comes apart within
    minutes (its cords): a tenth over only warms it, a quarter over bursts it. Within the index
    nothing changes, to the bit; every factory tire is good for its car's top speed and weight
    (`factory_clusters_read_their_trims`). Numbers Claude's, to tune by driving.
  - A flat rolls on `TireParams::flat` (through `Corner::rolls_on`): its own tread only
    cools, never wears. A bare rim never pops.
  - R moves the car as it is: still flat. Elsewhere: the hint (`help.rs`), saved and sold
    (`Wear::Cords`), heard (see "Audio"), drawn (`WheelMotion::flat`).

## Aero balance

`sim/aero.rs` measures the winged car (the Skerry) in steady turns (`circling`: steering,
the tires' and the body's slip, the understeer gradient) and with the throttle opened or
shut mid-turn, the steering held (`throttle_step`); the printer `formula_car_balance`.

- **A winged car's aero balance sits behind its weight balance** (its front share of the
  downforce below the front's share of the weight, but not by far): as the downforce
  grows it grows more stable. Forward of it, the car got looser with speed and stepped
  out on the throttle in a fast bend. Held by
  `the_formula_car_carries_its_weight_on_the_air_at_speed`,
  `the_formula_car_grows_more_stable_with_speed` (understeer at any speed, no less at
  180 km/h than at 120, the rears never slipping more than the fronts) and
  `the_formula_car_keeps_its_line_on_and_off_the_throttle_at_speed`.
- Tune it with the parts' data (the `air` of the lip, the spoiler and the diffuser in
  `catalogue/skerry/`), not the physics: the downforce acts at the axles, with no aero
  yaw damping.

## Slipstream

`sim/slipstream.rs` (`src/wake.rs` is the water's): the air a car meets in other cars'
wakes, wanted for races on the motorway. Strength as planned by Claude from published
road-car and platoon figures, to be tuned by driving (user's decision).

- **No state**: `slipstream::air(own, others) -> Air` works it out from the cars' bodies
  and boxes as the step starts, so nothing goes into `snapshot!`. Cars clearly beyond
  `RANGE` by their bodies' positions are passed over before their boxes are placed: a
  bound that must stay conservative (its comment), or the server and the game differ.
  `Air` holds factors on the drag, the downforce over each axle and the cooling airflow;
  `Air::CLEAR` (all 1) is a car alone (`step_car`): keep it changing nothing when
  changing `step_car_in`.
- **From the box alone**: a wake's size is the leader's frontal area (its `Obb`) against
  the follower's, never its Cd: the game knows no remote car's. Its axis runs back
  against the leader's velocity; it fades with the gap along it, sideways and by the
  follower's heading, and up or down only past what a taller leader covers (else a
  lorry cut its own wake). Several wakes multiply, capped. A slow or oncoming car leaves
  none. The car in front gains a little drag from one close behind.
- **What it does** (`step_car_in`): the drag; the downforce, the front losing more than
  the rear (a winged car understeers close behind; user's decision); the air through the
  radiator and oil cooler and the engine bay's warmth (`Engine::airspeed`: an engine
  that breathes from its bay draws warmer air close behind) and onto the brakes. The intercooler and
  the tires' cooling stay on the car's own speed. The shares don't depend on speed; the
  forces go with its square.
- **Side by side** (`alongside`): overlapped along their length, a car is pulled
  sideways towards the other where they overlap (`Air::pull`, `Air::twist`, over its own
  drag): a nose beside another's tail turns in; the one in front feels less, at its tail.
  Level, both feel halfway, the share blending smoothly about level (`SIDE_LEVEL`): no
  step, or the server and the game, a hair apart, pull differently.
  A few percent of the drag at close quarters, nothing past a lane or so: held straight,
  two cars a lane's half metre apart drift a few cm together in seconds. Kept modest so
  it never unsettles a car at speed.
- **Who**: every car in the same realm that isn't a ghost leaves a wake: players' cars
  where they collide (`Rounds::players_collide`), AI racers' shadows, traffic. Players'
  cars and AI racers feel it; traffic doesn't (its powertrain has no real physics). A car
  whose step's input is away (a shop's scene, held, carried) meets clear air. Over the
  net a player's car meets the others as they were a little before, carried on straight
  (`net::drafting`), so the server and the game agree to the bit (see "Drafting" in
  `src/net/CLAUDE.md`).
- `ai::Grip::of` never counts downforce and `Profile` has no drag, so the AI's reckoning
  ignores the tow; AI drivers don't seek it.
- Shown: the telemetry (2) from `sim::AirMet` (the air the game's car met in its last
  step, never sent); heard: the wind's rush (see "Audio" in `src/audio/CLAUDE.md`).
- Tests: the geometry in `slipstream.rs`; driving in its `driving` module (coasting
  behind a car, the coolant, side by side) and `aero.rs` (the winged car in a fast bend
  close behind); over the net in `net/tests/authority.rs` (behind and alongside).
