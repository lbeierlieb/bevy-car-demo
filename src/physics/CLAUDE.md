# Notes: Cars, handling and the engine model

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/physics/`; keep it up to date.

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
  `engines.rs` (families: B series, R-series V10, K family). Tire compounds' rubber is
  `physics/tire.rs`'s `COMPOUNDS`, named in `catalogue/parts.rs`.
  `EngineHardware::default` is the W20 2-litre four everything is scaled from (a test
  engine). Tests needing another kind of car change one: `catalogue::builtin_changed`,
  or the drive on the `CarSetup` itself (`setup.engine.drive = Drive::Rear`).
- **A car** is a `CarBuild` (chassis, paint, gearbox, clutch, final drive, suspension, a
  `Wheel` per axle) plus its engine's `Parts` (family, version, a part per slot, ECU).
  The drive and differentials come from the car's tree (`items::driveline`, see
  "Drivetrains made of parts"): `EngineSetup::drive`, `differentials` (front, rear; each
  counts on a driven axle, one driven only through the centre coupling too) and `centre`.
  A transverse gearbox drives the front through its differential; with a transfer output
  and a centre coupling also the rear, when a prop shaft links it to a rear subframe's
  differential with drive shafts; an inline gearbox the rear through the prop shaft.
  - The AWD Bothy's reactive coupling is `Drive::All { front: 1.0 }` with the centre
    `Differential` 250 N·m·s / 1500 N·m (`catalogue/items.rs`'s `CENTRES`; stable in the
    air from 150 to 500, at 500 cruising got a limit cycle on the rears); open and
    viscous centres split 50/50 (viscous 60 / 600). Tests: `sim::all_wheel_drive`. With
    AWD, locked front wheels drag the rears along through the centre differential.
  - **Shafts** (see "Drive shafts"): `EngineSetup::shafts` (what each front drive shaft,
    rear one and the prop shaft takes) and `Drivetrain::shaft_wear` (`FRONT_SHAFTS`,
    `REAR_SHAFTS`, `PROP_SHAFT`; in the snapshot). `sim::shaft_torques` takes each step's
    torque from the corners: `drive_torque − drive_inertia × Δω/dt` (a wheel catching
    grip is a shock), the more of each pair, the rear pair's sum ÷ final drive for the
    prop shaft. `Drivetrain::load_shafts` wears each by `SHAFT_WEAR` (3/s) × (share
    over)²; at 1 it's broken and `Drivetrain::drive` leaves that axle out (AWD becomes the
    other axle's drive; none: the gearbox turns freely, ratio 0, `Car::stranded`).
    `apply_controls` drives by that drive. With the clutch locked shafts carry about what
    the tires grip, so clutch dumps (clutch capacity × first × final drive ÷ 2) break
    them. Hints in `help.rs`.
  - `CarSetup::new` works out everything the simulation needs: engine and gearbox masses
    sit where their bay has them (`CarBuild::bay()`: the chassis', or an engine
    subframe's behind the seats, see "The rear-engine subframe"), giving balance and
    inertia; springs and dampers from ride frequencies and axle weights
    (`AxleSetup::tune`); brake torque is a share (~0.8) of the stock tires' grip (a
    floored pedal doesn't lock wheels on a dry road), balance following the weight
    shift. The linkage is the same double A-arm for every car, moved to its track and
    wheel size.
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
  `tires_are_sized_for_their_cars` holds the cars at 70 % grip; `cornering_temperatures`
  (ignored) prints every car.
- **Anti-roll bars** (user's decision: a part, never adjustable; each chassis has its own
  sizes per axle, `Chassis::bars`, `RollBars`; suspension kits are only springs, dampers
  and camber): solid bars, roll stiffness ∝ diameter⁴ from a 20 mm rate. Each axle's bar
  is a force ±rate × the travel difference on the corners' arm equations (`bar_force`,
  set every substep, so the substep loop runs over substeps outside and corners inside).
  Factory bars: roll 1.4–5 °/g at 0.5 g, load transfer front-biased on RWD, rear-biased
  on FWD (`roll_stiffness` prints every car). Not done: hollow bars, a bar's mass.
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
  sold and fitted at the engine shop. `items::drivetrain_misfit` (a reason and a `Fix`)
  is checked by `fitting::Bench::finish`; the shop window offers the part with the plate
  (or the plate off) in one request (`fitting::with_fitted`, `adapter_slot`).
- **Headers depend on engine and chassis**: the bay's `header_room`, less when the engine
  fills the bay sideways, caps the primaries' length (`Parts::header_room`, set by
  `CarBuild::install`), so a swapped engine can differ on the cylinder side and need its
  maps baked. Factory offerings must not be capped (a test checks), or the game would
  bake at startup.
- **Parts are relative** to the engine they go onto (`parts.rs`: a stroker is +7 %
  stroke, turbos sized by displacement), labels worked out from the result. The cylinder
  head (port flow) is a slot: the cycle simulation's valves and ports scale with it.
- **Bodies** (`body.rs`) are generated: a deck outline and a cabin outline in metres
  from the nose and above the ground, plan taper, tumblehome, details as boxes;
  four-doors have `Body::rear_door`; a cabin ending more than 0.4 m ahead of the tail (a
  saloon) keeps its rear window in the shell and gets a boot spoiler. An open car's
  windscreen is a one-sided pane in a frame (two cabin points). One mesh with vertex
  colours, in pieces (see "Owning cars and parts"). The cockpit is placed by the
  chassis' eye point.
- The server builds what's bought or fitted, and the game builds what it's told
  (`client::take_your_car`): a changed `CarBuild` respawns the car's entity (meshes are
  children); an engine-only change swaps it in while driving.
- **Driving aids** are the driver's, not the car's (user's decision): `car::DriverAids`,
  saved in `settings/aids.cfg`, handed to the active car by `drive`, in the central
  menu's driving aids; both on by default.
  - Traction control: eases the throttle to hold the driven wheels at slip ratio 0.12,
    at a rate following the slip smoothly (no chopping; turbos still hunt a little).
    Without it, full throttle on the keyboard just spins anything strong.
  - ABS: per wheel, eases the brake share to hold slip ratio 0.1 the same way (`ABS_*`
    in `sim.rs`), off below 2 m/s. Without it, braking while steering locks the inside
    front of most cars (`abs_keeps_the_wheels_turning`).
- **Maximum throttle** (for keyboard players): `Profile::max_throttle` (per control
  profile, 30–100 %, 100 = off and default; `wheel.cfg` `max_throttle` after the
  profile's curves), a slider in Bindings. `read_wheel` scales the throttle (after the
  curve, before the linkage, so not exactly the torque share): the server just gets a
  smaller throttle. Held, `Action::FullThrottle` ("Full power", left Shift) lifts it.
- **A clutch slips** when the engine makes more torque than it passes, so a swapped
  engine may need the sport or race clutch. Gearboxes have no torque limit.
- **The automatic clutch** (no clutch control bound; with one bound, none of this): up a
  gear, the throttle stays shut after the gear goes in until the engine is down to the
  gear's speed (`CUT_RPM`), then fades back in (`CUT_FADE`). Pulling away it bites from
  idle + `BITE_ABOVE_IDLE` (150) to full `BITE_SPAN` (750) higher (pulls away ~1450
  rpm), and closes anyway over `FEED_TIME` (0.8 s) on the gas (`feed`), so in too high a
  gear it stalls: on flat ground 1st and 2nd always pull away, 3rd stalls the Vireos on
  light gas, 4th always stalls. Under `FEED_GAS` (after traction control) `feed` goes
  back down (`FEED_BACK`; otherwise traction control cutting the gas stalled every
  launch). Off the gas at a crawl it opens (braking to a stop in gear never stalls). It
  stalls only with a gear in, and while shifting the ECU's overrun cut does the firing
  cut, so a gear going in from idle doesn't stall it. No automatic restart: ignition (I),
  with a hint.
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
  the ignition once fuel comes back. Cars start full. `consumption` (ignored) prints
  every car at 100 and 150 km/h.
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
- **Traffic** (`traffic.rs`, `traffic/network.rs`; user's decisions: no real physics
  needed, following the roads matters, crashes at junctions are fine, 0–60 cars, default
  20 (the server's `--traffic`)).
  - Network: roads 4 m and wider (not water) split into edges at shared OSM points, a
    lane each way a quarter of the width right of the centreline (1.05–2.6 m), ~151 km,
    built in ~5 ms. Speed limits every 20 m, German defaults from what the map has: open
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
  - `drivers_follow_the_roads` runs 30 cars for a minute (~0.21 ms per step for all).
    Each driver keeps its path, rebuilt only when the route changes (rebuilding every
    step cost 4× and a small server couldn't keep up).
  - **Engines and gears** (`traffic/powertrain.rs`: proper sound and accelerations,
    cheaply): per chassis its factory gears, final drive, driven wheels and the base
    engine's full-throttle torque curve (`Powertrain`, every 500 rpm, made when first
    needed); per driver a `Shifter` (keenness sets shift points, launch rpm and how much
    torque it uses, 45–80 %, but enough for 0.6 m/s² if the car has it): kickdown,
    clutch slip pulling away, load = torque for the wheel force over the curve, 0.4 s
    without pull per shift, turbos spool with rpm and load. The IDM's acceleration is
    capped by `most_acceleration` (`traffic_shifts_through_the_gears` prints every car).
    Only the server's `Motion` changes.
  - Police are traffic too (see "Heists", `traffic/police.rs`).
  - Not done: right of way, overtaking; wrecks blocking a lane hold the queue behind
    them until they despawn.
- Not done: other suspension types; turbo kits limited by bay room; gearbox and clutch
  damage; body damage.

## Handling

The user drives with the wheel and found slides hard to catch on the power.
`src/sim/handling.rs` has a power-slide test on flat ground (`Terrain::flat`, tests
only) with a bot driver: circle, floor it, catch after 0.15 s by pointing the front
wheels where the front axle goes, lifting more the further it's sideways. `power_slides`
(ignored) prints every car with and without traction control; `trace_power_slide` prints
one step by step (`SLIDE_CAR=chassis,engine SLIDE_TRACE=1`).

- Throttle linkage: progressive (`drivetrain::LINKAGE`, about proportional at 3500 rpm);
  a linear plate gave nearly all the torque in the first third of the pedal. The biggest
  single factor for catching slides.
- Snap back comes from countersteering to zero front slip while the rear is still
  saturated. Real drivers unwind early, helped by caster: mechanical trail is 30 mm.
- Load sensitivity (`TireParams::load_sensitivity` 0.27) makes axle balance matter.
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
- With the bot, mid- and rear-engined cars spin without traction control (plausible);
  `a_power_slide_can_be_caught` asserts the Merrow is caught with it (see "The Merrow").
- Tire compounds (`tire::COMPOUNDS`): touring (least grip, best at 55 °C, lasts longest,
  rolls easiest), street (grips from cold, best at 65 °C, lets go gently, overheats when
  driven hard), sport, race (needs heat, best at 95 °C, peaks early and drops off, wears
  fast). Each has grip, peak slip angle/ratio with Magic Formula C (B follows from the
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
  - Heat: surface per rib (sliding heat, the road's share growing with √slide speed;
    cools into the core, the air, and the road only while sliding), core per rib (0.7 of
    the flex power × (load + grip force)), carcass and air (0.3 of the flex; sets the
    pressure by the gas law from `inflation`, the cold pressure). Pressure also sets
    vertical stiffness ((p + 0.6)/(2.5 + 0.6)), the peak slip angle and rolling
    resistance. A 3 s spin at 12 m/s flashes the surface over 100 °C and back within
    seconds; near the limit on a 40 m circle (`tire_temperatures`, ignored) outside cores
    reach ~50 °C in 30 s and 80 °C in 2 min on street tires.
  - `CarBuild` has `camber` and `pressure` per axle (factory: `Chassis::camber`,
    `Chassis::pressure`, checked against `suited_pressure` by
    `factory_pressures_suit_the_tires`); a suspension kit comes aligned to its extra
    camber and allows ± its reach (`SUSPENSIONS`). Set at alignment shops with toe and
    the brakes' force and balance (`CarBuild::toe`, `brake_force`, `brake_balance`; not
    sent to others; applied live by `Car::rebuilt`).
- Not tuned by driving yet: heating rates, the windows, how much overheating costs, wear
  rates, how strongly camber and pressure matter. Ideas: rim width affecting the
  sidewall, brake heat into the rim and the tire's air.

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
  coolant temp, octane).
- **Live components (no re-bake):** throttle (orifice flow), idle valve, filter,
  intercooler, cat, silencer, pipes (pressure drop ∝ ṁ²/ρ), compressor and turbine maps,
  wastegate, turbo shaft inertia, manifold volumes, mechanical limits.
- **Live states:** intake (and boost) pressure, exhaust manifold pressure, turbo speed,
  temperatures, knock/damage accumulators.
- **The cycle simulation** (`cycle.rs`, in the game crate, not `tools/bake`: parts are
  swapped in the game, so any build may need baking): one cylinder, crank degree by
  crank degree: single-zone gas with fresh/burnt mixture, cam lift curves through orifice
  valves, Wiebe burn, Woschni heat transfer, Douaud-Eyzat knock integral (constant
  calibrated so the stock NA engine is knock-limited a few degrees at low rpm), intake
  runner and header primary as acoustic delay lines (wave reflected inverted after 2L/a),
  which is what tunes them. How much of the header's wave comes back depends on how the
  manifold is made (`hardware::Made`: tubes 0.8, cast 4-2-1 0.6, cast log 0.45, a
  turbine's inlet 0.3), and a cast manifold's merge is a live restriction too
  (`Exhaust::resistance`; see "How a manifold is made"). Header tuning is a small effect
  on mild, low-overlap cams (the 8-valve B16 gains under 1 % from any header). ~1 ms per
  converged operating point; a whole build bakes in ~5 s on one core (`maps.rs` spreads
  it over threads, none on wasm). Friction is still a correlation. Calibration knobs are
  the constants at the top of `cycle.rs`. **Any edit to `cycle.rs`/`maps.rs` needs the
  stock maps re-baked** (see "Sandbox workflow").
- `EngineMaps::for_hardware` takes embedded maps when the fingerprint (cylinder-side
  hardware plus the bake code) matches, else bakes synchronously. `maps::Bake` bakes a
  batch of grid points at a time, for the garage. A car built anew bakes if the
  fingerprint changed and the server hasn't got them (native: a thread; wasm: 12 ms
  slices per frame) and caches them (`~/.cache/car-sim/engines/<fingerprint>.maps`,
  local storage on the web).
- Built: `src/physics/engine/` (hardware, maps, ECU with overrun fuel cut and an intake
  temperature sensor, the runtime model; the drivetrain calls it). Coolant/oil lumps with
  thermostat, radiator and fan (`thermal.rs`); turbo (`turbo.rs`: parametric compressor
  and turbine, spring wastegate, intercooler, diverter valve; `EngineHardware::turbo`,
  the B16T, is a test engine). No exhaust thermal mass: the exhaust temperature is that
  of the gas leaving the cylinders and drives the turbine directly (so exhaust
  temperatures run hot, hence the high turbine limit).
- **ECUs**: each has its own idea of the engine (its own VE table), so changed hardware
  needs a retune. Speed-density (rpm, MAP, throttle position), fuel (VE table × target
  λ), spark map, rev limiter, idle valve. `EcuModel` (Stock, Programmable; see "ECUs") is
  chosen like a part; one `Ecu` struct for all models, the model deciding which features
  it uses (cam control lives in every `Ecu` but only the programmable one drives it, and
  only it writes cam settings and maps to tunes). Tunes record `ecu <model>`; loading
  keeps the fitted model and warns.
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
  - Phase axes have 3 points and the ratio axis is coarser with phasers (bake: intake
    phaser ~2 s, both 6 s, with the switching cam 13 s on 4 cores).
- **Tuning cams**: the ignored `maps::tests::full_load_ve_by_cam` prints full-load VE per
  profile across the revs (`VE_ENGINE`, `VE_HEADERS`, `VE_MADE`, `VE_CAMS`, `VE_FLOW`,
  `VE_RPM`); `engine::tests::factory_engines_on_their_manifolds` prints every factory
  engine's peaks on each of its family's manifolds (`MEASURE=B16,K20R`). Lessons: port
  flow scales runners and headers too, so a mild cam isn't choked at high revs by
  duration; valve area saturates past about 0.225 × the valve's diameter of lift, so
  lift chokes only below that; a longer duration moves the header's tuned speed up.
- ECU tuning (`src/ecu_ui.rs`, a tab in the dyno's room): VE, target λ and spark grids
  with the operating point, block selection and +/-/set, "Correct VE here" (scales the
  cells around the operating point by measured/target λ), rev limiter, idle, factory
  tune. Tunes are saved by name as text with the build they were made for, per account on
  the server (`src/tunes.rs`, `ToServer::Tune`, `ToClient::Tunes`; the database's `tunes`
  table; a guest's for the session; at most 50); loading reads over the engine's factory
  tune and warns if the build differs.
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
- Engine parts (fitted at workshops and tuning shops, see "Owning cars and parts";
  `engine/parts.rs`: a slot per kind, each part a list of `Effect`s on the hardware,
  relative to it; built-in ones in `catalogue/parts.rs`; a factory version is a block and
  a `Preset`). Cam-gear timing and wastegate spring are set in the dyno's room
  (`dyno::cams`). A new engine has no damage; the tune stays (the ECU is the car's:
  retune at a dyno). The redline follows from the hardware (`safe_rpm`: 95 % of the
  valve float speed, rods' pull under 70 % of their strength); the factory tune's rev
  limit and the rev counter follow it.
- Chassis dyno: see "Shops". The curves are piecewise linear between the maps' 500 rpm
  grid points.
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
- **The R-series V10** (the Merrow's): R80 "8.0 V10", 90°, two valves on pushrods,
  101.6 × 98.6, CR 9.1, runners 400 mm, headers 500, flow 0.95, a 276° cam on a 130°
  lobe separation (the model's cams are abstract: a mild cam made far too much torque;
  only a late intake closing brings the low end down, and the wide separation keeps the
  overlap, so the idle, low), springs made for 6000 (float 6380 rpm), flywheel 0.35;
  545 N·m at 1500, ~637 N·m at 3900, peak 305 kW at 5100, idle 850. 0.86 × 0.78 ×
  0.60 m, 300 kg (long block item `r80`, 210 kg). `the_pushrod_v10_pulls_low_and_broad`;
  the NA torque range in `every_factory_engine_idles_and_pulls` starts at 75 N·m/l for
  it. Layout `Layout::OddFireV10` (see "Audio").
- Next ideas: knock sensor/control, boost control, launch/anti-lag; clutch and gearbox
  damage; misfire sound for dead cylinders.
