# Notes: Handling

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/sim/` (the step that runs a car: steering, shifting, aero, kerbs, the automatic); keep it up to date.
The cars' physics and parts are in `src/physics/CLAUDE.md` ("Cars"); the printers for measuring a car and the tires' heat and relaxation in `src/physics/NOTES-reference.md`.

## Handling

The user drives with the wheel and found slides hard to catch on the power.
`src/sim/handling.rs` has a power-slide test on flat ground (`Terrain::flat`, tests
only) with a bot driver: circle, floor it, catch after 0.15 s by pointing the front
wheels where the front axle goes, lifting more the further it's sideways (printers in the
reference).

- Throttle linkage: progressive (`drivetrain::LINKAGE`, about proportional at 3500 rpm);
  a linear plate gave nearly all the torque in the first third of the pedal. The biggest
  single factor for catching slides.
- Snap back comes from countersteering to zero front slip while the rear is still
  saturated. Real drivers unwind early, helped by caster: mechanical trail is 30 mm.
- Load sensitivity (`TireParams::load_sensitivity` 0.27) makes axle balance matter.
- Relaxation: `Corner::slips` lag the patch (`TireParams::relax`; standing, they
  integrate the creep, so the carcass is a spring); lengths shortened by the Magic
  Formula's local slope (else a huge deflection winds up in a slide); low-speed damping
  against the **unshortened** lengths (against the shortened one it blew up on locked
  wheels). No slip floor (only the steady `force` for tests). Lengths and constants: the
  reference's "Relaxation: details".

- **Steering lock** is the chassis' `max_steer` times the front knuckles' factor (see
  "Parts with physics": standard 1, modified 1.5; the Harlow 30° → 45°). The steering
  wheel's range stays the full lock, so more lock is a quicker ratio (user's decision;
  nothing on the input side changes). Parallel steer (no Ackermann): at walking pace
  the Harlow circles 10 % wider than rolling would at the standard lock (5.5 m), 21 % at
  the modified (3.8 m), the fronts scrubbing; there the steering pulls slightly further
  into the lock (0.14 of full scale standard, 0.28 modified: the tires' aligning moments
  outweigh the lift's centring), centring again from ~6 m/s
  (`modified_knuckles_turn_tighter`). Lift and roll at 45° are small (under 1 cm, 1°).
- **Drifts** (`handling.rs`'s `drift`: a driver holding a set body slip angle round a
  15 m circle, the throttle on the angle, the fronts pointed where the front axle goes):
  the Harlow 5.0 and the Merrow hold about 32° on standard knuckles (the lock runs out),
  46° on modified ones (`modified_knuckles_hold_a_deeper_drift`, the ignored
  `knuckle_drifts`). `power_slide`'s catching driver isn't the tool for comparing locks:
  with the modified ones it catches sooner but then snaps back the other way.
- Keys and pads with modified knuckles (not tuned for, user's decision: drifting is for
  wheels; the ignored `keys_and_pads_with_knuckles`, Harlow at 90 km/h): the same input
  turns the wheels further, a key lane change yaws ~40 % harder (36 against 25 °/s), a
  quarter stick ~40 %; both still settle. Half a stick spins it either way. How keys
  steer (the slip window, the rates): "Keys and buttons" (`src/input/CLAUDE.md`).
- With the bot, mid- and rear-engined cars spin without traction control (plausible);
  `a_power_slide_can_be_caught` asserts the Merrow is caught with it (see "The Merrow").
- Tire compounds (`tire::COMPOUNDS`): touring (least grip, best at 55 °C, lasts longest,
  rolls easiest), street (grips from cold, best at 65 °C, lets go gently, overheats when
  driven hard), sport, race (needs heat, best at 95 °C, peaks early and drops off, wears
  fast), classic (the sixties car's: 0.85 of street grip, peaking late at 0.22 rad and
  letting go softly, best at 60 °C, lasts long; a bias-ply's stand-in). Each has grip, peak slip angle/ratio with Magic Formula C (B follows from the
  peak), a temperature window and a tread life (sliding energy). Cars start on cold
  tires; a car's tire state survives an engine swap. Tests about other things call
  `Car::warm_tires`.
- Ribs, heat and pressure (`tire.rs`; user's decisions: grip from the surface, a spin
  must not cook the tire, temperatures across the width, pressure, adjustable camber, no
  permanent overheating damage): each tire is 5 ribs (`RIBS`, inside to outside
  everywhere, also the HUD and telemetry). `Corner::step` samples the ground under each
  rib's lowest point; `TireParams::patch` turns the depths into rib loads: belts pass on
  0.6 of a tilt, the sideways force rolls the carcass under, and pressure against what
  the load wants (`DESIGN_PRESSURE` 2.5 bar hot at the design load, × √load) loads the
  shoulders (under-inflated) or the middle (over). Each rib grips by its own load (load
  sensitivity punishes an uneven patch: that gives camber and pressure an optimum),
  surface temperature and wear; the forces are the ribs' grip summed on one Magic Formula
  curve. Camber thrust as an equivalent slip angle (0.06 × lean).
  - Heat: per rib a surface and a core, then carcass and air, whose temperature sets the
    pressure by the gas law from `inflation` (the cold pressure); pressure also sets
    vertical stiffness, the peak slip angle and rolling resistance. The shares and
    paths: the reference's "Tire heat: details".

  - `CarBuild` has `camber` and `pressure` per axle (factory: `Chassis::camber`,
    `Chassis::pressure`, checked against `suited_pressure` by
    `factory_pressures_suit_the_tires`); a suspension kit comes aligned to its extra
    camber and allows ± its reach (`Suspension::reach`, the kits in
    `catalogue::chassis::suspensions`). Set at alignment shops with toe and the brakes'
    force and balance (`CarBuild::toe`, `brake_force`, `brake_balance`; not sent to
    others; applied live by `Car::rebuilt`).
- The tires' heat, wear and camber/pressure numbers aren't tuned by driving yet.
- **Tires that pop** (user's wish: too much pressure, or worn out; tests in `sim/pops.rs`;
  numbers picked by Claude, to tune by driving): `Tread::cords` (in the snapshot and the
  saved car) at 1 is popped (`Tread::popped`), for good until a tire shop replaces it.
  - When: the hot pressure over `tire::BURST` (4.3 bar; `TireParams::bursts`, checked
    each substep in `Corner::step`), or the cords worn through: once a rib's wear is at
    1 its sliding wears the cords, lasting `CORDS` (5 %) of a rib's tread life. Reach:
    race tires at 3.5 bar cold (the most `PRESSURES` allows) round a 40 m circle at 0.8
    of the grip pop after ~190 s; at 2.5 bar they peak at 3.25 bar (carcass ~108 °C, the
    hottest driving got), street at 2.5 at 3.02; 3.3 bar cold would need ~109 °C. A
    burnout doesn't heat the carcass (78 °C). Street tires at 0.97 worn, hard round the
    circle: through at 45 s, popped at 69 s. A bare rim (`TireParams::rim` 0) never pops.
  - Rolling flat (`TireParams::flat`, through `Corner::rolls_on`: the corner rolls on
    those params on a `Tread::default` whose state doesn't count; its own tread only
    cools, never wears): radius halfway to the rim flange (`tire::flat_radius`), half
    the stiffness, half the grip (never under `RIM_GRIP`), peaking twice as late, 3× the
    relaxation length, 9× the rolling resistance; its pressure reads 0. The Vireo floored
    3 s: 11.6 m/s on tires (grip 1.06), 6.2 on front flats (0.51), 3.4 on bare rims
    (0.30); 40 mm down on its front flats; coasting 10 s from 20 m/s in neutral, 17.5 m/s
    on tires, 8.2 on four flats; steering held straight, 20 m to the side of a front
    flat's (0.7 m on tires).
  - Elsewhere: the hint ("Flat tire at front left", `help.rs`), saved and sold
    (`Wear::Cords`, see "Owning cars and parts"), heard (bang, flapping: "Audio"), drawn
    flat for every car (`WheelMotion::flat`; `visuals.rs`'s `flat_tire_mesh`), shot with
    `FLAT` (the `screenshots` skill). R moves the car as it is: still flat.

