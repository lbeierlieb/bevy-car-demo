# Notes: Cars

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/physics/`; keep it up to date.
Reference in `src/physics/NOTES-reference.md` (read the section a task needs): the ignored tests that print every car or engine, measured costs and temperatures, the automatic gearbox's and the live axle's measured numbers, and the details behind the summaries of collisions, tire heat and relaxation.
Elsewhere: "Handling" in `src/sim/CLAUDE.md`, "Traffic" in `src/traffic/CLAUDE.md`, "Engine model" in `src/physics/engine/CLAUDE.md` (loads with this one there).

## Cars

User's decisions: lots of variety; a chassis is independent of engines and other
components, engines are shared between cars, and a bigger (or better) engine can be
dropped into another car. **Space is the only hard limit** for a swap. Front-, rear- and
all-wheel drive exist. A car is an instance built from catalogue entries (a tree of
parts, see "Owning cars and parts"), owned and changed through the server.

- **Catalogues** (a `catalogue::Catalogue`, the server's, see "Server catalogue";
  entries referred to by their place; engine versions also by code). The built-in one
  (`src/catalogue/`): `chassis.rs` (chassis, gearboxes (`k_gearbox` for the K-series
  ones; AWD with `Gearbox::transfer`), adapter plates, clutches, suspension kits, paints;
  see "The K cars" for which chassis has which engine; names made up, no real cars),
  `engines.rs` (families: B series, R-series V10, K family, D-series turbo four, H-series
  V8, F-series V8, N-series four). Tire compounds' rubber is
  `physics/tire.rs`'s `COMPOUNDS`, named in `catalogue/parts.rs`.
  `EngineHardware::default` is the W20 2-litre four everything is scaled from (a test
  engine). Tests needing another kind of car change one: `catalogue::builtin_changed`,
  or the drive on the `CarSetup` itself (`setup.engine.drive = Drive::Rear`).
- **A car** is a `CarBuild` (chassis, paint, gearbox, clutch, final drive, suspension, a
  `Wheel` per axle) plus its engine's `Parts` (family, version, a part per slot, ECU,
  whether it's there and can run: `Parts::fitted`; a car lacking parts: "Missing parts"
  in "Owning cars and parts"). `EngineSetup::can_run` false: the engine never fires
  (`Drivetrain::dead`, `new` standing at 0 rpm), the starter turns a dead one over, none
  turns nothing; `EngineSetup::connected` false: the gearbox turns freely. Both come
  from the setup, so nothing new is in the snapshot.
  The drive and differentials come from the car's tree (`items::driveline`, see
  "Drivetrains made of parts"): `EngineSetup::drive`, `differentials` (front, rear; each
  counts on a driven axle, one driven only through the centre coupling too) and `centre`.
  A transverse gearbox drives the front through its differential; with a transfer output
  and a centre coupling also the rear, when a prop shaft links it to a rear subframe's
  differential with drive shafts; an inline gearbox the rear through the prop shaft.
  - **Corners lacking parts** (every slot optional, see "Missing parts"): `CarSetup::front`
    and `rear` are each axle as a whole car has it (the first corner's parts that has
    each, `items::corner_parts`); `CarSetup::corners` (`CORNERS`' order) are what
    `sim::step_car` and `Corner::step` use: the axle's less what the corner lacks. No
    wheel (or no rim, or a front one without its knuckle: `items::Rolls::Nothing`):
    `AxleSetup::contact` false, never touching the ground, the hub spinning as a wheel in
    the air (nothing new in the snapshot), the body resting on the ground there through
    the hull's collision. A bare rim (`Rolls::Rim`): `Rim::params` (flange radius, its
    width, `RIM_GRIP` μ 0.3 under any load, 1.5 MN/m, rolls ×3; picked, not measured).
    A popped tire rolls between a tire and a bare rim (`TireParams::flat`: "Tires that
    pop" in `src/sim/CLAUDE.md`); a bare rim never pops (`TireParams::rim` 0).
    No spring: `spring_rate` 0, the bump stop holds it (the Vireo sits 12 cm down, on its
    floor and stops); no damper: `damping` 0, and `BUMP_DAMPING` (2 kN·s/m, only for such
    corners, only past the limit) so a hub hanging on its droop stop doesn't ring for ever
    (it shook the bare formula shell); no bar: `roll_bar` 0; no brake: `AxleSetup::braked`
    false, no pads or handbrake there. Unsprung mass and spin inertia are the corner's own
    parts (a hub always). A car with a corner that touches nothing is `Car::stranded`;
    one with none is put down on its body (`Car::spawn_at`). A live axle's end feels the
    other end's own spring and damper (`Partner::spring_rate`). Resting on the hull is
    steady (`sim/missing.rs`: a bare shell and three wheels on flat ground and a 0.2
    slope, `Terrain::tilted`, under 1e-3 m/s after 30 s, no creep). The fixtures'
    fingerprint prints an axle without `contact` and `braked` where both are true, and
    a corner only where it differs from its axle.
  - The AWD Bothy's reactive coupling (a pressed clutch pack, like real on-demand
    couplings; share and curve picked by Claude, not settled with the user) is
    `Drive::All { front: 1.0 }` (the engine turns the fronts) with the centre
    `Differential` 250 N·m·s / 2500 N·m, preload 0.4 (`catalogue/items.rs`'s `CENTRES`;
    `Differential::centre_transfer`): the preload's share of the drive × pedal² goes to
    the rear while the rears don't outrun the fronts, plus 250 per rad/s the fronts spin
    faster, within the limit (the stiffness: stable in the air from 150 to 500, at 500
    cruising got a limit cycle on the rears). Cruising the rears pull ~11 %, floored ~45 %;
    against a wall on asphalt it pushes with all four (rears 41 %, fronts don't spin), on a
    meadow all four spin alike. Open and viscous centres split 50/50 (viscous 60 / 600,
    no preload). Traction control watches every driven wheel, rears through the coupling
    too. Tests: `sim::all_wheel_drive`. With AWD, locked front wheels drag the rears along
    through the centre differential.
  - **Shafts** (see "Drive shafts"): `EngineSetup::shafts` (what each front drive shaft,
    rear one and the prop shaft takes) and `Drivetrain::shaft_wear` (`FRONT_SHAFTS`,
    `REAR_SHAFTS`, `PROP_SHAFT`; in the snapshot). `sim::shaft_torques` takes each step's
    torque from the corners: `drive_torque − drive_inertia × Δω/dt` (a wheel catching
    grip is a shock), the more of each pair, the rear pair's sum ÷ final drive for the
    prop shaft. `Drivetrain::load_shafts` wears each by `SHAFT_WEAR` (3/s) × (share
    over)²; at 1 it's broken and `Drivetrain::drive` leaves that axle out (AWD becomes the
    other axle's drive; none: the gearbox turns freely, ratio 0, `Car::stranded`).
    `apply_controls` drives by that drive. With the clutch locked shafts carry about what
    the tires grip; a clutch dump passes the clutch's capacity (× first × final drive ÷ 2)
    for the moment the wheels take to spin up, so many dumps break them (the turbo hatch
    with the race clutch: 7 % of its stock front shafts' life a dump). Hints in `help.rs`.
  - `CarSetup::new` works out everything the simulation needs: engine and gearbox masses
    sit where their bay has them (`CarBuild::bay()`: the chassis', or an engine
    subframe's behind the seats, see "The rear-engine subframe"), giving balance and
    inertia; springs and dampers from ride frequencies and axle weights
    (`AxleSetup::tune`); the brakes are the fitted `Brake` parts' (each a torque at the
    wheel with the pedal floored): `brake_torque` their sum over the four wheels ×
    `CarBuild::brake_force`, `brake_bias` the front pair's share of it plus
    `brake_balance` (within 0.3–0.95). The linkage is the subframe's (`items::linkages`, `Does::FrontSubframe`,
    `Does::RearSubframe`): `suspension::Linkage` double wishbone (`ArmGeometry::default`),
    MacPherson strut (`ArmGeometry::strut`: the strut through a fixed top mount, the
    spring on it) or a single-pivot arm about a 3D axis (`semi_trailing`; the hub turns
    with the arm but the patch stays under the wheel's centre: only the axle's direction
    counts), each behind one `pose`, moved to the car's track and wheel size
    (`ArmGeometry::of`, `moved`). Factory: the Tessel's front on struts (a wishbone
    conversion subframe, `tessel.front-subframe.wishbone`, at tuning shops), the
    Bothy's rear on trailing arms swept 6° (`SEMI_TRAILING_SWEEP`: at 20° its inside
    rear locked braking hard in a turn), the Corwin's on a live axle (see below), the
    rest wishbones (`catalogue::items::linkages`).
    `ArmGeometry::character` (roll centre, camber gain, from the moving patch; a live
    axle's in roll) is shown for subframes in the shop window.
  - **The live axle** (`Linkage::LiveAxle`, `ArmGeometry::live_axle`, `axle_pose`; user's
    decision: a real beam, not independent arms): each rear corner's θ is its end's
    travel (m), its pose takes the other end's (`pose_with`; `pose` is both ends level):
    the beam's tilt over the track is both wheels' camber against the body (so square to
    the road whatever the roll), it shifts sideways about its location (`upper_pivot`'s
    height: the roll centre, ~0.29 m up) and yaws as the leaves' front halves (eyes at
    `lower_pivot`, `arm_pivot_z` 0.65 m ahead, 4 cm under the axle) swing each end
    forward as it rises (roll understeer, ~6 % of the roll). The springs sit on the beam
    at the leaves' seats (0.18 m in from the wheels), so each end's travel moves both.
    `sim::step_car` gives each end the other as the substep began (`Partner`: travel,
    rate, its tire's force); `Corner::step` adds the other end's tire, spring and damper
    through the beam (`Coupling`). The leaf's wind-up: each end's housing turns against
    `LEAF_WINDUP` (12 kN·m/rad, `HOUSING_INERTIA` 1.2, `LEAF_DAMPING` 36: ~16 Hz) under
    the tire's force × radius (drive or drums), `Corner::windup` in the snapshot; the
    wound leaf pushes the axle down and the body up at the eye, and the tire's
    longitudinal force acts on the body at the hub (the torque goes through the leaf:
    late and springy). Axle tramp doesn't come of it in the bot's launches (backlog).
    Other linkages have no windup and don't go through it. Bump stops at `TRAVEL_LIMIT` 0.12 m of wheel travel
    (`BUMP_STOP` 250 kN/m). Springs stay tuned through each linkage's motion ratio.
- **Rims and tires** (`wheels.rs`; user's decision: sizes like real ones, every car on a
  matching factory size, upgradable per axle at tire shops): a `Wheel` is a rim (diameter
  and width, tenths of an inch), a `TireSize` (`205/55 R16`) and a compound. A tire goes
  on rims of its diameter within 1.25" of its ideal width (0.8 × mm / 25.4); the
  chassis' `room` per axle limits outside diameter, width and the smallest rim (brakes).
  The body and arches stay built around the factory wheels. Size sets: mass and spin
  inertia (`chassis.hub` is the corner without its wheel); the design load (14.5 kN per
  metre of width × √(diameter/0.64)), at which it grips its compound's friction
  (`tire::GRIP` 1.05 × compound), load sensitivity 0.27 (wider grips ~5 % more for a
  fifth more width; no per-chassis grip); tread heat capacities, cooling and life ∝
  tread area; rolling resistance per compound × √(width/215 mm); a lower sidewall is
  stiffer and peaks at a smaller slip angle; extra tire front adds drag.
  `tires_are_sized_for_their_cars` holds the cars at 70 % grip.
- **Anti-roll bars** (user's decision: a part, never adjustable; each chassis has its own
  sizes per axle, `Chassis::bars`, `RollBars`; suspension kits are only springs, dampers
  and camber): solid bars, roll stiffness ∝ diameter⁴ from a 20 mm rate. Each axle's bar
  is a force ±rate × the travel difference on the corners' arm equations (`bar_force`,
  set every substep, so the substep loop runs over substeps outside and corners inside).
  Factory bars: roll 1.4–5 °/g at 0.5 g, load transfer front-biased on RWD, rear-biased
  on FWD.
- **What fits** (`Chassis::fit`): the engine's length, width and height against the
  bay's (a transverse engine needs its length plus 36 cm for the gearbox across). That's
  all the chassis can stop. A family the factory never offered in the chassis "needs a
  swap subframe" (derived, only shown). A gearbox must be of the chassis' kind and bolt
  to the engine: `Family::bellhousing` and `Gearbox::bellhousing` are pattern names
  (`B-series`, `K-series`, `R-series`); `Catalogue::bolting` says `Direct`,
  `Adapter(a)` or `Never`. Transverse gearboxes never cross families (the B series turns
  the other way from the K series); an inline one goes through an adapter plate
  (`Catalogue::adapters`, `AdapterDef`, items `Kind::Adapter`/`Does::Adapter`) in the
  gearbox's optional "Adapter plate" slot (only non-transverse gearboxes; it stays with
  the gearbox on an engine swap). One plate: `adapter-plate.k-to-r` (a K in the Merrow),
  sold and fitted at the engine shop. `items::drivetrain_misfit` (a reason and a `Fix`):
  a gearbox that doesn't bolt drives nothing (`Driveline::driven`, see "Missing parts");
  the shop window offers the part with the plate (or the plate off) in one request
  (`fitting::with_fitted`, `adapter_slot`).
- **Headers depend on engine and chassis**: the bay's `header_room`, less when the engine
  fills the bay sideways, caps the primaries' length (`Parts::header_room`, set by
  `CarBuild::install`), so a swapped engine can differ on the cylinder side and need its
  maps baked. Factory offerings must not be capped (a test checks), or their maps
  wouldn't be shipped (the traffic needs them: `CarSetup::shipped`).
- **Parts are relative** to the engine they go onto (`parts.rs`: a stroker is +7 %
  stroke; turbos, injectors, intercoolers and radiators are the exception, the same on any engine), labels worked out from the result. **Rods are
  made for their crank** (user's decision; no rod length parts): `Parts::hardware` sets
  the rod length to the factory's + (factory stroke − stroke) / 2, so the pistons reach the
  same deck (a stroker's rods are shorter: more pull, a lower `safe_rpm` where the rods
  limit); the "Connecting rods" slot reads it. The insides' slots are `PISTONS`,
  `CRANKSHAFT`, `CONNECTING_RODS`, `HEAD_GASKET` (items made per engine and nested: see
  "Owning cars and parts"). The cylinder
  head is a slot: its ports (`ports.rs`) are what the cycle simulation's valves breathe
  through.
- **Bodies** (`body.rs`) are drawn from Blender models the server sends (see "Car
  models"; nothing until one comes, user's decision); their outlines (a deck and a
  cabin outline in metres from the nose and above the ground, plan taper or a plan
  outline (`Body::plan`, a waist), tumblehome;
  two cabin points are an open car's windscreen) say where everything is for the rest
  (collision box, engine room, mechanicals). One mesh with vertex colours, in
  pieces (see "Owning cars and parts"). The cockpit is placed by the chassis' eye point.
- The server builds what's bought or fitted, and the game builds what it's told
  (`client::take_your_car`): a changed `CarBuild` respawns the car's entity (meshes are
  children); an engine-only change swaps it in while driving.
- **Driving aids** are the driver's, not the car's (user's decision): `car::DriverAids`,
  saved in `settings/aids.cfg`, put into each step's input by `car::take_input`, in the
  central menu's driving aids; both on by default.
  - Traction control: eases the throttle to hold the driven wheels at slip ratio 0.12,
    at a rate following the slip smoothly (no chopping; turbos still hunt a little).
    Without it, full throttle on the keyboard just spins anything strong.
    On an axle with an open differential it also brakes the wheel spinning more than 0.1
    ahead of the other one (the lighter or low-grip side; `Car::traction_brake`, shares
    of the pedal, in the snapshot), one wheel at a time, so the diff's torque drives the
    gripping wheel: in at 4/s per 0.1 over, out at up to 4/s, at most 0.25 standing,
    fading to none at 15 m/s (`TRACTION_BRAKE_*` in `sim/mod.rs`); only with gas on, the
    brake pedal off, in gear; not while the other wheel spins past 0.24 too (that's the
    throttle's). While it brakes a wheel the throttle goes by the other wheel's slip
    unless the braked one gets 0.4 ahead (`TRACTION_WINDOW`). Limited-slip and locked
    diffs (and the Bothy's centre coupling) are left to themselves. Floored in first on
    the road's edge (one side on grass) the Vireo makes 30 km/h in 3.4 s (4.4 without
    traction control); on asphalt 2.0 (2.2) (`traction_control_brakes_a_spinning_wheel`).
    The most is set by the shafts: braking a flaring wheel slows the engine's inertia
    share through its shaft (see "Drive shafts" below), and at 0.4 the Bothy 2.4's and
    Aldine 2.4's launches came within 13–15 % of what their front shafts take
    (`factory_cars_keep_their_shafts` asserts 12 %: such a peak moves a few per cent
    with any small change in the body's motion).
  - ABS: per wheel, eases the brake share to hold slip ratio 0.1 the same way (`ABS_*`
    in `sim/mod.rs`), off below 2 m/s. Without it, braking while steering locks the inside
    front of most cars (`abs_keeps_the_wheels_turning`).
- **Throttle on keys by gear** (for keyboard players): a full press gives less in low
  gears, limited in `car::take_input` by the gear the car is in; see "Keys and buttons"
  (`src/input/CLAUDE.md`).
- **A clutch slips** when the engine makes more torque than it passes, so a swapped or
  supercharged engine may need the sport or race clutch (the Harlow 5.0 with the Roots
  blower makes ~655 N·m on its 620 N·m clutch: floored from third up the revs run away
  from the wheels, and it's no quicker than stock until 150 km/h). A gearbox doesn't
  slip or cut torque: `Gearbox::torque` is a rating, above which its gears wear.
  - **The pedal clutch** (`Drivetrain::step_pedal`; a clutch control bound) passes what
    keeps or brings the two sides together within the step, up to its capacity, with
    both sides moving: the engine under its torque, the gearbox's side (the driven
    wheels' inertia through the gears, `EngineSetup::wheel_inertia`, a fifteenth of the
    engine's in first) under what resists it, taken from how its speed answered the
    torque it got (`resisted`, evened out over `LOAD_LAG`). Within the capacity it's
    locked (implicit: the engine's inertia goes to the wheels), beyond it slips at full
    capacity. Never decide the slipping torque's sign by the slip alone: just let go,
    the slip is the wheels' last change of speed, and the clutch drove and braked the
    wheels in turn every step (two rev counter needles, no drive: any engine over its
    clutch's capacity, and any launch with the pedal half up). Its state (`driven`,
    `driven_ratio`, `drove`, `carried`, `resisted`) is in the snapshot. Tests:
    `a_weak_clutch_slips_one_way_under_the_drivers_foot`, `sim::blown`.
- **Automatic gearboxes** (`drivetrain/automatic.rs`; a gearbox with
  `Gearbox::automatic`, an `Automatic`: converter capacity, stall multiplication,
  coupling point, lock-up torque; the Harlow's 10-speed and the Corwin's 3-speed, see
  "The Harlow" and "The Corwin"). `EngineSetup::automatic` sends `Drivetrain::step` to `step_automatic`.
  - The lever (`Selector` P/R/N/D/S, `Drivetrain::selector`, in the snapshot): shift
    up moves it P → R → N → D → S, shift down back towards P (user's decision);
    `move_lever` refuses P at |speed| ≥ `REVERSE_SPEED`, R rolling forward that fast
    (`ReverseRefused`, the same hint message). N by default: `Drivetrain::new` and
    `neutral` (every teleport) put it there (user's decision). The starter only cranks in
    P or N. P puts `sim::PAWL` (20 kN·m) as a brake on the driven wheels. An H-shifter's
    gates do nothing; `shift_by`/`shift_to` work on the lever (`shift_to` of a forward
    gear holds it in D, `held`: the dyno and tests). `presses_to` gives the shift presses
    to forward or reverse for either kind of gearbox (the AI uses it); the robot flag
    `automatic` puts the lever from N into D. `gear_label` (P, R, N, D4, S3) is what the
    HUD, telemetry and dyno show.
  - The converter (`converter`): impeller (rpm / capacity)², falling to nothing from the
    coupling point to equal speeds, the turbine × multiplication (2.0 at stall to 1 at
    the coupling point); overrun half that. The engine is stepped implicitly against the
    impeller; the turbine side gives the wheels `WheelDrive::damping` (its torque's fall
    per rad/s, × ratio²), which `Corner::drive_damping`/`drive_omega` take implicitly
    (explicit, a spinning wheel chattered and the shocks broke the prop shaft; manuals
    have 0 and take the explicit path, bit-identical to having no damping). The lock-up passes at most what
    brings the engine to the turbine within a step and locks there (then like a locked
    clutch). No stalling, no clutch wear; the gears wear by the impeller's torque over
    the rating. Shifts blend the ratio over `shift_time` (0.25 s), the torque × 0.6
    going up, a blip going down; the lever's garage shifts engage over the same time.
  - The controller (`controller`, by the turbine's rpm in each gear and the pedal,
    `Drivetrain::pedal`/`braking`/`spinning` set by `apply_controls` before each step):
    up past a pedal-dependent point only if the gear lands `UP_LANDING` above its own
    down point (that's what stops hunting); D up from 1400 to 3200 turbine rpm, cruising
    (pedal < 0.3) as many gears as land, down below 1000–1300; kickdown once per press
    past 90 % to the lowest gear under 3000. S up from 2500 to 300 under the redline (by
    the engine's rpm too), down when the pedal plus a quarter of its rate asks more (to
    the lowest gear under 2500 … redline − 600), holds 3 s after a quick lift and while
    braking (and shifts down braking, under 60 % of the redline). No upshift while a
    driven wheel slips past 0.2 (holds second in a drift). Lock-up from 3rd in D (4th in
    S) above 1200 turbine rpm on a light steady pedal. Numbers: the reference's
    "Automatic gearbox: measured".
- **The automatic clutch** (manual gearboxes; no clutch control bound; with one bound,
  none of this): up a
  gear, the throttle stays shut after the gear goes in until the engine is down to the
  gear's speed (`CUT_RPM`), then fades back in (`CUT_FADE`). Pulling away it bites from
  idle + `BITE_ABOVE_IDLE` (150) to full `BITE_SPAN` (750) higher (pulls away ~1450
  rpm), and closes anyway over `FEED_TIME` (0.8 s) on the gas (`feed`), so in too high a
  gear it stalls: on flat ground 1st and 2nd always pull away, 3rd stalls the Vireos on
  light gas, 4th always stalls. Under `FEED_GAS` (after traction control) `feed` goes
  back down (`FEED_BACK`; otherwise traction control cutting the gas stalled every
  launch). Off the gas at a crawl it opens (braking to a stop in gear never stalls). It
  stalls only with a gear in, and while shifting the ECU's overrun cut does the firing
  cut (with a clutch pedal bound too: a hard cut for the shift's time stalled an engine
  near idle), so a gear going in from idle doesn't stall it: standing at idle, first
  goes in without the revs moving (`sim/shifting.rs`, which drives through `Car::drive`).
  No automatic restart: ignition (I), with a hint.
- **Dog boxes** (`Gearbox::dogs`, `EngineSetup::dogs`; the "K 6-speed dog (transaxle)"):
  any forward gear goes in without the clutch, from neutral too (an H lever passes
  through neutral between gates; reverse still wants the clutch): the clutch stays as it
  is (`engaged` stays 1; with a pedal bound, as the pedal holds it), so a gear put in
  standing with the pedal up stalls the engine. Up a gear the driver's throttle stays
  and the ECU cuts the ignition (`Drivetrain::spark_cut`, in the snapshot) for the
  shift's time and on until the engine is down to the gear's speed (`CUT_RPM`, at most
  `CUT_MOST`), the clutch pulling it down; down a gear the usual blip. No synchros: a
  gear always goes in (no grinding, no synchro hint), its dogs wearing only past
  `DOG_REACH` (3000 rpm off) by the engine's inertia's work. Pulling away is the clutch's
  as with any manual. Flat out the Skerry 2.0 goes 100–200 km/h in 8.3 s against the
  close-ratio box's 9.1 (automatic clutch; `the_dog_box_shifts_flat_out_in_the_formula_car`,
  `a_dog_gear_forced_in_far_off_its_speed_wears`,
  `the_game_predicts_dog_box_shifts_as_the_server_drives_them`).
- Gotchas: engines much bigger than 2 litres on light flywheels hunt at idle (the big
  engines' flywheels are heavier than realistic for that); wild cams idle faster (ECU
  idle speed follows the cam). Unsteered test runs leave the road within seconds in the
  quick cars.
- **Fuel** (`physics/fuel.rs`): each chassis has a `Tank` (litres, centre behind the
  front axle, height). Filled at gas stations (the tank's octane mixes by volume,
  `Fuel::fill`; the car sets `EngineBuild::octane` from it every step); R keeps the fuel.
  The engine reports what it injects (`Engine::fuel_flow`) and gets `fuel_supply`, a
  share of it. Level kept in **f64** (a step's burn vanishes against a full tank in f32).
  The fuel is a point mass at the tank: `RigidBody` has a centre-of-mass offset
  (`center`, `load`, `add_force_at_center` for gravity and drag), reset and reloaded
  each step from the empty car (`Car::load_fuel`). Springs, tires and brakes are matched
  to half a tank (`corner_mass`). Starvation: the fuel needs 1 % of the tank plus 12 %
  per g (sideways and lengthwise, against the floor, so slopes count) to cover the
  pickup, sloshing over 0.4 s, lines bridging 0.25 s. Empty, the engine stops and needs
  the ignition once fuel comes back. Cars start full.
- **The driver** (user's decision): every car carries `car::DRIVER_MASS` (75 kg) at
  `CarSetup::driver_at` (`car::driver_place`: along the car where the front seats are,
  across it under the eyes (`Chassis::eye`, left of the centre line), 0.5 m below them),
  a point load in `Car::load_fuel` like the fuel, so the centre of mass is off the centre
  line and the inertia includes it. Traffic cars driven carry it too (`TrafficCar::new`).
  - `sprung_mass` and `inertia` are without it; `mass_with`, `front_weight_with`,
    `corner_mass` (springs, ride height, pressure spec, brakes' handbrake, `Looks::mass`)
    with it. Kerb figures (catalogue, brochure, mass tests) use `kerb_mass_with` and
    `kerb_front_weight_with`.
  - Springs stay per axle, matched to the axle's average corner, so the car leans
    ~0.15–0.35° towards the driver standing (`the_driver_weighs_on_the_drivers_side`).
    `CarSetup::corner_loads` works out each wheel's load standing level: each axle's
    share, the driver's sideways moment split by the axles' roll stiffness (springs'
    `AxleSetup::wheel_rate` plus 2 × the bar, in series with the tire); within ~3 kg of
    the simulated car rolling free (braked, the tires' fore-aft fight squeezes the
    numbers, most on the Corwin).
  - Asymmetry shows: an open differential lets the lighter driven wheel flare on a
    floored launch (traction control brakes it), and unsteered cars wander off
    at the limit, so test bots that go straight steer (`sim::steer_straight`).
- **Collisions** (`physics/collision.rs`, `obstacles.rs`; the box tests and impulses in
  the reference's "Collisions: details"): a car's body is one box (`CarSetup::hull`);
  houses, tree trunks, fences, bridge parapets, foot bridges' piers and the edge
  barricades are `Upright` boxes in `Terrain::obstacles` (built by a startup system; **empty in tests unless set**); a race's barriers are more, for its racers'
  cars only (`sim::step_car_among`; see "Races and time trials"). Impulses go between
  `RigidBody::integrate_velocity` and `integrate_position`. Car against car is the
  server's: `sim::collide_cars` over the pairs of players' cars after their steps
  (`server::step_shadows`; traffic has its own). The game steps only its own car
  (`sim::simulate`) and pushes it off the others as the server has them (`sim::push_off`,
  `client::push_off_remote_cars`). Crashes feed
  `Car::knocks` (crash sounds, rumble). No body damage or wheel collisions; a crash at
  speed just stops the body (wheel spin left as it was).
  - **No contact makes energy** (`collision::resolve`, also traffic's wrecks): the
    velocities only stop the approach (and bounce it, restitution on the approach only);
    overlaps are pushed out by moving the bodies (the same normal impulses on still
    copies, their motion turned along, so the push makes no energy), never by leaving a
    parting speed in them (that made up to 1 kJ a step in a car wedged or rammed). The
    gyroscopic term ω × Iω is integrated implicitly (`rigid_body.rs`'s `gyroscopic`):
    explicitly a fast tumble gained energy every step and blew up to NaN.
  - **Safety nets** (constants in `collision.rs`; never in driving, jumps, kerbs or slow
    rollovers: `sim/crashes.rs`'s `caps_never_act_in_driving`): a contact that still
    makes energy (over 1 J or 1e-5 of it) has its change scaled back to none made; a hit
    changing a body's centre of mass speed by over `HARD_HIT` (8 m/s) sets
    `RigidBody::wreck` (`WRECK_HOLD`, 1 s; in the snapshot) and the spin is held under
    `MAX_SPIN` (12.5 rad/s) while it's in the air or touching, running out back on its
    wheels (`step_car_among`; a traffic wreck's never does). Tests count each net's
    actions (`collision::log`). Numbers: the reference's "Collisions: details".

- **Wading** (user's decision: water is shallow and drivable, a car slows hard and
  throws spray but always gets through; nobody gets stuck): the ground in water is its
  bed (the bake carves it, at most `terrain::water::MAX_DEPTH` 0.5 m under the surface,
  banks at most 12 %); `Terrain::water`/`wading` say how deep a point stands (none on a
  road: fords stay dry). `step_car` drags the body against its motion by the wheels'
  mean depth at their contacts: `WADE_WHEELS` (60) per metre plus `WADE_BODY` (600) per
  metre over `WADE_CLEARANCE` (0.2 m), × v², capped at what stops it within the step. No
  state (from position and terrain), nothing in the snapshot; the engine never drowns.
  The bed's `Surface::Water` grips 0.5 and rolls ×3 (as gravel and mud: at 0.3 and
  ×15 cars stuck on any bank). `wading_slows_hard_but_gets_through_in_first`: into
  0.5 m at 50 km/h, 3.2 m/s two car lengths in, then through in first; a 15 cm ditch
  costs ~5 % of the speed over dry ground. What it looks and sounds like (wake, splashes,
  wet cars) is local: visuals skill, "Wading: wake, wet cars".
