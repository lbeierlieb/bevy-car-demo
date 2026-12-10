# Notes: Engine model

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/physics/engine/`, with `src/physics/CLAUDE.md`; keep it up to date.
Reference in `src/physics/engine/NOTES-reference.md` (read the section a task needs): the R-series V10's specs, the heads on the flow bench and their burns (and as measured with a port-flow multiplier, which the model doesn't have), and the details behind the summaries of engine damage, lambda control, injectors and knock. The printers for measuring engines are in `src/physics/NOTES-reference.md`, "Measuring tools".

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
    `Ecu::maps_on`; the tuning's "Cam" choice). No fallback to the first profile's: a saved
    car's text always has them (`Ecu::to_text_whole`), and a tune without them keeps
    what the ECU it's read into had (`Ecu::read_text`; at the dyno the factory tune's).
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
    over the intake), dying away over the compression with `MOTION_DECAY` (40 ms), times
    a density and a residual gas term (a denser charge burns quicker, residual gas
    slower). So big ports burn slower low down: a race-ported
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
  carburettor's lean tip-in step, which an injected ECU doesn't have, see "Transient
  fuelling"). `Cycle::knock_limit` and `mixture_knock` say where the limit was. Live; the
  factory calibration (`Ecu::calibrated`) leaves it out, so factory maps and power don't
  depend on it, and flat out they gain 1.7–4.4°. Measured: the reference's "Injectors and knock:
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
  level is off; it knows no compressor (a turbo's boost comes in through the sensor
  alone). `Ecu::intake` goes over the wire with the ECU (`spec.rs`), not into tunes. A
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

