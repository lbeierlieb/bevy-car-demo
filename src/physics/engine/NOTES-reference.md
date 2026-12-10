# Reference: the engine model

Reference for the notes in `src/physics/engine/CLAUDE.md`, read the section a task needs:
the R-series V10's specs, the heads on the flow bench (and as measured with a port-flow
multiplier, which the model doesn't have), and the details behind the notes' summaries (damage, lambda sensors,
injectors and knock). Section names match the notes'.

## The R-series V10

R80 "8.0 V10" (the Merrow's), 90°, two valves on pushrods, 101.6 × 98.6, CR 9.1, runners
400 mm, headers 500, pushrod ports shrouded 0.12, a 276° cam on a 130° lobe separation,
springs made for 6000 (float 6380 rpm), flywheel 0.35; 546 N·m at 1500, 639 N·m at
4000, peak 303 kW at 5000, idle 850. 0.86 × 0.78 × 0.60 m, 300 kg (long block item `r80`, 210 kg).

## Damage: details

- **Damage** (`damage.rs`; user's decision: interference engine, engine and turbo only):
  wear 0..1 per part. Per cylinder (a fixed spread so they fail one by one; up to 12,
  `damage::MAX_CYLINDERS`): pistons (knock ÷ `piston_toughness`; holed = dead cylinder),
  valves (float past 6 %: they meet the pistons; bent = dead cylinder), rods (fatigue
  above 75 % of strength, `load^40` per cycle; broken = wrecked), scuffing (`scuff`: mean
  piston speed past `BottomEnd::piston_speed`, `Strain::piston_speed`; 0.003/s × (overshoot
  / 5 %)⁴: ~5 min 5 % past, ~4 s 15 % past, at once from 30 %; seized = dead cylinder;
  scuffed rings cost efficiency as knocked ones do, the larger of the two counts; the
  "Piston n" line shows the larger). Engine-wide: head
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

## Lambda sensors: details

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

## Injectors and knock: details

- **Factory injectors** (`catalogue::parts::FACTORY_INJECTORS`): each version gets the set
  of `INJECTOR_SETS` nearest to holding them open 80 % flat out where it burns the most
  fuel (`factory_engines_have_injectors_to_spare` holds 70–86 %): B16 140, B20 170,
  B16R 260, R80 290, K20 240, K20R 310, K24 260, D23T 630, H50 350, K20S 550, N16 190
  cc/min. Dead time 0.90 ms up to 290, 0.95 (310, 350), 1.00 (440), 1.05 (550), 1.08
  (630), 1.10 (750), 1.15 (1000), 1.20 (1300).
- Measured: the B16T on the B16's 138s (ECU told) at 5000 rpm flat out: duty 130 %,
  λ 1.07, 188 N·m, 1173 °C; on 310s λ 0.82, 203 N·m, 1078 °C. The K20 on 440s with its
  stock ECU: flat out at 4000 λ 0.49 (0.88 on its own); at part throttle (10 %, 3000 rpm)
  the trim at −25 %, λ 0.77; on 310s trimmed out (λ 1.01); a programmable ECU told
  440 cc/min: λ 0.880, as the factory's. The D23T on 310s (told) at 6000 rpm: λ 1.15,
  knock 1.2° (none on its own 625s, and none without the mixture's shift).
- **Mixture and knock**, measured (`factory_power_and_knock`, `factory_tip_in_knock`):
  peaks unchanged (B16 66.24 kW … H50 345.73); settled at a third, two thirds and full
  throttle no factory engine knocks (the D23T 0.48° at 6000 rpm two thirds without the
  mixture's shift, none with it); flat out the mixture moves the limit +1.7–1.8° (NA,
  λ ≈ 0.88), D23T +1.9–4.4°, F47 +2.1–2.3°.
- **Tip-ins** (`factory_tip_in_knock`: from 0, 10, 30, 60 % to 40, 70, 100 % at 1500,
  2500, 3500, 5000 rpm, the first second; `trace_tip_in` prints one step by step).
  Before transient fuelling the ECU fuelled and fired for the manifold of the step
  before: the B16 from 5 % to flat out at 2000 rpm ran λ 5.0 with the spark 30.5° on a
  19.3° limit (11° of knock) in the first step, λ 0.935 (0.88 meant) in the second; out
  of the overrun cut λ up to ~60 × what was meant. Every injected factory engine knocked
  in its tip-ins (°·s summed over the 48: B16 0.649, B20 0.70, B16R 1.05, R80 0.13, K20
  0.87, K20R 1.59, K24 1.02, D23T 0.43, H50 2.12; up to 22–31° in one step), 2–2.5 %
  more with the mixture's shift than without. With it (`Ecu::manifold_ahead`): none
  knocks at all (0 °·s, 0° in any step), the K20's sensor hears nothing; λ within 0.93–1.02
  of what the ECU means at the manifold's pressure for the NA engines (B series and R80
  0.99–1.01, K20 0.93 at 5000 rpm from 30 % flat out), the D23T 0.85–1.08 (its model
  fills the ducts ahead of the throttle faster than the real compressor side does: two
  steps a little rich). Peaks (`factory_power_and_knock`) and cruising consumption
  (`consumption`) unchanged (H50 at 100 km/h 10.5 → 10.4 L/100 km, rounding). The
  carburettor's F47 is as before (0.026 °·s).
- **Knock control**, measured (`knock_control_pulls_the_spark_back_until_it_stops`, K20
  stock ECU, spark 12° past its map, 2000 rpm from a light throttle to flat out): knock
  7.6° in the tip-in step, 5.4° at 0.1 s (3° back), 2.1° at 0.2 s (6°), none from 0.3 s
  (9°); given back 0.5° every 0.5 s to 7° at 2.3 s, light knock (0.37°, unheard) until
  0.9° at 2.8 s pulls it to 9.5°, and so on. Without the sensor 12° knock on. Sensitivity
  200 %: from ~4800 rpm the noise counts (at 6400 rpm 10° back without knock).

## Heads with a port-flow multiplier: measured

The heads as they were with a port-flow multiplier (one number on the valves' whole area and the
runner's and header's), for comparing the geometry's heads against. `head_flow_bench`:

| Head | mean Cf (per cam) | bench 0.1 / 0.2 / 0.3 d (cfm) | 10–90 % burn, MBT at 1500 / 3000 / 6000 rpm |
|---|---|---|---|
| B16 | 0.283 | 53 / 86 / 104 | 24.5° 12.9°, 27.2° 19.5°, 34.8° 29.3° |
| B20 | 0.288 | 63 / 102 / 123 | 25.4° 14.5°, 28.1° 20.9°, 36.3° 31.2° |
| B16R | 0.257 / 0.399 | 131 / 215 / 259 | 25.1° 12.2°, 28.7° 19.8°, 31.8° 25.9° (cam 1 at 6000: 30.7° 25.0°) |
| R80 | 0.304 | 100 / 163 / 196 | 27.6° 19.1°, 30.5° 25.0°, 36.8° 33.2° |
| K20 | 0.385 | 93 / 152 / 183 | 25.6° 14.1°, 28.6° 20.8°, 31.9° 26.8° |
| K20R | 0.418 / 0.488 | 154 / 251 / 302 | 25.3° 12.5°, 27.8° 19.1°, 30.6° 24.8° |
| K24 | 0.385 | 95 / 156 / 188 | 25.7° 15.0°, 28.5° 21.3°, 32.5° 27.7° |
| D23T | 0.401 | 101 / 165 / 198 | 26.0° 15.2°, 28.8° 21.6°, 31.9° 27.2° |
| H50 | 0.403 | 163 / 266 / 321 | 26.5° 14.2°, 29.2° 20.8°, 31.5° 26.0° |
| F47 | 0.181 | 54 / 89 / 107 | 26.9° 17.3°, 29.7° 23.4°, 42.3° 38.0° |
| N16 | 0.350 | 70 / 114 / 137 | 24.6° 14.1°, 27.7° 20.7°, 30.9° 26.4° |
| K20R race-ported | 0.502 / 0.585 | 184 / 301 / 363 | as the K20R |
| N16 race-ported | 0.420 | 83 / 137 / 164 | as the N16 |

(The K20S is the K20R's head.) Peaks then (`factory_engines_on_their_manifolds`): B16
153 N·m, 66 kW at 5000; B20 188, 79 at 4500; B16R 171, 129 at 8000; R80 633, 303 at
5000; K20 211, 119 at 6500; K20R 225, 160 at 7500; K24 242, 122 at 5500; K20S 285, 231
at 8500; D23T 374, 217 at 6000; H50 558, 345 at 7000; F47 352, 137 at 4500; N16 138, 86
at 6500; W20 206, 115 at 6500; B16T 229, 106 at 5000. The built K20R 229 N·m, 221 kW at
10,000 (limit 10,100); the built N16 197 N·m, 139 kW at 7000 (limit 7900).

## Heads from their geometry: measured

`head_flow_bench` with the heads' ports (`ports.rs`) and the burn from the charge's
motion (10–90 % burn, MBT and the charge's speed in the intake ports, flat out; idling
850 rpm at 30 kPa):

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

Peaks (`factory_engines_on_their_manifolds`): B16 155 N·m, 67 kW at 4500; B20 192, 79 at
4500; B16R 171, 127 at 8000; R80 639, 303 at 5000; K20 211, 117 at 6500; K20R 216, 153 at
7500; K24 244, 121 at 5500; K20S 278, 219 at 8000; D23T 393, 225 at 6000 (233 at 6250);
H50 549, 340 at 7000; F47 351, 134 at 4500; N16 137, 87 at 6500; W20 205, 117 at 6500;
B16T 236, 106 at 5000. Built K20R 216 N·m, 190 kW at 9000 (limit 10,100); built N16 191,
137 at 7500 (7900). With the insides as parts made per engine (no long rods: the rods'
length from the crank; race pistons forged): built K20R unchanged (216 N·m, 190 kW at
9000, limit 10,100: its short-stroke crank's rods come out 1.02× long instead of the
long rods' 1.05×, and the pistons still hold it); built N16 191 N·m, 136 kW at 7500,
limit 7900 (was 137 kW: its stroker's rods are now 0.98× instead of 1.05×). Race porting on the K20 (programmable ECU): less torque at 2000, 124
against 117 kW. Calibration: `FLAME_TRAVEL` sets the factory four-valve heads' 10–90 %
burn at 3000 rpm to 23–33° (B16R and H50 slowest); `MOTION_DECAY` shorter slows the low
revs (race-ported 1500 > 4000 rpm) but took the low-rpm and idle tests with it (W20
pulling away, the F47's idle, the wheel's hands-off settling): 40 ms holds both.
