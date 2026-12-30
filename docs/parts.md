# Plan: the tuning parts come back

Agreed with the user. Cars are built of real parts, each with its physics, its geometry and a
shop that fits it: what's there is in `src/catalogue/CLAUDE.md`, `src/geometry/CLAUDE.md`,
`src/garage/CLAUDE.md` ("Kinds of shop") and `src/physics/engine/CLAUDE.md`. Only the
factory's parts are sold. What's left is step 6 of the plan, the tuning parts. This file goes
once they are back.

## The aim

Parts should feel like real parts that you swap and work with, not a car "configured" with
options:
- products by made-up makers;
- real fitments and interfaces (bolt patterns, mounts, flanges);
- fit worked out geometrically;
- one-of-a-kind fabricated pipes where nothing ready-made fits.

## Step 6: one part at a time

**Tuning parts are added back one at a time, each tested by the user for fit and function**
(user's decision). What there is to bring back is in `docs/backlog.md`
("Engines and parts"): from "Parts the catalogue's reset took out" on, and the lines that say
"step 6". The physics of nearly all of it is built and tested, and most parts are files
already, the tests' (`src/catalogue/testdata/parts`): such a part moves to `catalogue/`, gets a
maker and a line in the shops file, and is tried. How: "To add a product" in
`src/catalogue/CLAUDE.md`, "To give a kind of part its geometry" in `src/geometry/CLAUDE.md`.
`every_part_is_the_factorys` has to let each one in.

What was agreed for the parts to come:
- **Engine mounts for another family** come back as mount kits (user's decision), an adapter
  between the car's points and the engine's. Until then a swap that needs mounts or shafts no
  factory part gives doesn't fit (user's decision). A gearbox whose mount doesn't reach its point needs a kit
  too; its shafts are products for the combination ("swap axles"), or made to measure.
- **Made for one car, or universal**: springs, anti-roll bars, knuckles, brackets, bushings,
  tanks and panels are made for a car; the engine's insides, manifolds, clutches and injectors for
  an engine family; wheels, tires, coilover springs, seats' shells, turbos, intercoolers,
  radiators, pumps, sensors and programmable ECUs are universal, within what they say they take.
- **A programmable ECU** goes on any engine within its features (cylinders, kinds of injectors,
  sensors, table limits). A factory one can be flashed at the dyno and gains no feature by it
  (user's decision); changing the tune on the road needs a programmable one and the laptop.
- **Port injection beside direct**: a manifold with bosses (or a spacer), an ECU that drives both, both
  rails fed. Taking direct injection out isn't modelled.
- **A conversion to another bolt pattern is another hub** (or an adapter), never a rule.
- **Everything on an exhaust or intake that's more than a tube is bought**: cats, silencers,
  resonators, tips, turbos, cast manifolds. Ready-made tube products for popular engine and car
  pairs may exist too.

Left out on purpose: wiring looms (an ECU connects by itself to what it supports), the engine's
accessories (alternator, air conditioning, steering pump), bearings, hub rings and studs, brake
fluid that boils, scripts for the shops.

## ABS and traction control

The user's wish, to come with the tuning parts: both become components of the car.
- Which car has them from the factory follows its age and kind, and is the catalogue's.
- **Traction control has a button in the car**; the driving mode Drift switches it off.
- **ABS has no button**, but the workshop can take it out or retrofit it.
- Better or adjustable units are tuning parts.
- The menu's switches (`car::DriverAids`) then go for steering wheels too.

To check then: the driving mode Safe must still not spin a car without them, AI drivers must cope
without them, and the server and the players' games are updated together.

## What a step may change

- **The factory cars stay as they are**: their fingerprints (`src/catalogue/fixtures.rs`), the agreed
  numbers and the handling tests hold. A test that would need a looser bound or another
  scenario is a question for the user.
- New physics state goes into the `snapshot!` lists, and what lasts into the car's saved
  condition.
- The exhaust's and the intake's graphs are reduced to a fixed set of figures when the car is
  built, never solved each step.
- The server works out the geometric fit, once for each change of the car, and sends the result to the
  shop; the game only shows it. It's no part of `Item::fine` or of resolving a car.
