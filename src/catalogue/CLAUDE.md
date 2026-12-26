# Notes: Catalogue, owned cars and parts

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when
working in `src/catalogue/`; keep it up to date. Screenshot recipes: the `screenshots`
skill's `recipes.md`.

Reference in `src/catalogue/NOTES-reference.md`, read on demand: the ignored printers
and measuring tests; the server binary's account options; and what to know before
changing trading, accounts and saving, the drawing of the body and what's under it, or
the superchargers. The cars' and engines' data is in the files (`catalogue/`, "The
catalogue's files"), not the notes'.

## Server catalogue

The game knows no cars or parts by itself: the server defines which exist and sends them
on joining, like shops and events (user's decisions: car changes are requests to the
server; the server sends engine maps; the catalogue is files the server reads).

- `src/catalogue.rs`: `Catalogue`, compared by a fingerprint; the resource
  `catalogue::Current`. The server makes it as it starts (`catalogue::load`, **built only
  with the server's side**, `cfg(any(test, server))`: not in the packaged game, native or
  web) and hands it to `net::server_app`. `builtin()` is the repo's, only for tests (read
  once for all of them), so nothing of the server's can use it by mistake past a
  `--catalogue`.
  The baked maps (`engine/store.rs`) ship with the native game, not the web's.
- `CarSetup::factory`, `CarBuild::factory`, `Parts::factory`/`stock` are the built-in
  catalogue's, for tests; all other code uses the `_in` versions with a catalogue. The `Default` impls of `CarSetup`, `EngineSetup` and `EngineBuild` exist
  only under `cfg(test)`.
- `CarBuild` and `Parts` carry their catalogue (`Shared`) and refer to entries by place,
  so nothing reads a global. Cars only read from the wire with a catalogue
  (`Reader::with`, `decode_with`; `catalogue/wire.rs`).
- Every car comes as `ToClient::YourCar`. The server gives a car only once it has its
  engine's maps (stock, or baked on the server: `BakedMaps`); `client::take_your_car`
  waits for maps that aren't in its cache (`ToServer::Maps`). The game never bakes; the
  dyno's trial builds come from the server too (see "Trial bakes").
- Body models are asked for on `Catalogue` and cached (`body/model.rs`, see "Car
  models").
- `CarSetup::to_look_at` and `looked_at` (blank maps and ECU) are for cars only looked
  at: the showroom's, traffic's, the garage's.

## The catalogue's files

`catalogue/` in the repo (`src/catalogue/files.rs` reads them, `load.rs` makes the
catalogue): RON, only the server parses it. The files are the only source; the code makes
just the `wheel` that holds a rim and a tire, and the "None"s.

- **Where the server looks**: `--catalogue DIR`; else the packaged server's own
  (share/car-sim/catalogue beside its bin folder), `catalogue/` in the working directory, the
  source tree's. The NixOS module's `services.car-sim.catalogue` gives another. A change
  needs a restarted server, no compile. The race editor reads it too (its cars' size).
- **To look at it**: the catalogue viewer (`cargo run --bin catalogue`, `src/viewer/CLAUDE.md`)
  reads the files again as they change and says what fits where; its `--report` lists parts
  nothing has and places nothing's made for.
- **The files**: `catalogue.ron` (the start car, a trim's id); `makers/*.ron`;
  `interfaces/*.ron`; `dials/*.ron` (below); any other `.ron`
  file is a product (other types are left alone).
- **Ids** come from the path: `tire/street.ron` is `tire.street`. Neutral and
  descriptive, never a maker's or product's name; lower case, digits, dashes. A file may
  state its `id`, to be moved without its items changing. The shops file's `sells` lines
  and saved cars name them, so moving a file without that changes the game's data.
- **`dials/*.ron`** are looks several instrument clusters share, no products: a cluster
  names one ("Instrument clusters").
- **A tire** (`tire/street.ron`) has a `category` (`wheels::Category`; only shown), its
  `construction`, its `rubber`, and for each size its load and speed indices (`wheels::Rating`),
  in the usual sizes of its kind, whether a rim is made for them or not. Tests of another
  category or construction make their own. The touring tire is the tests' (`testdata/parts`).
- **What's made for a chassis** is in a folder of its name (`vireo/brake/rear-drum/drum.ron`)
  and goes on the chassis' own mounts, declared in `interfaces/vireo.ron`. The chassis
  (`vireo/chassis.ron`, stating its id `vireo`) and its trims (`vireo/trim/1-6.ron`, stating
  `vireo.1-6`) are there too: see "A car's files".
- **`paints/*.ron`**: colours by their ids, a trim's by its id. The shops' are offered in
  the order they're listed in; the shops' come first in `Catalogue::paints`. Saved cars have
  the id (or, from before, the name).
- **`shops/*.ron`** are the kinds of shop that work on parts ("Kinds of shop" in
  `src/garage/CLAUDE.md`), no products: `shops/tire.ron` is the word `tire` in the shops file.
- **A product** is its kind around one envelope (`files::Product`), the same for every
  kind: `Tire(maker, name, packed, mass, price, interfaces, geometry, data, variants)`.
  `data` is the kind's own block, a variant's `size` the kind's own type (`files::Sort`:
  what a size is called, which interface it needs, what's wrong with either). A kind made
  in one form (`files::one_form!`: a seat, a horn) has no `variants`. A variant may have
  its own `name`, `mass` and `price`; it's saved by its name (a tire's is its size's
  label, a rim's too), and an `Item::variant` is its place in `PartDef::variants`. `mass`
  is what a part weighs; a rim's and a tire's file leaves it out, and it follows from the size
  (`Sort::weighs`: `Rim::mass`, by its material, and `TireSize::mass`), loose as on the car
  (`Catalogue::wheel_masses`).
- **`geometry`**: where a part connects and the room it takes (checked, not sent): "Geometry and
  fit" (`src/geometry/CLAUDE.md`). A car's `space.ron` is made by `tools/models/space.py`, never
  by hand.
- **Makers**: one to a product and to a car (`Car::maker`), its id neutral
  (`cars-everyday`), its name inside, made up. Everything but the wheel and the "None"s has
  one (`everything_has_a_maker`); no menu shows them yet.
- **A gearbox's mount follows from its block** (`files::Gearbox::mount`: its pattern's
  bellhousing or where such a box hangs on the shell), so its file lists no `interfaces`;
  the block also says what its places take and the parts that go into them empty (`files::Inside`).
  A shaft's mount is its outer end (`hub`, `axle`): see "Drivetrains made of parts".
- **Interfaces**: `interfaces/*.ron` lists names with what each is (`files::Meets`): a
  rim's bead seat of a diameter, a wheel's bolt pattern, a bellhousing, or a pattern that's only a name. Using one
  that isn't declared is an error. A product's `interfaces` become its `PartDef::mounts`.
- **An error stops the server**, naming the file and the problem. Loading goes in stages
  (`load.rs`): the hardware, the engines' maps (one without shipped maps is refused by
  its code: `load::shipped`), the ECUs (tuned on the maps), the items and stock cars;
  then it's checked as a game checks it, and held to `net::MAX_MESSAGE` (the receivers
  drop a longer message). The server logs its size as it starts.
- **Files are read in the order of their paths, which means nothing**
  (`the_files_order_means_nothing`): a test finds a tire's compound by name
  (`catalogue::tire`, `physics::tire::rubber`), never by a number.
- **A car's files** (`files/cars.rs`; made by `catalogue/chassis.rs` and `trims.rs`):
  - **Places have roles** (`roles::Role`: `FrontCalipers`, `Hatch`), the only names the files
    use for them. A role is both sides of a car at once (a factory car has the same on
    either), and knows its kind, what its slots are called, whether they need a part and who
    fits them; a file overrides the name (not a pair's) and `required`. A `slots` list says
    which places a shell, a panel or a subframe has and the interface each offers (checked to
    be declared). Slots come in one order whatever the file's (`roles::on_shell`: the corners
    are counted, `items::corner_parts`).
  - **A chassis** states its figures in groups, the gearbox, clutch and bars they're
    for, and its body model by name (`models.rs`: compiled in; an unknown one is refused with
    the names there are). Its factory engines and its paint aren't in it: they follow from
    its trims (`chassis::factory`), the base trim's first.
  - **A trim** lists a part for each place but the engine's own insides and bolt-ons, which
    come with the engine (named by its code): `"vireo.bonnet"`, or with its size
    `("tire.street", "185/60 R14")` (an x does for a ×). A place that needs a part and isn't listed, a
    part that's listed and has no place, one that doesn't go there, an engine too big for the
    bay, wheels the arches have no room for, a spring that doesn't go on its damper, a camber the
    chassis can't be set to, a car that can't run or drive: each refuses the
    catalogue with the trim's file and why (`trims::built`, `trims::problem`).
  - `shown` orders the cars in showrooms, and a chassis' trims. `year` and `price` are sent
    but nothing shows or uses them yet.
  - A panel's `air` is `items::Aero` (with an `angle` it's a wing), `arch` a widebody's or a bolt-on
    flare's. See "Panels and aero parts".
    A rear subframe has a mount for an axle drive iff it has a place for one.
- **Engines** (`files/engines.rs`, made by `catalogue/engines.rs`): a family has a folder
  (`b-series/`), with what's made for it in a folder each kind.
  - `family.ron` (its `id` is what its parts name as their `family`), no product: the size,
    the layout, the bellhousing, what its rough `shape` is made of. `block/b16.ron` is an engine version as the factory builds
    it, whole: the block's own figures and the `parts` it's built of, by id, those of the car
    it's tuned with too (the ECU, the exhaust). A trim lists the car's own.
  - **Every figure is one part's**, in its file, and absolute: the crankshaft the stroke;
    the rods their length and strength; the pistons the compression; the head the valves and
    ports; the camshafts their profiles, lift included; springs, phasers, intake manifold,
    throttle body, exhaust manifold, flywheel (with the
    crankshaft's inertia) theirs; the block the bore, the capacities, the octane and the
    boost. `files/engines.rs` says each one's unit.
  - **Exceptions**: the block's `exhaust`, `intake` and `radiator` are what an engine runs with out of a
    car, on the bench (in one the car's own pipes and cooling count: "Exhausts", "Intakes", "Cooling"); and a diverter valve is as big as its turbo's port
    (`Turbo::diverter`), as it stays with the car in a swap.
  - **What goes where follows from the figures**: a part goes on its family's mount
    (`items::made_for`), a crankshaft into blocks of its `stroke`, rods onto cranks of theirs,
    pistons into bores of theirs; each such mount is declared in `interfaces/b-series.ron`.
    Turbos, superchargers, intercoolers, radiators and sensors go on
    any engine; exhaust pipes are made for a car with its engine.
  - Versions of a family share a part where every figure is the same; it's called after the
    first with it.
  - `Version::block` is worked out of the parts (`engines::version`): what stands in for a
    missing part, and what an effect that changes a figure changes.
  - **A new engine, or another figure on its cylinder side, needs its maps baked** ("Re-bake
    rule"), or the server refuses the catalogue, naming it. A version needs its ECU
    (`ecu/`, `tuned_for` its code), a trim with it, and its line in the shops file's `sells`.
- **Engine mounts** are files in a chassis' folder, one for each family its trims have (user's
  decision: no others are made or sold until mount kits come back, `docs/parts.md`). How far from the
  car's bolts the gearbox's mount may be that comes with them is theirs (`gearbox`, mm). Those for
  every other family that fits its bay are the tests' (`testdata/parts`;
  `every_family_that_fits_a_bay_has_mounts`).
- **To add a product** of a kind there is: a file, and its new maker or interface. A tire
  no factory car has fails `every_part_is_the_factorys` until tuning parts come back. **To
  add a kind**: its line in `files::kinds!`, a `Sort` with its `data` and `Size`, what
  makes its `PartDef`s in `catalogue/items.rs` (from `made`), `items::Size` where it has
  sizes, and a place for it (a `Role`, or a slot of the part it goes on). Every tire needs a rim that's made
  (`every_tire_has_a_rim`).
- Tests: hardware the factory doesn't fit is `with_every_variant`'s, which also reads
  `testdata/parts` (the touring tire, big brakes, clutches, a gearbox, headers and turbo
  manifolds, programmable ECUs), has shafts made to measure for every gearbox in every car
  (`tuning::shafts`, ids `test.…`), has the engine parts of `catalogue/tuning.rs` (what a part
  can do to an engine beyond the files: `Parts::factory` builds on it, `Parts::fit`,
  `fit_head`, `fit_manifold`, `fit_turbo` fit them), and tires and
  rims (`rim.alloy`, `rim.steel`: `Rim::plain`) in every size, and the anti-roll bars in more.
  `catalogue::on_track_springs` puts the tests' coilovers on a road car. The web's one
  test has no folders to read: `build.rs` puts the files into its build.

## Owning cars and parts

### Design decisions (user's)

The game is about tuning every aspect of a car.
- **Parts are items** you own (a catalogue definition and a condition), fitted to cars
  or carried. A car is a chassis with parts in slots; the engine is a long block with
  bolt-ons on it and its head. Body parts and most other parts are chassis-specific. A
  stock car is an assembly of part definitions, in trims (more than the engine); no
  generated stock parts. Catalogue entries are never meant to be removed (if one is, its
  items go, smoothly).
- **Money**: a wallet per account. Catalogue prices are all 0 € for now, so money is
  spent only at the dealers and the marketplace, and earned by selling there. Special
  parts are to come only from multiplayer events.
- **Persistence**: SQLite for a local server (`--alone`), MySQL for a single server, PostgreSQL for
  several instances sharing it (a player active on one at a time: a lock row). With
  several instances everything persisted is shared, marketplace included: instances
  only spread the physics.
- **Accounts**: username and password, made by the server's admin (who also resets
  passwords); the username is the name in the game; a server option allows guests (kept
  for the session); a local server's one player (`--alone`) is a default user.
- **Garage park**: one shared place on the map, everyone their own garage there;
  storage only, limits high enough never to be hit. Switching cars only there.
- **Trunks**: a grid per car, parts placed **by the game** (no placing by hand, no
  folding seats; passenger and rear seats are removable parts, giving room and saving
  weight); what's carried adds its mass where it lies. Loading and unloading at shops
  that keep parts; shipping is the paid alternative (free for now).
- **Slots**: every slot is optional: no car is refused for what it lacks; a car without
  an engine, or lacking a part it needs, doesn't run or drive (see "Missing parts");
  missing body parts add drag. Engines come out whole (bolt-ons on); the ECU, the
  exhaust after the manifold and the cooling stay with the car. Rims and tires are items
  of their own, put together only at the tire shop. Springs, dampers, brakes and wheels
  are per corner (the left one counts for per-axle values). Doors are parts. Gearboxes
  are worked on by car workshops, not the engine shop.
- **Shops**: car workshops sell stock parts, fit any non-long-block part, new or
  brought. **Tuning shops only
  sell** ("You buy parts there (or win from events), go to the normal shop, they
  install"): a part bought goes into the trunk if it fits, else is held at the shop, or
  is shipped (free) to a parts-keeping shop the player picks. Tire shops do wheels and
  tires. The engine shop works only on long blocks (in the car or brought), sells their
  internals and keeps two engines for you. Repairs are new parts, except the engine
  shop's rebore. Assortments are per shop (the shops file). A new body part's colour is
  picked when buying it.
- **Used car dealers**, a **used parts shop** (buys and sells; new-part shops only
  sell), a **marketplace** (offers locked there; offered engines and cars show what
  they're built of). Parts sold to the used parts shop disappear.
- **Special rescue** for a car that can't drive: to a shop or a gas station.
- Crashes don't damage cars. Brakes, clutch and gearbox wear like engine and tires:
  worse before failing.
- Lent cars in events: your own car, trunk and all, comes back as it was.
- **The body is built of real pieces**: a missing bonnet shows the engine under it;
  upside down you see the silencer, cat or straight pipe.
- Cars look like real cars of their kind, from any era, with made-up names and no real
  badges.

### Items (`src/items.rs`, definitions in `catalogue/items.rs`)

- **The catalogue holds the factory's parts only** (user's decision; `docs/parts.md`), a
  tire in the usual sizes of its kind besides the factory's: what the trims and
  factory engines are built of, the
  gadgets (sensors, gauges, the laptop) and the "None" parts (`every_part_is_the_factorys`
  holds it). The physics of other hardware stays, so a part can come back as data: tests
  build it on `catalogue::with_every_variant` or with parts made for them
  (`catalogue::items::test_part`, `catalogue::with_parts`). The special fitting cases to come back are in the backlog.

- `PartDef` is a definition, `Item` a part owned, `Trim` a stock car's tree,
  `items::Assembly` a factory engine as the trims have it. `SlotDef::required` refuses
  nothing: it says which empty slots a new part or trim gets filled (`assemble`) and
  which the engine needs to run.
- **A car is a tree of mounted parts** (user's decision): what goes where is the mount,
  not rules beside it. A part goes into a slot iff `SlotDef::takes` it: its kind, and
  one of its `mounts` is the slot's (a part with none goes on any slot of its kind).
  Taking a part off takes what's on it. Mounts are made in `catalogue/items.rs`.
- **Engines sit on subframes** (user's decision): every shell has a required front
  subframe with a slot for engine mounts. Mounts are made for the families
  a chassis has from the factory and carry an engine of their family: a swap in play is
  between engines of one family (or the Harlow's two). A swap to another family is new
  mounts with the engine on them, in the tests alone for now.
- **The engine is the long block** (`Kind::LongBlock`, on the mounts). Its insides
  and head (`HEAD_SLOTS`) are engine shop work. A **transverse
  gearbox is on its bellhousing**, so it stays with its family and comes out with the
  engine (user's decision). The exhaust from the catalyst back, cooling, the
  intercooler and the diverter valve are the car's. An inline gearbox or
  transaxle hangs on the shell's "Gearbox" slot and stays on an engine swap; whether it
  bolts to the engine is `Catalogue::bolts` (the same bellhousing pattern;
  `items::drivetrain_misfit`). So a family whose gearboxes are all transverse can't
  drive lying along a car (`IMPOSSIBLE` in `every_swap_drives`).
- **The engine's insides** (user's decisions: nested block → crankshaft → connecting
  rods → pistons, the long block staying the top item; rods made for their crank;
  pistons made for their engine): `engine_parts` in `catalogue/items.rs`.
  `items::bores_mismatch` keeps an engine from running whose pistons aren't made for
  its block or aren't its oversize. Rod length isn't a part: `Parts::hardware` works it
  out from the crank.
- **The bridge**: the simulation and the shops use `CarBuild` + `Parts`.
  `Item::resolve` works them out of a tree (`CarSetup::car`), finding parts by kind
  wherever they hang; `items::assemble` puts a changed `CarBuild`/`Parts` back into a
  tree, keeping what they don't say. A shop's setting on the car (`CarSetup::changed`)
  assembles with `items::assemble_keeping`, so what the car lacks stays lacking.
- **Missing parts**: what can't exist is refused; anything else lacking or not going
  together only keeps the car from running (`items::engine_lacks`, `Parts::fitted`) or
  driving (`Driveline::driven`, its `problem` for hints). What's missing keeps the
  factory's figures in `Parts` and `CarBuild`. An engine that doesn't run has blank
  maps and keeps its tune; it weighs `car::lacking_mass`, never more than a whole one.
  Corners may lack any part (`items::corner_parts`; "Corners lacking parts" in "Cars").
  Tests: `sim/missing.rs`.
- Refused (`Item::fine` on the wire and in saves, `resolve`, `Bench`): a part in a slot
  that doesn't take it, values out of range, `items::engine_misfit`,
  `items::bay_problem`, `items::unmet_need`, `items::knuckle_misfit`, a welded part
  coming off. **Don't add refusals for what a car merely lacks.**
- `PartDef::absent` (the "None" turbo, intercooler, diverter valve) stands for
  nothing: put in when the part is taken off, never kept.
- **No order means anything** (`docs/parts.md`): what's special is said, not first: the
  start car (`Catalogue::start`, a trim), a chassis' base trim and the stock car with
  each engine (`Trim::base`, `Trim::stock`; `Catalogue::holds_together` checks there's one
  each, the base one with the chassis' base engine), what stands for none in an engine slot
  (`Slot::none`), what goes into a gearbox's empty slots (`SlotDef::stock`). Engine slots
  are known by their `Slot::role`; the constants the code uses for their places
  (`catalogue/parts.rs`) are checked against the roles as the slots are made.
- A factory car is its trim's tree (`items::trim_of`), always complete: the start car,
  showroom and lent cars, traffic. Only what players do to their cars leaves parts out.
- **Wear** is on items: `PartDef::wear` lists the kinds (`items::Wear`), whose values
  lie one after another in `Item::wear`, each `PartDef::wear_len` long; use
  `Item::wear_of`/`set_wear`. Pistons carry both piston wear and scuffing (user's
  decision). Scuffing and a tire's popped cords never come from mileage. The server
  puts a car's live damage on its parts and reads it back around every shop's work
  (`Condition::put_on`, `of_parts`, `stash::worked_out`), so a part taken off keeps its
  wear.
- **How worn, for people** is one wording everywhere (shops, dealers, trunks):
  `trade::wear_note` (counting what's fitted inside, so an engine with failed pistons
  says "a part failed"), `trade::condition` ("like new" when new), `trade::worn_name`.
  Every trunk, garage and held row shows it after the mass, red (`kit::Tone::Alarm`)
  when something failed (`trade::failed`); the trunk's Part screen has a Condition row.
- **Fixtures** (`catalogue/fixtures.rs`) hold reworks of the tree to the physics: a
  fingerprint of what every trim and a few changed cars give the simulation, and the
  same cars as saved before (`catalogue/testdata/saved`), which must keep loading as
  the fingerprint says. Where physics is meant to change, re-bless with
  `CAR_SIM_BLESS=1` and read the diff. After a change to the tree, fix `changed_cars`;
  the ignored `write_saved_cars` writes only cars with no file yet. The kept files are
  rewritten only when `saved.rs`'s version is bumped (delete them, run it).

### The Merrow

The open V10 roadster (`catalogue/merrow/chassis.ron`). Its power slides are caught
only **with traction control**; without, the test bot spins it
(`a_power_slide_can_be_caught`; see "Handling").

### The body in pieces (`body.rs`, `mechanicals.rs`)

Every chassis' body is a Blender model (`Body::model`; `body/model.rs`, see "Car
models"), drawn with a `Dress` (`items::dress`: the colour of the shell and of each
fitted body part): a piece is drawn if its part is fitted, add-ons only with what
they're on. **Until the game has the model, the body isn't drawn** (no stand-in, user's
decision); the wheels and mechanicals are, and `visuals` draws the car again when it
comes. A model is flat shaded unless its file gives a smoothing angle (see "Smooth
shading" in `tools/models/CLAUDE.md`). `mechanicals.rs` draws what's under the body from
the tree (`mechanicals::underside`: the triangles' lists, which `Body::shell` puts after
the body's in one mesh).
Read the reference's "The body in pieces" before changing either file.

### Panels and aero parts (`body/addons.rs`, `catalogue/panels.rs`)

- **A panel is a piece of its body's model**, made for that one shell, and its file says what it's
  `made` of (`Sheet`; a factory panel's mass is stated, as the shells' are what's left of the car's).
  - `like: "vireo.bonnet"`: the same shape in another sheet. It goes, looks, takes room and lets in air
    as that one, and weighs its mass times what the two sheets weigh a square metre
    (`Sheet::weighs`: guessed from what bonnets in each weigh).
  - `sport: true` on a bumper: it's drawn as its model's other make of it (the Tessel 2.0R's, user's
    decision: its own bumpers, side skirts and roof spoiler are products on the plain car's shell; see
    "Another make of the bumpers" in `tools/models/CLAUDE.md`). Its bumpers weigh so much less than the
    plain ones as its skirts weigh, so the car's mass is what it was.
- **A wing, splitter, canards, diffuser or bolt-on flare has no piece in a model**: the file has its
  `figures` (a flare its `arch`), and `catalogue/panels.rs` lays it along the edges and mounts measured
  off the body it's for (`edges` and the wing mounts in `space.ron`), found by the interface it goes on.
  So a new body moves them all by measuring it again; no part says where it is.
  - `Addon` (`PartDef::addon`, sent with the catalogue) is all there is of it: the game draws it
    (`Dress::addons`, into the body's own mesh: triangles, no draw call), the server checks its room, its
    weight and `Aero` follow from its size (`Addon::mass`, `Addon::air`: a finite wing's lift slope, the
    rest from what tests of such parts give on their area).
  - Its force is split over the axles by where it is, its drag's height too: a wing behind the rear axle
    lifts the front a little.
  - Factory spoilers, lips and wings stay pieces of the models with their stated `air`, so a factory
    car's sum is what it was to the bit.
- **Bolt-on flares** (`Panel::Flare`): on a stock front fender and on the shell's rear quarters, each
  side its own part; an axle has their room only with both (`items::wheel_room`). At the rear they don't
  add to welded ones, the wider counts.
- **A missing piece**: `Panel::missing_drag`, its weight off, what's under it seen; without the front
  bumper the radiator stands open (`items::openings`). A missing add-on costs nothing.
- Every aero part by figures, bolt-on flare and the carbon bonnet is a test's part (`testdata/parts/vireo`, the
  Shrike's swan neck wing); the factory has none.

### Seats and mirrors (`adjust.rs`)

- **A seat is the car's own, or a shell on a bracket made for the car** (`Kind::Seat`: `Front` in the car's
  place, `Shell` on the bracket). The stock seat goes in any car. The Harlow 5.0 Drift's buckets are such
  shells on the Harlow's bracket. A bracket alone holds nobody and draws nothing.
- `Does::Seat(Chair)`: how much lower than the car's own the driver is held, and how far it moves back and up;
  with a bracket, what both allow. Another seat moves the eyes and the driver's weight
  (`adjust::seat_lower`), a seat moved only the eyes (`CarSetup::eyes_moved`), so driving doesn't change with it.
  `CarSetup::eye` stays the design's: the dash, the cluster and the models' mirrors go by it.
- **Set from the driver's seat, not at a shop**: they're knobs of the parts (the seat's: on a bracket the shell's, so it's
  set the same in another car; each door mirror's; the interior mirror's on the chassis itself), saved
  with them. `ToServer::Adjust` changes the car as it drives (`adjust::refused` checks), no rebuild.

### Accounts and saving (`db.rs`, `net/accounts.rs`, `saved.rs`)

- `db.rs` (native only): sqlx `Any` over SQLite, MySQL/MariaDB and PostgreSQL.
  `MIGRATIONS` per dialect starts with the whole schema as of version `BASE`; **a
  schema change is a new entry after it, never an edit** (the dialects must end up
  alike, and MySQL/PostgreSQL only run in the ignored `on_another_database`). A
  database older than `BASE` or of a newer game is refused on opening (user's decision:
  no bringing older ones up to date).
- `saved.rs` reads one version only (`VERSION`): **a change of the tree's shape bumps
  it**, and a car saved in another version is refused (the player gets the start car,
  or none if they own others; a garage car or offer that doesn't read is left out). No
  converting of older versions (user's decision).
- What a saved car survives without a bump: a definition gone or renamed, or a variant
  of one, takes its item and what's in it; a part with no slot for it goes; a new required engine part slot in
  a long block gets the version's factory part and a new horn slot the chassis' base
  trim's horn (`fill_new_slots`); no other slot is filled (knuckles aren't), and a
  required slot saved empty stays empty. A stock diverter valve in a car with no turbo
  becomes "None" (`drop_idle_charge_parts`).
- Server: an account plays once per server, a name once (case-insensitive).
- A local server's one player: `--alone FILE` (`Accounts::alone`, an SQLite file;
  `tools/dev/run-local.sh` keeps it in `~/.local/share/car-sim/alone.db`).
- Read the reference's "Accounts and saving" before changing the lock or what is saved
  when.

### Garage park, trunks, owned things

- **Holds** (`cargo.rs`): `Chassis::hold`; `Grid::pack` packs afresh whenever the cargo
  changes, so nothing about places is sent. A place of a seat or bench counts only
  while its slot is empty, and an engine subframe's bay closes its length. What's
  carried is loaded where it lies (`cargo_load`).
- **Owned** (`owned.rs`, server `net/stash.rs`): `Owned` per `Peer` (garage cars and
  parts, parts held per shop), told as `ToClient::Owned`; `ToServer::Stash` acts by
  where the car stopped (`Peer::at_shop`). Buying a car parks the old one in the garage
  unless traded in. The server starts its copy of a car built anew where it's to go and
  says so (`Yours::moved`); the game then forgets its kept steps
  (`Prediction::forget`).
- **Only some shops keep parts** (user's decision): `ShopKind::keeps_parts` (the garage
  park, the shops that fit parts, the used parts shop, the marketplace). Elsewhere the
  server refuses unloading, loading and shipping (`stash::keeping`); parts held at a
  shop that doesn't keep parts go to the garage on joining
  (`Owned::send_home_from_shops_not_keeping`; a shop gone from the list keeps them).
- Garage park: `garage/park.rs`; `trunk.rs` is "Trunk and parts" in every parts-keeping
  shop's window and, view-only, in the central menu.
- **Special rescue**: `ToServer::Rescue`, `Shadow::special_rescue`, only for
  `Car::stranded`.

### Fitting at shops (`fitting.rs`, `garage/fit/`)

`fitting.rs` is shared: the server's rules and the game's previews. Works (`Work`) go
as `ToServer::Work`; the game builds the server's car once all its requests are
answered (`Connection::work`). Settings a shop shows on the car (alignment, paint, the
dyno's cams and tune) are works too (`shops::set`, see "Shops").

- A shop sells only what its `sells` lines in the shops file list (`Shop::sells`).
- **`Bench` does works in order on a copy, all or none.** Anything comes off but welded
  parts, so a swap goes a part at a time in any order, each step a car that maybe
  doesn't run or drive. `Bench::finish` checks the car and puts what came off into the
  trunk, else held at the shop, else thrown away (said).
- **Who does what is the slot's** (`SlotDef::craft`, one `items::Craft` each, by the kind it
  takes; which crafts a kind of shop fits is its file's: `fitting::fits_into`), never a rule by
  part. A shop's window lists the slots it works
  on, looking through parts it doesn't (`fitting::worked_on`). What's fitted to the old
  part moves into the new one's empty slots that the shop works on (`take_over`): only
  one that builds engines (`shops::Job::Engines`) moves everything, so only there does a bare
  block get the old one's head and bolt-ons.
- **What it costs** is `fitting::price`, by the shop's file (all 0 now): the server takes it with
  the works, or refuses them; the dialogs show it when it's more than nothing.
- **Tuning shops only sell** (user's decision): `fits_into` is false for them, so every
  `Fit` and `Remove` there is refused (`ShopKind::only_sells`); they sell with
  `Work::Buy` into the trunk, held, or shipped, for the slots a car workshop fits
  (`fitting::lists_into`). Car workshops fit anything brought, whoever sells it; their
  own new wares stay their stock parts.
- **Which one stays**: where the new part and the old both have something in a slot (a
  whole engine's gearbox and the car's), `Fit`'s `keep` says where the old one's stays
  (`fitting::choices`, with defaults: the car's gearbox stays when it bolts to the new
  engine). It covers only the new part's own slots and only a fit into one place.
- **A gearbox that came on a new part stays out** (`stays_out`) where the car has one
  of its own on the shell or the engine lies along the car. Two gearboxes fitted on
  purpose are still refused.
- **What a swap leaves to watch**: the ECU stays with the car on a whole-engine swap,
  so the new engine runs on the old one's maps until its own ECU is
  fitted. `engine.k20s` comes without a gearbox (the Skerry's is on the shell).
- **Every swap drives or is a known gap**: `fitting::tests::every_swap_drives` (a test
  per chassis; `every_chassis_is_here` keeps the list whole) swaps (`swaps::swapped`, the
  viewer's too) every factory engine
  of every family a chassis has mounts for (the tests' own too: the shipped ones are only for
  a car's own families) into its bay and checks it pulls away and
  that a Gerach shop sells every part. Pairs no gearbox makes drive are in
  `IMPOSSIBLE`, routes that stall pulling away in `STALLS`. A change that makes one
  drive or breaks another fails the test: update the lists (and the backlog).
- Tests fit at a car workshop selling `*` (helpers `fitting::with_part`, `supercharged`),
  standing for parts bought at a tuning shop and brought.

**Engine shop** (`shops/engine.ron`):
- Bores: `items::OVERSIZES`; a block's and its pistons' `variant` is the oversize step,
  which `Parts::bore` adds to the hardware's bore, so the maps change. `Work::Rebore`
  only goes bigger; new blocks come only with the stock bore.
- It holds few engines per player (its file's `engines_kept`, `ShopKind::room_for`).
- **The server bakes**: maps neither stock nor in `BakedMaps` wait in its queue ("One queue for all
  bakes" in `src/net/CLAUDE.md`). A car already driving goes on as it was
  (`Shadow::pending`), then is built anew and the player told; saved, parked or traded in
  meanwhile it's the car as changed (`Shadow::whole`).

### Parts with physics

- **Every part on the shell carries its own mass and counts only when fitted** (user's
  decision: a part not there weighs nothing). `Chassis::mass` is the bare shell's,
  without seats and every part on it. `car::hung_masses` sums the tree by group
  (`Hung`): a fitted group adds to the body as much as the factory's group weighs (the
  chassis' base trim, `items::factory_car`, found by kind, never by id), and what it
  weighs more or less at its own place (`car::hung_at`). So each chassis' base trim
  carries everything in its body, and trims that differ from it in such parts weigh
  differently. **Two tests hold this, keep both passing**:
  `factory_bodies_weigh_what_the_shells_did` and the fixtures' fingerprint. Counted
  elsewhere: seats, knuckles with what's on them (the brakes too, unsprung), the engine (`built_mass`), the
  gearbox (its own mass and its differential's). Traffic weighs the factory car (`car::factory_body`). The engine parts'
  masses are placeholders per slot.
- What else must hold: aero is `Does::Body` with an `Aero`, scaled by ride height and
  pitch (`CarSetup::downforce`), and a missing piece adds `Panel::missing_drag`;
  `BrakeState` is in the `Corner` snapshot; `Condition`
  carries pads, clutch, gears and shafts (`Car::place` keeps them, `rebuilt` for the
  same parts).
- **The track is the subframes'** (`items::track`): the chassis' `track`, wider by what
  the fitted front and rear subframe add (`wider` in `Does::FrontSubframe` and
  `Does::RearSubframe`; an engine subframe adds nothing). `CarSetup::track` is what the
  bars' leverage, the hull and the drawn drive shafts go by (the linkages by `items::arms_track`): for a built
  car never read `Chassis::track`, which is what the body model and traffic are built
  on.
- **Superchargers** (user's decision): the centrifugal one is universal, on the block's
  slot (`catalogue::SUPERCHARGER_SLOT`; the K20S's), the same size on any engine, as a turbo. The
  **Roots blower replaces the intake**: the blower manifold (`catalogue::BLOWER_MANIFOLD`
  in the intake manifold's slot) carries the throttle body, the injectors and the
  blower's slot (`catalogue::ROOTS_BLOWER`). So a blower and a normal intake can't both
  be there, and the manifold without its blower leaves the engine dead. No factory
  engine has one, so the catalogue makes neither (tests: `sim/blown.rs`). Not in the
  maps' fingerprint (no bake). Read the reference's
  "Superchargers" before changing how a kit is scaled.
- **Forced induction's parts are separate** (user's decision: a turbo fitted is just a
  turbo; the intercooler and the diverter valve are fitted on their own): a factory
  engine without a turbo has "None" in both slots (its block's file lists neither), so a turbo or supercharger put on it
  runs without either until they're fitted. Tests' turbo engines: `Parts::fit_turbo`.
  A vented diverter valve isn't in the fingerprint either.
- **Intercoolers and radiators are the same on any engine** (user's decision), sized
  absolutely, and the car's: they stay on
  an engine swap, and `Parts::is_factory` ignores the radiator and the exhaust after
  the manifold, so a trim's freer exhaust leaves its engine the
  factory's.
- **The fuel system** (`physics/fuel.rs`): a tank is made for its shell (`<car>/fuel-tank.ron`: its
  litres, its slosh, its box, which is what's drawn and checked), a pump goes in any tank.
  `items::fuel_parts` reads them. The chassis' file names the tank it left the factory with
  (`Chassis::tank`: what springs, tires and brakes are matched to); what a car has is
  `CarSetup::tank`, without litres where there's none, so go by `Tank::share`, not a division.
  - Without a tank or its pump the engine lacks a part (`items::engine_lacks`), and the shop says so.
    Taken off, a tank's fuel is gone; a new one comes with a few litres (`Car::rebuilt`).
  - Every trim's pump has flow to spare as its boost overshoots too
    (`factory_pumps_have_flow_to_spare`): one that hadn't would change how its car drives. A changed
    pump, boost or engine wants that test.
- **Cooling** (`physics/cooling.rs`; what it does in a car is `items::cooling`, resolved into
  `Parts::cooling`): a radiator and an intercooler are cores (width, height, thickness; a pair is
  one part), the radiator with its fans on its back.
  - **A radiator's part changes nothing on the bench**: only in a car does it get air. The openings
    (`items::openings`) are the front bumper's and the bonnet's (`Aero::openings`, in their
    files), or the shell's own (`Chassis::cooling`), and free area, not the grille's outline. More
    open than the factory's drags more (`items::openings_drag`).
  - What a core lets through goes against its opening, a front-mount intercooler's core ahead of
    the radiator covering part of it. The figures come out rounded (the area to 50 cm², the share
    to a hundredth, the fans' air to a cm/s): the factory's cores and fans were found so that each
    trim cools to the bit as it did, and a radiator weighs what its size says
    (`radiators_weigh_and_take_room_by_their_size`). A trim's radiator and fans weigh as much
    together as its chassis' other trims', or its body does no longer.
  - **An intercooler works by its layout's opening** (`cooling::Layout`): the front's, the bonnet's
    scoop, the corners'. A shell takes the layouts it says a place for; `items::cooling_misfit`
    refuses others, and fans bigger than the core.
  - Without fans a car overheats standing only; without a radiator its engine runs, and overheats
    ("None" goes into the slot, as for the intercooler).
  - The room they take, and the radiator support and crash bar round it, are `geometry/cooling.rs`'s,
    and what's drawn. Tests: `sim/cooling.rs`; `cooling_of_the_trims` (ignored) prints every trim's
    temperatures.
- **Knuckles, hubs, wheels** (user's decision: each car's own, no others): each corner of the
  shell has a knuckle (a rear one is called a hub carrier and doesn't steer), in it a hub, on
  that the wheel (`items::corner_parts`). What's off takes what's on it along; another knuckle
  or hub takes the old one's over (a wheel only if it bolts on), so swaps keep the wheels.
  - `Does::Knuckle` has a front one's steering lock and Ackermann (`items::steering`), absolute;
    `Chassis::max_steer` and `Chassis::ackermann` are the base trim's, standing in without any. A
    mixed front pair doesn't make a car, so the window fits them only as a pair. The Harlow 5.0
    Drift's modified ones steer parallel, as drift knuckles do. See "Handling".
  - `Does::Hub` has the bolt pattern (the wheel's slot's mount), its centre and its face. A rim
    is drilled for one pattern, with an offset and a bore (`wheels::Rim`): `Rim::misbolt` says
    why it doesn't go on, which `Bench::finish` refuses where it's new and a trim is refused for.
    The Pipit 1.6 R4 has five-stud hubs, the 1.5 four-stud ones.
  - **Where a wheel sits** is the hub's face less its offset (`wheels::out`). `Chassis::track` is
    with the factory's (`Chassis::offset`), so all trims of a chassis need the same sum
    (`offset_moves_the_wheel_out_of_the_same_arms`); other ones move the wheel on the same arms
    (`items::wheels_out`): the track and the scrub radius follow.
  - `Chassis::arms` is what the arms and shafts add to a corner's unsprung mass.
  - A slot's name in a corner says which: "Wheel, front left" (`items::slot_name`).
- **Brakes** (`physics/brakes.rs`: what each part's figures mean, and `Brake::of`, what they come
  to; a folder for each brake: `vireo/brake/front-vented/caliper.ron`, `disc.ron`, `pads.ron`;
  every car's own, no others): the caliper is on the knuckle (its front or rear mount), the pads
  in it (a mount for each caliper), the disc on the hub under the wheel, on the hub's bolts. A
  drum is a disc, its backing plate a caliper, its shoes pads (`Acts::Drum`, `Cast::Drum`). The
  master cylinder and the booster are on the shell, and where a car has them a proportioning
  valve and an axle's ducts.
  - A caliper goes over discs of one size, a disc over a hub's centre no wider than its bore
    (`CornerParts::brake_misfit`): `Bench::finish` refuses what's new, a trim is refused for it.
    So a bigger brake goes on whole (the dialog's "Fit it with a new disc and pads",
    `fit::brake_set`), or once the old disc is off. Many cars share a bolt pattern: the shops list
    only discs some caliper for that corner takes (`items::disc_for`).
  - **The torque, the balance, the heat and the cooling are worked out, never stated**: the pedal
    (`brakes::PEDAL`) through the booster over the master cylinder's area is the pressure
    (`items::brake_pressures`; the rears get the share the master cylinder's own valve lets
    through), times the pistons' area, the pads' friction and how far out they press. The figures
    come out to the newton metre, the heat to ten J/K and the cooling to a tenth: the factory's
    were found so (thickness and piston to a tenth of a mm, the friction to three places) that
    every trim brakes to the bit as it did when its brakes were one part. A change of one shows
    in the fixtures' fingerprint.
  - A corner brakes with all three of its parts. Without a master cylinder the pedal does
    nothing, the handbrake still holds; without the booster the foot presses alone. An axle's
    figures are its left brake's, as its wheel's. Tests: `a_brakes_parts_go_together`,
    `sim/missing.rs`.
  - **The balance is set only with a valve** (user's decision): the knob is the valve's
    (`Kind::BrakeValve`, `CarBuild::brake_balance`, none without one), so without it neither the
    alignment shop shows it nor the server has anything to set
    (`the_brakes_balance_needs_a_valve`). It moves the share of the braking, none of it lost. The
    brakes' force can't be set at all: it's the parts'. From the factory only the Skerry has one, a
    race car's balance bar, which goes on no other car; the valve for the others, and ducts
    (`Does::BrakeDucts`: more of the air driving moves), are the tests'.
  - The disc's inertia isn't its own yet: it's in `wheels::HUB_INERTIA`'s share of the hub's
    mass.
- **Springs and dampers** (`physics/springs.rs`: what a file's figures mean, and `rest_length`):
  - **Every car's own, front and rear, each trim's a size of its own** (`vireo/spring/front.ron`,
    `damper/front-sport.ron`): a spring's size is its rate and free length, a damper's its damping. A
    spring without an interface is a coilover's (`coilover-spring/`), for any damper with a threaded
    body of its inner diameter (`Damper::thread`), whose knob is the perch (`items::PERCH`).
    `Damper::misfit` says why one doesn't go on the other: refused at a shop where it's new, and for
    a trim; the shops list coilover springs only where some damper takes them (`items::spring_for`).
  - **The ride height is nowhere stated**: it's where the springs hold the car's weight
    (`AxleSetup::stand`, "Cars"), so an engine swapped in, a trim's springs on another or parts left
    out move it. The factory's free lengths were found so that every trim gives the simulation what
    it did when springs were tuned to the weight, to the bit; **a change of a car's mass wants its
    springs' `rate` and `free` and its dampers' sizes again** (the fixtures' fingerprint shows it:
    `AxleSetup::rest_for` gives the length for a height).
  - A leaf's free length is its camber (the Corwin's rear). `Spring::turns` follow from the rate.
  - A trim of another height doesn't take its camber along: camber and toe are the upright's knobs
    (`items::knuckle_knobs`), a coilover's perch and clicks its damper's.
- **Alignment has the chassis' own range** (user's decision): `Chassis::cambers` and `toes`; a live
  axle's is nothing. Camber and caster plates (`TopMounts` in place of the rubber ones, the Harlow's
  alone) add to it (`chassis::Plates`, `CarBuild::camber_range`, `caster_range`). The server holds
  every car it reads to it (`CarSpec`), and a part taken off brings the alignment back within
  (`Bench::finish`). The screen's spec is the camber the trim with those dampers left the factory
  with (`items::factory_camber`).
- **Anti-roll bars** are made for an axle in the sizes its trims have; an axle without one has an
  empty slot (the Corwin's rear), not a bar called none.
- **Needs/provides** (tags; `items::unmet_need`, `fitting::needs_missing`): phasers
  and switching cams need `OVERHEAD_CAMS`, a prop shaft `TUNNEL`. `BONNET_CUT_OUT` is
  provided by no bonnet at all (user's decision), and nothing in the catalogue needs it
  now.

### Trading (`trade.rs`, `net/trading.rs`, `dealers.rs`)

- Money changes only on the server (`Peer::pay`; with an account in one transaction
  with the belongings, never below 0); cents everywhere (`euros` formats). A test
  checks that the `accounts.money` column default equals `START_MONEY`.
- Shop kinds `used`, `usedcars`, `market` (needs a database; guests buy, never offer).
  They are window-only shops (`dealers.rs`).
- While catalogue prices are 0, `new_value` is a guess per `Kind`, so free new parts
  sold to the used parts shop make money.
- Read the reference's "Trading" before changing the wallet or the marketplace.

## Exhausts

After the manifold or the turbo everything is the car's: five places (`Kind::Piping`, by `Stage`: front
pipe, catalyst, middle pipe, silencer, tailpipe), all on the car's `<car>.exhaust` mount, none required.
- **A part is pipes** (`physics::exhaust::Piping`, `catalogue/<car>/exhaust/<engine>/`): each a path
  in the body's frame, a bore at either end, how its ends are made (flange, V-band, slip, welded to the
  part's others, tip), maybe a body round it (a catalyst, resonator or silencer, with the area it
  flows) and sensors' bosses. What a part does follows from that, never from its place: a front pipe
  may have the catalyst in it. Two banks are two pipes in a part, with a crossover welded between.
- **They make a graph** (`exhaust::reduce`): what meets what follows from where the ends are, their
  bores and how they're made (`Apart` says why not). It's reduced as the car is built to a `Line`:
  areas, volume, each bank's share, where the gas leaves, the gaps. Nothing of it is in a step.
  The volume does nothing yet.
- **A gap** (a place empty, a part that doesn't meet): the gas leaves there, what's after it holds
  nothing up and quiets nothing; the engine runs, its turbo too.
- **Without a manifold** the engine runs on open ports (`Header::Open`, `End::Port`): each port is an outlet
  nothing meets. See "Open ports" in `src/physics/engine/CLAUDE.md`.
- **An engine swapped in** has its outlets elsewhere than the car's front pipe: it runs open there until
  a pipe is made for it at a fabrication shop.
- **Made of tube** (`physics::tubes`; user's decision: any shape, nothing rounded): one-of-a-kind
  headers and pipes are `Item`s of a definition a place or an engine family (`made.…`,
  `Does::MadePipe`, `Does::MadeHeader`, `PartDef::made`) with a `Shape` of their own, which is all they
  are: mass, size in a trunk, restriction, and a header's primaries (`Gathers`: the bake has their length
  and width as they are; the bends only count in `Line`). Nobody sells one: `Supply::Made` has the shape,
  at a shop with `Job::Tubes`.
  - `Shape::is_header`, `is_pipe` bound what's read off the wire or a save, before anything is worked
    out of it: a new figure goes in there too. Others get `Shape::reduced`.
  - What a tube isn't (a cat, a silencer, a mount for a turbo) stays a bought part.
  - A header holds only sensors its shape has bosses for.
- Factory parts are laid by a tool: "The exhaust" in `src/geometry/CLAUDE.md`. The layouts are guesses
  (`docs/backlog.md`). Others to try: `src/catalogue/testdata/parts/vireo/exhaust/`.

## Intakes

Up to the throttle the intake is the car's too: four places (`Stage::Filter`, `Inlet`, `Hot`, `Cold`, the
last two only filled with a compressor), on the car's `<car>.intake` mount, none required. They're the
exhaust's kind of part (`Piping`, "Exhausts"; `catalogue/<car>/intake/<engine>/`), made of tube the same way
(but for the filter: nobody bends one). The throttle body and the intake manifold are the engine's.
- **What's particular** (`physics::intake`): ends are couplers with clamps (a little out of line is all
  right: `End::play`), plastic clips or an open mouth; a filter is a body with an area and its clean
  side's volume, as wide as high it's a cone; bosses for the charge air's sensor and the boost line,
  and the flange a diverter valve sits on: without one there's none.
- **Reduced to a `Breath`** as the car is built, back from the throttle or the compressors: the area it
  all flows, the duct's volume, how much of it is the bay's air and how much unfiltered; and to a `Charge`
  from the compressors through the intercooler's cores to the throttle: what the pipes flow (counted
  into the intercooler's area by how it differs from the block's own `charge`), what they hold, where
  their joints let go. `EngineHardware::breathe` puts it into the figures the engine always ran on, so a
  factory car's are the block's to the bit.
- **Where a mouth breathes**: outside air near one of the car's `fresh` spots (`Chassis::fresh`: grille,
  arch, scoop; guesses), else the bay's (`intake::bay_warmth`).
- **Without a part** it runs on (`geometry::intake::gaps` says how): no filter, a little freer and
  unfiltered (nothing wears by it); no inlet pipe, on bay air; no charge pipe, or one off its joints,
  no boost (see "No boost" in `src/physics/engine/CLAUDE.md`). An engine swapped in, or a turbo put on
  one, needs its pipes made; so does injection in a carburettor's place (its throttle is wider).
- **A joint lets go** at a boost that goes by its bore (`COUPLER_HOLDS`, `CLIP_HOLDS`), more than half again
  over what any factory car overshoots to. The pipe is then off (`Wear::Coupler`, `Damage::popped`, the server's to
  say) until a shop puts it back (`Work::PutBack`) or it's another.
- Where the pipes run is laid by a tool ("The intake" in `src/geometry/CLAUDE.md`).

## Exhaust manifolds

**The manifold decides the layout; turbos sit in its mounts.** `Family::manifolds`
(`ManifoldDef`); `Parts::manifold` is its place in the family's. The manifold is an item
in the head's slot, turbos are items on its mounts.
- Rules (`items::engine_misfit`): every mount holds the same turbo with the same knobs,
  or none; no turbo with a supercharger. Turbos go on and come off every mount at once;
  another manifold takes them over only onto as many mounts.
- A factory manifold has turbo mounts only where the factory fits a turbo.
- One's `primaries` are drawn short or long against its family's usual ones
  (`Family::primaries`), and as thick as they're wide.
- **A primary's `bore`** (user's decision: the manifold's own figure) is what the bake takes the pipe's
  area from. The factory's have their engine's ports' to the last digit (`factory_primaries_are_as_wide_as_the_ports`
  prints it), so a head with other ports on the same manifold keeps the manifold's pipes; two engines of a
  family with other ports have a manifold each.
- **Turbos are the same on any engine** (user's decision), named by the compressor wheel. Too small a turbo for its engine creeps past its wastegate's boost
  and overspeeds (`twin_turbos_hold_boost_where_one_small_turbo_cannot`).
- The maps' fingerprint has the primaries' length and bore, the collector and `made`, not the branches.

### How a manifold is made

`hardware::Manifold::made` (`Made`: tubes, cast, cast in pairs; user's decision), in
the fingerprint and on the wire. It sets the reflection in `cycle.rs`; a cast
manifold's merge is also a live restriction (`Exhaust::resistance`, none while it feeds
a turbine), which needs no re-bake to tune.

## Cylinder heads

A head is an item (`Does::Head`) in the long block's slot: `Family::heads` (`HeadDef`),
each version's factory head its preset's. Any head of a family
fits any of its blocks. `HeadDef::fit` lays it over the block in `Parts::hardware`
before the parts: valve sizes stay what they are on its own bore, so a small engine's
head on a bigger block has small valves for it. The cams, springs, phasers and ports' work
are parts in it: a new head is bare, and takes over the old one's (so it keeps those cams).
Head work is the engine shop's; the
manifolds on it are workshops'.
- Each factory engine's breathing is tuned by its head's `shroud` (second values where that
  isn't enough: the cams' lift, the valves, the runners). The F47's large shroud is deliberate: the model can't hold a
  sixties V8 back otherwise.

## Gadgets: sensors, gauges, the laptop

`Kind::Gadget`, `Does::Nothing`: things the game shows but the simulation doesn't know.
Only their masses count, and no factory car has one, so they aren't in the fixtures'
fingerprint. Every chassis has optional slots for them (every chassis' file).
`items::Gadgets::of` says what a car has; the HUD (`hud::instruments`) shows each gauge
only when fitted, and the λ gauge, knock light and EGT gauge also need the wideband
sensor, the knock sensor and the EGT probe (without the probe the EGT gauge reads a
dash; its lamp is the ECU's EGT protection). The laptop opens the ECU tuning while driving (`laptop.rs`, see "Menus").

## Horns

User's decisions: a horn slot on every car but the race car (the Skerry), several
kinds, each stock car with one (some sharing), others swapped in; their names and
numbers are assumptions.
- `Does::Horn` with an `items::Horn` (how each sounds: "Audio"); each car's stock one is
  `Car::horn` (its part's id). The slot is the shell's last, required (so filled in trims
  and saved cars from before it) but may be empty: then the button does nothing. Any horn
  fits.
- `Horn::of` reads the shell's slot, for the own car and for every other from its
  `Looks`; traffic honks with its chassis' stock horn.
- `Chassis::mass` is less the stock horn's: the fitted horn carries its mass.

## Sound deadening

User's decisions: removable on every road car (not the Skerry), to save weight; it
changes what's heard in the cabin; a light one as well as the full one, the Shrike R
leaving the factory with the light one, made only where a trim has it.
Its numbers are assumptions.
- `Kind::Deadening`, `Does::Deadening` with its share of the full lining, made per
  chassis (`<id>.sound-deadening` and `<id>.sound-deadening.light`),
  in a required slot after the horn, so trims and cars saved before it have it (the
  chassis' base trim's); taken out, a car is saved with it empty and stays so.
- The full one's mass was set by the shell's floor and insulation (bigger and quieter
  shells carry more; the rule is at `files::SoundDeadening`), the light one's is its share
  of it, and the files state both; `Chassis::mass` is without it: the fitted one carries its
  mass. It hangs at the shell's centre.
- `CarBuild::deadening` (on the wire) is the share fitted: the cabin keeps `BARE` of the
  shell's `Chassis::insulation` without any, and that share of the rest (see "Inside
  and outside" in `src/audio/CLAUDE.md`).
- Car workshops sell them (the shops file).

## Suspension bushings

A part chosen by Claude: a set made for each road car
(the Skerry's arms are on rod ends: no slot). Its numbers are assumptions.
- `Kind::Bushings`, `Does::Bushings` with a factor on all the chassis' compliance (see
  "Bushings" in "Cars"): the factory's rubber is 1 on every car (`vireo/bushings.ron`). `CarSetup`
  scales the chassis' figures by `items::bushing_give` (1 without any: an empty slot gives as
  rubber); `stiffer_bushings_give_less` holds it with a set made for the test.
- In a required slot on the shell after the sound deadening. Weighs nothing (in the arms' mass).
- Car workshops sell them (the shops file).

## Top mounts, camber and caster plates

- `Kind::TopMounts` in a required slot on every road car's shell, the front's pair: rubber
  (`Does::TopMounts` with nothing), or camber and caster plates (`chassis::Plates`): how much
  further in and out than the chassis' own adjusters the camber goes, and how far the caster can be
  set from the chassis' (their knob, `CarBuild::caster`; "Caster" in "Cars"), set at alignment shops.
- **Each car's own** (user's decision): only the Harlow has plates, the 5.0 Drift's, as heavy as its
  rubber ones. Empty, nothing changes but their mass.
- Taken off at a workshop, the alignment comes back within the chassis' (`Bench::finish`
  clamps it for any shop but the alignment shop, which refuses what's out of range).
- Car workshops and tuning shops sell them (the shops file).

## Adjustable dampers

The Harlow Drift's coilovers (`springs::Damper::clicks`, chosen by Claude) are set in clicks, bump
and rebound each, at alignment shops; their valving and the clicks' numbers are assumptions.
- Such a damper has the knobs "Bump" and "Rebound" (`items::damper_knobs`), in `chassis::CLICKS`
  from the valving as made (0), each click `chassis::DAMPER_CLICK` on that way's rate.
  `CarBuild::dampers` per axle (none: not adjustable; `click_range`), the axle's first damper's
  knobs, rounded to whole clicks; checked by the server as any knob and in `CarSpec`'s settings. Not
  on the wire (others don't need it).

## Instrument clusters

User's decisions: the cockpit's cluster is a part; one standard size and mounting, so any
cluster fits any car; it reads the car's standard signals (rpm, road speed, the
indicators) whatever the engine; it shows only the rev counter, the speedometer and the
indicator arrows (the HUD has the rest); km/h only; its scales are its own: the factory
one matches its trim, and an engine swapped in keeps it (a stale red band, the needle
stopping at the scale's end); a look per car, trims with other scales other parts of it;
the Corwin a late-sixties design of its own, the Vireo an early-nineties one, the Shrike
a sports car's with a large rev counter in the middle, the other cars a plain standard
one until they're remade; the HUD stays neutral (`hud.rs` reads the engine, never the cluster).
A programmable digital cluster is for later (the backlog).
- `cluster.rs`: `Cluster` (`Does::Cluster`, on the wire in `catalogue/wire.rs`): the
  speedometer's top, the rev counter's top and the red band's start, and its `Look`
  (an enum: `Look::Dials` now, a digital one would be another variant), drawn by
  `cockpit.rs` (see "The game draws the interior" in `tools/models/CLAUDE.md`).
  `Cluster::of` finds the fitted one; its readings stop at the scale's ends.
- `Kind::Cluster` in a required slot, the shell's last (every chassis', the Skerry's
  too), no mount. Car workshops fit it (the slot's default trades) and sell every
  cluster (`cluster.*`); tuning shops none. Weighs nothing (in the dashboard's mass, as
  the bushings' in the arms), so no factory car changed by a bit.
- A design is a file in `catalogue/dials/` (`Dials`: each dial has its own place and
  size, so twin dials and a large centre rev counter with a smaller speedometer are both
  just data); a cluster is a product naming its dials with its scales, one per design and
  scales the trims have (`cluster/<design>/<speedo>-<revs>-<red>.ron`; trims alike share
  one). A remade car gets a design of its own there.
- **The scales** (`factory_clusters_read_their_trims`, which measures every trim's top
  speed): the speedometer goes to the first 20 km/h at or above the trim's top speed (a
  change that moves a top speed across one fails the test: another cluster), the rev
  counter and its red band follow the factory engine's redline (`cluster::rev_top`,
  `cluster::red_from`).
- Saved cars from before it: the empty required slot gets the factory cluster of the
  chassis' trim nearest the car (`Cluster::factory_for`: its engine version first, then
  the most parts on the shell alike; `fill_slots_in`).

## ECUs

`Catalogue::ecus` (`EcuDef`, `EcuModel`), `ecu/*.ron`: what each can do. A factory one says
the engine it's `tuned_for`, and is only flashed at a dyno; programmable ones are only the tests'
(`testdata/parts/ecu`): no car can have one now. A stock ECU's tune is made from the baked
maps of the factory build when the catalogue is made (`engines::ecus`): the catalogue
carries it, so the web client needn't bake.
- **A factory ECU runs its own tune on whatever engine** until it's flashed (`Work::Tune` at a
  dyno). The tune, with every table in it, is the car's (`CarSpec::ecu`), not the box's (user's
  decision: tunes are a lot of data, and an account's cars are easier to limit than its ECUs):
  another ECU fitted, a factory one comes with its own maps, so a flash is lost with the box taken
  off. A carburettor has no maps (`Work::Tune` on it is refused). An ECU firing fewer cylinders than the engine has
  leaves it dead. `Parts::is_factory` ignores the ECU.
- Programmable ECUs record logs (see "ECU logs"); stock ECUs and carburettors don't.
- **Injectors** are made for a family's rail (`docs/parts.md`, "Fuel system"; the tests' sets go on
  any), each factory version with the set nearest its need: held open about 80 % of the time where it
  burns the most fuel flat out. A stock ECU thinks its version's set is fitted until it's
  flashed; a programmable one's factory tune (`Ecu::calibrated`) takes what's fitted. Fitting new
  injectors keeps the tune (the ECU isn't told). See "Engine model".
- **Direct injection** (`Head::direct` in a head's file; the slots `DIRECT_INJECTORS` and
  `HIGH_PRESSURE_PUMP` are only on such a head): the T16T, D23T, H50 and the S engines. Its
  injectors are a kind of their own, made for a family like the port ones; its pump runs off the cam.
  Port injectors go in a manifold with bosses for them (`IntakeManifold::bosses`): the factory
  manifolds of these engines have none, so there's no slot for port ones either. Fitting a head or
  a manifold without the slot leaves the "None" part there, and
  `items::engine_lacks` says why it can't run: no injectors, no pump, an ECU that doesn't drive
  what's there (`EcuModel::injection`), no place for injectors at all. Direct injection can't be
  taken out of a head. A manifold with bosses, an ECU for both kinds and port sets for these
  engines are the tests' own. Shops selling an engine family's injectors sell its direct ones and
  pumps too.
- **Knock sensors**: from the factory on all but the 8-valve B series, the N16, the R80 and
  the F47; their stock ECUs have `EcuModel::knock`, the programmable ones too.
- **Intake pressure sensors** (`MAP_SENSOR`, on the block, `map-sensor/*.ron`; tuning shops sell
  the factory's): a 1 bar one on the engines that draw their air, a 2.5 bar one on the boosted
  ones, whose range has a good margin over their boost with its overshoot; the F47's carburettor
  has none. A sensor swapped isn't told to the ECU: a dyno (or the laptop) does. See "Engine
  model".
- **Boost control solenoids** (`BOOST_CONTROL`, on the block, needs a turbo): the B16T
  has one (`boost-control/*.ron`), its ECU and the programmable ones drive it (`EcuModel::boost`).
- **Flex fuel sensors** (`FLEX_SENSOR`, on the block, in its fuel line): for an ECU that reads one
  (`EcuModel::flex`; "Flex fuel" in `src/physics/engine/CLAUDE.md`): the B16T's (which has the
  sensor, `flex-sensor/*.ron`) and the programmable ones.
- **EGT probes** (`EGT_PROBE`, on the exhaust manifold after its lambda sensor, so it
  comes off with it; tuning shops sell them): no factory engine has one. The turbo
  engines' stock ECUs and the programmable ones have `EcuModel::egt`: with a probe they
  protect the turbine (`EgtProtection`, see "Engine model").
- **Carburettors** (user's decision: the sixties engines' factory "ECU" is a
  carburettor and distributor, jets and advance set at the dyno, injection with a
  programmable ECU): `EcuModel::carburettor`, the F47's. Its knobs (`items::carburettor_knobs`) are `Parts::carburettor`, sent
  as knob works like the cams. Its tune is the injected engine's calibration:
  only its idle speed and rev limit count, and a programmable ECU fitted in its place
  starts from it.

## The cars and engines

The cars and the engine families are in their folders of `catalogue/`; their numbers are there
and in the tests that hold them (`src/catalogue/chassis.rs` for the cars), not here.

- **A new car** needs its folder (a chassis, its own parts, its trims: copy a car of its
  kind), its interfaces, its body model (`src/catalogue/models.rs`), and what is checked per
  car: the fixtures, `every_swap_drives`, the shops file. No code matches on a car's name.
- **Tests name the car they mean** (`CarSetup::named("vireo.1-6")`, `catalogue::car`,
  `catalogue::trim`), never its place.
- Index: Vireo (hatch; B family, the start car; the B16T in the 1.6 TX), Merrow (R80), Tessel, Aldine, Bothy
  (the K cars, front drive), Harlow (D23T, H50), Corwin (F47), Skerry (formula car;
  K20R, K20S), Linnet (roadster; N16), Pipit (small hatch; the T triples: T15, and
  the T16T in the all-wheel-drive 1.6 R4), Shrike (rear-engined 2+2; the S flat sixes:
  S36, S40, S37T). The D and H families share a bellhousing.
- **The hot trims leave the factory on sport tires and the sport suspension** (user's
  decision): the Merrow R80, the Vireo 1.6R, the Tessel 2.0R, the Harlow 5.0 (and its
  automatic; the Drift on coilovers), the Shrike 4.0 R and 3.7 TT, and the Pipit
  1.6 R4, which also has a freer silencer.
- One trim with each engine says it's the `stock` car with it (`Trim::stock`: what
  `items::trim_of` gives), and one of a chassis that it's its `base` (`items::base_trim`).
- Everything factory goes through `Parts::hardware` of the preset, not the block alone
  (the D23T's block is naturally aspirated; its preset fits the turbo).
- **The engines with direct injection** (T16T, D23T, H50, S36, S40, S37T) make what it gives them,
  never tuned by its knock term; the targets moved with it (user's decision). The turbo ones are
  still knock-limited at their torque peaks (more boost gains little), and a spring holds its boost
  to the top, so their boost is set between the planned torque and the planned power. The D23T's
  is also held by its automatic's tires, which are only rated for the speed it gets to. `the_pony_engines_make_their_numbers`,
  `the_triples_make_their_numbers` and `the_flat_sixes_make_their_numbers` hold what they make.
- **Triples** (`Layout::Inline3`): nothing in the engine, the ECUs, damage or the sound
  goes by a count of four; `mechanicals.rs` draws a four's long tubes and paired
  manifold as a 4-2-1 and any other count's as one merge.
- **The F47's and the N16's cams are abstract** (as the R80's): real figures made far
  too much torque. Don't "correct" them.
- Tests that break things with a turbo on the B16 use the B16R (`twin_cam_turbo`): the
  8-valve head doesn't breathe enough.
- The Vireo takes no AWD parts (user's decision).
- **The Vireo 1.6 TX** (user's wish: an "experimental" flex fuel trim; its figures Claude's): the B16T,
  mild on petrol and about a fifth stronger on E85, on the 1.6R's tires, brakes and suspension, with a
  clutch and a 5-speed of its own rated for E85's torque. Its injectors are sized for E85, so on petrol
  they're hardly half open. The gearbox's first gear is long: with a shorter one the wheels spin on E85,
  and driven without a clutch it shifts up and back down. Its turbo stands on the gearbox's side
  (`ExhaustManifold`'s `aside`): on the usual side the front strut is in its pipes' way.
  `the_flex_fuel_vireo_drives_well_on_any_mix` holds it.
- **Harlow**: accepted as they are (user's decisions): the 5.0 is lighter than the real
  car (no per-trim mass), and the test
  bot's 0–100 km/h times are about a second slower than the real cars'. Its brakes are
  its own: the hatch's made for its weight would be far too front-biased.
  - **The Drift's wide body** is parts on the 5.0's shell: wide fenders, rear flares, lip, skirts, diffuser
    and wing. None says what it does to the air, and the car weighs what it did, to the bit and at every
    place: its bumpers are carbon and its boot lid plastic by as much as lip, diffuser and wing weigh, the
    flares and skirts count nothing. Give one a downforce or a mass and the Drift's setup has to be
    tuned again (`drift_setups`).
  - **The 5.0 Drift** (user's wish; its setup Claude's, from `drift_setups`): the 5.0
    on its modified knuckles, coilovers on camber and caster plates
    (at the factory's caster) with its own camber (the trim's `settings`: the front's past the chassis' own, so the loaded outside front, which the caster leans out
    at opposite lock, stands about upright 40° into a drift), bucket seats, the 5.0's sport tires all
    round (street rears kicked out hardly sooner and oversteered on the road). Listed
    last, after the automatics, so the others keep their places.
- Half the traffic cars of a chassis with automatic trims (Harlow, Corwin) sound like
  automatics, by a bit of the driver's seed (user's decision; `Powertrain::automatic`).
- **Linnet** (name, engine family and closed pop-ups are the user's decisions): the
  pop-up lamps are drawn closed, so the head lights shine from the front lamps' clear
  parts, the model's only `HeadLamp` faces. Its factory pressures are what
  `factory_pressures_suit_the_tires` wants, not the real car's; the rear's at the high
  end of that, for a touch more understeer (user's decision). Its rear brake is held
  light so track springs and race tires don't lock it.
- **Pipit** (name, trims and the T family are the user's decisions): one three-door
  shell for both trims, the wide one (user's decision: no widebody fenders or welded flares to buy; the
  1.5 stands wider under it than it was planned, on the chassis' own `track`). The 1.5's has
  its floor tunnel's slot empty; the 1.6 R4 comes with it welded in and the
  wide-track subframes (`front-subframe/wide.ron`, `rear-subframe/wide.ron`), 15 mm wider still, the rear
  one on wishbones where the plain one has trailing arms. Its centre coupling is the reactive one, as the
  Bothy's.
  - Both trims have a roof spoiler: the 1.5's (`rear-spoiler/plain.ron`) does nothing to the air that
    isn't in the car's own figures, the R4's works.
  - The R4 drives to the bit as it did with the kit: its subframes weigh what fenders and flares did too,
    their `wider` makes the old track, `front_overhang`, `hull_overhang` and `hung_overhang` in its chassis keep where
    things are. Old cars' widebody fenders come back as the one fender (`REPLACED` in `saved.rs`); their
    flares go, the shell has them.
  - The R4 is lighter than the car it's modelled on: it weighs more than the 1.5 only
    by what its parts do (as the Harlow's trims). Accepted as it is unless the user
    says otherwise (the backlog).
- **Shrike** (user's decisions: a rear-engined flat-six 2+2 of a 911's kind with its
  own name, its body and lamps closely like the real one's, without its badges; the 3.6, the 4.0 R and the 3.7 TT;
  dual-clutch gearboxes, a manual only on the 3.6; the R and the TT wide, the TT
  all-wheel drive; no rear-wheel steering for now): one shell for
  every trim; the R and the TT come wide. Each trim
  weighs what its parts make it (as the Harlow's), so the R isn't the lightest. The 3.6
  is on sport tires with a limited slip (Claude's: without, it swung its tail far out
  lifting off), the hot trims also on the sport suspension. Its bay is the chassis' own, behind the rear axle
  (`place` "rear"), lengthwise, the transaxle ahead of the engine (`gearbox_at` <
  `engine_at`); only the flat six is low enough for it. The bonnet is the front trunk's
  lid (its slot's `name`), hung at the front axle (`car::hung_at`), the hatch the engine
  lid. Its wide rear subframe carries only drive shafts, as behind any transaxle.
  - **All-wheel drive from a rear transaxle** (the TT): the gearbox's transfer output
    through its centre coupling and a prop shaft forward (the floor has a factory
    tunnel) to a front axle drive and front drive shafts on the shell, slots only its
    shell has; `items::driveline`'s transaxle
    arm.
  - **The S series needs 98 RON** (user's decision): `Version::octane`, so its stock
    ECUs are calibrated for it and the cars come filled with it. Its only gearbox is the
    Shrike's, so swapping it anywhere else is a known gap (`S_PATTERN` in
    `every_swap_drives`).
  - The R leaves the factory with the light sound deadening (user's decision), the
    rear wing, without a splitter (it spun the car lifting off at speed).
  - **The R and the TT forgive as the 3.6 does** (the user's wish; their setup Claude's,
    from `sim/spins.rs`): on the wide trims the tires are staggered further than the
    3.6's (a narrower front, the widest rear there is), the large brakes put no more of
    the braking on the rears than the small ones, and the TT's centre coupling is the
    controlled one, pressed by the pedal but not pulled by the axles'
    speeds. Less stagger, more of the braking on the rears or the reactive coupling (which
    brakes the rears with the fronts) spin them turning in off the gas and lifting or
    braking in fast bends, though their steady balance is the 3.6's.
    Held by `the_wide_shrikes_forgive_a_person_as_the_3_6_does` (see "Handling").
- **Skerry** (user's decisions: a made-up F3-sized single-seater to show aerodynamics;
  a quick rack, `wheel_range`; a supercharged trim; the dog box sold at car workshops
  and tuning shops; no horn):
  - Its close-ratio gearbox isn't called sequential (user's decision), but its id stays
    `gearbox.k-6-speed-sequential-transaxle`, as saved cars have it.
  - Its body's slots are its own (a nose, wings on the shell, no doors or lid) and
    `Body::open_wheels` is on the wire: tests that want the body
    over the wheels, doors, a lid or a driver on the left take them into account.
  - **`Body::floor` must not go lower**: the collision box, which reaches out to the
    wheels, then meets the road as the car rolls and pumps energy into it.
  - Its body's roll inertia is a box as wide as the track (`CarSetup::new`): as wide
    as the tub, the car shook itself up standing still.
  - Its outline's `plan` and `width` are the sidepods' floor's: what wants the tub's
    width (the gas filler, the cabin's sound) has its own number.
  - Its radiators lie back under the pods' tops at the end of their ducts, the 2.0S's
    intercooler on its side in the left pod behind one (`CoolingPlaces::leans`,
    `side_leans`), the battery in the right one; the exhaust comes out of the engine
    cover's open end.
  - The rear wing's angle is `CarBuild::wing`; the front wing's lives only in the tree.
  - **Its aero balance sits behind its weight balance** (the rule for any winged car, see
    "Aero balance" in `src/sim/CLAUDE.md`): most of the downforce is the rear wing's and
    the diffuser's rear share.

## The chassis shop

Shop kind `chassis` (`shops/chassis.ron`): welds parts into the shell for good, bought
like any part and fitted only there. A welded slot (`SlotDef::welded`) takes a part
once: it's never taken off, swapped, sold or carried again, and takes the car's paint
(user's decision: no shell variants, so welded parts combine). Welded now: the floor
tunnel (the Pipit 1.6 R4's) and rear flares, made where a trim has them (the wide
Shrikes').
- **Arches** (user's wish: fenders limit the wheels): `items::wheel_room` is the
  shell's `Chassis::room` widened by the parts at the arches (`Does::Arch`): widebody
  fenders in front (the narrower of the two counts), welded flares at the rear.
  `Bench::finish` and the tire shop's sizes check every wheel against it: only the most an
  arch takes at all, less what a wider subframe or less offset moves the wheel out. What
  really goes on which wheel is measured by the server ("A wheel's room" in
  `src/geometry/CLAUDE.md`).
- They are drawn where the car's model has the pieces (`body::Dress`'s `wide` and
  `flares`; the Shrike's has): elsewhere a widebody fender is drawn as the stock one and
  flares not at all.

## Drivetrains made of parts

The drive is worked out from the tree (`items::driveline`; see "Cars"), from the flywheel to the
hubs, each part a product for what's beside it, all in the files:
- **Flywheel** (`b-series/flywheel/`): on its family's crank, its inertia with the crankshaft's; the
  clutch bolts to it (its family's mount; a clutch for two families, the Harlow's, names both).
- **Clutch** (`Kind::Clutch`; `clutch/`, `torque-converter/`, `clutch-pack/`): `catalogue::Clutch`,
  its disc's splines, its diameter, and what it does (`drivetrain::Coupler`: plates with the torque
  they pass, their facing and the slipping they take; a torque converter; a dual-clutch gearbox's
  two packs). Its capacity is its own, no factor on the gearbox's. Its mass is in the engine's.
- **Gearbox** (`gearbox/`): its ratios and, but for an inline one, its final drive (nothing in it but
  the differential and the centre coupling is a part yet: `docs/parts.md`), what it takes on the
  engine (`chassis::Shifts`, the input shaft's splines, the bellhousing's room), and what its drive
  shafts and its prop shaft go on by.
- **Axle drive** (`Kind::AxleDrive`, `harlow/rear-axle-drive.ron`): the final drive (its size) in a
  housing of its own, with the differential in it: in the rear subframe where the gearbox is
  elsewhere, on the shell for a rear transaxle's front axle. With all-wheel drive it's geared as the
  gearbox's own final drive, or it turns nothing (`driveline` says the axles would fight).
- **Differential** (`Does::Differential`, `drivetrain::Slip`: open, viscous, plates with preload,
  helical), made for one housing family's place: the K gearboxes', a car's axle drive's.
  The factory's limited slips are all viscous ones (`Differential::LIMITED_SLIP`), as the
  simulation had them; the other two kinds are for step 6.
- **Centre coupling**: one made for each AWD gearbox family. A new AWD gearbox comes without.
- **Shafts** (`physics/shafts.rs`): below.

What goes together:
- **What's made for each other by a mount** (a clutch and its flywheel, a differential and its
  housing, a shaft's outer end) is the slot's, as anywhere. **What meets across the tree** is worked
  out: `items::drivetrain_misfit` (bellhousing), `clutch_misfit` (a clutch or a converter, the
  splines, the diameter in the bellhousing), `shaft_misfits` (a shaft's inner end). None of them is
  refused: the car just doesn't drive, the tree says why, so a swap goes a part at a time in any
  order. A trim is refused for them.
- **`fitting::drive_set`** says what has to go on besides for a car to drive (a clutch, shafts,
  a differential), of what a shop sells: the dialog's "Fit it with a new clutch and prop shaft",
  and `swaps`.
- A whole engine leaves the car's clutch where its own doesn't go on the gearbox that stays (an
  automatic keeps its converter: `fitting::keep_clutch`).
- A piece missing on the way to an axle leaves it undriven; a prop shaft with nothing
  to turn it or nothing to drive turns nothing, and a car may drive no wheels. An automatic
  without its converter has a plain one's figures (`Gearbox::automatic`) and turns nothing.
- `CarBuild::final_drive` follows from the tree (`items::final_drive`): no setting.

## Drive shafts

`Does::DriveShafts` and `Does::PropShaft` say what their two ends go on (the gearbox's or the axle
drive's splines or flange, the hub's splines) and the torque each takes for good
(the files in the chassis' folder; only where the factory fits them).
`factory_cars_keep_their_shafts` holds that no factory car breaks its own.
`Driveline::shafts` puts the ratings into `EngineSetup::shafts`. Wear is
`Condition::shafts`: `Car::rebuilt` keeps it while it's the same part, `place` (R,
rescues) always, so a broken shaft stays broken until a workshop fits another.

## The rear-engine subframe

A rear subframe with an engine bay (`Does::EngineSubframe`) with slots for engine mounts
(the front subframe's) and drive shafts. The physics and drawing stay, but the catalogue
makes none now (it was a conversion for the hatchbacks: the backlog).
- **Where the engine is**: `items::engine_subframe` (fitted, even empty),
  `items::powertrain` (the subframe if it holds the engine, else the car),
  `items::rear_engine`. `resolve`, `driveline`, `car::hung_masses` and `mechanicals`
  look there. `CarBuild::rear_bay` is on the wire.
- Rules (`items::bay_problem`): one engine and one gearbox to a car, no rear bench with
  an engine subframe. Front drive shafts or a prop shaft left with the engine at the
  rear turn nothing.
