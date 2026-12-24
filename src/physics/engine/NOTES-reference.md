# Reference: the engine model

Reference for `src/physics/engine/CLAUDE.md`: the heads as `head_flow_bench` prints
them and the engines' peaks (for calibrating `cycle.rs` and `ports.rs`), what wears
what in the damage model, the factory injector sets, direct injection's sources, the R-series V10's specs. The
printers are listed in `src/physics/NOTES-reference.md`, "Measuring tools"; re-run them
rather than trust a number here after a change to the bake.

## Heads from their geometry: measured

`head_flow_bench`: the mean intake flow coefficient per cam profile, flow-bench flow at
0.1, 0.2 and 0.3 × the valve's diameter of lift, then the 10–90 % burn, MBT spark (and
for some the charge's speed in the intake ports) flat out at 1500, 3000 and 6000 rpm,
and idling.

| Head | mean Cf (per cam) | bench 0.1 / 0.2 / 0.3 d (cfm) | 1500 / 3000 / 6000 rpm | idling |
|---|---|---|---|---|
| B16 | 0.284 | 54 / 86 / 104 | 24.3° 12.7° 30 m/s, 21.6° 13.9° 58, 32.5° 27.1° 80 | 38.7° 20.4° |
| B20 | 0.286 | 63 / 101 / 122 | 24.7° 13.8°, 22.1° 15.0°, 34.0° 29.0° | 40.1° 22.6° |
| B16R | 0.267 / 0.387 | 105 / 171 / 208 | 36.4° 22.8° 20 m/s, 32.4° 23.4° 41, 31.5° 25.6° 76 | 51.9° 30.6° |
| R80 | 0.302 | 99 / 162 / 197 | 26.5° 18.1°, 24.5° 19.2°, 35.2° 31.6° | 43.3° 29.1° |
| K20 | 0.373 | 91 / 147 / 178 | 30.9° 19.2° 25 m/s, 26.2° 18.5° 52, 29.5° 24.4° 85 | 47.2° 28.2° |
| K20R | 0.350 / 0.403 | 118 / 193 / 235 | 34.5° 21.2° 22 m/s, 29.9° 21.1° 45, 28.0° 22.3° 86 | 48.9° 28.1° |
| K24 | 0.373 | 93 / 150 / 182 | 27.6° 16.8°, 23.4° 16.4°, 27.5° 22.8° | 43.2° 25.7° |
| D23T | 0.392 | 95 / 155 / 189 | 29.2° 18.3°, 24.7° 17.6°, 27.5° 22.9° | 46.2° 28.3° |
| H50 | 0.382 | 139 / 227 / 278 | 38.0° 25.1°, 32.8° 24.2°, 34.0° 28.4° | 55.6° 34.7° |
| F47 | 0.198 | 53 / 90 / 115 | 25.8° 16.3°, 27.1° 20.9°, 51.6° 47.0° | 41.7° 26.3° |
| N16 | 0.358 | 74 / 116 / 139 | 27.2° 16.6°, 23.5° 16.6°, 26.5° 22.1° | 41.3° 24.5° |
| K20R race-ported | 0.353 / 0.414 | 133 / 222 / 277 | 41.7° 27.9° 17 m/s, 37.5° 28.2° 35, 34.7° 28.8° 70 (4000: 35.1°) | 55.6° 34.0° |
| N16 race-ported | 0.370 | 83 / 135 / 165 | 33.4° 22.5°, 29.3° 22.2°, 30.7° 26.2° (4000: 28.5°) | 48.3° 30.9° |

(The K20S has the K20R's head.) Peaks (`factory_engines_on_their_manifolds`): B16
155 N·m, 67 kW at 4500; B20 192, 79 at 4500; B16R 171, 127 at 8000; R80 639, 303 at
5000; K20 211, 117 at 6500; K20R 216, 153 at 7500; K24 244, 121 at 5500; K20S 278, 219
at 8000; D23T 433, 253 at 6250; H50 588, 358 at 7000; F47 351, 134 at 4500; N16 137, 87
at 6500; W20 205, 117 at 6500; B16T 236, 106 at 5000. Built K20R 216 N·m, 190 kW at 9000
(limit 10,100); built N16 191 N·m, 136 kW at 7500 (limit 7900).

Calibration: `FLAME_TRAVEL` sets the factory four-valve heads' burn at 3000 rpm (held by
`factory_four_valve_heads_burn_in_their_time`). A shorter `MOTION_DECAY` slows the low
revs but takes the low-rpm and idle tests with it (the W20 pulling away, the F47's idle,
the wheel's hands-off settling).

## Damage: details

What wears each part (`damage.rs`; rates and thresholds are its constants):

- Per cylinder: pistons by knock (÷ `piston_toughness`; holed) and by scuffing past
  `BottomEnd::piston_speed` (seized; scuffed rings cost efficiency as knocked ones do,
  the larger of the two counts); valves by float (they meet the pistons; bent); rods by
  fatigue near their strength (broken: the engine is wrecked).
- Engine-wide: head gasket (coolant overheating, peak pressure with knock spikes; blown:
  less efficiency, the coolant heated), bearings (oil overheating; spun: wrecked), turbo
  (failed: no boost): its shaft past its speed limit, gently a few % over, bursting
  at `TURBO_BURST` over (the shaft is clamped a little above, `TURBO_LIMIT`), and its
  housing's metal (`Engine::exhaust_metal`) past `TURBINE_LIMIT`, the wear rising with the
  square of the excess (minutes 50 K over, half a minute 150 K over).
- Rod loads: the pull at top dead centre from mass, stroke, rpm and rod ratio; the push
  from the baked peak pressure, raised by spark advance (knock spikes count only for the
  gasket), against buckling.
- Valve float speed comes from the spring's force at full lift, the moving mass, lift and
  duration (`ValveTrain::float_rpm`); floating loses VE.
- Greedy spark on race fuel with big boost breaks stock rods.

## Factory injectors

Each version's set is in its block's file (`catalogue/<family>/block/`), the sets with their dead
times in `catalogue/<family>/injectors/`; the rule they were picked by is in "ECUs"
(`src/catalogue/CLAUDE.md`).

## Direct injection

What `direct.rs` is set from (read as abstracts and summaries, not the full papers):

- Cooling: a fuel's heat of evaporation taken from the charge alone would be about 20 K for petrol
  at λ = 1 and 25 K rich. Measured, about 70 % of the most possible is realised, 14 K for petrol
  and 49 K for E85 (SAE 2012-01-1275): `REALISED`.
- Knock: that cooling was worth 5 octane numbers with petrol, 18 with E85 (Kasseris and Heywood,
  SAE 2012-01-1284; Kasseris' thesis, MIT 2011): 0.36 octane numbers a kelvin for either
  (`OCTANE_PER_KELVIN`), at the degrees an octane number is worth in `knock_limit_shift`, so it
  scales with the model's own octane response. That response is steeper than some modern engines'
  (Remmert et al., SAE 2014-01-1397). In all under 8° at full load for petrol.
- Breathing: up to 9 % more air on one engine that went from port to direct injection (Wyszynski,
  Stone and Kalghatgi, SAE 2002-01-0839), which also loses the ports' vapour and wall film; the
  game gives only what the cooling itself draws in time (`IN_TIME`), about 3 %.
- High-pressure pumps: 200 bar for the first generations, 250 to 350 for newer ones (makers' data
  sheets). `WINDOW`, the pump's losses and the injectors' dead times are estimates.

## Fuels

What `fuel.rs` has for ethanol (`fuel::Blend`: petrol to the bit with none in it), mixed by weight:

- 789 kg/m³ and 26.9 MJ/kg (a Univ. of Bologna paper on ethanol blends: 794 and 26.9; IEA-AMF: 0.79
  kg/l), 9.0:1 by weight against petrol's 14.7 (US DOE fuel table), 920 kJ/kg to evaporate (NREL
  63091: about 924, against 350 to 400 for petrol's hydrocarbons).
- E85's 104 octane is the least its standard asks for (from memory, not looked up). Octane mixes
  linearly by volume, which gives small shares of ethanol too little.
- Estimates: the share of a port-injected fuel's cooling that reaches the charge
  (`direct::PORT_REALISED`, the rest evaporates on the walls); the best spark's later advance
  (`ETHANOL_LATER`) and the better efficiency (`ETHANOL_GAINS`), from its flame being some 10 to 15 %
  faster.
- Not modelled: ethanol's vapour taking air's place in the ports, cold starts on E85, the fuel left
  in the lines, the water it draws.

## The R-series V10

R80 "8.0 V10" (the Merrow's), 90°, two valves on pushrods, 101.6 × 98.6, CR 9.1, a 276°
cam on a 130° lobe separation, layout `Layout::OddFireV10` (see "Audio"); about 546 N·m
at 1500, 639 N·m at 4000, 303 kW at 5000, idle 850. Long block item `r80`.
