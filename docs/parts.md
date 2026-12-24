# Plan: parts as real parts

Discussed and agreed with the user, who has approved building all of it. It is built on a
branch of its own in a git worktree (user's decision), so `main` stays free for quick
fixes; those are merged into the branch as they come. The branch isn't deployed before
the rework is done (user's decision), so no saves have to survive between its steps.

## The aim

Parts should feel like real parts that you swap and work with, not a car "configured"
with options:
- products by made-up makers;
- real fitments and interfaces (bolt patterns, mounts, flanges);
- fit worked out geometrically;
- one-of-a-kind fabricated pipes where nothing ready-made fits.

## How we get there

1. **Reset the catalogue to the factory parts** (built: "Items" in
   `src/catalogue/CLAUDE.md`). There are no saves anywhere, so it's a plain reset with no
   migration.
   - Kept: every factory trim with its own parts, engine swaps within a car's factory engine
     families (on its factory mounts), sensors and gauges (universal), and all physics
     capabilities. The code stays, so a
     part can come back later as data.
   - Removed: aftermarket parts, engine mounts no trim has from the factory (user's
     decision: they come back as mount kits in step 6), and the special fitting rules (mount
     lists, adapters, bolting tables).
   - The special cases go to the backlog, to come back later: the hatchbacks' rear
     subframe with engine mounts, camber plates, the modified knuckles.
   - Tests built on aftermarket parts either test the physics directly or go with their
     part.
2. **The catalogue as files.** Factory cars stay identical.
   - First the fixtures print ids instead of places in lists, so a reorder shows as none
     (built).
   - Then the format, loader, makers and interfaces, with one kind of part as the proof
     (built: the tires; "The catalogue's files" in `src/catalogue/CLAUDE.md`).
   - Then the other factory parts, a kind at a time, the engines last, whose parts became
     absolute values with the resolved engine the same to the bit (built: everything is in
     files). Left relative: the diverter valve, as big as its turbo's port.
3. **The catalogue viewer** (built: `src/viewer/CLAUDE.md`): browsing, the game's own
   pictures, and what fits where as the shops have it.
4. **Geometry and fit** (built: `src/geometry/CLAUDE.md`): connection points, collision
   shapes, the check and its view in the viewer and the shops, and each chassis' own geometry
   (keep-out spaces, bumper openings, wings, hangers, the bonnet's underside). Parts get their
   shapes with their system's step; the check covers the parts that have one. Factory cars stay
   identical.
5. **The systems, a step each** (finished; what's still open of them is in `docs/backlog.md`), every one with its parts' geometry, its factory parts
   and its physics:
   1. wheels, hubs, knuckles and tyres (built: "Parts with physics" in
      `src/catalogue/CLAUDE.md`, "A wheel's room" in `src/geometry/CLAUDE.md`; every factory
      car drives as before to the bit);
   2. brakes (built: "Brakes" in `src/catalogue/CLAUDE.md`, "The brakes" in
      `src/geometry/CLAUDE.md`; every factory car brakes as before to the bit);
   3. suspension (built: "Springs and dampers" and the sections after in
      `src/catalogue/CLAUDE.md`, "What a car rides on" in `src/geometry/CLAUDE.md`; every factory
      car drives as before to the bit);
   4. drivetrain and engine mounting (built: "Drivetrains made of parts" in
      `src/catalogue/CLAUDE.md`, "The drive" in `src/geometry/CLAUDE.md`; every factory car weighs and
      drives as before to the bit);
   5. shops as data, with the generic blocks (built: "Kinds of shop" and "The shops" in
      `src/garage/CLAUDE.md`; the shops do what they did, and every factory car drives as before to
      the bit);
   6. exhaust, its missing parts and the fabrication shop (built: "Exhausts" in
      `src/catalogue/CLAUDE.md`, "The exhaust" in `src/geometry/CLAUDE.md`, "Open ports" in
      `src/physics/engine/CLAUDE.md`, "Made of tube" in `src/garage/CLAUDE.md`, "One queue for all
      bakes" in `src/net/CLAUDE.md`; every factory car drives as before to the bit);
   7. cooling and the fuel system (built: "Cooling" and "The fuel system" in
      `src/catalogue/CLAUDE.md`, "Fuel pump" in `src/physics/engine/CLAUDE.md`; every factory car
      weighs, drives and keeps its temperatures as before to the bit);
   8. intake and its missing parts (built: "Intakes" in `src/catalogue/CLAUDE.md`, "The intake" in
      `src/geometry/CLAUDE.md`, "No boost" in `src/physics/engine/CLAUDE.md`; every factory car weighs
      and drives as before to the bit);
   9. ECUs, pressure sensors, boost control and flashing (built: "ECUs" in
      `src/catalogue/CLAUDE.md`, "Engine model" in `src/physics/engine/CLAUDE.md`);
   10. direct injection (built, its physics too, all but the H50's, see the backlog: "Direct injection" in
      `src/physics/engine/CLAUDE.md` and `src/catalogue/CLAUDE.md`; every other car drives as before
      to the bit);
   11. E85 and flex fuel (built: "The fuel" and "Flex fuel" in `src/physics/engine/CLAUDE.md`, the gas
      station in `src/garage/CLAUDE.md`, the Vireo 1.6 TX in `src/catalogue/CLAUDE.md`; on petrol every
      other car drives as before to the bit);
   12. body, aero, seats and mirrors (built: "Panels and aero parts" and "Seats and mirrors" in
      `src/catalogue/CLAUDE.md`, "Mirrors" in the `visuals` skill, "What a new body must bring for its
      parts" in `tools/models/CLAUDE.md`; every factory car weighs, drives and looks as before).
6. **Tuning parts added back one at a time,** each tested by the user for fit and function.

**What a step may change:** the factory cars' fingerprints (`catalogue/fixtures.rs`) stay
the same where the step says "identical". In step 5 they may change where the new model
computes a figure another way, but the agreed numbers and the handling tests hold as they
are. A test that would need a looser bound or another scenario is a question for the user.

**Rules for every step:**
- New physics state (charge pipe pressure, popped couplers, the bay's temperature, the
  tank's ethanol share) goes into the `snapshot!` lists, and what lasts into the car's
  saved condition.
- The exhaust and intake graphs are reduced to a fixed set of figures when the car is
  built (per bank: restriction, volumes, where it's open), never solved each step.
- The server works out the geometric fit and sends the result to the shop; the game only
  shows it. It's no part of `Item::fine` or of resolving a car, which run in the game
  before it has any geometry. It's worked out once per change of the car.

## The catalogue as files

- **Format and location:**
  - RON. Only the server parses it; the game gets the catalogue over the wire as now.
  - The folder is `catalogue/` in the repo for now, loaded by the server by default.
    `--catalogue DIR` loads another, so the real catalogue can live outside the repo
    later. Tests and the viewer use the repo's.
- **Files and ids:**
  - One file per product. The id comes from the path. The path is neutral and
    descriptive, never a maker or product name (for example
    `wheels/cast-six-spoke-a.ron`), so names can change freely; they live inside the
    file. Chassis folders are named after the cars. A file may state its id itself, so
    moving it doesn't change what its items are.
  - Files load in sorted order, so the catalogue is the same on every machine. No order
    carries a meaning: the start car, the order of the trims, a chassis' first trim and
    the factory part of a place are stated in the files, and places in a car are named
    roles, not numbers compiled in.
  - **Every kind shares one envelope** (id, maker, product, variants, interfaces,
    optional geometry), which step 2 settles. Each kind has its own data block, which its
    system's step in 5 may replace.
  - Factory parts state exact weights and prices where a rule would round differently.
  - Models sit next to their part's file, made by Blender scripts in `tools/models/`.
    Parts drawn from their numbers have no model file.
- **Product, variant and item:**
  - **Product:** what's shared: name, maker, model, material, behaviour, and rules that
    derive values such as weight and price from a variant's size.
  - **Variant:** one buyable size or version, with only what makes it itself (a wheel's
    diameter, width, ET and bolt pattern). Variants are written as an explicit list,
    and each may override a derived value.
  - **Item:** an owned piece: product plus variant, with its own wear, paint, knob
    settings and, for a fabricated part, its shape.
  - A part that exists in one form is a product with one variant.
  - Variants belong to their product and are saved by name, never as a position in a
    list shared by all parts.
- **Assemblies:** a car is a tree of places, each part under one parent, except for the
  exhaust and the intake. A Y-pipe has two inlets, so a tree can't hold them. Each of
  the two is one assembly on the car: a list of its items, and a list of joints from
  one part's port to another's.
  - An engine still comes out whole, with its bolt-ons (user's decision), so each
    assembly has two sections: the engine item carries its own (exhaust: header and
    turbo; intake: from the throttle body to the ports), and the car carries the rest.
    A joint connects the two sections.
  - An engine swap leaves a gap where that joint no longer meets.
- **Loading goes in stages:** hardware, engine maps, ECUs (their factory tunes are worked
  out from the maps), then items. At first the server refuses a catalogue with an engine
  that has no shipped maps, naming it. Baking such engines, with a disk cache, and body
  models from the catalogue's folder come later; traffic then needs the server's maps too.
- **The packaged server** comes with the repo's `catalogue/` folder and finds it by itself;
  the NixOS module has an option for another folder.
- **The size on the wire:** the receivers drop a message over their limit, so the server
  checks the catalogue's size at start, and a test does too.
- **Makers** (`makers/*.ron`, neutral ids, the name inside):
  - Each product has exactly one maker, the company that makes it. Which car a factory
    part comes on shows from the trims that list it.
  - A maker's kind: car maker, supplier, aftermarket, or a mix.
  - Optional: a price level, a made-up origin, later a logo.
  - Cars get makers too: a car's full name is maker + model.
  - All names stay made up.
- **Interfaces** are declared in `interfaces/*.ron`: bolt patterns (studs, circle,
  centre bore), engine mounts, flanges, subframe points, bellhousings, splines, and so
  on. A name that isn't declared is rejected when the server starts.
- **Factory cars:** the chassis' file holds the shell: mount points, interfaces,
  keep-out spaces, exhaust route, hangers and panels. Each trim lists a product and
  variant for each place. Factory parts are ordinary products.

## Geometry and fit

- **Every part has its own geometry in its own frame,** with named connection points.
  It's placed by what it connects to, never built with one car.
  - **Drawn from numbers by code:** pipes, silencers, turbos, cats, brakes, radiators,
    the engine's rough shape. Drawing and collision shape come from the same numbers.
  - **A Blender model per product:** wheel designs, seats, wings, superchargers, each
    with connection points and a simple collision shape.
  - **Body panels:** made for one body shell, exported by the car's script as separate
    part models, with the bumper's openings and the bonnet's underside marked.
- **Collision shapes** are simple primitives (boxes, cylinders, tubes along paths), not
  the drawn meshes. Margins cover the engine rocking on its mounts, heat, and the gap to
  the bonnet.
- **Keep-out spaces** come from each chassis' body model:
  - in the bay: walls, firewall, strut towers, rails, radiator support, steering rack,
    subframe, the bonnet's underside;
  - underneath: tunnel, floor, tank, and the bumper's openings.

  Swapped panels change them, for example a bonnet with a cut-out or a widebody.
- **Interfaces join parts:**
  - engine mounts, with mount kits as adapters;
  - subframes with two sides (to the shell, and offering engine and suspension points);
  - the hub.
- **Swaps** that need mounts or shafts no factory part gives simply don't fit; that's fine
  until such parts come back (user's decision). A car that no longer fits after a change
  of the catalogue still loads and drives: the shop shows what collides and refuses only
  new misfits (user's decision). Every factory trim must fit with no
  collision, which a test checks.
- **Geometry goes to the game only when needed** (shops, the viewer), like the body
  models, not with the catalogue on joining.
- **The check runs on the server when parts are fitted.** Shops show what collides in
  3D, in red, with a sentence such as "the compressor housing hits the left strut tower
  by 2 cm".

## Wheels and hubs

- **A wheel design is a product:**
  - maker, material (steel, cast or forged) and model;
  - fitments: diameter, width, ET and bolt pattern.
  - Weight follows from material and size. Some designs clear big calipers only from a
    certain diameter.
- **ET and bolt pattern are modelled for real.** The wheel's inner edge must clear the
  strut or spring, and its outer edge the wing (a widebody moves it). Track and scrub
  radius follow from where the wheel sits.
- **Later:** spacers and bolt-pattern adapters as parts.
- **First:** stock wheels only, each chassis' factory designs in exactly its trims'
  sizes. Aftermarket wheels in many sizes later.
- **Knuckles and hubs are parts** (user's decision; replaces the two knuckles for any
  car):
  - **Knuckle:** a product for a chassis' corner. It joins the arms, the strut and the
    steering arm, carries the caliper's mount, and sets the steering lock and Ackermann.
  - **Hub:** a product that bolts into a knuckle (or the rear carrier), with the bolt
    pattern, centre bore and face position, and the splines for a drive shaft. A
    conversion to another bolt pattern is another hub.
  - Each factory car gets its own of both. The Harlow 5.0 Drift's modified knuckles
    become Harlow parts.
  - Left out: bearings, hub rings, studs against bolts.

## Tyres

- **Products with a category:** economy, touring, performance, semi-slick or slick;
  winter maybe later.
- **Each has its own character,** built on the existing compound values: grip, peak,
  drop-off past the limit, temperature window, wear, wet grip, rolling resistance.
- **Construction:** sidewall stiffness (the carcass) and weight are the product's, not
  set by its category; semi-slicks are often heavier.
- **Sizes:** each product comes in its real list of sizes, each with a speed index (far
  above it the tyre overheats and bursts) and a load index.
- **Factory fitments** per trim.
- **Later:** treadwear text, age and heat cycles, winter tyres, aquaplaning, directional
  tread.

## Brakes

- **Components:**
  - **caliper:** pistons and their area, fixed or floating, the discs it takes, the
    room it needs inside the wheel, the knuckle mount, its mass;
  - **disc:** diameter, thickness, solid, vented, drilled or slotted; it fits the hub's
    pattern;
  - **pads:** friction against temperature, and wear;
  - **drums** at the rear of cheap cars;
  - **master cylinder and booster:** turn pedal force into line pressure;
  - **cooling ducts.**
- **Torque and the front/rear balance** follow from the components.
- **The balance can be adjusted only with a proportioning valve part.** The alignment
  shop shows its setting only on cars that have one.
- **No fluid boiling** for now.
- **Factory:** each trim's own components, tuned so it brakes exactly as now.

## Engine

- **Products:**
  - the block, with crank, rods and pistons;
  - the head, with cams and springs;
  - the intake manifold;
  - the exhaust manifold or header.

  No accessories (alternator, AC, power steering pump).
- **Real products with absolute values,** made for an engine family. Only factory parts
  at first; pistons, cams and the like come back one by one.
- **What a swap needs:**
  - engine mounts (an interface, with mount kits);
  - the gearbox's bellhousing pattern;
  - the geometric fit;
  - exhaust and intake connected.

  No wiring or harness parts: the ECU connects by itself to the sensors it supports.
- **The gearbox sits where its mount really is:** on the subframe for transverse
  engines and transaxles, on the shell's tunnel for front-engine rear-drive cars.
  - Bolted together, engine and gearbox are one unit, placed by the engine mounts. The
    gearbox's mount must reach its point, or a mount kit is needed.
  - What must match:
    - the bellhousing and the block;
    - the clutch disc's splines and the gearbox's input shaft;
    - the clutch's diameter and the bellhousing.
  - Drive shafts and prop shafts depend on where the gearbox ends up: products for a
    combination ("swap axles"), or fabricated.

## Drivetrain

- **Flywheel and clutch:** products for an engine family (the crank flange) and a
  gearbox (input splines, bellhousing).
  - **Flywheel:** mass and inertia. A light one revs freely but is harder to pull away
    with.
  - **Clutch:** torque capacity, disc type (organic is smooth, a ceramic puck grabs and
    takes more heat), and a diameter that fits the bellhousing.
- **Gearbox:** a product. For now, factory gearboxes with their own ratios. Later its
  insides become parts, fitted at a gearbox workshop:
  - gear sets, for other ratios, or stronger straight-cut gears;
  - the final drive (ring and pinion);
  - dog-ring conversions.
- **Differential:**
  - inside the gearbox on transverse and transaxle layouts, so an LSD is a part for
    that gearbox;
  - on front-engine rear-drive cars, a housing of its own on the rear subframe, with
    the final drive and the diff inside;
  - types: open, viscous, clutch-type with preload, helical, as products for a housing
    family.
- **Shafts:** products for a combination, or fabricated. Each has a torque rating and
  wears, as now.

## Suspension

- **Dampers (struts and shocks):** products made for a car, by its knuckle and top
  mount and its travel. Factory ones per trim.
- **Springs:**
  - factory and lowering springs are made for one car, with a fixed rate and free
    length;
  - coilover springs are universal, by inner diameter, rate and length.

  A coilover is a damper with a threaded body, plus any spring that fits its diameter.
- **Ride height** follows from the spring's free length and rate under the car's
  weight, plus a coilover's perch setting. No abstract "lowering" value.
- **Anti-roll bars:** always products made for a chassis. Adjustable bars later.
- **Arms and linkage:** the geometry stays with the chassis or subframe. Adjustable
  camber and toe arms later.
- **Bushings:** sets made for each car; the factory's are rubber.
- **Alignment** stays a shop setting. Its range is the chassis' own; camber, toe and caster
  plates add to it.

## Exhaust

- **A graph of separate parts, bolted or clamped together:** flanges, V-band clamps,
  slip joints; no welded joints.
  - It starts at the engine's outlet groups: one per bank, or two groups of three on
    an inline six.
  - It runs through headers, merges (Y-, X- and H-pipes), cats, resonators, silencers
    and tips, and ends through the bumper's openings.
  - It's a line on most cars, a graph with two banks or a dual exhaust.
- **Each part has inlets and outlets,** with a diameter and a flange.
- **It fits when:**
  - every joint meets the next (reducers and adapters are parts);
  - everything clears the underside;
  - the hangers are reached;
  - the tips line up with the bumper's openings.

  All worked out geometrically, never by rules like "fits bumper X".
- **Two lines** each carry half the flow, so they restrict less. How crossovers sound is
  a later audio job.
- **The car keeps** the order of the parts and where each sits along the route. **The
  parts keep** their shape, size, joints and wear.
- **The chassis gives** the free space underneath, the hanger points, the bumper's
  openings, and where the engine or turbo outlet is.
  - A long-tube header simply runs further, using the cat's space.
  - A cat can move into the front pipe, or be left out.
- **Fabrication** makes one-of-a-kind tube parts: headers, downpipes, mid pipes, merges,
  a resonator delete.
  - Each is an item of a shared definition per kind (a custom header, a custom
    downpipe), carrying its own fixed shape: the route, diameters, primary lengths,
    collector and material.
  - **Any shape is allowed, and nothing is rounded** (user's decision). Maps belong to the
    whole engine build, not the header, so the part is handed over at once and the
    engine's maps are baked when it's fitted, as now.
  - The bake sees the primaries' length, their diameter (user's decision) and the
    collector; bends act as a live restriction. Length and gas temperature set when a
    wave comes back; the diameter sets the pulses' strength and the gas column's inertia,
    so it moves the tuned rpm too (built).
  - Bakes for players go through one queue with a limit for the whole server, one waiting
    bake per player and a daily limit (user's decision). A bake that's no longer wanted
    is cancelled, and finished maps are kept on disk, within a size limit.
  - Other players get a reduced form of a shape.
  - The shape is a bounded field of the item: a fixed most points, ranges the server
    checks, its own text form in the saves. The game only asks for a shape; the server
    makes it.
  - Everything that's more than a tube is a bought product: cats, silencers,
    resonators, tips, turbos, cast manifolds. Ready-made tube products for popular
    engine and car pairs exist too.
- **Sensor bosses** (wideband, EGT) are a property of a pipe; the fabricator adds them on
  request.

## Cooling

- **Radiators and intercoolers:** products with a real core: width, height, thickness,
  material (aluminium or copper-brass), rows.
  - Cooling follows from the core's front area and thickness.
  - They fit by geometry in the front space: the bumper's openings, the crash bar, the
    radiator support.
- **A bumper's openings have an area:** more opening lets more air through the cores, at
  a little more drag.
- **Intercooler layouts:**
  - front-mount, with pipes to the turbo and the throttle (see "Intake");
  - top-mount, which needs a bonnet scoop;
  - side-mount, in a bumper's corner.
- **Electric fans** are a part, for cooling when standing.
- **Later:** an oil cooler, aftermarket.

## Fuel system and direct injection

- **Tank:** a product for a chassis, with its volume and how its pickup copes with
  slosh. Later: a baffled or surge tank, a fuel cell.
- **Fuel pump:** a product that delivers so much at a pressure, a real limit. Too little
  runs the engine lean at the top, risking knock and damage. Factory pumps are sized
  for their trims.
- **Injectors:** products for an engine family's rail, with their flow. They work as
  now: the ECU fuels for the set it's told of.
- **Later:** a fuel pressure regulator (base pressure, rising with boost).
- **Direct injection:** its parts and its physics are step 5.10 (user's decision).
  - **Parts:**
    - a head's injection is port or direct; a DI head is its own product, with
      injector bores;
    - the supply comes in stages: the tank's lift pump, then a high-pressure pump on
      the head driven by the cam (100–350 bar), which is where DI runs out of fuel;
    - DI injectors are their own kind;
    - an ECU must support DI; with one that doesn't, a DI engine can't run, and the
      shop says so.
  - **Adding port injection to a DI engine** is supported: an intake manifold with
    injector bosses (or a spacer), an ECU that drives both (or an extra controller),
    and both rails fed. Taking DI out entirely isn't modelled.
  - **Physics, with no separate maps:** the baked maps stay port-injected. DI acts live
    through the share of the fuel injected directly, an ECU map by rpm and load that
    can be tuned. Fuel evaporating in the cylinder cools the charge by up to about
    20–25 K, through the existing corrections for the charge's temperature (density,
    knock limit). Maybe a small gain in breathing too. The maps' fingerprint doesn't
    change.
  - **Factory engines with DI only:** the Pipit 1.6 R4, the Shrike, and the Harlow
    2.3 T and 5.0. The others stay port-injected. Port injection on top of DI comes only
    as an aftermarket addition, since the factory high-pressure pump is sized for its
    trims. The engines may be adjusted (user's decision): several were left below their
    planned power for want of DI, and are to go back up towards those targets. How far
    DI carries them is tried on the D23T and T16T first, and the targets may move
    (user's decision). DI gets a knock term of its own, set from published measurements:
    `knock_limit_shift`'s share for the charge's temperature is weak beside its share for
    octane, and would undersell it. Its cooling acts on a
    temperature in the cylinder of its own, not the one the ECU's sensor reads, and
    mustn't count twice with the knock margin rich mixtures already get.

## E85 and flex fuel

- **Counting the fuel right:** torque follows from the air and λ, never from the fuel's
  mass, or the extra E85 counts twice. λ is relative to the mixture ratio of the fuel
  really in the cylinder, while the ECU injects for the fuel it assumes.
- **E85 needs no new baked maps.** A fuel is a few properties, applied live:
  - **Octane:** E85 behaves like roughly 100–105. The knock limit already follows the
    fuel's octane live.
  - **Charge cooling:** the heat it takes to evaporate (about three times petrol's) and
    how much is injected cool the charge, through the same live correction as DI.
  - **Mixture ratio and energy:** about 9.8:1 and less energy per kilogram, so the ECU
    injects about 35–40 % more for the same power. That calls for bigger injectors and
    a stronger pump.
  - **Burn speed:** ethanol burns about 10–15 % faster. A small live correction to
    best-torque timing and efficiency, not separate maps.
- **The tank mixes ethanol content by volume,** as it does octane. Half a tank of E85
  topped up with petrol is about E40.
- **A flex-fuel sensor** is a part. With it, an ECU that reads it adapts its fuelling,
  timing and boost to the ethanol share. Without it, a wrong mix runs lean or knocks.
- **A factory flex trim (user):** the Vireo, an "experimental" trim with the B16T.
  - It comes with the flex-fuel sensor, injectors and pump sized for E85, and an ECU
    that raises boost and timing with the ethanol share.
  - Normal power on petrol, noticeably more on E85.

## ECUs

- **ECUs are products with a feature list.** Factory ECUs and aftermarket ones differ in
  what they have:
  - **inputs:** the sensors it reads (wideband, knock, EGT, flex fuel, boost);
  - **outputs:** injector kinds (port, DI, both), cam control (switching, phasers),
    boost control;
  - **table limits,** such as how much boost its maps reach;
  - **extras:** launch control, a flat-shift cut, logging.

  A sensor does something only if the ECU reads it. No wiring parts: an ECU connects
  by itself to what it supports.
- **Aftermarket ECUs are universal,** for any engine, within their features (cylinders,
  injector kinds).
- **Factory ECUs can be flashed** at the dyno (user's decision): the same box with new maps, within
  its own features; it gains no new ones. Changing the tune on the road needs an
  aftermarket ECU and the laptop.
- **Intake pressure sensors (MAP, user)** are parts with a range, for example 1 bar
  absolute on naturally aspirated engines, and 2.5, 3 or 4 bar on boosted ones.
  - The ECU fuels by the pressure it reads. Above the range, the reading sticks at its
    top, so the ECU fuels for less air than there is, and the engine runs lean, risking
    knock and damage. More boost needs a sensor that reads higher.
  - After a sensor swap, the ECU must be told its range: a flash on a factory ECU,
    within its table limits, or a setting on an aftermarket one. A sensor the ECU isn't
    told of reads wrong everywhere.
  - The ECU's maps must also reach that pressure, which is one of its table limits.
- **Electronic boost control:**
  - a solenoid part, driven by an ECU that has the feature;
  - it raises boost above the wastegate spring's, by rpm and gear;
  - the targets are tune settings.

## Body, aero, seats and mirrors

- **Panels:** products for one body shell: bonnets, bumpers, front wings, side skirts,
  boot lids.
  - Material (steel, aluminium, fibreglass, carbon) sets the weight; paint is per item.
  - From the model: a bumper's openings for exhaust and cooling, and a bonnet's
    underside, vents or scoop.
- **Aero parts:** rear wing, splitter, canards, diffuser, each with its downforce, drag
  and where it acts on the car.
  - A wing has its span, chord, an adjustable angle, and a mount: stands made for a
    boot lid, or a swan neck.
  - A splitter fits a bumper's lower lip.
- **Widebody:** welded flares stay at the chassis shop; bolt-on or riveted flares are
  panels. Both move the outer edge for the wheel fit.
- **Seats:** a universal seat plus a bracket made for the car. A bucket seat is lighter
  and lower, and the driver's eye follows the seat. Passenger and rear seats stay
  removable.
  - **Seat adjustment:** fore and aft, up and down, within the range the seat and its
    mounts allow; a fixed bucket barely moves. It's saved with the seat on the server,
    so a seat moved to another car keeps its position.
- **Mirrors:**
  - When the seat changes, each glass is re-aimed by itself to show the factory seat's
    view.
  - In the cockpit, an adjust mode: pick a mirror, tilt it within a real mirror's
    range, or reset it to automatic. The same mode moves the seat.
  - Saved with the car and its mirrors on the server.
- **Later:** a steering wheel (only a look), a roll cage (weight), lighter windows.

## Shops

- **Car workshop:**
  - bolt-on swaps where the joints match; slip joints give a few centimetres of play;
  - ready-made products for the car;
  - taking any part off and putting it back.
- **A new fabrication shop** (built, but for inserting parts): new tube shapes, changes to an exhaust's layout, inserting
  parts where the lengths don't match. It fits what it makes.
- **Tuning shops** only sell, as now. **The engine shop** keeps the engine's insides;
  headers are fitted at a workshop.
- **Parts-fitting shops are data from the server** (built: `catalogue/shops/`; the dyno, pumps,
  alignment and paint shops stay code for now): scene, trades, views and prices.
  - They're put together from generic blocks in the game: zoom to the selected part,
    collisions in red, a route view, the parts list, the fitting dialog (built), and a fabrication
    form (built).
  - No scripting for now. Scripts could come later, on top of the same blocks.

## The catalogue viewer

A native app beside the editors (built: `src/viewer/CLAUDE.md`):
- browse by category and maker, with each part's model, connection points and
  collision shape; files reload live when they change;
- for a part, the cars it fits and, where it doesn't, why; for a car, what fits each
  place;
- an engine × chassis table, with what each swap needs;
- a 3D bay view with the keep-out spaces and collisions, the same view the shops use;
- it uses the server's fitting code;
- a command-line report that a test can use.

## Intake

- **A graph of separate parts, like the exhaust,** from where the air comes in to the
  intake manifold:
  - naturally aspirated: filter (airbox or cone), inlet pipe, throttle body, manifold;
  - turbo: filter, inlet pipe, compressor, hot charge pipe, intercooler, cold charge
    pipe, throttle body, manifold;
  - twin turbos: two inlets and two hot pipes, joined before the throttle or through
    their own intercooler sides;
  - a supercharger on the manifold, or a centrifugal one in the charge path.
- **Joints:** silicone couplers with clamps, which allow a little misalignment, and
  flanges where parts bolt on (throttle body, compressor).
- **Parts:**
  - the throttle body is a part of its own, its bore a limit on the air;
  - a diverter or blow-off valve sits on a flange in the charge pipe;
  - sensor bosses: intake air temperature, boost reference.
- **Fit:** the same geometric check as everything else, with fabrication for pipes that
  aren't sold ready-made.
- **Physics:**
  - each pipe's length, diameter and bends cost a little pressure;
  - **where the air comes from sets the intake air temperature:** a pipe drawing in
    the bay gets warm bay air, a pipe to a bumper opening, scoop or arch gets outside
    air;
  - the volume between turbo and throttle (pipes and intercooler) slows the boost's
    build-up, so a huge intercooler costs response;
  - couplers and factory plastic pipes can pop off far over the boost they were made
    for. Boost is then lost until the part is put back.

## Missing parts in the intake and exhaust

An open end in either graph is where the gas leaves, or the air comes in.
- **Exhaust:**
  - **No header or manifold:** the engine runs with its exhaust straight out of the
    ports, into the bay: very loud, no turbo, no λ reading. The bay heats up, and so
    does intake air drawn from it. Such a build gets its own maps, baked as "open
    ports", like any other build. That needs the bake to know open ports: one re-bake of all stock
    maps, together with the header's diameter.
  - **A gap along the line:** the exhaust leaves there, loud, from that spot. Nothing
    after the gap restricts anything. A gap after the turbo leaves the turbo working.
  - **No cat, silencer or tips:** less restriction and more noise, as now.
- **Intake:**
  - **No filter:** runs on unfiltered air, with a little less restriction. Dust wearing
    the engine could come later.
  - **No inlet pipe on a turbo car:** the compressor draws straight from the bay.
  - **No charge pipe, or a popped coupler:** the throttle draws unfiltered bay air, and
    the engine runs naturally aspirated. The compressor blows into the open, so the
    wastegate never sees boost and never opens, and the turbo can overspeed: the
    realistic danger of a boost leak.
  - **No throttle body or intake manifold:** the engine can't run; the shop says why.
- **Sound:** a gap is louder and heard from where it is. That's a later audio job; the
  physics comes with the rework.
