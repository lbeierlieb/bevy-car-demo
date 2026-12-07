# Plan: fitting rework (every part optional, the tree in the shop, tuning shops sell)

What the user wants: swaps that can be done part by part in any order (a K20 into the
Linnet, a K20R into the Bothy 2.4 AWD), a shop window that shows the car's tree as it
is, a flat list of what the shop sells that fits, and tuning shops that only sell.

## Why swaps fail today

- Every single work must leave a complete, valid car: required slots can't be emptied
  (`Bench::work`'s `Work::Remove`), and a part that's right only once the next part is in
  (an adapter plate on the N gearbox while the N16 is still in) is refused by
  `drivetrain_misfit` in `Bench::finish`.
- A whole engine (`engine.<code>`) brings its transverse gearbox. Into a car with an inline
  gearbox on the shell (the Linnet) that's two gearboxes (`bay_problem`); into the Bothy
  AWD it replaces the AWD gearbox with a front-drive one, and the prop shaft has nothing
  to turn it (`Driveline::problem`). `take_over` never keeps the car's gearbox, since the
  assembly's slot is already full.
- The only adapter plate is K to R (`chassis::adapters`); there's none for K to N.

## Decisions (user's)

- **Every slot is optional.** A bare shell lies on the ground on its body. A subframe and
  one wheel make a car with one wheel; a rim without a tire rolls on the rim with very low
  grip. No car is refused for what it lacks. What can't exist is still refused: two
  engines, two gearboxes, a welded part coming off, one item in two places.
- **Engine state:**
  - Off when a car is put into the world afresh: joining, a new car (the start car, the
    gift, a dealer's), and coming out of a shop (the engine goes off going in).
  - R and the rescue helicopters (R, special rescue, the simulation-blew-up put-back)
    change nothing about the engine: running stays running, stalled or switched off
    stays so, blown stays blown. Today `Car::place` builds a fresh car, which runs.
  - An event's round start: running (started as `Drivetrain::start` does; a blown engine
    or one that can't run stays dead).
  - The quick start then needs I (ignition) beside E/W for driving off.
- **K to N adapter plate**: added (`adapter-plate.k-to-n`). The N gearbox's 200 N·m is
  its limit: the K20R over it wears it.
- **Tuning shops only sell** (car workshops fit everything, aftermarket included, and the
  rear-engine conversion); engine, tire and chassis shops stay as they are. A part bought
  goes into the trunk if it fits, else is held at the shop, or is shipped (free) to a
  parts-keeping shop the player picks.
- **The shop window**: the car's tree exactly as it is, each part with "Take off" (with
  what's on it) and "Replace with new" (the same part, if the shop sells it); and a flat
  list, by category, of what the shop sells that fits the car. Fitting asks where (left,
  right, both), whether what's on the old part moves over or comes off ("move over"
  greyed only where nothing can move; otherwise it says what stays behind), and, where
  both the old and the new part have something in a slot, which one stays (the engine's
  own gearbox or the car's).

## What a missing part does

| Missing | Then |
|---|---|
| Wheel (or its hub, or a front knuckle) | that corner has no contact; the body rests on the ground there |
| Tire on a rim | contact at the rim's radius, very low grip, very stiff, no pressure |
| Spring / damper | bump stop only / undamped |
| Brake | that corner doesn't brake |
| A subframe | nothing hangs there (mounts, engine, rear parts) |
| The engine, or any part it needs to run (head, insides, manifolds, intake, injectors, flywheel, ECU, …) | dead weight: it doesn't start, a hint says what's missing |
| Clutch, gearbox, final drive, differential, shafts, or a gearbox that doesn't bolt | the engine runs, those wheels aren't driven |
| Driver's seat | its mass is gone; the car still drives |
| Body parts | as today (drag) |

An engine runs only with every part it needs today, so engine maps and the bake don't
change: a part-built engine never needs maps.

## Steps (each its own commits, `check.sh` green, done one after another)

1. **Part masses off the chassis** (done: `car::hung_masses`). The factory front and rear subframes, engine mounts
   and other factory parts whose masses are in `Chassis` mass get their own masses, and the
   chassis' mass drops by as much, so a bare shell weighs what a shell weighs. Stock cars
   must drive exactly as before: the fixtures' fingerprint (`catalogue/fixtures.rs`) must
   not change. If it moves, that's a bug, not a re-bless.
1b. **Every other part's mass off the chassis** (done: `car::hung` walks the shell's slots
   into groups, `car::hung_at` places them). Body panels, springs, dampers, bars, flares,
   the car's engine parts, the ECU and gadgets carry their own masses; absent parts
   weigh nothing; a supercharger's intercooler stays in `built_mass`. Re-blessed (user's
   decision) only where trims differ in such parts: Vireo 2.0, 1.6R, Tessel 2.0R (+2 kg
   spoiler), Harlow 5.0 and 5.0 Automatic (−5.4 kg), and the changed car
   `vireo.1-6r.turbo` (+7.4 kg). Left for step 2: the engine's (`built_mass`) and the
   gearbox's masses, and what's in the gearbox (final drive, differential, adapter).
2. **Every slot optional, physics and rules** (done). 2a rules, engine and drivetrain
   (`Parts::fitted`, `items::engine_lacks`, `Driveline::driven`, `EngineSetup::connected`,
   `sim/missing.rs`); 2b the corners (`CarSetup::corners`, `items::corner_parts`, `Rolls`,
   `Rim::params`; a bare shell on its body); 2c what's seen, heard and said of it (hints,
   the HUD, telemetry, sound, `visuals` per corner, `mechanicals`, the shop's stand, the
   dyno's reason; see "Missing parts" in `src/catalogue/CLAUDE.md`). Traffic and lent
   cars stay complete trims. Left over, for later steps or the backlog:
   - `mechanicals` draws a gearbox, prop shaft or transaxle shafts only with an engine
     there (their places come from the engine's size): a gearbox alone in the bay isn't
     drawn. A V engine's heads are drawn with its banks whether fitted or not; other
     missing engine parts (manifolds, intake) are drawn as the family's own.
   - The dyno's screen in the room says READY for a car that can't run (the window says
     why not).
   - The shop's tire rack shows the axles' tires (`CarBuild::wheels`), not what each
     corner has.
3. **Engine states** (done): `Shadow::start` switches every player's car started off
   (`Drivetrain::stop`), `Car::in_scene` switches it off every step the player's game is
   in a shop's scene (game, prediction replays, server by real inputs only), `Car::place`
   keeps the engine's state (`Drivetrain::keep_engine_state`), `Car::rebuilt` too for the
   same engine (another is off), `Spot::start` at a round's start, `Rollers::new` starts
   it for a dyno run and `Strapped::undo` switches it off again; the quick start's I.
   PROTOCOL 164. See "Shops" (`src/garage/CLAUDE.md`).
4. **Shop rules.**
   - Parts come off freely, so a swap goes step by step.
   - Fitting where both old and new have a part in a slot can keep either: a whole
     engine into a car with an inline gearbox keeps the car's gearbox by default (the
     engine's own transverse one goes into the trunk or is held); into the Bothy AWD it
     keeps the AWD gearbox when it bolts.
   - The K-to-N adapter plate.
5. **The tree screen** in `garage/fit.rs`: replaces the rows by group. Expand and
   collapse, keyboard, pad and wheel; wear shown; empty slots and misfits marked; "Take
   off", "Replace with new".
6. **The parts list**: the shop's wares by category that fit the car (a slot in the tree
   takes it) or would fit once something else is in (listed greyed with what it needs,
   e.g. "needs K-series engine mounts"). The fitting dialog: where, move over or take
   off, which part stays in a conflicting slot.
7. **Tuning shops only sell**: buying into the trunk, held, or shipped to a shop picked;
   car workshops fit what's brought, aftermarket included, and do the rear-engine
   conversion.
8. **The swap test**: for every chassis and every family it has engine mounts for,
   shop works give a car that runs and drives (so no swap the shops seem to offer is
   impossible).
9. **Notes**: what's worth knowing into the topic notes (`src/catalogue/CLAUDE.md`,
   `src/garage/CLAUDE.md`, `src/physics/CLAUDE.md`, `/repo/CLAUDE.md`'s "Beginner help"),
   the user's decisions marked, open items into the backlog, this plan deleted.

Bump `PROTOCOL` in every step that changes a message's content (steps 2–4, 7 at least).

## Hard refusals (what can't exist; step 2a)

Everything else a car lacks or that doesn't go together only keeps it from running or
driving. Still refused (by `Item::fine` on the wire and in saves, by `resolve`, and by
`Bench` at shops):
- A part in a slot that doesn't take it (another kind, not made for its mount: a head or
  manifold of another family), a definition not in the catalogue, knobs, sizes or paints
  out of range (`Item::fine`, `items::engine_misfit`).
- A manifold whose turbo mounts aren't all empty or all the same turbo set alike, a turbo
  and a supercharger together (`engine_misfit`; the shops fit turbos on every mount at
  once, so it's never reached).
- Two engines or two gearboxes, a rear bench where an engine subframe has its bay
  (`items::bay_problem`).
- A part that needs another the car lacks (the Roots blower and a bonnet without a
  cut-out: `items::unmet_need`).
- An engine that doesn't fit its bay (`CarBuild::install`; engine mounts are only made
  for families that fit, so it's never reached).
- A mixed pair of front knuckles (`items::knuckle_misfit`).
- A welded part coming off (`Work::Remove`); one item in two places can't be built.

No longer refused, now only a car that doesn't run or drive: any required slot empty
(a corner's wheel, rim, tire, knuckle, spring, damper or brake, an anti-roll bar too)
(the engine itself too), pistons not made for the block or not its oversize, an ECU
firing fewer cylinders than the engine has, an injected ECU without injectors (no fuel),
a gearbox that doesn't bolt on, a prop shaft with nothing to turn it or nothing to
drive, front drive shafts or a prop shaft left with the engine at the rear, a car
driving no wheels.

## Open for the user

- Engine states (step 3), picked by Claude:
  - The engine is switched off on *every* step in a shop's scene, not only going in,
    so it can't be started in a shop (the ignition does nothing while away anyway) and
    is off after a dyno run or hold too.
  - A shop's work that leaves the engine as it was (paint, alignment) still starts the
    car anew on the server, so off; the player is in the shop then anyway.
  - A change that waited for its engine's maps is started anew where the car is once
    baked (`Shadow::take_switched`), engine off, even if the player drove off meanwhile.
  - Own cars given back after a round are as they were when lent (running, usually).
  - The "engine off" hint shows on gas only (as before); its words no longer point to
    a "Start the engine" menu row, which doesn't exist.

- An engine lacking a part weighs `car::lacking_mass`: its parts' share (by their
  placeholder masses) of its factory assembly's, times `Family::built_mass`. Picked so a
  dead engine never weighs more than a whole one; a better split by real part masses
  would need real masses for the engine's parts.
- The shop's refusal "fit injectors first" (an injected ECU onto an engine without
  injectors) is gone, as the plan says only what can't exist is refused: such an engine
  gets no fuel. A hint (step 2c) should say so.
- Still refused at shops when an engine becomes whole: a programmable ECU's tune for
  another number of cylinders ("The tune is for another number of cylinders"). A swap
  across cylinder counts with a programmable ECU kept needs a new tune first; step 4
  may want the ECU's factory tune for the new engine instead.
- Corners (step 2b), all picked by Claude, not settled with the user:
  - A bare rim grips μ 0.3 (`wheels::RIM_GRIP`, the same under any load), rolls three
    times as hard as a tire, 1.5 MN/m stiff, on its flange's radius (bead seat + 15 mm).
  - A front wheel without its steering knuckle hangs on nothing: it doesn't touch the
    ground, but its mass and the brake's still count at the corner (unsprung).
  - A wheel with a tire but no rim touches nothing (a tire alone can't carry the car).
  - A car missing a wheel (or with one that touches nothing) is `Car::stranded`, so
    the special rescue is offered; it may still crawl on its body.
  - A corner without a damper gets a little damping from its bump stops' rubber while
    past the limit (`BUMP_DAMPING`), or a hub hanging on its droop stop rings for ever;
    corners with dampers are as before.
- What a car lacking parts says and sounds like (step 2c), picked by Claude: the hints'
  words (`help.rs`; a car it can't drive on is pointed to the special rescue), a bare
  rim scraping like the body (`effects::RIM_SCRAPE` 0.6 of a full scrape) and not
  squealing, the tach's "NO ENGINE" / "ENGINE INCOMPLETE", an empty engine stand.
