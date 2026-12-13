# The Shrike (plan)

A rear-engined flat-six 2+2 coupe in three trims. It has the same layout and range of trims
as a 911 but its own name, trim names and body (user's decision): its shape and lamps are
not the 911's. This plan is deleted once the car is built (see "Where the rest of the notes
are" in `CLAUDE.md`).

## Trims (user's decisions)

| Trim | Engine | Gearbox | Drive | Body |
|---|---|---|---|---|
| Shrike 3.6 | 3.6 flat six, naturally aspirated | DCT; a manual as an option trim | rear | narrow |
| Shrike 4.0 R | 4.0 flat six, naturally aspirated, high-revving | DCT, closer ratios | rear | wide |
| Shrike 3.7 TT | 3.7 flat six, twin turbo | DCT | all four | wide |

- The engine sits behind the rear axle. There's a rear bench, and the trunk is in the nose.
- No rear-wheel steering (user's decision, for now).
- No direct injection yet (user's decision): the TT will miss its torque targets the way the
  D23T does (it's knock-limited on boost).
- The R leaves the factory with the light sound deadening (user's decision; see "Sound
  deadening" in `src/catalogue/CLAUDE.md`, `TrimSpec::light_deadening`); the others with
  the full one. A full race trim, if one comes, would have none. The R has a fixed big rear
  wing (angle in `CarBuild::wing`) and a front splitter, but no moving aero.
- One shell for every trim, as the Pipit's. The wide trims come with widebody fenders,
  welded rear flares and wide-track subframes (`TrimSpec::wide`).
- Staggered tires. The R and the TT are hot trims: sport tires and the sport suspension.
- Weight per trim comes only from its parts, as for the Harlow and the Pipit.

## Assumed (not yet confirmed by the user)

- Rough targets: 3.6 about 260 kW and 390 N·m; 4.0 R about 385 kW at 8,500 rpm (9,000 rpm
  limit) and 465 N·m; 3.7 TT about 470 kW and 800 N·m (it will make less, see above).
- The DCT has 8 speeds (7 on the R). The 3.6's manual has 6 speeds.
- Only the flat six fits the rear bay to begin with.

## Fuel (user's decision)

All three need 98 RON. Factory ECUs are calibrated for `PUMP_OCTANE` (95) today, and every
car comes with 95 in the tank. The flat six's versions get a fuel grade of their own: their
factory tune is calibrated for it (`Ecu::calibrated`), and the car comes filled with it. On
95 the engines knock, as any tune does on fuel below what it was set for. The gas station's
window says which grade a car needs.

## Steps

Each step is one or more commits that pass `check.sh`.

Done: the rear bay, the S flat sixes (`the_flat_sixes_make_their_numbers`) and the car
with its model and its three trims. For now every trim is on the 6-speed manual
transaxle and the TT drives only its rear wheels.

3. **A dual-clutch gearbox**, a third kind beside the manual and the automatic.
   - Built on the automatic (`Automatic::dual_clutch`): the lever, its controller in D
     and S, `hold_gear`, the gear label; no torque converter: the clutch closes by the
     pedal pulling away (the engine held at a launch speed that rises with the pedal,
     creeping at idle off the brake), then stays shut; a shift blends the ratios over
     its short `shift_time` with the engine pulled to the new gear's speed (no cut).
   - M (manual) past S on the lever: there up and down shift gears (refusing an
     over-rev), down in first goes back to S. Launch control: in D, S or M standing,
     brake and throttle held, the engine is held at a launch speed; letting go of the
     brake launches.
   - Two clutches with the next gear preselected; a shift hands the torque over with
     almost no gap.
   - It pulls away and creeps on clutch slip.
   - D/S shift by themselves (the automatic's controller); manual mode shifts by up/down
     (the paddles).
   - Launch control.
   - The clutches heat up and wear.
   - New state goes into `snapshot!`. Also: the HUD, the sound, traffic, and a `PROTOCOL`
     bump.
4. **AWD with the engine at the rear**: a transaxle with a front output, a prop shaft
   forward to a front differential, and the centre coupling with the rear as the main
   axle (`Differential::centre_transfer` assumes the front). It opens with the handbrake,
   as the front-based one does.
5. **The car's gearboxes**: the DCT on every trim (8 speeds, 7 on the R), the manual as
   an extra 3.6 trim; the TT on its AWD transaxle. The R's aero balance behind its
   weight balance (see "Aero balance").
6. **Tuning and tests**: 0–100 km/h and top speed, handling (lift-off oversteer), the DCT
   on the dyno and on the drag strip.
7. **Notes and backlog**: move what's worth keeping into the topic notes, then delete this
   plan.
