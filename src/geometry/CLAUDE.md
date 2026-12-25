# Notes: Geometry and fit

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when
working in `src/geometry/`; keep it up to date. The plan it's part of: `docs/parts.md`.

Whether a car's parts are in each other's way: each part's connection points and the room it
takes, as simple solids. What a car is like to drive never depends on it.

- **Who has it**: the server, the tests and the catalogue viewer, in `Catalogue::geometry` (by a
  part's place in `defs`, worked out once as the catalogue is loaded). It's no part of the
  catalogue's fingerprint nor of its message. A game is told only what hits what, the solids
  with it (`ToClient::Fit`), and draws them (`view.rs`).
- **Frames**: a part's own, m, x right, y up, z back; a shell's, its panels' and subframes' is the
  body's design frame. An engine's has x along the crank to its front end, a gearbox's x away
  from the engine (`engine.rs`).
- **Placement** (`fit::placed`), by interfaces, nothing for one car: a part goes where its holder
  has a point with the slot's `mount`, else into its holder's frame (a panel); one with a
  `held` point (a gearbox: its bellhousing) goes to whatever part offers that interface,
  wherever its slot is, and is nowhere if none does. A point's x goes from the part it's on into
  what joins it, both sides' axes alike.
- **The drive** (`shafts.rs`, of the parts' figures; `mechanicals` and `visuals` draw by the same
  functions): a gearbox's outputs (`engine::gearbox_ends`, its `chassis::Case`), the axle drive over
  its axle at the hubs' height, the drive shafts between joints on those and in the hubs, the prop
  shaft between two flanges. As the springs, no point places the shafts (`fit::driving`).
  - **Length**: a shaft's `reach` has to hold it with its wheel hanging, standing and over a hard bump
    (`fit::reaches`): "The front right drive shaft doesn't reach the front right hub: it's 4 cm short".
    The factory's come from the ignored `where_the_drive_runs`, with some play: a car's `track`,
    `engine_at`, a hub or a case changed wants them again.
  - **Room**: against the engine, bars, tank, rack, subframes and rails as the car stands, and against
    its own corner's spring and damper over the wheel's travel (`fit::over_travel`). Not against its
    own upright, the wells, nor the floor, which the models have flat under everything: only a prop
    shaft minds that and its tunnel, unless one's welded in.
  - **A damper beside a shaft**: shock absorbers of a driven axle stand off the axle
    (`springs::Damper::beside`), as the simulation's line goes through the shaft. Only where it's
    drawn and checked: the simulation doesn't know it.
  - **The gearbox's mount** must come within what the engine mounts allow (their `gearbox`, mm) of the
    car's own bolts (`Chassis::gearbox_mount`: on the front subframe, the tunnel's crossmember or the
    rear subframe), else it's refused with how far it's off. The Harlow's bolts are midway between its
    two engines' gearboxes.
  - A live axle's shafts are in it, its axle drive goes up and down with it.
  - Engine mounts aren't checked: they're bolted to what they're by.
- **At the corners** (`wheels.rs`): a corner's frame is x out of the car on either side, the left
  one the right one's mirror image (`Pose::mirrored`). The subframe's arms have a point for each
  upright (one interface, the left one first: a part `held` by one of several takes the one its slot
  is), the knuckle one for the hub and one for the caliper, the hub its face (the wheel's and the
  brake disc's), the rim (each size its
  own geometry: `Geometries::in_size`) its bead seats, which hold the tire. A hub is as high as the
  tire's radius and the springs make it.
- **A wheel's room**: outwards the tread under the wing's lip over the wheel's middle (`Arch`; a
  widebody's or flare's is further out), inwards the tire off the well's walls, straight ahead and
  turned to the knuckle's full lock about the steering axis (`Well`), off the strut, spring or
  damper beside it, and under the well's top over a hard bump. "The rear left tire stands 1 cm out of
  the rear wing". What's at a corner isn't checked against the shell's solids (the wells are taken
  for everything else).
  - A rim and a tire are hollow (`Solid::Ring`), and only the hub and the tire are joined to a rim.
  - **Full lock**: some models' straight wells are drawn into where the car's own wheels turn (the
    Shrike's, the Corwin's, the Bothy's, the Harlow Drift's): there the wall counts as far as the
    factory's widest sweep (`wheels::with_room_to_steer`).
  - **Over a bump** (`AxleSetup::bumped`: the ground pushing with three times what it does standing,
    so some way into the bump rubber): the models' wells are 5 cm over the tires at most, the
    simulation's wheels go up nine and more, so the wall can't be the model's. The top (`Well::top`)
    counts as high as the tallest tire the chassis takes at all (`Chassis::room`) comes on the factory
    suspension that lets it up furthest. So every tire `room` allows goes on every factory
    car, and a softer or shorter spring, a perch turned down or a shorter bump rubber wants a lower
    tire. "The front left tire hits the top of the front wheel well by 8 mm over a hard bump".
  - A knuckle's file states its `joints` where the arms' usual ones (`ArmGeometry`) aren't inside
    its wheels: the struts' clamps for the widest factory tires (where the strut's `foot` is too:
    keep them alike), the Skerry's small uprights. Guessed, not measured: the models have no
    suspension.
  - Which sizes go where, and why not: the ignored `tires_in_the_arches`.
- **The brakes** (`brakes.rs`, of the parts' figures: `mechanicals` and `rims` draw them by the same
  functions): a caliper about its knuckle's point (`brakes::MOUNT`), always behind the axle, alike
  above and below; a disc about the hub's face. They're checked inside the rim's barrel and behind
  its middle, against each other, the knuckle and the strut, spring or damper beside them: **that is what
  says which wheel goes over a brake**, no figure of a rim's size. "The front left rim hits the
  front left brake caliper by 2 mm". A caliper and the knuckle it's bolted to aren't checked.
  - `Caliper::at` and `Disc::depth` must agree (the hub's face less the depth is where the caliper
    has its disc's middle), or they hit.
  - The booster bolts to the shell at `Chassis::brakes_at` (stated in its file, on the firewall
    before the driver) and offers the master cylinder's point; a shell without a place for a booster
    has that itself. With the booster out, the master cylinder is on nothing, so isn't checked.
  - Hoses aren't modelled.
- **What a car rides on** (`suspension.rs`: `stand`, and `fit::riding`; `visuals` draws them by the
  same functions): dampers, springs, top mounts and anti-roll bars go between the arms and the body,
  so no point places them: they're worked out for the car as it stands on its springs
  (`CarSetup::looked_at`, `AxleSetup::stands`), in the simulation's linkage.
  - A damper lies along the simulation's spring line, the coil round it from its seat to `TOP` under
    the line's end; a strut's line starts where the knuckle clamps it (`springs::Damper::foot`),
    further from the tire than the simulation's, and is as long. All of a strut is called "the
    strut", its spring too. A live axle's leaf goes from eye to eye, its damper beside it.
  - Camber leans the tire (and a strut in its knuckle); camber plates push a strut's top in
    for what's past the chassis' own (`plated`).
  - They're checked against the tire, the rim and the brake at their corner, the engine, the gearbox
    and what's bolted to them, and the bonnet; not the shell's other walls (they stand in its wells
    and towers) nor each other. A bar (`chassis::BarRun`, in its file) minds the engine's side and the
    wheels.
  - `factory_dampers_and_springs_reach_as_far_as_their_wheels_go` holds the files' lengths to the
    stops.
- **The exhaust** (`exhaust.rs`, `physics::exhaust`; what its parts are: "Exhausts" in
  `src/catalogue/CLAUDE.md`): its parts are laid in the body's design frame by their own files, so no
  point places them: a car's own.
  - **The outlets** (`exhaust::outlets`) are where the manifold's collectors or the turbines end up with
    the engine on its mounts; `items::Item::resolve` and `mechanicals` go by the same ones.
    An inline engine's collector stands off its middle, between a transverse one's drive shaft and the steering rack.
    A cast manifold's file may put its turbo elsewhere along the head (`aside`).
  - **Gaps are told, not refused** (`exhaust::gaps`): a part that doesn't meet the next leaves the
    exhaust open. A front pipe that meets no outlet (an engine swapped) isn't checked against what's on
    the engine. What's refused is what's in the way, a hanger out of reach (`BRACKET`; silencers and
    longer parts, a front pipe hangs on the engine) and a tip outside the bumper's opening
    (`How::Beside`).
  - **A header made of tube** is in the engine's frame and moves with it (`exhaust::carried`): one made for
    ports elsewhere is refused. Its pipes are checked against the block, gearbox and shafts too.
  - **Laying tube** (`exhaust/making.rs`, the game's too; `exhaust/routing.rs`, only the server's): a plan
    has the two ends (the engine's outlets or the part before, the part after or the bumper's opening) and
    the bends between, by random search from a few straight starts, the same every time, clear of
    everything `fit::low_down` gives and near a hanger. A header's plan is figures (how long, where its
    collectors are, which way the primaries go to be so long), searched likewise; one that doesn't go in
    as long as asked is laid shorter. Two banks join, or one goes into two, at a bend of the first.
    It takes up to half a second for a factory car, so the server does it on threads of its own
    (`net::laying`: two at once, one waiting a player); a plan is no promise, the shape is checked as
    any part when it's fitted.
  - **Another route, manifold or collector**: the ways are given roughly in `exhaust/cars.rs`, and the
    ignored `lay_the_factory_exhausts` (`exhaust/laying.rs`, `LAY` for one car's) pushes them clear of
    everything, finds bores that flow what the engine's own exhaust did **to the bit** (some handling
    tests turn over at the last digit) and writes the parts' files. Never edit those by hand.
- **The intake** (`intake.rs`; what its parts are: "Intakes" in `src/catalogue/CLAUDE.md`) goes the same
  ways: `intake::mouths` says where the throttle's mouth and the compressors' inlets and outlets are,
  `intake::cores` the intercooler's ports, of the engine's and the cooler's figures; what's drawn, checked
  and reduced goes by them.
  - A corner cooler's pipes go on top of its tanks; a formula car's lies in its pod on its side
    (`CoolingPlaces::side_leans`), so there they go towards the engine.
  - A formula car's room is its pods' walls and tops (the shell's) and the engine cover over them;
    the cover's sides inside the pods aren't there, the bay goes on into them. Its skin fits the
    engines closely (the manifold's plenum on the left, the K20S's compressor): a slimmer cover needs a look at both.
    Beside the engine the cover's flanks and the pods' tops are left out of it below `heads` (`CARS` in
    `tools/models/space.py`): the heads and turbos of a flat six, which goes in too, stand out through them. The
    car's own pipes are laid with all of it: `heads=(0, 0)`, `space.py skerry`, lay, then back.
  - Throttle bodies and compressors' housings are checked with the engine (`intake::housings`). A
    compressor's housing goes by the turbine's radius, not its own wheel's.
  - An intake pipe isn't checked against what it goes onto (the throttle, the manifold, the turbo, the
    tanks), nor against the engine at all if it meets nothing there (an engine swapped).
  - The factory's are laid by the ignored `lay_the_factory_intakes` (`intake/laying.rs`, `LAY` for a trim's):
    boxes by dice near the throttle and outside air, pipes by the exhaust's search, a resonator and the
    filter's own figures for the block's volume and area **to the bit**. It prints `charge`, which goes into the block's
    `intake` by hand after laying a charged one again. Never edit its files by hand.
- **The check** (`fit::check`): every two parts' solids by the separating axis theorem (`apart`), each
  taken apart once (`Pieces`) and only the pieces near each other measured. What it takes:
  the ignored `how_long_a_check_takes`; a new shape adds to every step of a dragged alignment slider.
  Not checked: parts joined to each other, the shell with its own panels and subframes. A margin
  is the room something needs; an engine and what's bolted to it move together and need none
  between them. Only the worst of the shapes with the same two names counts. Parts without a
  geometry (most still: `docs/parts.md`, step 5) aren't checked.
- **Where it's asked**: `net::stash::worked_out`, for works asked for and for those a dialog tries,
  once for each change of what the car is built of (`Fitting` keeps the last few; and of the settings that move something, the camber and the perches: `fit::key`), never in `Item::fine`, `resolve` or `fitting::Bench`: those run in the game, which
  has no geometry, and a car that doesn't fit after a change of the catalogue must load and drive
  (user's decision). **Only new misfits are refused** (`fit::new_hits`): a pair of parts that
  hit before, no deeper now, stays. Another part in the same place is new. Before is ever since the
  car is the one driven (`Fitting::known`, in memory: not over a rejoin), so a part taken off that
  didn't fit goes back where it was.
- **Where a geometry comes from**, the later over the earlier:
  - A part by its own figures (`body::addons`: a wing, splitter, canards, diffuser): `Addon::room`, along
    the edges of `space.ron`; a bolt-on flare only an arch's lip (`Addon::arch`). A panel `like` another
    has that one's.
  - An engine's block, head and manifolds and a gearbox: worked out of their figures
    (`engine.rs`): bore, stroke, cylinders, layout, rods, and the family file's `shape`.
    **`mechanicals.rs` draws them by the same functions**: change a shape there, and the drawing
    and the check stay together. A gearbox's is by its kind and its own `case`; a head's is for
    the first engine with it.
  - The fuel tank's is the box its file states (`fuel::Tank::solid`, drawn by it too), in the body's
    frame: left of the middle, clear of a prop shaft where the floor has room for one. The shell
    has a point for it, so it's joined with it.
  - A radiator, its fans and an intercooler: `cooling.rs`, of their figures, on the places the
    chassis' file has for them (`CoolingPlaces`), with the radiator support and the crash bar round
    them. They stand in the shell's own room, so they're checked against the shell that holds them
    (`in_the_shells_room`), as nothing else joined to its holder is.
  - `catalogue/<car>/space.ron`: the room in and under a body, **measured off its model** by
    `tools/models/space.py` (below).
  - A product's own file (`geometry: (held, points, shapes)`; `catalogue/files/geometry.rs` says
    what's in them). A bonnet with a scoop says its underside there, and it replaces the
    measured one.
- **A body model changed**: the server refuses the catalogue until `nix develop -c python3 -I
  tools/models/space.py <car>` has run (`space.ron` has the model's fingerprint). It finds the
  wells, the wings' lips, the edges other makers' parts go along, the firewall, the undersides, the openings and the wing's feet by itself; `CARS` at
  its top states what models haven't got (the tunnel, the steering rack, the crossmember).
  Then run `geometry::` tests and look at the bay (`cargo run --bin catalogue -- <trim>/bay`).
  Never edit `space.ron` by hand.
- **If a factory engine hits something in its own car, a figure is wrong**: measure again, no
  special case and no margin made to fit.
- **Mounts** put an engine as low as its sump goes, in the bay's middle (`engine::seat`), or
  `moved` from there (their file), which is on the wire (`Chassis::seats`), as the game draws by it.
- Every shape's name goes into a sentence: "The cylinder head hits the left strut tower by 2 cm".
  Of a pair alike, the side is added by itself.
- Tests: `every_factory_car_fits`, `every_swap_that_drives_goes_in` (with the tests' mounts too),
  the refusals in `src/net/tests/fit.rs`.
- **To give a kind of part its geometry** (step 5): a shape from its figures in
  `catalogue/geometry.rs` (`figured`) drawn by the same function, or in its files; points with
  the interfaces of its slots. One whose sizes differ has one a size (`catalogue::geometry`'s
  `sizes`).
