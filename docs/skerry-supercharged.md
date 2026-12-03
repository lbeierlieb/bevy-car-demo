# Plan: a centrifugal-supercharged Skerry

A second factory trim of the Skerry (see "The Skerry") with a belt-driven centrifugal
supercharger: the same chassis and aero, more top end, boost climbing with the revs.

## Assumptions (to confirm)

1. "The race car" is the Skerry, the only race car.
2. "Variant" means a factory trim sold at the car dealer, `skerry.2-0s` ("2.0S"). Fitting
   the existing centrifugal supercharger at a tuning shop already works on any car; that
   path stays as it is (step 1 only checks it on the Skerry).
3. It gets an engine version of its own in the K family, placeholder code "K20S" (made
   up): the K20R's block, head, cams and 8600 rpm redline, with lower compression for
   boost on 95 RON (about 10.0:1, settled in step 1), the supercharger fitted from the
   factory, bigger injectors, a knock sensor and its locked ECU with a factory tune for
   boost. That's how the D23T is a factory turbo ("The D and H families"): a preset
   choosing the part. A new compression ratio is in the fingerprint, so it needs baked maps.
4. The supercharger is the catalogue's existing `CENTRIFUGAL` kit, unchanged: fixed
   pulleys, scaled to the engine's size by `SuperchargerKit::fit`. That's 0.35–0.45 bar at
   85 % of the redline, so roughly 0.5–0.6 bar at 8600 rpm (boost goes with rpm²). No
   boost knob (still in the backlog).
5. No intercooler: the model allows one only with a turbo (`needs_turbo`; the backlog's
   "Superchargers" item). The lower compression and the knock sensor handle the hotter
   charge. Option B below adds the intercooler if wanted.
6. The body, wings, brakes, tyres, transaxle and final drive stay as they are, unless
   the numbers in step 4 say otherwise. Never in traffic (weight 0), like the 2.0.
7. No new physics state and no message change. The supercharger's state is already in
   the engine's snapshot, and a trim is catalogue data. So no `PROTOCOL` bump is expected;
   check this when the catalogue's wire form is touched.

Rough targets (estimates, to be measured): ~280–310 N·m and ~200–215 kW net of the belt
(the 2.0: 225 N·m, 160 kW), about 15 kg heavier, 0–100 about as fast (traction-limited,
3.3 s now), top speed ~250 km/h at the factory wing angle (234 now). At 8600 rpm, sixth
on the 3.6 final drive tops out at about 268 km/h, so the gearing should still fit.

## Steps (a commit each)

1. **Measure before choosing.** In a test, fit the existing kit to `skerry.2-0` with
   `fitting::supercharged`, on the 11.5:1 K20R and on the K20R block at 10.0 and 10.5:1.
   Print boost, torque, power, knock retard and wear flat out at 85 % and 100 % of the
   redline (as `a_centrifugal_supercharger_suits_small_and_big_engines` does). Pick the
   compression that doesn't knock much on the stock tune's spark. Also confirm that the
   shop route works on the Skerry: the bay, the transaxle and the drawing.
2. **The engine version.** In `catalogue/engines.rs`, add the version "K20S" to the K
   family. Its preset is `chosen[SUPERCHARGER]` = the centrifugal part, keeping the
   K20R's cast 4-2-1 (`preset.manifold` = 4). Give it an entry in `injectors_part` sized
   for the boost (cf. `small_injectors_run_lean_on_boost`) and add it to `KNOCK_SENSED`.
   `made_for` sets the springs and rods for the redline. Add an empty
   `engine/baked/K20S.maps` and a line in `BAKED`, then run `bake_stock_maps`. Put its
   specs and outputs in the catalogue's reference under "The K family". Check that the
   family tests still pass: `blocks_are_what_they_say`,
   `the_factory_manifolds_are_the_blocks_headers` (its manifold has no turbo mounts and
   no factory turbo, as it should) and `springs_and_rods_are_made_for_the_redline`.
3. **The trim.** Add "K20S" to the Skerry's `engines` (`chassis.rs`). Add a second
   `TrimSpec` in `trim_specs` ("2.0S", the same wheels, brakes and limited slip). Give
   it a dealer price and a saved fixture (`testdata/saved/skerry.2-0s.car` in
   `fixtures.rs`).
4. **The drivetrain against the torque.** The transaxle is rated 320 N·m and its clutch
   passes 330. If the K20S comes near those, choose one: a sport clutch from the factory
   and a stronger gearbox rating for this trim, or let the measured boost decide. Don't
   leave a factory car that slips its clutch or wears its gears flat out. Check the top
   speed against sixth on the 3.6, and give it a `final_drive` of its own if it hits the
   limiter before the drag stops it.
5. **What it looks and sounds like.** The supercharger is drawn beside the engine
   (`mechanicals.rs`), where the Skerry's long tubes already run. Check it with a
   screenshot (the `screenshots` skill, under the engine cover with the cover hidden) and
   move it if it clips the primaries or shows through the cover. The centrifugal whine
   is already in the sound (`EngineCharacter::whine`); listen for whether it suits a car
   with an open cockpit.
6. **Tests.** Extend `sim::aero`'s numbers (`formula_car_numbers`) to the 2.0S: 0–100,
   top speed and grip, with its numbers pinned like the 2.0's. Add a test that its
   factory tune holds flat out (little knock, wear below the usual bounds for a long
   run), as the backlog's "Superchargers" item shows a locked tune doesn't always do.
   Check that `supercharged_cars_through_the_gears` handles a trim that already has a
   supercharger. Run the full `check.sh`.
7. **Notes.** Add the trim to "The Skerry" (note and reference) and the K20S to "The K
   family". Move whatever is left open into the backlog and delete this plan.

## Option B: an intercooler with the supercharger

Let the "Intercooler" slot take forced induction of either kind (`needs_turbo` becomes
"needs a compressor", or a slot need of its own). The supercharger's charge then goes
through the intercooler's effectiveness and pressure drop (in `supercharger.rs` /
`Engine::step`; no new state). Fit the large one from the factory. That allows more
compression or more boost without knock, and it closes part of the backlog's
"Superchargers" item. It also touches every car that can take a supercharger, so it would
be its own commit before step 2. It needs a `PROTOCOL` bump if the slot's wire fields
change.

## Questions for the user

- Option B (intercooler) in, or the plain kit?
- The boost level: is the stock kit's ~0.5 bar at the redline enough, or do you want more
  (a race kit with a higher step-up ratio as a new part)?
- Name and code: "2.0S" / "K20S" are placeholders.
