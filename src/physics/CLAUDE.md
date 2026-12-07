# Notes: Cars, handling and the engine model

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/physics/`; keep it up to date.
Reference in `src/physics/NOTES-reference.md` (read the section a task needs): the ignored tests that print every car or engine, measured costs and temperatures, the R80's specs, the automatic gearbox's and the live axle's measured numbers, and the heads on the flow bench and their burns (with and without the old port-flow multiplier), and the details behind the summaries of traffic, collisions, engine damage, lambda control, injectors and knock, tire heat and relaxation.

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
    fingerprint prints an axle as before and a corner only where it differs.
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
    (`AxleSetup::tune`); brake torque is a share (~0.8) of the stock tires' grip (a
    floored pedal doesn't lock wheels on a dry road), balance following the weight
    shift. The linkage is the subframe's (`items::linkages`, `Does::FrontSubframe`,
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
  stroke, turbos sized by displacement), labels worked out from the result. **Rods are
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
  saved in `settings/aids.cfg`, handed to the active car by `drive`, in the central
  menu's driving aids; both on by default.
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
    Aldine 2.4's launches came within 15 % of what their front shafts take
    (`factory_cars_keep_their_shafts`).
  - ABS: per wheel, eases the brake share to hold slip ratio 0.1 the same way (`ABS_*`
    in `sim/mod.rs`), off below 2 m/s. Without it, braking while steering locks the inside
    front of most cars (`abs_keeps_the_wheels_turning`).
- **Maximum throttle** (for keyboard players): `Profile::max_throttle` (per control
  profile, 30–100 %, 100 = off and default; `wheel.cfg` `max_throttle` after the
  profile's curves), a slider in Bindings. `read_wheel` scales the throttle (after the
  curve, before the linkage, so not exactly the torque share): the server just gets a
  smaller throttle. Held, `Action::FullThrottle` ("Full power", left Shift) lifts it.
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
  houses and tree trunks are `Upright` boxes in `Terrain::obstacles` (built by a startup
  system; **empty in tests unless set**); a race's barriers are more, for its racers'
  cars only (`sim::step_car_among`; see "Races and time trials"). Impulses go between
  `RigidBody::integrate_velocity` and `integrate_position`. Car against car is
  `sim::collide_cars`, over all pairs in `simulate` after the steps (on the server
  between players' cars in `step_shadows`; traffic has its own). Crashes feed
  `Car::knocks` (crash sounds, rumble). No body damage or wheel collisions; a crash at
  speed just stops the body (wheel spin left as it was).

- **Wading** (user's decision: water is shallow and drivable, a car slows hard and
  throws spray but always gets through; nobody gets stuck): the ground in water is its
  bed (the bake carves it, at most `terrain::water::MAX_DEPTH` 0.5 m under the surface,
  banks at most 12 %); `Terrain::water`/`wading` say how deep a point stands (none on a
  road: fords stay dry). `step_car` drags the body against its motion by the wheels'
  mean depth at their contacts: `WADE_WHEELS` (60) per metre plus `WADE_BODY` (600) per
  metre over `WADE_CLEARANCE` (0.2 m), × v², capped at what stops it within the step. No
  state (from position and terrain), nothing in the snapshot; the engine never drowns.
  The bed's `Surface::Water` grips 0.5 and rolls ×3 (as gravel and mud: at the old 0.3
  and ×15 cars stuck on any bank). `wading_slows_hard_but_gets_through_in_first`: into
  0.5 m at 50 km/h, 3.2 m/s two car lengths in, then through in first; a 15 cm ditch
  costs ~5 % of the speed over dry ground. What it looks and sounds like (wake, splashes,
  wet cars) is local: visuals skill, "Wading: wake, wet cars".

- **Traffic** (`traffic/mod.rs`, `traffic/network.rs`; user's decisions: no real physics
  needed, following the roads matters, crashes at junctions are fine, 0–60 cars, default
  20 (the server's `--traffic`)).
  - Network (`traffic/network.rs`), drivers on rails with an intelligent driver model,
    crashes and spawning, engines and gears (`traffic/powertrain.rs`): how each works,
    with its numbers, in the reference's "Traffic: details" (read it before changing
    traffic). Any box contact with another car crashes it (a loose `RigidBody`).
  - Each driver keeps its path, rebuilt only when the route changes (rebuilding every
    step cost 4× and a small server couldn't keep up). Only the server's `Motion`
    changes.

  - No right of way or overtaking (but at narrow parts, below); a wreck blocking a lane holds the queue behind it
    until it despawns, its hazards blinking (`TrafficCar::motion`).
  - Drivers signal turns at junctions (`signal`, decided once per junction from
    `SIGNAL_TIME` ahead and kept until through it, `Driver::indicators`); a short lane
    between two close junctions is judged by where it leads. Not pulling away from a
    stop. Lamps themselves: "Lamps and night lights" in the `visuals` skill.
  - Lanes from the lane layout (`lanes.rs`; `network.rs`' header has the rules): on
    two-way roads with turn pockets the lane is the through lane (smoothed over
    `SMOOTH`), and legs with a turn lane open at their end have a second path
    (`Edge::turns`). A driver takes the turn lane where its route turns that way at the
    leg's end (`choices`, judged as `signal` does), moving over as it opens; `plan`
    plans past such legs so a leg's lane never changes once planned. No other lane
    changes. Following needs no lane ids: only what reaches into the driver's own path
    counts (a car waiting in the turn lane is a lane width beside the through path).
    Players build the same `Network` (join and event spots, `online::lane_spots`, on
    through lanes), so it must stay a pure function of the map.
  - Two-way single-lane roads (under `MIN_WIDTH`, residential and up, up to `LONG` 200 m;
    longer stretches stay out, user's decision) are in the network with one lane on the centreline both ways (`Edge::single`); no
    spawns or join spots on them. Each chain of them is a narrow part (`Narrows`) with
    waiting lines; drivers wait or go there (`admit`, user's decisions: first come
    first served, no side has priority, a group from one side goes until someone waits
    at the other end; players' cars and wrecks inside hold traffic at the line, but
    traffic doesn't hold back for a player driving in). Details in the reference.
  - One-way roads (`Edge::oneway`, the map's `oneway`; motorways one way unless tagged
    otherwise, in the bake) are driven their way only (user's decision): `Network::next` gives only legal
    legs, no U-turn onto one (`turn_back`); spawns and join spots face the legal way
    (`Network::legal`). Where one ends with nothing legal on (on Gerach the two
    carriageways leaving the map) the route ends and the car is removed there
    (`TrafficCar::gone`, despawned in `step`; no turning round on a one-way road, user's
    decision). Lane: the legal way's through lane, the
    middle on one lane; no turn lanes on them. One-way single-lane roads (slip roads)
    are `Edge::single` but no narrow parts (spawns allowed, no join spots). Slip lanes
    drop the corner turn they replace at a junction of the same two roads within
    `SLIP_REACH` (`Network::dropped`; user's decision), so right-turners take the slip
    lane. No give-way at roundabout entries (user's decision; Gerach has no roundabout on
    the map). R on a one-way road faces its legal way (see "Beginner help").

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
  turns the wheels further, a key lane change yaws ~30 % harder (47 against 36 °/s), a
  quarter stick ~40 %; both still settle. Half a stick spins it either way.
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

## Engine model

User's plan: a mean-value engine model that runs live, with an ECU that only sees
sensors and only drives actuators, and maps baked offline per engine build. Hardware
changes should eventually cover almost everything (cams, rods, pistons, turbo and
compressor, NA runner lengths, header lengths, cat/silencer restrictions, cam phasing,
cam switching).

- **Baked per build (cylinder side; re-bake when the bottom end, head, cams, runners or
  headers change):** volumetric efficiency by rpm, intake pressure, exhaust/intake
  pressure ratio, cam profile (discrete slices), intake and exhaust phase (coarse axes,
  length 1 without phasers); residual gas fraction (same axes); MBT spark, indicated
  efficiency at MBT and λ=1, knock-limited spark at reference conditions, exhaust
  temperature, heat to coolant, peak pressure, all by rpm and load, per cam profile
  (unphased; `LoadMaps`, tables `mbt0`, `mbt1`, …; user's decision); friction by rpm (and
  oil temperature). Load is air per cycle relative to filling the displacement at
  ambient.
- **Universal curves:** torque vs. spark offset from MBT, efficiency vs. λ, exhaust
  temperature shift with spark retard and λ, knock-limit corrections (intake temp,
  coolant temp, octane; the mixture, live in `mod.rs`).
- **Live components (no re-bake):** throttle (orifice flow), idle valve, filter,
  intercooler, cat, silencer, pipes (pressure drop ∝ ṁ²/ρ), compressor and turbine maps,
  wastegate, turbo shaft inertia, manifold volumes, mechanical limits.
- **Live states:** intake (and boost) pressure, exhaust manifold pressure, turbo speed,
  temperatures, knock/damage accumulators.
- **The cycle simulation** (`cycle.rs`, in the game crate, not `tools/bake`: parts are
  swapped in the game, so any build may need baking): one cylinder, crank degree by
  crank degree: single-zone gas with fresh/burnt mixture, cam lift curves through orifice
  valves (each a chain of restrictions from the head's ports, see "Heads and the burn"),
  Wiebe burn, Woschni heat transfer, Douaud-Eyzat knock integral (constant
  calibrated so the stock NA engine is knock-limited a few degrees at low rpm), intake
  runner and header primary as acoustic delay lines (wave reflected inverted after 2L/a),
  which is what tunes them. How much of the header's wave comes back depends on how the
  manifold is made (`hardware::Made`: tubes 0.8, cast 4-2-1 0.6, cast log 0.45, a
  turbine's inlet 0.3), and a cast manifold's merge is a live restriction too
  (`Exhaust::resistance`; see "How a manifold is made"). Header tuning is a small effect
  on mild, low-overlap cams (the 8-valve B16 gains under 1 % from any header). A whole
  build bakes in seconds (`maps/bake.rs` spreads it over all cores; times in the
  reference). Friction is still a correlation. Calibration knobs are
  the constants at the top of `cycle.rs`. **Any edit to `cycle.rs`/`maps.rs`/`maps/bake.rs`/`ports.rs` needs the
  stock maps re-baked** (see "Sandbox workflow").
- **Only the server bakes** (user's design: the client knows nothing of cars). Maps
  come shipped with the native game (`store.rs`, the factory engines' and two test
  engines', found by fingerprint: cylinder-side hardware plus the bake code; none on the
  web), cached (`workshop::at_hand`, `~/.cache/car-sim/engines/<fingerprint>.maps`, local
  storage on the web), or from the server: our car's by `ToServer::Maps` (the car waits,
  `client::take_your_car`), a build tried at the dyno by `ToServer::BakeFor` (see
  "The server's car"). The server bakes on threads of its own at the lowest priority
  (`shadow::bake`).
  - The bake (`cycle.rs`, `maps::Bake`, `EngineMaps::bake`, `EngineMaps::for_hardware`,
    `EngineBuild::new`/`of_parts`, `CarSetup::factory_in`/`of_trim`) isn't built for
    `wasm32` (outside tests), nor are the server's modules: anything that would bake
    doesn't compile on the web. The game builds engines on maps it has
    (`EngineBuild::on_maps`; `CarSetup::shipped` takes shipped maps only, never baking:
    the traffic's drivetrains).
  - Natively the game links the server ("Play alone"), so there it's a rule with a
    guard: `Bake::new` on a thread that isn't one of the server's baking threads
    (`maps::bakes_here`) logs an error and counts (a panic in debug builds). Tests may
    bake on their own threads (`bake_once` shares each build) unless the test says its
    thread is the game's (`maps::game_side_here`, `stray_bakes`):
    `cars_only_looked_at_bake_nothing`, `the_dyno_fits_a_cam_change_with_the_servers_maps`.
- Built: `src/physics/engine/` (hardware, maps, ECU with overrun fuel cut and an intake
  temperature sensor, the runtime model; the drivetrain calls it). Coolant/oil lumps with
  thermostat, radiator and fan (`thermal.rs`); turbo (`turbo.rs`: parametric compressor
  and turbine, spring wastegate, intercooler, diverter valve (recirculating, or vented:
  `Diverter::vents`; what it lets out is `Engine::diverted`, in the snapshot, for the
  sound); `EngineHardware::turbo`,
  the B16T, is a test engine; the D23T is the factory turbo, see "The D and H
  families"). No exhaust thermal mass: the exhaust temperature is that
  of the gas leaving the cylinders and drives the turbine directly (so exhaust
  temperatures run hot, hence the high turbine limit).
- **ECUs**: each has its own idea of the engine (its own VE table), so changed hardware
  needs a retune. Speed-density (rpm, MAP, throttle position), fuel (VE table × target
  λ), spark map, rev limiter, idle valve. `EcuModel` (Stock, Programmable; see "ECUs") is
  chosen like a part; one `Ecu` struct for all models, the model deciding which features
  it uses (cam control lives in every `Ecu` but only the programmable one drives it, and
  only it writes cam settings and maps to tunes). Tunes record `ecu <model>`; loading
  keeps the fitted model and warns. A programmable ECU logs (see "ECU logs"): the
  engine keeps the throttle plate it ran with (`Engine::throttle`, in the snapshot) and
  shows the ECU's rev limiter and overrun cut (`Engine::ecu_state`) for it.
  - Programmable: cam switch-over (rpm and MAP, hysteresis) and intake/exhaust phase
    maps; its factory tune switches where the second profile breathes better at full load
    all the way to the redline (none: 9500), and phases for the most air from 45 to 75
    kPa up (at rest below, for the idle). The second profile has its own fuel, λ and
    spark maps (`CamControl::ve`, `lambda`, `spark`, tune tables `*_high`,
    `Ecu::maps_on`; the tuning's "Cam" choice); saved cars without them get the first
    profile's.
  - A locked stock ECU whose model has `switching`/`phasers` (the B16R's, the K20R's)
    runs the same factory cam control, frozen in its tune (B16R switches from 5500, K20R
    from 5900; the K20R's phaser advances the intake 25° from 1500 to 3500 rpm under load
    and rests above). With a plain stock ECU, switching cams and phasers stay on the
    first profile, at rest.
  - Phase axes have 3 points and the ratio axis is coarser with phasers (bakes take
    longer with phasers and switching cams).
- **Heads and the burn** (`ports.rs`, `cycle.rs`; no flow multiplier: a head flows what
  its shape lets through). A head's `Ports` (intake and exhaust `Port`: throat, seat
  angle, area and length relative to the valve or bore, turn, short side, stem, `Finish`,
  `shroud`) make each valve a `ValveFlow`: curtain (discharge coefficient 0.75 at low lift
  to 0.72 high, × (1 − shroud)), throat (0.95 × its area less the stem's) and port (area
  over √ its bend loss (Idelchik) plus friction (Haaland)) in series, 1/A² = Σ 1/Aᵢ². A
  good four-valve port flows a coefficient ~0.5 of its valve at a third of its diameter of
  lift; factory heads' mean over a cam's opening 0.20 (the F47) to 0.40, none
  past 0.45 ported (`no_head_flows_more_than_real_heads`). Runner and header primary are
  as big as the ports they feed. `ports.rs` is built for every target (the shop's flow
  bench, `Readout::FlowBench`, `ports::bench`) and its text is in the maps' fingerprint.
  - The burn: the Wiebe duration is the flame crossing `FLAME_TRAVEL` bores at its
    laminar speed (Metghalchi–Keck in the unburnt gas compressed to top dead centre) plus
    `MOTION` × the charge's speed in the intake ports (`Charge::motion`, mass-weighted
    over the intake), dying away over the compression with `MOTION_DECAY` (40 ms), with
    the old density and residual terms. So big ports burn slower low down: a race-ported
    head takes more degrees at 1500 rpm than at 4000 (`a_race_ported_head_burns_slowly_low_down`);
    factory four-valve heads 23–33° (10–90 %) at 3000 flat out (held 18–35,
    `factory_four_valve_heads_burn_in_their_time`). Combustion efficiency 0.97 falls to
    `SLOW_MIXING` 0.94 with the port speed under `MIXING_SPEED` (18 m/s): part load and
    idle only.
  - Porting trades low end for top end (`race_porting_trades_low_end_for_top_end`).
- **Tuning cams** (printers in the reference). Lessons: past about a third of the
  valve's diameter of lift the throat and port set the flow, so lift chokes only below
  that; a longer duration moves the header's tuned speed up; the model's cams are
  abstract (shorter than real ones), which is what limits how much a real head can feed
  a bigger or faster engine (see the backlog).
- ECU tuning (`src/ecu_ui.rs`, a tab in the dyno's room): VE, target λ and spark grids
  with the operating point, block selection and +/-/set, "Correct VE here" (scales the
  cells around the operating point by measured/target λ), rev limiter, idle, factory
  tune. Tunes are saved by name as text with the build they were made for, per account on
  the server (`src/tunes.rs`, `ToServer::Tune`, `ToClient::Tunes`; the database's `tunes`
  table; a guest's for the session; at most 50); loading reads over the engine's factory
  tune and warns if the build differs.
- **Carburettors** (`engine/carburettor.rs`; see "ECUs" for the part): an ECU model
  with `carburettor` puts `Parts::carburettor` (its knobs) into
  `EngineHardware::carburettor` (live, not in the maps' fingerprint) and narrows the
  throttle to the four-barrel's venturis (`Carburettor::throttle_diameter`: ~480 cfm,
  an effective 2.46e-3 m²; a bigger throttle body part scales it). `Ecu::step` then
  takes fuel and spark from it: the fuel follows the air the cylinders draw
  (`Sensors::air`, the engine's own VE) at the carburettor's λ (main circuit 0.95, the
  power valve richening to 0.86 from 65 to 78 kPa, idle circuit 0.92, a lean spot off
  idle, a little richer at high flow; each jet number 2.5 % more fuel), the spark
  initial + mechanical (from 1000 rpm, all in by the knob's speed) + ported vacuum
  advance (12° below 50 kPa, none from 80 kPa or with the throttle shut). No closed
  loop (trim 0), no overrun cut (the idle circuit feeds), the ECU's idle control and
  rev limiter stay. The factory's distributor keeps ~1.7° under the knock limit at
  3500 rpm on 95; more advance knocks (`the_carburettor_feeds_and_fires_the_classic_v8`).
- **Lambda sensors and closed loop** (narrowband stock, wideband
  `EngineHardware::wideband`: live, not in the fingerprint): the loop closes only below
  `PART_THROTTLE` (80 %; user's decision), never at full throttle; narrowband only where
  the target is λ = 1, wideband (an ECU model with `wideband`) to any target; trims up to
  `Ecu::trim_limit`, no long-term trims. The sensor's lag, trim steps and gains: the
  reference's "Lambda sensors: details".
- **Injectors** (`hardware::Injectors`: flow in cc/min of petrol at 0.74 kg/l, dead time;
  `EngineHardware::injectors`, live, not in the fingerprint; the parts: see "ECUs"). The
  ECU works its pulse out from the injectors it's told of (`Ecu::injectors`: a stock
  ECU's tune has the factory set, a programmable one's tune line `injectors <cc/min>
  <ms>`; `Actuators::fuel` is what it means, `Actuators::pulse` what it commands).
  `Engine::cycle` gives the cylinders what the fitted set delivers in that pulse, held open
  at most a cycle (two revolutions): bigger injectors than the ECU thinks run rich, too
  small ones run lean past 100 % duty (`hardware::duty`). With the fitted set the one the
  ECU thinks and the pulse within a cycle, the cylinders get exactly `Actuators::fuel`
  (`injected`: to the bit, so factory engines' numbers don't depend on their injectors). The rail follows the boost (no
  drop under boost); no injectors and no carburettor: no fuel.
  - Factory sets run at most ~80 % flat out (`factory_engines_have_injectors_to_spare`);
    the test engines: the W20 300 cc/min, the B16T (`EngineHardware::turbo`) 310 (the
    B16's run out on boost: `small_injectors_run_lean_on_boost`).
- **Mixture and knock** (`mixture_knock_shift`; approved by the user): the
  knock limit gains `MIXTURE_KNOCK` (15°) per λ richer than 1 and loses as much leaner,
  within ±`MIXTURE_KNOCK_MOST` (0.4), through `Engine::charge_lambda`: λ evened out over
  `MIXTURE_LAG` (0.3 s, the fuel film on the ports; in the snapshot; it evens out a
  carburettor's lean tip-in step, which an injected ECU no longer has, see "Transient
  fuelling"). `Cycle::knock_limit` and `mixture_knock` say where the limit was. Live; the
  factory calibration (`Ecu::calibrated`) leaves it out, so factory maps and power are as
  before and flat out they gain 1.7–4.4°. Measured: the reference's "Injectors and knock:
  details".
- **Knock control** (`ecu::KnockControl`, `Ecu::knock`; an `EcuModel::knock` ECU with
  `EngineHardware::knock_sensor`): the sensor hears the last step's knock
  (`Engine::knock`, in the snapshot) when knock plus the engine's own noise (3° × (rpm /
  7000)², `engine_noise`) passes the factory's threshold (the noise plus 0.5° at 2000 rpm,
  2° at 7000) ÷ sensitivity (`hears`; deterministic). Then the spark comes back `step`
  (3°) at once and again every `KNOCK_REACTION` (0.1 s) while it hears, at most `most`
  (10°); `KNOCK_HOLD` (0.5 s) quiet, it gives back `recovery` (1°/s) × 0.5 s every 0.5 s.
  One retard for the engine (`Actuators::retard`, `heard`; `EcuState` in the snapshot).
  The engine still knocks until the retard brings it under. Factory engines with a sensor
  (see "ECUs") hear nothing, in tip-ins too (see "Transient fuelling"). A
  programmable ECU's tune: `knock_control`, `knock_sensitivity` (too much: the noise
  counts high up, `a_too_sensitive_knock_sensor_pulls_spark_for_nothing`), `knock_step`,
  `knock_recovery`, `knock_most` (ranges `KnockControl::SENSITIVITIES` …).
- **Transient fuelling** (`Ecu::manifold_ahead`; every injected ECU, a fixed factory
  behaviour, nothing to tune): the cylinders fill at the end of a step with the manifold
  where the throttle took it, but the MAP sensor read it before, and a tip-in fills the
  manifold within a step or two (the B16 from 5 % to flat out at 2000 rpm: 25 → 96 kPa in
  the first step). So the ECU runs a model of the intake (`Ecu::intake`, the factory's
  `Intake`: the ducts through the filter from ambient, the throttle and idle valve, the
  plenum, its own VE table for the draw; stepped as `Engine::step` steps the real one) and
  fuels, aims λ and fires (fuel, λ and spark maps) at the sensor's MAP plus the change its
  model makes in the step. The model's pressures (`EcuState::tract`, `manifold`, in the
  snapshot) run free, never set from the sensor, so a settled engine gets exactly
  nothing (peaks, settled knock and consumption unchanged) however far the model's own
  level is off; it knows no compressor (a turbo's boost comes in through the sensor as
  before). `Ecu::intake` goes over the wire with the ECU (`spec.rs`), not into tunes. A
  carburettor has none (its fuel follows the air). Measured: the reference's "Injectors
  and knock: details".

- Engine parts (sold at workshops and tuning shops, fitted at car workshops, see
  "Owning cars and parts";
  `engine/parts.rs`: a slot per kind, each part a list of `Effect`s on the hardware,
  relative to it; built-in ones in `catalogue/parts.rs`; a factory version is a block and
  a `Preset`). Cam-gear timing and wastegate spring are set in the dyno's room
  (`dyno::cams`). A new engine has no damage; the tune stays (the ECU is the car's:
  retune at a dyno). The redline follows from the hardware (`safe_rpm`: the lowest of
  95 % of the valve float speed, rods' pull under 70 % of their strength, and the
  pistons' mean speed limit, `BottomEnd::piston_speed`: `PISTON_SPEED` 25 m/s cast,
  `FORGED_PISTON_SPEED` 27 with forged pistons; user's decision; no factory
  engine is held by it, `no_factory_engine_is_held_by_its_pistons`, and it's not in the
  maps' fingerprint); the factory tune's rev limit and the rev counter follow it.
- Chassis dyno: see "Shops". The curves are piecewise linear between the maps' 500 rpm
  grid points.
- **Damage** (`damage.rs`; user's decision: interference engine, engine and turbo only):
  wear 0..1 per part; per cylinder (pistons, valves, rods, scuffing; up to
  `damage::MAX_CYLINDERS` 12, a fixed spread so they fail one by one) and engine-wide
  (head gasket, bearings, turbo). A holed or seized piston or bent valve is a dead
  cylinder, a broken rod or spun bearing a wrecked engine, a failed turbo no boost
  (pistons scuff past their speed limit: minutes 5 % past, seconds 15 %). What wears each
  and at what loads: the reference's "Damage: details" (read it before changing damage
  or limits). The factory tune is knock-limited at boost and stays safe; factory tunes
  richen where the turbine inlet would come within `TURBINE_MARGIN` (40 K) of its limit
  (otherwise a turbo engine lost its turbo in ~10 min of hard driving). Repairs are new
  parts.

- **Valvetrain kinds**: `EngineHardware::valvetrain` (`ValveLayout`: `CamDrive`
  Ohv/Sohc/Dohc, 2–4 valves, valve diameters relative to the bore; in the fingerprint)
  is what `cycle.rs` breathes through; `ValveTrain` has `rocker_ratio`, `cam_side_mass`
  (lifter and pushrod, at the valve ÷ ratio², `moving_mass`) and `rollers`. With one cam
  (Ohv, Sohc) `Parts::hardware` retards the exhaust by minus the intake advance and the
  dyno shows one knob. Valvetrain friction is live (`spring_drag`: force × valves/4,
  rollers half). Phasers and switching cams need `items::OVERHEAD_CAMS`, provided by long
  blocks not `Ohv`. A block's head is data (`catalogue::engines::Head`: layout, rocker
  ratio, cam side mass, rollers, lift relative to the bore; `TWIN_CAM` for the B series,
  `PUSHROD` 1.6:1, 0.2 kg, rollers, 0.125). The factory idle speed follows the cams'
  overlap (duration − 2 × separation, past 20°: 12.5 rpm a degree), not the duration.
- **The R-series V10** (the Merrow's R80, pushrod two-valve, specs in the reference): a
  276° cam on a 130° lobe separation, because the model's cams are abstract: a mild cam
  made far too much torque; only a late intake closing brings the low end down, and the
  wide separation keeps the overlap, so the idle, low. Layout `Layout::OddFireV10` (see
  "Audio").
