# Notes: Catalogue, owned cars and parts

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when
working in `src/catalogue/`; keep it up to date. Screenshot recipes: the `screenshots`
skill's `recipes.md`.

The details are in `src/catalogue/NOTES-reference.md`, one section each, to read before changing:
the files' format; panels and seats; how the parts' figures come about (cooling, brakes, springs,
exhausts, intakes); the small parts (horns, sound deadening, bushings, top mounts, dampers,
clusters); which engine has which ECU, sensors and injection; what was decided for each car ("The cars");
the drive's parts; trading, accounts and saving; the drawing of the body and what's under it;
superchargers. Also the ignored printers and the server binary's account options. The cars' and
engines' figures are in the files (`catalogue/`), not the notes.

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

`catalogue/` in the repo (`src/catalogue/files.rs` reads them, its header says which file is what;
`load.rs` makes the catalogue): RON, only the server parses it. The files are the only source; the
code makes just the `wheel` that holds a rim and a tire, and the "None"s. The fields are described
in `files.rs` and `files/`, the rest in the reference's "The files' format".

- **Where the server looks**: `--catalogue DIR`; else the packaged server's own
  (share/car-sim/catalogue beside its bin folder), `catalogue/` in the working directory, the
  source tree's. The NixOS module's `services.car-sim.catalogue` gives another. A change
  needs a restarted server, no compile. The race editor reads it too (its cars' size).
- **To look at it**: the catalogue viewer (`cargo run --bin catalogue`, `src/viewer/CLAUDE.md`)
  reads the files again as they change and says what fits where; its `--report` lists parts
  nothing has and places nothing's made for.
- **Ids** come from the path: `tire/street.ron` is `tire.street`. Neutral and
  descriptive, never a maker's or product's name; lower case, digits, dashes. A file may
  state its `id`, to be moved without its items changing. The shops file's `sells` lines
  and saved cars name them, so moving a file without that changes the game's data.
- **What's made for a chassis** is in a folder of its name (`vireo/brake/rear-drum/drum.ron`)
  and goes on the chassis' own mounts, declared in `interfaces/vireo.ron`; the chassis
  (`vireo/chassis.ron`) and its trims (`vireo/trim/1-6.ron`) are there too.
- **`paints/*.ron`**: the shops' colours are offered in the order they're listed in and come first in
  `Catalogue::paints`. Trims and saved cars name them by their ids.
- **`shops/*.ron`**: "Kinds of shop" in `src/garage/CLAUDE.md`. **`dials/*.ron`**: "Instrument
  clusters".
- **`geometry`**: where a part connects and the room it takes (checked, not sent):
  `src/geometry/CLAUDE.md`. A car's `space.ron` is made by `tools/models/space.py`, never by hand.
- **Makers**: one to a product and to a car (`Car::maker`), its id neutral
  (`cars-everyday`), its name inside, made up. Everything but the wheel and the "None"s has
  one (`everything_has_a_maker`).
- **Interfaces** (`files::Meets`): using one that isn't declared is an error. A product's
  `interfaces` become its `PartDef::mounts`.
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
    use for them: both sides of a car at once. Slots come in one order whatever the file's
    (`roles::on_shell`).
  - **A chassis**' factory engines and its paint follow from its trims (`chassis::factory`), the base
    trim's first. Its body model goes by name (`models.rs`, compiled in).
  - **A trim** lists a part for each place but the engine's own insides and bolt-ons, which
    come with the engine (named by its code): `"vireo.bonnet"`, or with its size
    `("tire.street", "185/60 R14")`. Whatever doesn't go together, or makes no car that runs and
    drives, refuses the catalogue with the trim's file and why (`trims::built`, `trims::problem`).
- **Engines** (`files/engines.rs`, made by `catalogue/engines.rs`): a family has a folder
  (`b-series/`), with what's made for it in a folder each kind.
  - **Every figure is one part's**, in its file, and absolute. Exceptions: the block's `exhaust`,
    `intake` and `radiator` are what an engine runs with out of a car, on the bench (in one the car's own
    pipes and cooling count); and a diverter valve is as big as its turbo's port (`Turbo::diverter`), as
    it stays with the car in a swap.
  - **What goes where follows from the figures** (`items::made_for`): a crankshaft into blocks of its
    `stroke`, rods onto cranks of theirs, pistons into bores of theirs. Turbos, superchargers,
    intercoolers, radiators and sensors go on any engine; exhaust pipes are made for a car with its engine.
  - Versions of a family share a part where every figure is the same; it's called after the
    first with it.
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

The game is about tuning every aspect of a car. What the sections below don't say:
- **Parts are items** you own (a catalogue definition and a condition), fitted to cars
  or carried. Body parts and most others are chassis-specific. A stock car is an assembly of
  part definitions, in trims (more than the engine); no generated stock parts. Catalogue entries
  are never meant to be removed (if one is, its items go, smoothly).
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
  weight); what's carried adds its mass where it lies. Shipping is the paid alternative (free
  for now).
- **Slots**: every slot is optional: no car is refused for what it lacks. Engines come out whole
  (bolt-ons on); the ECU, the exhaust after the manifold and the cooling stay with the car. Rims and
  tires are items of their own, put together only at the tire shop. Springs, dampers, brakes and wheels
  are per corner (the left one counts for per-axle values). Doors are parts. Gearboxes
  are worked on by car workshops, not the engine shop.
- **Shops**: car workshops sell stock parts, fit any non-long-block part, new or
  brought. **Tuning shops only sell**: a part bought goes into the trunk if it fits, else is held at
  the shop, or is shipped (free) to a parts-keeping shop the player picks. Tire shops do wheels and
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
- **No order means anything**: what's special is said, not first: the start car
  (`Catalogue::start`, a trim), a chassis' base trim and the stock car with each engine
  (`Trim::base`, `Trim::stock`: one each, `Catalogue::holds_together`), what stands for none in an engine
  slot (`Slot::none`), what goes into a gearbox's empty slots (`SlotDef::stock`). Engine slots are known by
  their `Slot::role`; the constants for their places (`catalogue/parts.rs`) are checked against the roles.
- A factory car is its trim's tree (`items::trim_of`), always complete: the start car,
  showroom and lent cars, traffic. Only what players do to their cars leaves parts out.
- **Wear** is on items: `PartDef::wear` lists the kinds, `Item::wear_of`/`set_wear` read and set them.
  Pistons carry both piston wear and scuffing (user's decision). Scuffing and a tire's popped cords
  never come from mileage. The server puts a car's live damage on its parts and reads it back around every
  shop's work (`Condition::put_on`, `of_parts`), so a part taken off keeps its wear.
- **How worn, for people** is one wording everywhere (shops, dealers, trunks): `trade::wear_note`,
  `trade::condition`, `trade::worn_name`, `trade::failed`.
- **Fixtures** (`catalogue/fixtures.rs`) hold reworks of the tree to the physics: a
  fingerprint of what every trim and a few changed cars give the simulation, and the
  same cars as saved before (`catalogue/testdata/saved`), which must keep loading as
  the fingerprint says. Where physics is meant to change, re-bless with
  `CAR_SIM_BLESS=1` and read the diff. After a change to the tree, fix `changed_cars`;
  the ignored `write_saved_cars` writes only cars with no file yet. The kept files are
  rewritten only when `saved.rs`'s version is bumped (delete them, run it).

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
  `made` of (`Sheet`), or that it's `like` another in another sheet. `sport: true` on a bumper: drawn as
  its model's other make of it (the Tessel 2.0R's, user's decision: its own bumpers, side skirts and roof
  spoiler are products on the plain car's shell).
- **A wing, splitter, canards, diffuser or bolt-on flare has no piece in a model** (`Addon`): the file has its
  `figures` (a flare its `arch`), and it's laid along the edges and mounts measured off the body it's for
  (`space.ron`). So a new body moves them all by measuring it again; no part says where it is. Their
  weight and `Aero` follow from their size, never stated.
- Factory spoilers, lips and wings stay pieces of the models with their stated `air`, so a factory
  car's sum is what it was to the bit.
- **Bolt-on flares** (`Panel::Flare`): each side its own part; an axle has their room only with both
  (`items::wheel_room`).
- **A missing piece**: `Panel::missing_drag`, its weight off, what's under it seen; without the front
  bumper the radiator stands open (`items::openings`). A missing add-on costs nothing.

### Seats and mirrors (`adjust.rs`)

- **A seat is the car's own, or a shell on a bracket made for the car** (`Kind::Seat`: `Front`, `Shell`).
  The stock seat goes in any car.
- Another seat moves the eyes and the driver's weight (`adjust::seat_lower`), a seat moved only the eyes
  (`CarSetup::eyes_moved`), so driving doesn't change with it. `CarSetup::eye` stays the design's: the
  dash, the cluster and the models' mirrors go by it.
- **Set from the driver's seat, not at a shop**: knobs of the parts, saved with them. `ToServer::Adjust`
  changes the car as it drives (`adjust::refused` checks), no rebuild.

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
- What a saved car survives without a bump: `saved.rs`'s header. A new required slot is filled
  (`fill_new_slots`) for an engine part in a long block, a horn, sound deadening, bushings, top mounts and
  the cluster; no other is (knuckles aren't), and a required slot saved empty stays empty.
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
  park, every shop that works on parts or sells them, the used parts shop, the marketplace). Elsewhere the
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
- **Which one stays**: where the new part and the old both have something in a slot, `Fit`'s `keep`
  says where the old one's stays (`fitting::choices`, with defaults: the car's gearbox stays when it bolts
  to the new engine). A gearbox that came on a new part stays out (`stays_out`) where the car has one of
  its own on the shell or the engine lies along the car; two gearboxes fitted on purpose are refused.
- A whole engine leaves the car's clutch where its own doesn't go on the gearbox that stays (an
  automatic keeps its converter: `fitting::keep_clutch`), and the car's ECU always.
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
  (`Shadow::pending`), then is built anew and the player told.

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
  gearbox (its own mass and its differential's). Traffic weighs the factory car, all of it (`car::factory_mass`). The engine parts'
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
  `Parts::cooling`): a radiator and an intercooler are cores, the radiator with its fans on its back.
  - **A radiator's part changes nothing on the bench**: only in a car does it get air, through the
    front bumper's and the bonnet's openings (`items::openings`) or the shell's own (`Chassis::cooling`).
  - The factory's cores and fans were found for the figures each trim cools by: a change of one shows
    in the fixtures' fingerprint. A trim's radiator and fans weigh as much together as its chassis' other trims', or its body does no longer.
  - An intercooler works by its layout's opening (`cooling::Layout`); a shell takes the layouts it says a
    place for (`items::cooling_misfit`).
  - The room they take is `geometry/cooling.rs`'s, and what's drawn. Tests: `sim/cooling.rs`;
    `cooling_of_the_trims` (ignored) prints every trim's temperatures.
- **Knuckles, hubs, wheels** (user's decision: each car's own, no others): each corner of the
  shell has a knuckle (a rear one is called a hub carrier and doesn't steer), in it a hub, on
  that the wheel (`items::corner_parts`). What's off takes what's on it along; another knuckle
  or hub takes the old one's over (a wheel only if it bolts on), so swaps keep the wheels.
  - Front knuckles have the steering lock and Ackermann (`items::steering`); a mixed front pair doesn't
    make a car, so the window fits them only as a pair (`items::knuckle_misfit`).
  - The hub has the bolt pattern; `Rim::misbolt` says why a rim doesn't go on.
  - **Where a wheel sits** is the hub's face less its offset (`wheels::out`). `Chassis::track` is
    with the factory's (`Chassis::offset`), so all trims of a chassis need the same sum
    (`offset_moves_the_wheel_out_of_the_same_arms`).
- **Brakes** (`physics/brakes.rs`; every car's own, no others): the caliper is on the knuckle, the pads
  in it, the disc on the hub under the wheel; the master cylinder, the booster and, where a car has them, a
  proportioning valve and an axle's ducts on the shell. A drum has the same parts (`Acts::Drum`).
  - A caliper goes over discs of one size (`CornerParts::brake_misfit`), so a bigger brake goes on whole
    (`fit::brake_set`). A corner brakes with all three of its parts.
  - **The torque, the balance, the heat and the cooling are worked out, never stated.** The factory's
    figures were found for each trim's braking: a change of one shows in the fixtures' fingerprint.
  - **The balance is set only with a valve** (user's decision): the knob is the valve's
    (`Kind::BrakeValve`, `CarBuild::brake_balance`; `the_brakes_balance_needs_a_valve`). The brakes'
    force can't be set at all: it's the parts'. From the factory only the Skerry has one.
- **Springs and dampers** (`physics/springs.rs`): every car's own, front and rear, each trim's a size of
  its own; a spring without an interface is a coilover's, for any damper of its inner diameter
  (`Damper::thread`, `Damper::misfit`).
  - **The ride height is nowhere stated**: it's where the springs hold the car's weight
    (`AxleSetup::stand`, "Cars"). **A change of a car's mass wants its springs' `rate` and `free` and
    its dampers' sizes again** (the fixtures' fingerprint shows it: the tests' `AxleSetup::rest_for` gives the
    length for a height).
  - Camber and toe are the upright's knobs (`items::knuckle_knobs`), a coilover's perch and clicks its
    damper's.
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
  also met by having no bonnet at all (user's decision); nothing in the catalogue needs it now.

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
- **A part is pipes** (`physics::exhaust::Piping`, `catalogue/<car>/exhaust/<engine>/`), and what it does
  follows from their ends, bores and bodies, never from its place.
- **They make a graph** (`exhaust::reduce`), reduced as the car is built to a `Line`; nothing of it is in a
  step. **A gap** (a place empty, a part that doesn't meet: `Apart`) lets the gas out there; the engine runs.
- **Without a manifold** the engine runs on open ports ("Open ports" in `src/physics/engine/CLAUDE.md`).
  An engine swapped in runs open until a pipe is made for it at a fabrication shop.
- **Made of tube** (`physics::tubes`; user's decision: any shape, nothing rounded): one-of-a-kind headers and
  pipes, `Item`s with a `Shape` of their own, never sold (`Supply::Made`, at a shop with `Job::Tubes`).
  **`Shape::is_header`, `is_pipe` bound what's read off the wire or a save, before anything is worked out
  of it: a new figure goes in there too.** What a tube isn't (a cat, a silencer, a turbo's mount) stays a
  bought part.
- Factory parts are laid by a tool, never by hand: "The exhaust" in `src/geometry/CLAUDE.md`. Others to
  try: `src/catalogue/testdata/parts/vireo/exhaust/`.

## Intakes

Up to the throttle the intake is the car's too: four places (`Stage::Filter`, `Inlet`, `Hot`, `Cold`, the
last two only filled with a compressor), on the car's `<car>.intake` mount, none required. They're the
exhaust's kind of part (`Piping`; `catalogue/<car>/intake/<engine>/`), made of tube the same way (but for the
filter). The throttle body and the intake manifold are the engine's.
- **Reduced as the car is built** to a `Breath` (what the engine breathes through) and a `Charge` (from
  the compressors to the throttle), which `EngineHardware::breathe` puts into the figures the engine
  always ran on, so a factory car's are the block's to the bit.
- **Without a part** it runs on (`geometry::intake::gaps` says how); without a charge pipe, or with one off its
  joints, there's no boost ("No boost" in `src/physics/engine/CLAUDE.md`).
- **A joint lets go** at a boost that goes by its bore (`COUPLER_HOLDS`, `CLIP_HOLDS`): the pipe is then off
  (`Wear::Coupler`, `Damage::popped`, the server's to say) until a shop puts it back (`Work::PutBack`) or it's
  another.
- Laid by a tool too ("The intake" in `src/geometry/CLAUDE.md`).

## Exhaust manifolds

**The manifold decides the layout; turbos sit in its mounts.** `Family::manifolds`
(`ManifoldDef`); `Parts::manifold` is its place in the family's. The manifold is an item
in the head's slot, turbos are items on its mounts.
- Rules (`items::engine_misfit`): every mount holds the same turbo with the same knobs,
  or none; no turbo with a supercharger. Turbos go on and come off every mount at once;
  another manifold takes them over only onto as many mounts.
- A factory manifold has turbo mounts only where the factory fits a turbo.
- **A primary's `bore`** (user's decision: the manifold's own figure) is what the bake takes the pipe's
  area from. The factory's have their engine's ports' to the last digit (`factory_primaries_are_as_wide_as_the_ports`
  prints it), so a head with other ports on the same manifold keeps the manifold's pipes; two engines of a
  family with other ports have a manifold each.
- **Turbos are the same on any engine** (user's decision), named by the compressor wheel.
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
Each factory engine's breathing is tuned by its head's `shroud` (second values where that isn't enough:
the cams' lift, the valves, the runners). The F47's large shroud is deliberate: the model can't hold a
sixties V8 back otherwise.

## Gadgets: sensors, gauges, the laptop

`Kind::Gadget`, `Does::Nothing`: things the game shows but the simulation doesn't know.
Only their masses count, and no factory car has one, so they aren't in the fixtures'
fingerprint. Every chassis has optional slots for them (every chassis' file).
`items::Gadgets::of` says what a car has; the HUD (`hud::instruments`) shows each gauge
only when fitted, and the λ gauge, knock light and EGT gauge also need the wideband
sensor, the knock sensor and the EGT probe (without the probe the EGT gauge reads a
dash; its lamp is the ECU's EGT protection). The laptop opens the ECU tuning while driving (`laptop.rs`, see "Menus").

## Horns, sound deadening, clusters and other small parts

Car workshops sell and fit them; the first four and the clusters have a required slot on the shell, which may
be left empty. Read a part's section in the reference before changing it.

- **Horns** (user's decisions: on every car but the race car, several kinds, any fits any car): `Does::Horn`;
  `Horn::of` reads the slot, for the own car and for every other from its `Looks`. Empty, the button does
  nothing.
- **Sound deadening** (user's decisions: removable on every road car, to save weight; heard in the cabin; a
  full one and a light one, made only where a trim has it): `Does::Deadening`, `CarBuild::deadening`.
- **Suspension bushings**: a set for each road car, a factor on the chassis' compliance
  (`items::bushing_give`; the factory's is 1).
- **Top mounts, camber and caster plates**: each car's own (user's decision); only the Harlow has plates.
  They add to the chassis' own range ("Alignment" above). Tuning shops sell them too.
- **Adjustable dampers** (the Harlow Drift's): clicks, bump and rebound each, at alignment shops
  (`springs::Damper::clicks`, `CarBuild::dampers`).
- **Instrument clusters** (`cluster.rs`, `src/cluster/`; user's decisions): one standard size and mounting, so
  any fits any car; km/h only; its scales are its own and match its trim, not the engine: one swapped in keeps
  it, stale red band and all. It may show more than revs, speed and arrows (gear, fuel, coolant, boost). The
  HUD stays neutral (`hud.rs` reads the engine, never the cluster). A look per car, wholly the server's: a list
  of generic blocks in a file of `dials/`, no code of a car's own in the game; how one is written is in the
  reference's "Instrument clusters". Which cluster a trim needs follows from its top speed and redline
  (`factory_clusters_read_their_trims`). The Corwin's (`chrome-twin`) stays as it looks.
- `Chassis::mass` is without the horn and the deadening (the fitted ones carry theirs); bushings and
  clusters weigh nothing (in the arms' and the dashboard's mass).
- **The rear-engine subframe** (`Does::EngineSubframe`): the physics and drawing stay, but the catalogue makes
  none now (the backlog). Where the engine is, is always asked of `items::engine_subframe`,
  `items::powertrain`, `items::rear_engine`; the rules are `items::bay_problem`'s.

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
- **Injectors** are made for a family's rail (the tests' sets go on any). A stock ECU thinks its version's
  set is fitted until it's flashed; a programmable one's factory tune (`Ecu::calibrated`) takes what's
  fitted. Fitting new injectors keeps the tune (the ECU isn't told). See "Engine model".
- **Direct injection** (`Head::direct` in a head's file; the slots `DIRECT_INJECTORS` and
  `HIGH_PRESSURE_PUMP` are only on such a head) can't be taken out of a head. Port injectors go in a manifold
  with bosses for them (`IntakeManifold::bosses`): the factory manifolds of those engines have none.
  `items::engine_lacks` says why an engine can't run on what's there.
- **Sensors and solenoids** (knock, intake pressure, boost control, flex fuel, EGT) do something only with
  an ECU that reads or drives them (`EcuModel`); a sensor swapped isn't told to the ECU: a dyno (or the
  laptop) does. Which engine has which: the reference's "ECUs: which engines have what".
- **Carburettors** (user's decision: the sixties engines' factory "ECU" is a carburettor and distributor,
  jets and advance set at the dyno, injection with a programmable ECU): `EcuModel::carburettor`, the F47's.
  Its tune is the injected engine's calibration: only its idle speed and rev limit count, and a
  programmable ECU fitted in its place starts from it.

## The cars and engines

The cars and the engine families are in their folders of `catalogue/`; their numbers are there
and in the tests that hold them (`src/catalogue/chassis.rs` for the cars), not here.

- **A new car** needs its folder (a chassis, its own parts, its trims: copy a car of its
  kind), its interfaces, its body model (`src/catalogue/models.rs`), and what is checked per
  car: the fixtures, `every_swap_drives`, the shops file. No code matches on a car's name.
- **Tests name the car they mean** (`CarSetup::named("vireo.1-6")`, `catalogue::car`,
  `catalogue::trim`), never its place.
- Index: Vireo (hatch; B family, the start car; the B16T in the 1.6 TX), Merrow (R80), Tessel, Aldine, Bothy
  (the K cars; front drive, a Bothy trim all four), Harlow (D23T, H50), Corwin (F47), Skerry (formula car;
  K20R, K20S), Linnet (roadster; N16), Pipit (small hatch; the T triples: T15, and
  the T16T in the all-wheel-drive 1.6 R4), Shrike (rear-engined 2+2; the S flat sixes:
  S36, S40, S37T). The D and H families share a bellhousing.
- **The hot trims leave the factory on sport tires and the sport suspension** (user's
  decision): the Merrow R80, the Vireo 1.6R (and the 1.6 TX), the Tessel 2.0R, the Harlow 5.0 (and its
  automatic; the Drift on coilovers), the Shrike 4.0 R and 3.7 TT, and the Pipit
  1.6 R4, which also has a freer silencer.
- One trim with each engine says it's the `stock` car with it (`Trim::stock`: what
  `items::trim_of` gives), and one of a chassis that it's its `base` (`items::base_trim`).
- Everything factory goes through `Parts::hardware` of the preset, not the block alone
  (the D23T's block is naturally aspirated; its preset fits the turbo).
- **What was decided for a car** is under its name in the reference's "The cars" (the Merrow, the Vireo 1.6
  TX, the Harlow and its Drift, the Linnet, the Pipit, the Shrike, the Skerry): **read it before changing
  the car**. What breaks from afar:
  - **`Body::floor` must not go lower** (the Skerry's): the collision box, which reaches out to the
    wheels, then meets the road as the car rolls and pumps energy into it.
  - **The Harlow Drift's and the wide Shrikes' setups are tuned** (`drift_setups`, `sim/spins.rs`): a mass, a
    downforce, tires, brakes or a coupling changed there wants them again. So none of the Drift's wide body's
    parts says what it does to the air, and together they change the car's weight nowhere.
  - The Skerry's gearbox keeps its id `gearbox.k-6-speed-sequential-transaxle`, as saved cars have it.
  - **The engines with direct injection make what it gives them, never tuned by its knock term**; the
    targets moved with it (user's decision).
- **Triples** (`Layout::Inline3`): nothing in the engine, the ECUs, damage or the sound
  goes by a count of four; `mechanicals.rs` draws a four's long tubes and paired
  manifold as a 4-2-1 and any other count's as one merge.
- **The F47's and the N16's cams are abstract** (as the R80's): real figures made far
  too much torque. Don't "correct" them.
- Tests that break things with a turbo on the B16 use the B16R (`twin_cam_turbo`): the
  8-valve head doesn't breathe enough.
- The Vireo takes no AWD parts (user's decision).
- Half the traffic cars of a chassis with automatic trims (Harlow, Corwin) sound like
  automatics, by a bit of the driver's seed (user's decision; `Powertrain::automatic`).

## The chassis shop

Shop kind `chassis` (`shops/chassis.ron`): welds parts into the shell for good, bought
like any part and fitted only there. A welded slot (`SlotDef::welded`) takes a part
once: it's never taken off, swapped, sold or carried again, and takes the car's paint
(user's decision: no shell variants, so welded parts combine). Welded now: the floor
tunnel (the Pipit 1.6 R4's) and rear flares, made where a trim has them (the wide
Shrikes' and the Harlow Drift's).
- **Arches** (user's wish: fenders limit the wheels): `items::wheel_room` is the
  shell's `Chassis::room` widened by the parts at the arches (`Does::Arch`): widebody
  fenders in front (the narrower of the two counts), welded flares at the rear.
  `Bench::finish` and the tire shop's sizes check every wheel against it: only the most an
  arch takes at all, less what a wider subframe or less offset moves the wheel out. What
  really goes on which wheel is measured by the server ("A wheel's room" in
  `src/geometry/CLAUDE.md`).
- They are drawn where the car's model has the pieces (`body::Dress`'s `wide` and
  `flares`; "Widebody pieces" in `tools/models/CLAUDE.md`): elsewhere a widebody fender is drawn as the stock one and
  flares not at all.

## Drivetrains made of parts

The drive is worked out from the tree (`items::driveline`; see "Cars"), from the flywheel to the
hubs, each part a product for what's beside it, all in the files (each kind: the reference's "The drive's
parts"). An axle drive with all-wheel drive is geared as the gearbox's own final drive, or it turns nothing.
A new all-wheel-drive gearbox comes without its centre coupling.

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
- A piece missing on the way to an axle leaves it undriven; a prop shaft with nothing
  to turn it or nothing to drive turns nothing, and a car may drive no wheels. An automatic
  without its converter has a plain one's figures (`Gearbox::automatic`) and turns nothing.
- `CarBuild::final_drive` follows from the tree (`items::final_drive`): no setting.
- **Drive shafts** and prop shafts (`physics/shafts.rs`): `factory_cars_keep_their_shafts` holds that no
  factory car breaks its own. A broken one stays broken until a workshop fits another
  (`Condition::shafts`: `Car::rebuilt` keeps it while it's the same part, `place` always).
