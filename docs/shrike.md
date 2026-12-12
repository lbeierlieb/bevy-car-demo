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
- The R leaves the factory without sound deadening (see below). It has a fixed big rear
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

0. **Sound deadening as a part** (any car, user's decision). Today the cabin's insulation
   is a fixed number per chassis (`Chassis::insulation`, used by `audio/paths.rs`).
   - A removable part on the body: closed cars come with it, and the Shrike R comes
     without it.
   - The part carries the insulation the chassis has now. The bare shell keeps a lower
     value (glass and panels still block some sound).
   - The part has a mass, so taking it off makes the car lighter. It's sold and fitted at
     car workshops and the chassis shop.
   - Saved cars without the slot get the part (or the cabin gets louder after an update).
     Open cars (the Skerry) get no slot.
   - The insulation the build ends up with goes on the wire. `PROTOCOL` bump.
1. **A factory rear-engine bay**: the chassis' own bay behind the rear axle, lengthwise,
   with the gearbox ahead of the engine.
   - Check whatever assumes the gearbox sits behind the engine or the bay sits in front:
     the hung masses, `mechanicals.rs`, exhaust room, the cabin's nearness to the engine
     (`CabinShape::of_bay`).
   - The bonnet becomes the front trunk's lid, and an engine lid goes at the rear
     (`Panel::Bonnet`). The front trunk becomes the cargo hold.
   - The radiators stay in the nose (`Nose`).
2. **A flat-six family** with three versions (3.6, 4.0, 3.7 TT): heads, a manifold for
   each bank, twin turbos on the TT (`turbos: 2`), the 98 RON grade (see "Fuel"). Bake their stock maps and add a test of
   their numbers.
3. **A dual-clutch gearbox**, a third kind beside the manual and the automatic.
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
5. **The car**:
   - its constructor and trims, its `Wide`, its shafts and brakes, the R's aero (aero
     balance behind the weight balance: see "Aero balance");
   - the Blender model (narrow and wide body, the R's wing) and the cockpit;
   - fixtures, `every_swap_drives`, the shops file, the dealers.
6. **Tuning and tests**: 0–100 km/h and top speed, handling (lift-off oversteer), the DCT
   on the dyno and on the drag strip.
7. **Notes and backlog**: move what's worth keeping into the topic notes, then delete this
   plan.
