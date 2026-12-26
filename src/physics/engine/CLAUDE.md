# Notes: Engine model

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/physics/engine/`, with `src/physics/CLAUDE.md`; keep it up to date.
Reference in `src/physics/engine/NOTES-reference.md`: the heads on the flow bench with their burns and the engines' peaks (read it when calibrating `cycle.rs` or `ports.rs`), what wears what in the damage model (read it before changing damage or limits), the factory injector sets, what the fuels' figures come from, the R-series V10's specs. The printers for measuring engines are in `src/physics/NOTES-reference.md`, "Measuring tools".
How each part of the model works is in its module's header and its constants' doc comments (`cycle.rs`, `ports.rs`, `ecu.rs`, `carburettor.rs`, `damage.rs`, `turbo.rs`, `thermal.rs`, `manifold.rs`); this note has the rules and the gotchas.

## Engine model

User's plan: a mean-value engine model that runs live, with an ECU that only sees
sensors and only drives actuators, and maps baked offline per engine build. Hardware
changes should eventually cover almost everything (cams, rods, pistons, turbo and
compressor, runner and header lengths, cat and silencer restrictions, cam phasing and
switching).

- **What is baked** (per build, the cylinder side: `cycle.rs`, one cylinder crank degree
  by crank degree): volumetric efficiency and residual gas by rpm, pressures, cam
  profile and phases; MBT spark, efficiency, knock limit, exhaust temperature, heat to
  coolant and peak pressure by rpm and load per cam profile, unphased (`LoadMaps`; user's
  decision); friction. Everything else is live and needs no bake: throttle, filter,
  intercooler, exhaust restrictions, turbo, thermal lumps, the ECU, damage.
  - Work and exhaust temperature are at MBT; the game shifts them for its spark's offset
    from MBT and its λ. The exhaust's heat per degree of retard is baked per point
    (`retard_heat`, measured 10° retarded: it falls with rpm, about twice as much at
    idle as at the redline); `EngineMaps::burnt_temperature` is the one way the engine
    and the ECU's calibration read the exhaust temperature for a spark and λ.
- **Exhaust temperatures** (Claude's choice): `Cycle::exhaust_temperature` is the gas
  leaving the ports (the baked map, shifted); `Cycle::collector_temperature` is that gas
  at the end of the manifold, steady (`manifold.rs`, live: the walls take more of its
  heat the less of it flows, so idling and light load run far cooler there than at the
  port); the turbine's drive, the exhaust's pressure, the ECU calibration's estimate and
  the driving UI go by it. The metal (manifold and turbine housings, one lump:
  `Engine::exhaust_metal`, in the snapshot) follows it, the quicker the more flows, and
  the turbo's heat wear goes by the metal, so a step's spike barely counts and the fuel
  cut doesn't drop it to the air's. The metal doesn't warm or cool the gas back (the
  turbine's drive would lag a pull by up to a minute). A car comes with its metal warm
  (`manifold::WARM_METAL`).
- **The EGT probe** (`EngineHardware::egt_probe`) reads the collector's gas `EGT_LAG`
  late (`Engine::egt`, in the snapshot, stepped only with a probe), and the ECU gets it
  as `Sensors::egt`. With `EcuModel::egt` (the turbo engines' own ECUs, the
  programmable ones) the ECU's `EgtProtection` steps in over its limit (a tune's
  `egt_limit`, `egt_protection` on/off; the factory's a little under `TURBINE_LIMIT`):
  first richer, then `Actuators::boost_cut` opens the wastegate early;
  `Actuators::protecting` is its lamp. It is logged (channels `Egt`, `EgtProtection`,
  `TurboShare`) and shown by the EGT gauge (`hud.rs`); the dyno's screen has an EGT
  probe of its own (the collector's gas) and a turbo's speed and wear. Every turbo car
  gets beginner hints before its turbo wears (`help.rs`: the metal near
  `TURBINE_LIMIT`, the shaft near its speed limit).
- **Open ports** (`Collector::Open`, `Manifold::none`: no manifold on the head): the exhaust valves open into
  the bay. The bake has no pipe but the port (its own area and length, an open end's wave back:
  `cycle.rs`'s `OPEN_REFLECTION`), so such a build has maps of its own. No turbo, wideband or
  EGT probe (they sit on the manifold), the narrowband reads nothing either (`Sensors::lambda` is none: the
  ECU runs open loop). The gas warms the bay (`Engine::bay`, state, `manifold::step_bay`), the more the
  slower the car goes, and `Engine::intake_air` draws from it: less charge, less knock margin. A
  supercharger works on; a turbo's compressor side is off with it, its oil and coolant lines aren't
  modelled. Test: `without_a_manifold_the_exhaust_blows_out_of_the_ports`.
- **No boost** (`Engine::unboosted`: a charge pipe missing, not meeting the next, or off its joints): the
  throttle draws the bay's air through its own open end, the engine runs as a naturally aspirated one of
  its compression, on its own maps, the bypass and the intercooler out of it. The compressor blows into
  the open, so the wastegate, which goes by the ducts' pressure, stays shut and the turbo runs up to
  where its housing chokes: past its limit it wears as any overspeeding one. Tests:
  `without_a_charge_pipe_theres_no_boost`, `a_charge_pipe_comes_off_at_too_much_boost`.
- **The fingerprint** (`maps::fingerprint`) is what maps are found by: bore, stroke, rod
  length, compression, cams with their phasing and timing, runner length, the manifold's
  primaries' length and bore, collector and how it is made, whether there is a turbo, the head's `Ports`,
  the valvetrain's layout, and the text of the bake's code. Not in it, so live: injectors, direct injection, the fuel pump,
  the lambda, knock and intake pressure sensors, the EGT probe, a carburettor's knobs, the pistons' speed limit, the
  valvetrain's friction, everything on the turbo's side.
- **Re-bake rule**: any edit to `cycle.rs`, `maps.rs`, `maps/bake.rs` or `ports.rs`
  outside their tests (a format change too: their text is in the fingerprint), or to a
  factory engine's cylinder side, needs the stock maps re-baked, or
  `stock_maps_are_current` and the tests expecting baked maps fail:
  `nix develop -c bash -c 'CARGO_TARGET_DIR=$PWD/target/sandbox cargo test --profile release-dev bake_stock_maps -- --ignored'`.
  The maps are `baked/<code>.maps`, listed in `store.rs`'s `BAKED`: every factory engine of the
  built-in catalogue (its `block` files), plus the W20 (`EngineHardware::default`, which tests measure
  against) and the B16T (`EngineHardware::turbo`); a new factory version
  needs an (empty) file there first and a line in `BAKED`.
- **Only the server bakes** (user's design: the client knows nothing of cars). The game's
  maps are shipped with it (`store.rs`; none on the web), cached (`workshop::at_hand`) or
  sent by the server: its car's by `ToServer::Maps` (the car waits,
  `client::take_your_car`), a build tried at the dyno by `ToServer::BakeFor`. The server
  bakes on threads of its own at the lowest priority (`shadow::bake`).
  - The bake (`maps::Bake`, `EngineMaps::bake`, `EngineMaps::for_hardware`,
    `EngineBuild::new`/`of_parts`, `CarSetup::factory_in`/`of_trim`) is built only with
    the server's side (`cfg(any(test, server))`, see "Apps" in the root `CLAUDE.md`), as
    are the server's modules: anything that would bake doesn't compile in the packaged
    game (native or web). The game builds engines on maps it has (`EngineBuild::on_maps`;
    `CarSetup::shipped` takes shipped maps only: the traffic's drivetrains).
  - Builds with the `server` feature (the dev shell's game among them) have the bake
    beside the game, so there it is a rule with a guard: a bake on a thread that isn't
    one of the server's baking threads (`maps::bakes_here`) logs an error and counts (a
    panic in debug builds). Tests may bake on their own threads
    (`bake_once` shares each build) unless the test says its thread is the game's
    (`maps::game_side_here`, `stray_bakes`).
  - `cycle.rs` is in the game crate, not `tools/bake`: parts are swapped in the game, so
    any build may need baking.
- **Model limits to know**: the port's temperature at light load runs hot (the bake's
  port loss is a fixed share); the manifold's loss makes up for it by the collector. Friction is a correlation. The cams
  are abstract (shorter than real ones): a real mild cam makes far too much torque low
  down, which is why the pushrod engines have long cams on wide lobe separations (the
  R80, the F47). Header tuning is a small effect on mild cams. The dyno's curves are
  piecewise linear between the maps' rpm grid points
  (`rpm_axis` in `maps/bake.rs`).
- **Heads** (`ports.rs`; no flow multiplier: a head flows what its shape lets through).
  `ports.rs` is built for every target (the shop's flow bench, `ports::bench`).
  `no_head_flows_more_than_real_heads` caps what a head may flow. The burn follows the
  charge's speed in the intake ports, so big ports burn slower low down and porting
  trades low end for top end; `FLAME_TRAVEL` and `MOTION_DECAY` are calibrated against
  both the factory heads' burns and the low-rpm and idle tests (see the reference).
- **ECUs** (`ecu.rs`; the parts: see "ECUs"): each has its own idea of the engine (its own
  VE table), so changed hardware needs a retune. One `Ecu` struct for all `EcuModel`s,
  the model deciding which features it uses; only a programmable one writes cam settings
  and maps to tunes.
  - Tunes are text (`src/tunes.rs`, at most `MOST_TUNES`, kept by the server). A tune's
    keys and the fields they stand for are one list for writing and reading (`by_key!`):
    add a key there. Tunes record their ECU's model; loading keeps the fitted model and
    warns.
  - The second cam profile has its own fuel, λ and spark maps (`Ecu::maps_on`) with no
    fallback to the first's: a saved car's text always has them (`Ecu::to_text_whole`),
    and a tune without them keeps what the ECU had (`Ecu::read_text`).
  - `EcuModel` is the box's feature list, data of its file: what it reads, what it drives, how
    far its maps reach (`pressure`, `revs`), whether it logs. A sensor or part does something
    only if the ECU has the feature for it. Launch control and the flat-shift cut are
    listed without a function yet.
  - A factory ECU (`EcuModel::flashed`) is flashed at a dyno, never tuned from a laptop
    (user's decision): the same tune, within its features. Until then it runs its own maps on
    whatever engine; one with `switching` or `phasers` has the factory cam control in them, a
    plain one leaves the cams on the first profile, at rest.
  - `Ecu::fine` is what the server holds any tune sent to: `TABLES` and `SETTINGS` say how far
    each map and setting goes (a new key goes there too, in the lists' order).
  - The factory calibration (`Ecu::calibrated`) richens where the turbine inlet would
    come within `TURBINE_MARGIN` of its limit; without that a turbo engine loses its
    turbo in minutes of hard driving.
  - Closed loop only below `PART_THROTTLE` (user's decision), never at full throttle;
    narrowband only where the target is λ = 1; no long-term trims.
  - Injectors (`hardware::Injectors`): the ECU works its pulse out for the set it is told
    of (`Ecu::injectors`), the cylinders get what the fitted set delivers, so a mismatch
    runs rich or lean. With the two the same, the cylinders get exactly `Actuators::fuel`,
    to the bit: factory engines' numbers don't depend on their injectors. Factory sets
    have room to spare (`factory_engines_have_injectors_to_spare`).
  - **The intake pressure sensor** (`EngineHardware::map_sensor`, how far it reads;
    `Ecu::sensor`, how far the ECU takes it to; `Ecu::reads`, what comes of both,
    `Actuators::reads`): the ECU goes by what it reads, never by `Engine::intake_pressure`; past
    the range the reading sticks and the engine runs lean. Told right and within the range the
    reading is the pressure to the bit. Without a sensor the ECU goes by its own model of the
    intake, which knows no boost (never let the true pressure leak into it). A carburettor needs
    none. The maps end at their last row, nothing else caps the reading. A test that puts boost on
    an engine by hand fits a sensor for it (`Parts::fit_turbo` does).
  - **Boost control** (`ecu::BoostControl`, `Ecu::control_boost`; `EngineHardware::boost_solenoid`,
    `EcuModel::boost`): the solenoid keeps up to `SOLENOID_SHARE` of the boost from the
    wastegate's actuator, so it only adds to what the spring makes. Closed loop by the pressure
    the ECU reads: the duty the target needs by the told spring and a slowly
    learnt one (`EcuState::boost`, only near the target), eased where the spring by itself would
    hunt (`BOOST_EASES`: a usual proportional gain makes that worse). Targets by rpm and gear
    (`Engine::gear`, set by the drivetrain) are held to `BOOST_MARGIN` under the sensor's range;
    EGT protection's `boost_cut` comes off the target. No target over the spring, no sensor or no
    solenoid: duty 0, exactly the spring's boost. The factory turbo cars but the flex fuel
    one have no solenoid: their curves are their springs' (Claude's choice).
  - What the ECU doesn't read or drive, or has wrong, `ecu::mismatches` says in plain sentences,
    at the dyno, on the laptop and in the shops; no factory car has any
    (`mismatches_are_told`).
  - **Fuel pump** (`EngineHardware::fuel_pump`, `fuel::Pump`, `Engine::fed`): it delivers less the
    more pressure it works against, the rail's and the boost over it. Asked for more, the rail's
    pressure falls until what goes through the injectors is what comes, and the engine runs lean,
    with the knock and heat that brings; the ECU doesn't know. Within its limit the share is exactly
    1. On a test bench there is none, and fuel is never short. A carburettor's float bowl asks for
    hardly any pressure. Worked out from the state, no state of its own; the ECU logs, the dyno's
    screen and its injectors page show it. Not modelled: volts, the pump's wear or heat, a sensor.
  - **Direct injection** (`direct.rs`, `EngineHardware::direct`, `Engine::fed_directly`,
    `Ecu::direct`): all live, the baked maps are a port-injected engine's. `Actuators::direct` is
    the share of the fuel injected into the cylinders: 0 or 1 by the ECU's kind of injection, a
    table by rpm and load for one that drives both. Only the engine's own share is injected
    through the ports.
    - It cools the charge in the cylinder (`Engine::chilled`, state), never what the ECU's sensor
      reads (`Engine::charge_temperature`): a little more air, and knock later by a term of its own
      (`direct::knock_shift`), which counts only the fuel that burns at λ = 1, since
      `mixture_knock_shift` already has the rest. That term is set from measurements
      (`NOTES-reference.md`, "Direct injection"): never tune it to reach a car's figures.
    - `direct::Evaporating` is the fuel's side of it (heat, mixture): another fuel is another one.
    - Three limits: the high-pressure pump's flow at the cam's speed (past it the rail's pressure
      falls, and the injectors flow less), the time there is to inject (`direct::window`), and the
      tank's pump, which feeds it at `direct::FEED` whatever the boost. The engine runs lean past
      any of them; within all of them the share is exactly 1.
    - Its rail pressure is a setting of the tune, held to what the pump's valve takes.
  - **The fuel** (`EngineBuild::fuel`, a `fuel::Grade`: octane and the share of ethanol, set from
    the tank by the car each step; `fuel::Blend` is what it does): all live, the baked maps are
    petrol's. Torque comes of the air and λ, never of the fuel's weight; λ counts by the fuel in the
    cylinder, while the ECU injects for the one it takes to be there (`Actuators::ethanol`). Injected
    into the ports, only what isn't petrol cools the charge there (petrol's share is in the maps):
    `direct::port_cooling`. With no ethanol every figure is petrol's to the bit; keep it so. Figures
    and sources: `NOTES-reference.md`, "Fuels"; printer: `sim::fuels::fuel_figures`.
  - **Flex fuel** (`ecu::FlexControl`, `EcuModel::flex`, `EngineHardware::flex_sensor`): the ECU
    takes the fuel to be what the sensor reads, else what the tune says (`FlexControl::ethanol`,
    petrol from the factory; on any ECU). One that reads the sensor adds a second set of figures for
    E85 (a small map of spark, one figure of boost) as far as there is ethanol
    (`FlexControl::counts`): one blend, no second set of maps (a tune stays small). The factory's
    are worked out in `Ecu::calibrated` (`FLEX_BOOST` of the spring's boost, with a solenoid). An ECU
    that drives both kinds of injectors gives the direct ones only as many litres as on petrol.
    On petrol nothing of it acts, to the bit. `suits.rs` tries an engine on a fuel and says what comes of it, for
    the gas station. Tests and printer: `sim/fuels.rs`.
  - Transient fuelling (`Ecu::manifold_ahead`, every injected ECU): the ECU runs its own
    model of the intake (`Ecu::intake`) and fuels and fires for the manifold as the step
    will leave it. The model's pressures run free, never set from the sensor, so a settled
    engine gets exactly nothing from it. `Ecu::intake` goes over the wire with the ECU
    (`spec.rs`), not into tunes.
  - Knock control (`ecu::KnockControl`; an `EcuModel::knock` ECU with a fitted sensor) is
    deterministic. Factory engines with a sensor hear nothing, in tip-ins too.
  - A carburettor (`carburettor.rs`) is an ECU model: `Ecu::step` takes fuel and spark
    from it. No closed loop, no overrun cut; idle control and rev limiter stay.
  - For ECU logs the engine keeps what the ECU did: `Engine::throttle`,
    `Engine::ecu_state` (see "ECU logs").
- **Mixture and knock** (`mixture_knock_shift`; approved by the user): a richer mixture
  raises the knock limit, a leaner one lowers it, through `Engine::charge_lambda`. It is
  live and the factory calibration leaves it out, so factory maps and power don't depend
  on it.
- **Engine parts** (`engine/parts.rs`: a slot per kind, `catalogue/parts.rs`, each part a list
  of `Effect`s on the hardware; the catalogue's set their own absolute figures, "The
  catalogue's files" in `src/catalogue/CLAUDE.md`; an effect can also change what the factory
  builds the engine with, as the tests' tuning parts do). The redline
  follows from the hardware (`safe_rpm`: valve float, the rods' pull, and the pistons'
  mean speed limit, `PISTON_SPEED` cast and `FORGED_PISTON_SPEED` forged; user's
  decision); the factory rev limit and the rev counter follow it. No factory engine is
  held by its pistons (`no_factory_engine_is_held_by_its_pistons`). A new engine has no
  damage; the tune stays with the car's ECU.
- **Damage** (`damage.rs`; user's decision: interference engine, engine and turbo only):
  wear per part, per cylinder (up to `damage::MAX_CYLINDERS`, a fixed spread so they fail
  one by one) and engine-wide. A holed or seized piston or a bent valve is a dead
  cylinder, a broken rod or spun bearing a wrecked engine, a failed turbo no boost. The
  factory tune must stay safe at boost: no factory turbo car wears its turbo driven flat
  out for minutes, on the road or cruising fast, in S or D (`sim/turbos.rs`). Repairs
  are new parts. What wears each: the reference's "Damage: details".
- **Valvetrains**: `EngineHardware::valvetrain` (`ValveLayout`) is what `cycle.rs`
  breathes through; a head is a file (`<family>/head/`). With one cam
  (Ohv, Sohc) `Parts::hardware` retards the exhaust with the intake's advance and the
  dyno shows one knob. Phasers and switching cams need `items::OVERHEAD_CAMS`. The factory
  idle speed follows the cams' overlap, not the duration.
- **The air's temperature** (`Engine::air`, set by the car each step; see "Weather in the
  physics" in `src/physics/CLAUDE.md`): the maps, the bake and the factory calibration
  stay at `AMBIENT_TEMPERATURE`; the intake draws `Engine::intake_air` (exactly that at
  the reference, so every engine test there is as before), the intercooler and radiator
  cool with the outside air. Never bake or calibrate for the weather.
- State: new fields go into the module's `snapshot!` list (root note).
