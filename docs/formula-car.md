# Plan: a formula car to show aerodynamics

A single-seat, open-wheel formula car whose grip grows visibly with speed: downforce about
equal to its weight at ~200 km/h, so it corners at 1.5 g at 80 km/h and past 2.5 g at
200, which no other car in the catalogue does. Working name **Skerry** (made up; any other
made-up name will do).

## Assumptions (to confirm)

1. **Kind of car: a small formula car, Formula 3 sized, not a top-class one.** It uses an
   engine the catalogue already has, the **K20R** (2.0, 8600 rpm, ~165 kW): its maps are
   baked and shipped, no new engine family, no new bake. A top-class car (V10/V8 at
   15 000+ rpm, 600+ kW) would need a new family with its own heads, cams, manifolds and
   maps, and the cycle simulation was never run that high; a later step if wanted.
2. **Nothing real**: a generic late-80s/90s formula shape (high nose, wing on endplates,
   sidepods, airbox), no real team, series, livery or car copied (CLAUDE.md's naming
   rule; "Car models" shapes are "like a real car of its kind", here the kind is generic).
3. **Physics stays one model for every car.** The existing aero (`items::Aero`: drag,
   downforce per axle, ground effect by ride height and pitch, wings scaled by their angle
   knob; `CarSetup::downforce`, applied at the axles in `sim::step_car`) is enough for the
   first version; the formula car only brings big numbers. No CFD, no per-yaw maps.
4. **Spec** (picked by Claude, numbers to tune in tests):
   - 470 kg without driver and fuel, ~555 kg with driver and 15 L; 2.75 m wheelbase,
     1.50 / 1.45 m track, ~40 % front.
   - Engine middle, longitudinal; a new **transaxle** gearbox ("K 6-speed sequential
     (transaxle)", the `GearboxKind::Transaxle` the code knows but no built-in gearbox
     uses yet), limited-slip differential in it, a short final drive for ~240 km/h.
   - 13" rims, wide low tires on the race compound (`tire::RACE`); a slick compound of
     its own only if the race one can't hold the car at the speeds the aero makes.
   - Aero at the design ride height: drag area ~1.1 m² (Cd ~0.9), downforce area ~2.8 m²
     (front wing ~0.9, rear wing ~1.1, floor and diffuser ~0.8 with ground effect),
     balance ~40 % front. Gives ~5 kN at 200 km/h and ~235 km/h top speed.
   - Stiff springs (ride 3.5 / 4 Hz), ride height ~40 mm, quick steering, small lock.
   - Never in traffic (`traffic: 0.0`), no cargo hold, no cabin insulation.
5. **Gerach's roads stay as they are**: the car is meant for fast roads and events; on
   bumpy village roads it will scrape and bounce. That is part of what it shows (ride
   height against ground effect), not something to engineer away. A circuit is not part
   of this plan.
6. **Bought like the other cars** (the used car dealer / showroom, an expensive price),
   through the server as everything else.

## Steps (one commit or a few each)

1. **Driveline: the transaxle.** A built-in transaxle gearbox on the K-series
   bellhousing; a chassis bay "middle, longitudinal" (mass placement `sim.rs`'s
   "middle", `Chassis::fit`, `mechanicals` drawing the engine and gearbox lengthwise
   behind the seat). Check `items::driveline`'s transaxle branch with rear shafts (it
   ignores them now), the shafts' ratings and `bay_problem`. Tests: driveline, fitting,
   `factory_cars_keep_their_shafts`.
2. **Body pieces for an open-wheeler.** A layout in `catalogue/items.rs` (`layout`)
   with only what the car has: nose (front bumper's place), **front wing** (a new
   `Panel::FrontWing`, an `Aero` with `wing: true` so its angle is a knob like the rear
   one's), engine cover (bonnet's place), sidepods, mirrors, **rear wing**
   (`RearSpoiler`, `Dress::wing`), floor/diffuser (`Diffuser`, with `ground`). Panels a
   formula car doesn't have must not count as missing (`Panel::missing_drag`). New
   panel = wire change: bump `PROTOCOL`.
3. **The chassis** in `catalogue/chassis.rs` (spec above), trim `skerry.k20r`, factory
   paint, own brakes and wheels; tires checked by `tires_are_sized_for_their_cars`;
   headers not capped by the bay (so the K20R's shipped maps are used, no bake);
   fixtures (`catalogue/fixtures.rs`) re-written for the new chassis.
4. **The model** (`tools/models/skerry.py`, see "Car models"): the loft is built for
   closed bodies; an open-wheeler is a narrow tub with the wheels outside, a nose cone,
   wings and sidepods as separate solids (move what's general into `car.py`, other
   models stay byte for byte). Outlines in the chassis follow it; the hull is widened
   to the open wheels (`body_box`). Renders sent for review before it goes in the game.
   The cockpit view: low eye point, the wheels and front wing in sight.
5. **Tuning and tests of the aero itself** (in `sim.rs`/`car.rs` tests):
   - downforce equals the car's weight at 190–210 km/h;
   - steady cornering on the circle: lateral g at 200 km/h well over that at 80 km/h
     (the Vireo's the same at both);
   - top speed with the rear wing at 0° clearly above that at 16°, cornering the other
     way round;
   - lowering the car raises the floor's share until it stalls (`GROUND_MOST`); high on
     its springs or in the air it loses most of it;
   - braking from 250 km/h: the first part much harder than the last.
   The springs and bump stops must keep the floor off the road at top speed on a smooth
   road (5 kN on ~4 Hz springs: check the travel against `TRAVEL_LIMIT`).
6. **AI drivers count on downforce.** `events::ai::Grip` is speed-independent; a bot in
   this car would take fast bends far too slowly. `Profile::new` takes the grip at each
   point's speed (`μ(mg + q·CLA)`, solved per point), braking and accel likewise. Also
   good for the cars with a wing already.
7. **Showing it** (the "demonstrate" part):
   - gizmos (1): arrows at each axle for its downforce and one for drag, scaled to the
     car's weight, through `menu::scene_text` for any labels;
   - telemetry (2) already shows downforce front/rear; add drag, downforce as a share of
     the weight and the aero balance;
   - hint the first time in the car: "grip grows with speed: the faster the bend, the
     more it holds".
8. **Selling it** at a dealer, price; the start menu / showroom shows it.
9. **Notes**: a section "The Skerry" in `src/catalogue/CLAUDE.md` (specs and measured
   numbers in its `NOTES-reference.md`), the model's notes, the backlog for what's left;
   this plan deleted.

## Later, not in this plan (ask first)

- Slipstream and dirty air: less drag and less downforce behind another car. Needs the
  other cars' places in each step (the server has them; the game's prediction doesn't),
  so it's a net change as much as a physics one.
- A wing flap on a button (drag reduction), active or failing wings.
- A top-class formula car with a new high-revving engine family.
- A circuit on Gerach (map editor) or a separate track map (Gerach is the only map in
  the repo, user's decision).

## Risks

- Stiff, low car on public roads: hull scraping the ground (`collision::ground_contacts`)
  may dominate; might need the floor's contact softer or the ride height a knob range of
  its own.
- 10 substeps at 4 Hz ride and stiff tires should be stable, but untested at 555 kg
  with 5 kN of aero load.
- The wheel's force feedback grows with downforce (the rack takes the tires' forces):
  check it doesn't saturate the base at speed.
- Open wheels touching other cars: one box per car (no wheel-to-wheel launching), fine
  for now.
