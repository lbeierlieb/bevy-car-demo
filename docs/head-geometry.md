# A head from its geometry: flow, charge motion and mixing

Status: plan, reviewed and approved by the user.

## Why

- **Flow.** A head's breathing is one number, `port_flow` (`EngineHardware`, `HeadDef`,
  `Block::flow` in `catalogue/engines.rs`: 0.6 for the F47 … 1.4 for the K20R), set by hand
  until the power matches. In `cycle.rs` (`Cylinder::new`) it multiplies the valves' whole
  effective area (`count = valves × flow`) and the runner's and header's areas too, so a
  head can flow more than its valves physically pass: the mean intake flow coefficient
  (mean effective area over the opening against the valves' head area) is ~0.35–0.38
  without it (real heads ~0.3–0.4), 0.49 on the factory K20R, 0.64 with race porting.
- **Burn.** `Cylinder::burn_duration` knows rpm (`^0.2`), density, residual gas and bore;
  nothing about how fast the charge came in. Combustion efficiency is a constant
  (`COMBUSTION_EFFICIENCY`, 0.97). So a big-port head is punished at low rpm only by the gas
  exchange (late intake closing pushing charge back, overlap's residual gas), never by a
  lazy burn or poor mixing, and porting is close to a free win.

Real heads: flow is a chain of restrictions set by the head's shape; the flame is spread by
turbulence made by the incoming charge, so slow gas in big ports burns slowly at low rpm;
slow air atomises the injected fuel poorly (wall film, uneven mixture) and burns it less
completely. Porting trades low-speed charge motion for top-end air.

## Goals

1. Port flow follows from geometry with published correlations; no free flow multiplier.
2. Burn speed follows from charge motion (the intake velocity), with a laminar part.
3. Combustion efficiency drops a little when the charge comes in slowly (mixing).
4. The porting parts change geometry, so they trade low-end for top-end.
5. Every factory engine keeps its agreed numbers (its tests' tolerances).

## The model

### Ports (replaces `port_flow`)

A `Ports` per head (intake and exhaust each; in `hardware.rs`, on `EngineHardware`,
`HeadDef`, `Block`), relative to the valve where it can be so heads keep their meaning on
other bores (as `ValveLayout`'s diameters are):

- `throat`: throat diameter / valve diameter (typical 0.85–0.90; ported 0.90–0.92);
- `seat_angle` (degrees; 45 typical, 30 on some intakes);
- `area`: port cross-section / valve head area (typical 0.75–0.9 intake);
- `turn`: how far the port bends into the valve (degrees between port axis and valve
  axis; a downdraft port small, a flat SOHC port large);
- `short_turn`: short-side radius / port diameter;
- `stem`: valve stem / valve diameter (~0.2);
- `length`: port length / bore;
- `roughness`: relative roughness (as cast, ported, polished: three named levels).

Flow, per valve, as orifices in series (`cycle.rs`, `Valve::area`), each an effective area:

- curtain: `Cd(lift/d, seat_angle) × π d L` (`Cd` from flow-bench data, ~0.7 at low
  lift falling a little, today's 0.7 the anchor);
- throat: `0.9 × π/4 (throat × d)² − stem area`;
- port: `A_port / sqrt(K)`, `K` the sum of the bend's loss (standard bend-loss
  coefficients by `turn` and `short_turn`) and the walls' friction (Darcy, by `roughness`,
  `length` / port diameter; the friction factor from the Haaland formula at a typical
  Reynolds number);
- combined `1/A² = Σ 1/Aᵢ²` (as today's saturation does for the curtain and an implicit
  throat at 0.225 d).

Runner and header areas follow the port's entry (port area × valves), not a multiplier.
Today's `0.225 × d` saturation disappears into the throat term. Constants for `Cd`, the
bend table and the friction factor go at the top of `cycle.rs` with their sources named.

A **flow bench** readout: `Ports::bench(lift)`, flow (kg/s and cfm) at 28 inH₂O (7 kPa)
through one cylinder's intake valves at a given lift, and the mean flow coefficient over a
cam's opening. It replaces `Readout::PortFlow` in the shop (shown at 0.25 d lift) and is
what tests and printers check.

### Charge motion and the burn

- `Cylinder::run` records the intake velocity: mass-flow-weighted mean of
  `ṁ / (ρ × A_eff)` through the intake valves over the intake stroke, `v_in` (m/s).
- Turbulence at ignition `u' = C_TURB × v_in` (a share decays by the closed phase; one
  constant).
- Flame speed `S = S_L + C_FLAME × u'`; `S_L` the laminar speed with today's density and
  residual terms (Metghalchi–Keck form, temperature and pressure exponents, λ near 1).
- Burn duration (degrees) ∝ bore / S × rpm, replacing `rpm^0.2`: at high rpm turbulence
  scales with speed (degrees about constant); at low rpm the laminar part shows; big ports
  (low `v_in`) burn slower low down.
- Calibrate: 10–90 % burn of the factory four-valve heads at 3000 rpm full load 20–30°,
  today's spark maps not moving far; `BURN_DURATION` becomes the reference point or goes.

### Mixing

- Port injection and carburettors: `COMBUSTION_EFFICIENCY` falls from 0.97 when `v_in`
  is under `V_MIX` (~15–20 m/s; calibrate), to at most ~0.94 at very slow intake, as a
  smooth curve. One constant pair; the efficiency goes into the baked maps as it does now.
- Leave Woschni's gas speed as it is (heat transfer on piston speed); note it in the
  backlog as a possible next step (it could use `v_in` too).

## Parts

- "Porting" (`catalogue/parts.rs`): "Ported": `throat` +0.03, `short_turn` ×1.3,
  `roughness` ported; "Race, big valves": valve diameters ×1.05 (`ValveLayout`), `throat`
  +0.04, `area` ×1.15, `short_turn` ×1.4, polished. New `Field`s for the port values (and
  the valve diameters, if not there). Bigger ports flow more and come in slower: less
  torque low down, more on top.
- Saved cars keep their part ids; nothing to convert there.

## Data and the wire

- Each factory head (`Head` consts and `Block`s in `catalogue/engines.rs`) gets plausible
  real dimensions instead of `flow`: the B16 SOHC flat ports (large `turn`), the twin-cams
  steeper, the K20R and B16R big throats and good short turns, the F47's small pushrod
  ports (large `turn`, long), the R80's and H50's. Then tune one port value per engine (its
  `area`, within plausible bounds) until its agreed numbers hold; say in the notes which
  value carries the tuning.
- `maps::fingerprint`: the ports instead of `port_flow`. Re-bake the stock maps.
- `catalogue/wire.rs` (`fields!` for `HeadDef`/`EngineHardware`), and anything else
  serialising heads (server catalogue files, the database): `Ports` instead of
  `port_flow`, with sanity checks. Find out how a server's own catalogue is stored; if
  saved catalogues can carry `port_flow`, read an old one by turning `port_flow` into a
  port `area` multiplier (say so in the notes), or reject it with a clear message if
  there's no such storage. Bump `PROTOCOL`.

## Steps (each a commit, `check.sh` passing; re-bake the stock maps where `cycle.rs`,
`maps.rs` or `maps/bake.rs` changed)

1. **Measure first**: an ignored printer test (`head_flow_bench`) with, per factory head,
   the mean flow coefficient, bench flow at 0.1/0.2/0.3 d lift, and the burn duration and
   MBT spark at 1500/3000/6000 rpm full load. Run it on today's code and keep the output in
   `src/physics/engine/NOTES-reference.md` (create it if missing) for comparison.
2. **Ports and the flow model**: `Ports`, the series flow, runner/header areas, factory
   heads' dimensions and tuning, fingerprint, wire, `PROTOCOL`, re-bake. The porting parts
   on the new fields. Factory tests pass.
3. **Charge motion and burn**: `v_in`, the flame speed, calibration, re-bake. Factory
   tests pass.
4. **Mixing**: the efficiency curve, calibration, re-bake. Factory tests pass.
5. **Bench readout** in the shop.
6. **Notes**: `src/physics/CLAUDE.md` "Engine model" (the cycle simulation, "Tuning
   cams" lessons), `src/catalogue/CLAUDE.md` "Cylinder heads" and the families' specs in
   `src/catalogue/NOTES-reference.md` (`flow` values gone, the head dimensions and the
   tuning value), the backlog (remove the head-flow item; add Woschni on `v_in` if not
   done). Delete this plan.

## Acceptance

- Every factory engine's agreed numbers hold: `the_k_series_is_what_was_agreed`,
  `the_roadster_engine_makes_its_numbers`, `the_pony_engines_make_their_numbers`,
  `the_classic_v8_makes_its_numbers`, `the_pushrod_v10_pulls_low_and_broad` and every other
  test asserting factory peaks, curves, knock or consumption; the cars' acceleration and
  top-speed tests.
- No head's mean intake flow coefficient above ~0.45, race porting included (a test).
- 10–90 % burn of factory four-valve heads at 3000 rpm full load within 18–35° (a test).
- A race-ported head against the stock one on the same engine: less torque at 2000 rpm,
  more at the top (a test).
- Burn duration in degrees longer at 1500 than at 4000 rpm on a race-ported head (a test).
- Re-measure and report the built N16, B16R and K20R peaks (the piston-speed limit in
  place): the built K20R should stay near real naturally aspirated race K20s (~280–300 hp)
  and the built N16 near ~180–190 hp.

## Risks

- Calibrating every factory engine again is most of the work; budget for it and keep the
  tuning to one value per engine.
- The burn change moves MBT spark and knock margins everywhere: factory knock tests
  (`rich_resists_knock_and_lean_knocks_sooner`, the carburettor's margin) may need the
  knock constant looked at; don't move `KNOCK_A` without saying so.
- The `events::ai` lap tests and car timings depend on power; they should hold if peaks
  hold, check them.
