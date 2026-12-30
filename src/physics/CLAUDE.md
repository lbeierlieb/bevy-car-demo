# Notes: Cars

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/physics/`; keep it up to date.
Reference in `src/physics/NOTES-reference.md`: the ignored tests that print cars and engines, and a few measured numbers; read it before tuning or measuring a change's effect.
Elsewhere: "Handling" in `src/sim/CLAUDE.md`, "Traffic" in `src/traffic/CLAUDE.md`, "Engine model" in `src/physics/engine/CLAUDE.md` (loads with this one there).
How each model works is in its module's header and its constants' doc comments (`drivetrain.rs`, `drivetrain/automatic.rs`, `suspension.rs`, `tire.rs`, `collision.rs`, `fuel.rs`, `wheels.rs`, `sim/mod.rs`); this note has the rules and the gotchas.

## Cars

User's decisions: lots of variety; a chassis is independent of engines and other
components, engines are shared between cars, and a bigger (or better) engine can be
dropped into another car. **Space is the only hard limit** for a swap. Front-, rear- and
all-wheel drive exist. A car is an instance built from catalogue entries (a tree of
parts, see "Owning cars and parts"), owned and changed through the server.

- **State**: every new state field goes into its module's `snapshot!` list (root note).
  What comes from the setup or from position and terrain needs none (a missing part, a
  dead engine, wading).
- **The wheels' ground is gathered once a step**: each wheel looks up the ground only
  among the roads in its `GroundNear`, filled once a chassis step round its hub's places
  and sized by `HUB_REACH` (`sim/mod.rs`: the suspension's travel to
  `suspension::TRAVEL_LIMIT`, the steering's and the bushings' motion). Anything that
  lets a hub travel further against the body within a step (longer travel, more
  compliance, wilder kinematics) must stay inside it, or grow it. See "Roads" in
  `src/editor/CLAUDE.md`.
- **Catalogues**: the server's `catalogue::Catalogue` (see "Server catalogue"); the
  repo's is `catalogue/` and `src/catalogue/` (its files, `engines.rs`, `parts.rs`).
  A tire's rubber is in its file (`catalogue/tire/`; in tests `tire::rubber`).
- **Tests**: `CarSetup`'s, `EngineSetup`'s and `EngineBuild`'s `Default` impls are
  test-only. `EngineHardware::default` is the W20, a test engine everything is scaled
  from. A test needing another kind of car changes one (`catalogue::builtin_changed`, or
  the `CarSetup` itself, e.g. `setup.engine.drive = Drive::Rear`). Unsteered runs leave
  the road within seconds in the quick cars: bots that go straight steer
  (`sim::steer_straight`). Gravity is `physics::G` / `physics::GRAVITY`.
- **A car** is a `CarBuild` plus its engine's `Parts`; `CarSetup::new` works out what the
  simulation needs (masses where the bay has them, `CarBuild::bay`; springs and dampers
  as they're made, and so how high the car stands, `AxleSetup::stand`).
  - `EngineSetup::can_run` false: the engine never fires (`Drivetrain::dead`), the starter
    still turns it. `EngineSetup::connected` false: the gearbox turns freely.
  - The drive and differentials come from the car's tree (`items::driveline`, see
    "Drivetrains made of parts"): `EngineSetup::drive`, `differentials`, `centre`.
  - Brakes: what the fitted calipers, discs, pads, master cylinder and booster come to
    (`Brake::of`; "Brakes" in `src/catalogue/CLAUDE.md`): `brake_torque` their torque (summed over
    the wheels); `brake_bias` the front pair's share of it plus a proportioning valve's
    `CarBuild::brake_balance`.
  - The linkage is the subframe's (`items::linkages`): `suspension::Linkage`, each kind
    behind one `pose`, moved to the car's track and wheel size (`ArmGeometry::of`).
    Kinematics and compliance are numbers per axle on top of the front-view linkage
    (user's decision): no 3D hardpoint solve (iterative, and `pose` runs several times
    a substep for finite differences), no control arms as bodies with joints (stiff
    joints need a constraint solver or much smaller steps); the arms' mass would go into
    the corner's generalised inertia.
    `SEMI_TRAILING_SWEEP` is small on purpose: with much more the Bothy's inside rear
    locked braking hard in a turn. A spring's and a damper's rates are along them: the
    linkage's motion ratio makes the wheel's (`AxleSetup::wheel_rate`).
    A pose is split in two: the travel (`ArmGeometry::at`, the front view solved) and
    the steer and placing (`placed`), so a substep's pose and its steering sweep share
    one solve. What no pose changes (the arms' lengths, the caster's tangent: `Fixed`;
    the tire's `TireParams::shapes`) is worked out once a chassis step (`Kept`), the
    bushings' turn once a substep (`Give`'s `Turned`). Anything new a pose needs that
    doesn't change with the travel or the steer goes there, never into `placed`.
  - **Caster** (`Chassis::caster`, the front only; `ArmGeometry::caster`, `kingpin_z`):
    the steering axis through the ball joints leans back, seen from the side only (the
    front-view linkage, its springs and roll centre are as without). Its foot sits where
    the axis meets the road `steering::MECHANICAL_TRAIL` ahead of the patch at the
    chassis' own caster (`CarSetup` works it out from the tire), so the force feedback's
    trail is the same on every factory car. Caster set on camber and caster plates
    (`CarBuild::caster`, within `CarBuild::caster_range`; see "Top mounts, camber and
    caster plates") turns the axis about its lower ball joint (`kingpin_z` stays the factory
    caster's), so more caster is more trail (`ArmGeometry::trail`): heavier steering, harder centring. The rack (`steering::Rack`) takes its
    moments from the linkage as it stands, never from `MECHANICAL_TRAIL`. Steered, the outside wheel of the turn leans in and the
    inside one out, and they rise and fall: at opposite lock in a drift the loaded
    outside front leans out. The patch's sweep as the wheel turns about the axis is in
    the tire's slip (`Corner::steer_rate`).
  - **Side view: anti-dive, anti-lift, anti-squat** (`Chassis::side_angle`,
    `side_arm`, per axle; `ArmGeometry::side_swing`, `side_centre`; wishbones and struts
    only, the trailing arm and the live axle have their own): the upright pitches about a
    side-view centre as the wheel travels (sheared, so heights stay the front view's), so
    the hub and patch move fore and aft and the caster changes with travel. No force
    code of its own: the tire's force works through the patch's path (braking: the brakes
    are on the upright), and the drive shaft's torque through the upright's pitch
    (`CornerPose::pitch`), which together put the drive's share along the hub's path.
    The body still takes the whole tire force at the patch: that is right wherever the
    drive is reacted (the shaft's reaction on the body and the upright's cancel). The
    side view counts from the ride height (`ArmGeometry::ride`, where the springs hold the
    car: `AxleSetup::stand`), so a
    lowered car keeps its caster and its anti figures shift only as its travel does.
    The arms' own mass isn't in the corner's inertia (a few per cent of the unsprung
    mass, nothing to feel). Printer: `anti_geometry`.
  - **Ackermann** (`Chassis::ackermann`, a percentage; `CarSetup::ackermann`, a share,
    the front knuckles'; `steering::wheel_steer`): each front
    wheel's steer is the steering's own angle (`max_steer` at full lock: a bicycle's on
    the axle's middle, so the turning circle is as without) moved that share of the way
    to where its axis passes through the bicycle's turning centre on the rear axle's
    line; the inside wheel steers more. Road cars a partial one, the modified knuckles
    none. Each front corner has its own `steer` and `steer_rate`; the rack adds each
    wheel's moment by its own ratio and damps the wheels' mean sweep (`Rack::of`). The
    ratios are worked out once a chassis step (`steering::Gearing`): the wheels are
    steered once a step (`apply_controls`), never between substeps.
  - **Bump steer** (`Chassis::bump_toe`, per axle; `ArmGeometry::toe_gain`; wishbones
    and struts only): toe-in per metre of travel from the ride height, in the pose's
    steer next to the static toe, no state. Rolling, the outside wheel goes up and the
    inside one down, so it is roll steer too: toe-out in bump at the front and toe-in at
    the rear both steer the car out of a bend (roll understeer, a stability lever).
  - **Bushings (compliance)** (`Chassis::compliance_steer`, `compliance_camber`,
    `recession`, `recession_steer`, per axle, any linkage; `ArmGeometry::give`,
    `CornerPose::given`): the tire's force in the chassis' frame (towards the car's
    middle, and backwards) toes, cambers and moves the upright back from where the
    linkage puts it, quasi-statically: no degree of freedom, a pose offset only, so the
    tire's slip and the virtual-work routing take it up with no new force code. The force
    is taken up `BUSHING_LAG` late (`Corner::bushed`, state; stepped implicitly), so it
    can't chatter against the tire from one substep to the next; the loop with the
    tire's relaxation has a gain well under one. The offset's own rate isn't in the
    hub's velocity (a recession moving the patch back isn't a slip), so impacts aren't
    harsher for it. Toe-out at the outside front and toe-in at the outside rear under
    cornering are compliance understeer, **the biggest balance lever after the tires**;
    the Corwin's leaves and
    the Bothy's trailing arms toe out at the rear (compliance oversteer, small). Linear
    in the force, so toe with braking at a driven rear would be toe-out under power:
    the rear-drive cars have none. Remote cars are drawn without it (`looks.rs`). The
    fitted bushings scale it all (`items::bushing_give`, see "Suspension bushings").
  - **Dampers** (`suspension::Valving`, the damper's own: `springs::Damper::rebound`,
    `knee`, `past_knee`): rebound stiffer than bump, linear up to the knee's shaft speed,
    flatter past it (digressive); no state (the shaft speed is `d.length * theta_dot`).
    `AxleSetup::damping` (the damper's size) is the linear damper with the same mean of bump
    and rebound at `REFERENCE_SPEED`, so below the knee the mean is stiffer, a strike's
    softer (`Valving::scale`). Holding the low speeds' mean to `damping` softened them all
    at a road's shaft speeds and sent the wheels further into the bump stops over a
    kerb. The live axle's coupled damping goes through the same curve (its own and its
    `Partner`'s). The Harlow Drift's coilovers are set in clicks (`CarBuild::dampers`, see
    "Adjustable dampers"). Even the stiffest rebound at the most clicks is far inside the
    corner step's explicit limit.
  - **Bump stops** (`suspension::bump_stop`): a progressive bump rubber on the damper's
    shaft touches `AxleSetup::bumper` (the damper's, `springs::Damper::bumper`) short of
    the hard stop at `TRAVEL_LIMIT` over the design ride height, its force growing
    linearly at first, then as the cube, to `BUMPER_SOLID` squashed solid; past that the
    hard stop's `BUMP_STOP` on top. The lowered cars' rubbers are shorter (stiffer), and shorter springs already eat into
    the travel before it (the stops count from the design
    height): lowering springs on stock dampers ride near the stock rubber. Droop: a hard
    linear stop at `TRAVEL_LIMIT`. Without the rubber a kerb's strike runs into the hard
    stop and the jolt jumps (`kerb_hits`). In steady cornering no road car's wheel reaches
    its rubber (the Harlow 5.0's outside ones come nearest), so the steady balance doesn't
    see it. Springs are linear, and pull as they push: a short one hanging past its free
    length holds the wheel up (real ones come loose; the backlog).
  - **The poses' angles are coarse near the design height** (`Vec2::angle_to` steps by a third of a
    milliradian there), so a balance worked out over a fine step is some millimetres off: the car
    stands up to 6 mm under its design height, and `AxleSetup::held` steps wide. A finer angle would
    change every car's physics by bits.
- **Corners lacking parts** (every slot optional, see "Missing parts"): `CarSetup::front`
  and `rear` are each axle as a whole car has it; `CarSetup::corners` (`CORNERS`' order)
  are what `sim::step_car` and `Corner::step` use, the axle's less what the corner lacks.
  - No wheel, no rim, or no hub or knuckle to have one on (`items::Rolls::Nothing`):
    `AxleSetup::contact` false; the corner never touches the ground and the body rests
    there on the hull's collision. A bare rim (`Rolls::Rim`) rolls on `Rim::params`.
  - No spring: its bump rubber holds it. No damper:
    `BUMP_DAMPING` on the rubber and past the stops (only for such corners), or a hub hanging on its droop stop rings for ever. No bar, no brake
    (`AxleSetup::braked`): none there.
  - A car with a corner that touches nothing is `Car::stranded`; one with none is put down
    on its body (`Car::spawn_at`). Tests: `sim/missing.rs`.
- **The Bothy's centre coupling** (`Drive::All { front: 1.0 }` with a centre
  `Differential`, the files in `catalogue/centre/`, `Differential::centre_transfer`;
  share and curve picked by Claude, not settled with the user). Its stiffness is bounded
  both ways: too stiff, the rears get a limit cycle cruising. Traction control watches
  every driven wheel, the rears through the coupling too. With AWD, locked fronts drag
  the rears along through the centre. A coupling with a preload has a controller, which
  opens it while the handbrake is pulled (`HANDBRAKE_OPENS`), as real ones do: closed, the
  locked rears braked the fronts harder than themselves; the viscous centre has none.
  **A rear transaxle's** (the Shrike TT's) works the other way round: a coupling's share
  is the axle its gearbox drives (`Does::Centre`), so `Drive::All { front: 0.0 }` there,
  and the step moves torque from the main axle to the other. The axles' speeds are
  compared at the road (`stagger`: smaller front tires turn faster; as wheel speeds the
  coupling braked the TT's fronts cruising). Tests: `sim::all_wheel_drive`.
- **Shafts** (see "Drive shafts"): `EngineSetup::shafts` is what each takes,
  `Drivetrain::shaft_wear` their wear. `sim::shaft_torques` takes each step's torque from
  the corners, the wheel's own acceleration included (a wheel catching grip is a shock);
  `Drivetrain::load_shafts` wears them; a broken one leaves its axle out of
  `Drivetrain::drive` (none left: `Car::stranded`). Clutch dumps and traction control's
  brake are what load them most: `factory_cars_keep_their_shafts` holds the factory cars
  clear, and its margin moves a few per cent with any small change in the body's motion.
  Printers: `shaft_torques_of_the_stock_cars`.
- **Differentials** (`drivetrain::Slip`, as figures `Differential`): an axle's moves torque by the
  speed between its wheels (`coupling`) up to `limit`, and a share of the torque going through it more
  (`bite`: plates and helical gears, which no factory car has). It's explicit in the step, so a hub without its wheel is too light for it:
  `sim::evens_out` bounds it, and the centre coupling, where a corner is lighter than its axle's.
- **The live axle** (`Linkage::LiveAxle`; user's decision: a real beam, not independent
  arms): `sim::step_car` gives each end the other as the substep began (`Partner`), and
  `Corner::step` adds the other end's tire, spring and damper through the beam. The leaf's
  wind-up is `Corner::windup` (state); other linkages have none. No axle tramp comes of it
  (backlog).
- **Rims and tires** (`wheels.rs`; user's decision: sizes like real ones, every car on a
  matching factory size, upgradable per axle at tire shops): a `Wheel` is a rim of a design
  (`Catalogue::designs`: its material), a `TireSize` and a compound. The chassis' `room` per axle limits what goes on; the body
  and arches stay built around the factory wheels. Grip, heat and stiffness follow from
  the size, and stiffness and weight from the tire's own `wheels::Construction` besides (the
  factory's are all 1: their figures were tuned so); there is no per-chassis grip. `tires_are_sized_for_their_cars` holds the
  cars to their tires.
- **Anti-roll bars** (user's decision: a part, never adjustable; each chassis has its own
  sizes per axle, its parts' variants; `CarBuild::bars` has the bars themselves,
  `RollBar`). The bar's force
  (`bar_force`) is set every substep, so the substep loop runs over substeps outside and
  corners inside.
- **What fits** (`Chassis::fit`): the engine's size against the bay's, nothing else. A
  gearbox must be of the chassis' kind and bolt to the engine (`Catalogue::bolts`: the
  same bellhousing pattern; transverse gearboxes never cross families). One that
  doesn't bolt drives nothing (`items::drivetrain_misfit`, see "Missing parts").
- **A header is as long as it's made** in every bay: one that's too long for it hits something
  ("Geometry and fit"), it's never cut.
- **Parts are relative** to the engine they go onto (`engine/parts.rs`); turbos,
  intercoolers and radiators are the same on any engine (what they do is the car's openings'
  too: "Cooling" in `src/catalogue/CLAUDE.md`). **Rods are made for
  their crank** (user's decision; no rod length parts): `Parts::hardware` sets the rod
  length so the pistons reach the same deck.
- **Bodies** (`body.rs`) are drawn from Blender models the server sends (see "Car
  models"; nothing until one comes, user's decision). Their outlines say where everything
  is for the rest: collision box, engine room, mechanicals.
- The server builds what's bought or fitted and the game builds what it's told
  (`client::take_your_car`): a changed `CarBuild` respawns the car's entity, an
  engine-only change is swapped in while driving.
- **Driving aids** are the driver's, not the car's (user's decision): `car::DriverAids`,
  put into each step's input by `car::take_input`: with a steering wheel the driver's own
  switches (both on by default), on keys and a stick by the driving mode ("Keys and buttons" in
  `src/input/CLAUDE.md`). Traction control
  eases the throttle and, on an axle with an open differential, brakes the wheel spinning
  ahead (`Car::traction_brake`, state); limited-slip and locked diffs are left alone. ABS
  works per wheel. Constants: `TRACTION_*` and `ABS_*` in `sim/mod.rs`. Raising
  `TRACTION_WINDOW` or the brake's strength loads the drive shafts (see Shafts).
- **Throttle on keys by gear**: limited in `car::take_input`; see "Keys and buttons"
  (`src/input/CLAUDE.md`).
- **Clutches**: a clutch slips when the engine makes more torque than it passes, so a
  swapped or supercharged engine may need a stronger one. A gearbox never slips or cuts
  torque: `Gearbox::torque` is a rating above which its gears wear.
  - A ceramic puck clutch bites sooner (`Facing::grabs`), with the pedal and without.
  - `Drivetrain::step` and the automatic's step share `crank`, `blip_to`, `run_engine`
    and `starter_torque`.
  - The pedal clutch (`step_pedal`, with a clutch control bound): **never decide the
    slipping torque's sign by the slip alone** (the clutch then drives and brakes the
    wheels in turn every step); it goes by what the gearbox's side resists
    (`resisted`).
  - The automatic clutch (manuals, no clutch control bound): pulling away in too high a
    gear stalls. It stalls only with a gear in. Traction control cutting the gas must not
    stall a launch (`FEED_GAS`, `FEED_BACK`). While shifting, the ECU's overrun cut does
    the firing cut (a hard cut stalled engines near idle). No automatic restart: the
    ignition, with a hint. Tests: `sim/shifting.rs`.
- **Automatic gearboxes** (`drivetrain/automatic.rs`; `Gearbox::automatic`,
  `EngineSetup::automatic`; numbers: the reference's "Automatic gearbox: measured").
  - The lever (`Selector`, `Drivetrain::selector`): shift up moves it P → R → N → D → S
    → M, shift down back (user's decision). In M shift up and down change gears instead
    (`manual_shift`, through `shift_by`, which `Car::drive` calls for every gearbox:
    never `move_lever` straight from the input, or M's presses move the lever); down in
    first goes back to S (user's decision). M holds its gear to the limiter and shifts
    down by itself only near a stall; a converter's lock-up closes there from second
    gear (Claude's choice). No help text or hint mentions the automatics (user's
    decision: the starter car is a manual). N by default: `Drivetrain::new` and `neutral`
    (every teleport) put it there (user's decision). `move_lever` refuses P and R while
    rolling (`ReverseRefused`). The starter only cranks in P or N. An H-shifter's gates do
    nothing.
  - `shift_to` of a forward gear holds it in D (`held`: the dyno and tests); `presses_to`
    gives the presses to a gear for either kind of gearbox (the AI; `presses_to_race`
    puts a dual-clutch gearbox in S, user's decision); `gear_label` is what the HUD,
    telemetry and dyno show.
  - The turbine side reaches the wheels as `WheelDrive::damping`, which the corners take
    implicitly (explicitly a spinning wheel chattered and broke the prop shaft). Manuals
    have 0 and must stay bit-identical to having none.
  - The controller shifts up only if the gear lands `UP_LANDING` above its own down
    point: that is what stops hunting. S keeps the engine between `sport_points` for
    the pedal: its down point rises with the up point, so pressed again after a lift
    has taken it up the gears it comes down; and the gear it comes down into stays
    `S_ROOM` under the up point for the pedal as it is (the driver's ask counts the
    pedal's rate too, which fades: a lower gear then shifted straight back up).
- **Dual-clutch gearboxes** (`Automatic::dual_clutch`, `drivetrain/dual_clutch.rs`;
  the Shrike's): the automatic's lever, controller, shift points and M without the
  converter (user's decision: D and S exactly as a converter's; D floored shifts early,
  the engine pulling from under 2500 rpm, so a Shrike is much slower in D than in S), so
  everything that asks `EngineSetup::automatic` treats one as an automatic (the lever,
  the starter in P or N, traffic, the AI). Its clutch bites by the pedal pulling away
  and creeps off the brake; pulling away ends with the first shift at the latest (D shifts up
  before a gear reaches the speed the engine is let go to), then it closes and stays shut
  (`lockup`, `CLOSING`) until the gear is near idle; slipping it never passes more than the engine makes and a
  little (`limit`: a clutch dump's spike broke the rear shafts and, matching a
  downshift's revs, locked a rear wheel braking). Launch
  control: standing, braking, the pedal floored. `clutch_heat` (state) and
  `clutch_wear` as a manual's. Tests: `sim/dual_clutch.rs`; M and S after a lift on both
  kinds: `sim/automatic.rs`, M over the net: `net/tests/authority.rs`.
- **Dog boxes** (`Gearbox::dogs`): any forward gear goes in without the clutch (reverse
  still wants it), so a gear put in standing with the pedal up stalls the engine. Up a
  gear the ECU cuts the ignition (`Drivetrain::spark_cut`, state). A gear always goes in;
  its dogs wear only far off its speed (`DOG_REACH`). The clutch pulling the engine down
  under the cut passes more than the gears' rating: that doesn't count as overload.
- Engines much bigger than 2 litres on light flywheels hunt at idle (the big engines'
  flywheels are heavier than realistic for that). The ECU's idle speed follows the cam.
- **Fuel** (`fuel.rs`): the level is kept in **f64** (a step's burn vanishes against a
  full tank in f32). The fuel is a point mass at the tank: `RigidBody` has a
  centre-of-mass offset, reset and reloaded each step from the empty car
  (`Car::load_fuel`). Springs, tires and brakes are matched to half a tank
  (`corner_mass`). Starved or empty, the engine stops and needs the ignition once fuel
  comes back; a dry tank (`Fuel::dry`) isn't started at all (`Car::start_engine`). The
  tank's octane and its share of ethanol mix by volume (`Fuel::fill`, `fuel::Grade`); the fuel's
  weight, what's burnt and the pump go by the mix (`fuel::Blend`). What the pump gives is the engine's ("Fuel pump" in
  `src/physics/engine/CLAUDE.md`). R keeps the fuel; cars start full.
- **The driver** (user's decision): every car carries `car::DRIVER_MASS` at
  `CarSetup::driver_at` (`car::driver_place`), a point load in `Car::load_fuel` like the
  fuel; driven traffic cars too.
  - `sprung_mass` and `inertia` are without it; `mass_with`, `front_weight_with` and
    `corner_mass` with it. Kerb figures (catalogue, brochure, mass tests) use
    `kerb_mass_with` and `kerb_front_weight_with`.
  - Springs stay per axle, so the car leans slightly towards the driver.
    `CarSetup::corner_loads` is each wheel's load standing level.
  - The asymmetry shows: an open differential lets the lighter driven wheel flare on a
    launch, and unsteered cars wander off at the limit.
- **Collisions** (`collision.rs`, `obstacles.rs`): a car's body is one box
  (`CarSetup::hull`). Houses, tree trunks, fences, bridge parapets, foot bridges' piers
  and the edge barricades are `Upright` boxes in `Terrain::obstacles`, built by a startup
  system: **empty in tests unless set**. A fence is a box a piece (`fences::solid`), but
  a guard rail's straight, level pieces join into boxes of up to `fences::JOINED`
  (user's decision; the tolerances in `fences.rs`): only the collision boxes, the drawn
  rail stays in pieces. Never much longer than a car: a car glancing off a rail of long
  boxes stopped dead or bounced off. Parked cars are boxes at its end (see "Parked
  cars" in `src/traffic/CLAUDE.md`). A race's barriers are more, for its racers only
  (`sim::step_car_in`).
  - Car against car is the server's (`sim::collide_cars`, after the players' cars'
    steps). The game steps only its own car and pushes it off the others as the server has
    them (`sim::push_off`, `client::push_off_remote_cars`).
  - Impulses go between `RigidBody::integrate_velocity` and `integrate_position`.
  - A car step (and every replayed one) allocates nothing once its buffers have grown:
    their lists are kept a thread (`sim::GROUNDS`, the body's contacts, `resolve`'s,
    `Obstacles::each_near`'s, which the step uses in place of `near`), or the caller's
    (the trains and remote cars met, `sim::push_off` handing each touch to a closure).
    Keep new per-step lists that way.
  - **No contact makes energy** (`collision::resolve`, traffic's wrecks too): velocities
    only stop the approach; overlaps are pushed out by moving the bodies, never by leaving
    a parting speed in them. The gyroscopic term is integrated implicitly
    (`rigid_body.rs`'s `gyroscopic`): explicitly a fast tumble gains energy and blows up.
  - Safety nets (`HARD_HIT`, `MAX_SPIN`, `WRECK_HOLD`, `RigidBody::wreck`) must never act
    in driving, jumps, kerbs or slow rollovers: `caps_never_act_in_driving`
    (`sim/crashes.rs`).
  - No body damage, no wheel collisions. Crashes feed `Car::knocks` (sound, rumble).
  - **A hard crash switches the engine off** (`sim/impact.rs`; user's decision: a bit of a
    penalty, the same in every event, no damage; the ignition starts it again, nothing
    else does, and a rescue leaves it off). What counts is the velocity the body's
    contacts take off the car within a moment (`impact::LOST`; wheels never count).
    **A car that is rammed keeps its engine** (user's decision): against a car, traffic or
    a train only the car's own closing speed's share counts (`impact::own_share`). It's in
    the snapshot (`Car::impact`), so the game predicts it and replays agree; `Car::knocks`
    isn't, never build a rule on it. Any new contact on a car's body has to go through
    `Car::struck`. Off by a crash, `Impact::cut` stays set until the engine runs again
    (the hint in `help.rs` goes by it). Choose `LOST` by what `what_knocks_take` prints
    (ignored test: kerbs, fields, jumps, walls, rams).
  - A ghost (`Shadow`'s, in events without collisions) meets no cars but still walls and
    the ground: a crash into those switches its engine off too.
- **Wading** (user's decision: water is shallow and drivable, a car slows hard and throws
  spray but always gets through; nobody gets stuck). The ground in water is its bed, at
  most `terrain::water::MAX_DEPTH` under the surface; `Terrain::wading` says how deep a
  point stands (none on a road: fords stay dry). `step_car` drags the body by the wheels'
  depth (`WADE_*`). No state; the engine never drowns. `Surface::Water`'s grip and rolling
  are mild on purpose: with less grip cars stuck on any bank. Looks and sound are local:
  the visuals skill, "Wading: wake, wet cars".

## Weather in the physics

What the weather does to a car (the timeline and each realm's weather: "Weather" in
`src/weather/CLAUDE.md`). User's decision: wet grip realistic, race tires have a bad time.

- **The car carries its weather** (`Car::climate`, in its snapshot): its world's
  `Timeline`, the game seconds a second and the game time of its next step, which each
  step runs on (`Car::weather`, once a step, as the step starts). So the server's car,
  the game's prediction and any replay meet the very same conditions, whatever their
  clocks say. Only the server sets it (`Shadow::climate`, every step from its realm's
  weather): a car put into the world gets it afresh (`Car::into_climate`: tires and
  brakes at the air's temperature), a car whose clock strays from the server's
  (`Climate::strays`: steps lost or caught up on) or whose realm's weather is another
  (an event's round's) gets it set again, as a move for the game. `Car::keep_settings`
  carries it through a rebuild. No climate (tests, the shops' and tools' cars) is `Ambient::REFERENCE`.
- **The step's conditions** (`physics::Ambient`): the air for the tires (°C, written into
  each `Tread::air`), for the engine, its coolant and the brakes (K, `Engine::air`), and
  the road's wetness (passed to `Corner::step`). `REFERENCE` keeps the tires' tuning
  temperature (`tire::AMBIENT`) and the bake's (`engine::AMBIENT_TEMPERATURE`) apart, so
  every test at the reference drives to the bit as before the weather; in a climate they
  are one air. Tests about other things stay at the reference, never on a seed.
- **Tires**: they cool towards the air; their cold pressure is set at the air's
  temperature whatever it is (`TireParams::pressure` over `Tread::air`), so a cold
  morning doesn't under-inflate them; `suited_pressure` and the compounds' `cold` grip stay
  at `tire::AMBIENT` (the rubber's). A wet road cools the tread and carcass more
  (`WET_SURFACE`, `WET_CARCASS`).
- **Wet grip**: `Surface::grip_in` blends each surface's soaked share for a street tire
  (`Surface::wet`) times the rubber's (`Compound::wet`, on the wire with the catalogue)
  by the wetness; dry it is exactly `Surface::grip`. No aquaplaning (backlog). An AI
  racer counts on the grip its tires keep on asphalt as wet as the road is when its
  brain is made (`Grip::wet`), for the whole race; traffic drives for its realm's road
  (see "Weather" in `src/traffic/CLAUDE.md`).
- **Engines**: the maps and the bake stay at `AMBIENT_TEMPERATURE` (the game never bakes
  for the weather). The intake draws `Engine::intake_air`, the outside air's difference
  from that halved (the bay's warmth), so the charge's density reaches the torque about
  as the standard correction has it; the ECU fuels for the charge as its sensor reads
  it, and the knock margin follows the charge. The intercooler and the radiator cool with
  the outside air. The dyno's rollers run at the reference air (a corrected sheet).
- Tests: `sim/weather.rs` (wet braking per compound, cold mornings' and wet roads' tires,
  a car in the rain driving on from its saved state), `cold_air_makes_a_little_more_torque`,
  the rainy drive in `sim::same_bits`, the wetness's in `weather::tests`.
