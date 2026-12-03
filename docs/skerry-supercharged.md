# Plan: a centrifugal-supercharged Skerry

A second factory trim of the Skerry (see "The Skerry"): a belt-driven centrifugal
supercharger with an intercooler, and a dog-engagement transaxle with a stronger
clutch. Same chassis and aero; more top end, boost climbing with the revs, flat upshifts.

## Assumptions (to confirm)

1. "The race car" is the Skerry, the only race car.
2. "Variant" means a factory trim sold at the car dealer, `skerry.2-0s` ("2.0S",
   user's decision). Fitting a supercharger at a tuning shop keeps working on any car.
3. No factory car has a supercharger yet, so letting a supercharger take an intercooler
   changes only cars that had one fitted at a shop (user's decision: in).
4. Its engine is a version of its own in the K family, code "K20S" (made up;
   user's decision):
   the K20R's block, head, cams and 8600 rpm redline, with lower compression for boost on
   95 RON (10.5:1, measured in step 2), the supercharger and the large
   intercooler fitted from the factory, bigger injectors, a knock sensor, and its locked
   ECU with a factory tune for boost. The D23T is the model for this: it's a factory
   turbo by a preset choosing the parts. A new compression ratio is in the fingerprint,
   so it gets baked maps.
5. The supercharger is the catalogue's existing `CENTRIFUGAL` kit, unchanged: fixed
   pulleys, so roughly 0.5–0.6 bar at 8600 rpm (boost goes with rpm²). No boost knob
   (still in the backlog).
6. The gearbox is a new transaxle (user's decision), "K 6-speed dog (transaxle)" (the
   name is the user's decision):
   - the 2.0's ratios;
   - straight-cut dog engagement, no synchros;
   - upshifts without lifting: the throttle stays open and the ECU cuts the ignition for
     a few hundredths of a second while the dogs unload and go in, with no clutch, with or
     without a clutch pedal bound;
   - downshifts blipped;
   - the clutch used only to pull away;
   - a higher torque rating than the 2.0's transaxle (320 N·m), and its own stronger
     (multi-plate) clutch, above the 2.0's 330 N·m. Sport and Race clutches still
     multiply that, as for every gearbox.
   From the measured 286 N·m with the 2.0's headroom (its transaxle 1.4×, its clutch
   1.47× its torque): 400 N·m rating, 420 N·m clutch, 0.05 s shifts.
7. Without synchros a gear always goes in, even far off its speed. What that costs is
   wear on the dogs, which goes with the speed difference as the gear goes in. The
   ignition cut and the blip keep that difference small. Dogs that jump out of gear when
   worn go in the backlog, not in this plan.
8. The body, wings, brakes, tyres and final drive stay as they are, unless the numbers in
   step 7 say otherwise. Never in traffic (weight 0), like the 2.0.
9. A `PROTOCOL` bump is expected. The slot rule for the intercooler and the gearbox's new
   field are both on the wire, and the ignition cut on a shift is new drivetrain state,
   which goes into the `snapshot!` list.

Measured in step 2 (`a_supercharged_k20r_by_compression`, the kit, the large
intercooler and 440 cc/min injectors on the K20R, flat out, its knock-controlled factory
tune): 0.11 bar at 3000 rpm, 0.34 at 6500, 0.57 at 8500; the charge 27–35 °C; peak
286 N·m at 6500 rpm, 232 kW at 8500 at 10.5:1 (283 N·m at 11.5:1, 287 at 10.0:1); no
knock, no retard and no wear in 20 s at 85 % and 100 % of the redline at any of them.
10.5:1: nearly all of 10.0's torque, more margin than 11.5 on worse fuel.

Rough targets (estimates before measuring): ~300–330 N·m and ~215–230 kW net of the belt
(the 2.0: 225 N·m, 160 kW). About 20 kg heavier with the supercharger, the intercooler
and its pipes. 0–100 about as fast, because traction limits it (3.3 s now). Top speed
~250–255 km/h at the factory wing angle (234 now). At 8600 rpm, sixth on the 3.6 final
drive tops out at about 268 km/h.

## Steps (a commit each)

1. **An intercooler with a supercharger.** The intercooler lives in the turbo
   (`turbo.intercooler`). Make it the engine's own instead (on `EngineHardware`, or one
   on each compressor), so the supercharger's charge goes through its effectiveness and
   heat soak (`turbo.rs`'s charge temperature) and its pressure drop (`Engine`'s drop
   ahead of the throttle). That replaces the comment "(no intercooler)" in
   `engine/mod.rs`. The "Intercooler" slot then takes forced induction of either kind:
   `needs_turbo` becomes "needs a compressor", on the wire as well (`catalogue/wire.rs`),
   and the slot's text changes with it. Bump `PROTOCOL`. If the turbo's intercooler is in
   the engine fingerprint, re-bake the stock maps. Tests: a supercharged engine's charge
   is cooler and knocks less with the large intercooler. A turbo engine's numbers don't
   change (D23T, B16T). Take "an intercooler with a supercharger" out of the backlog.
2. **Measure before choosing** (done). In a test, fit the kit and the large intercooler to
   `skerry.2-0` (`fitting::supercharged`, extended to fit the intercooler), on the
   11.5:1 K20R and on the block at 10.0 and 10.5:1. Print boost, torque, power, knock
   retard and wear flat out at 85 % and 100 % of the redline (as
   `a_centrifugal_supercharger_suits_small_and_big_engines` does). Pick the compression
   that knocks least, and take the peak torque the gearbox and clutch must hold.
3. **The dogbox.** A dog-engagement flag on `Gearbox`, on the wire, in the drivetrain
   (`physics/drivetrain.rs`):
   - **Up a gear:** no throttle cut waiting for the revs (`CUT_RPM`) and no clutch
     opening. The ECU cuts the ignition for the shift's time, then the gear is in.
   - **Down a gear:** the existing blip, with no clutch.
   - **No synchro:** `synchro`'s refusal and the grinding don't apply. Instead the speed
     difference as a gear goes in wears that gear (the existing per-gear wear), and
     there's no "synchro worn" hint for it.
   - **Pulling away:** the clutch (pedal or automatic) works as it does now.
   The ignition cut's timer goes into the `snapshot!` list. Add the gearbox
   (`catalogue/chassis.rs`): the 2.0's ratios, the rating, the clutch and the shift time
   from step 2, lighter or about as heavy (38 kg now). Sold at shops where gearboxes
   are sold (user's decision), so the 2.0 can take it too; only the Skerry's bay takes
   it. Bump `PROTOCOL`. Tests (in `sim/shifting.rs`):
   - swapped into the 2.0 at a shop, it fits and drives;
   - flat out through the gears the throttle never closes, and each upshift loses less
     speed than on the synchro transaxle;
   - a shift with a clutch pedal bound but not pressed goes in;
   - a gear forced in far off its speed wears it, and a cut shift barely does;
   - the game predicts the shifts as the server does.
4. **The engine version.** In `catalogue/engines.rs`, add the version "K20S" to the K
   family. Its preset is `chosen[SUPERCHARGER]` = the centrifugal part and
   `chosen[INTERCOOLER]` = the large one, keeping the K20R's cast 4-2-1
   (`preset.manifold` = 4). Give it an entry in `injectors_part` sized for the boost
   (cf. `small_injectors_run_lean_on_boost`) and add it to `KNOCK_SENSED`. `made_for`
   sets the springs and rods. Add an empty `engine/baked/K20S.maps` and a line in
   `BAKED`, then run `bake_stock_maps`. Put its specs and outputs in the catalogue's
   reference under "The K family". Family tests: `blocks_are_what_they_say`,
   `the_factory_manifolds_are_the_blocks_headers` (no turbo mounts, no factory turbo) and
   `springs_and_rods_are_made_for_the_redline`.
5. **The trim.** Add "K20S" to the Skerry's `engines` (`chassis.rs`). Add a second
   `TrimSpec` in `trim_specs`: "2.0S", `gearbox: Some(<the dogbox>)`, the same wheels,
   brakes and limited slip. Give it a dealer price above the 2.0 and a saved fixture
   (`testdata/saved/skerry.2-0s.car` in `fixtures.rs`).
6. **What it looks and sounds like.**
   - The supercharger is drawn beside the engine (`mechanicals.rs`), where the long tubes
     run.
   - The intercooler goes in a sidepod beside the radiator, with its pipes.
   - Check both with screenshots (the `screenshots` skill, the engine cover hidden) and
     move whatever clips or shows through the bodywork.
   - The centrifugal whine is already in the sound (`EngineCharacter::whine`).
   - A dogbox's shift is a sharp crack of the ignition cut. If the engine sound doesn't
     already carry a firing cut, that becomes a small sound step, or a backlog item.
7. **Tests.**
   - Extend `sim::aero`'s numbers (`formula_car_numbers`) to the 2.0S: 0–100, top speed
     and grip, pinned like the 2.0's. Give it its own `final_drive` if it hits the
     limiter in sixth before the drag stops it.
   - Add a test that its factory tune holds flat out (little knock, wear below the usual
     bounds over a long run) and that the clutch never slips and the gears don't wear in
     normal driving.
   - Check that `supercharged_cars_through_the_gears` handles a trim that comes with a
     supercharger, and the trim tests that iterate every factory car (roll, shafts,
     saved fixtures).
   - Run the full `check.sh`.
8. **Notes.**
   - Add the trim and the dogbox to "The Skerry" (note and reference), the K20S to "The
     K family", the intercooler rule to the superchargers' notes, and the dog
     engagement to the drivetrain's notes in `src/physics/CLAUDE.md`.
   - Move what's left open into the backlog (dogs jumping out when worn, a boost knob,
     maybe the cut's sound) and delete this plan.
