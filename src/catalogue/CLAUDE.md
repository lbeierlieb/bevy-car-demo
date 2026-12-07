# Notes: Catalogue, owned cars and parts

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/catalogue/`; keep it up to date.
Screenshot recipes (cars, parts, shops, races, the rescue): the `screenshots` skill's `recipes.md`.
Reference in `src/catalogue/NOTES-reference.md` (read the section a task needs): tests per area; the stock cars' and engines' specs and measured numbers; the built-in manifolds and shaft ratings; how trading, accounts and saving, the body pieces and the parts with physics (aero, brakes, clutch and gearbox wear, superchargers) work in detail; shop screens. Each summary below says when to read its part.

## Server catalogue

The game knows no cars or parts by itself: the server defines which exist and tells
players on joining, like shops and events. User's decisions: car changes are requests to
the server; the server sends engine maps (the client doesn't bake factory engines); the
catalogue is Rust data in the server.

- `src/catalogue.rs`: `Catalogue` (chassis, gearboxes, clutches, suspensions, paints
  with a `shop` flag, compounds (`TireCompound`: name, about, the `tire::Compound`
  rubber), engine families (`Version`: code, name, `block: EngineHardware`, `Preset`),
  part slots, defs, trims, assemblies, ECUs, adapters, `start`), compared by a
  fingerprint; `catalogue::Current` resource (the server's; on the client inserted when
  `ToClient::Catalogue` comes). `builtin()` (from `catalogue/{chassis,engines,parts,items}.rs`)
  is the server's default; it and the baked maps (`engine/store.rs`) **aren't compiled
  for wasm outside tests** (the web client needs neither). `CarSetup::factory`,
  `CarBuild::factory`, `Parts::factory`/`stock`, `CarSetup::default` are builtin's (tests,
  server, dev tools); game code uses the `_in` versions with a catalogue.
- `CarBuild` and `Parts` carry their catalogue (`Shared` = `Arc<Catalogue>`) and refer to
  entries by place, so the simulation, looks and shops never read a global. Engine parts
  are data: `Part { name, effects }`, `Effect` = change a hardware `Field` (times, over,
  plus, to, at least, rounded to a step), remove the cat/silencer, regrind cams,
  switching cams, a `TurboKit`, a `SuperchargerKit`, an `Intercooler` (in place of the
  compressors' own, scaled to the displacement), `Wideband`; a slot has a `Readout` and
  `needs` (`Needs`: nothing, a turbo, a compressor). Traffic's chassis weights are `Chassis::traffic`.
- Wire (`catalogue/wire.rs`): the whole catalogue, checked to hold together on reading.
  `Reader::with(bytes, catalogue)`/`decode_with`: cars (`CarBuild`, `Parts`, `Looks`,
  `CarSpec`) only read with a catalogue.
- After `Welcome` the server sends `Catalogue` and `YourCar(spec)` (the start car); lent
  cars and the own car given back come as `YourCar` too. The client
  (`client::take_your_car`) builds what it's told, a first car only once the server has
  started it and said where (see "The server's car" in "Server authority"); there's no
  car before that (the camera looks down the spawn's road, under the start menu too);
  shops open once there's a car (`garage::open`).
- Maps: `ToServer::Maps { fingerprint }` → `ToClient::Maps { fingerprint, text }` (zlib,
  `wire::Blob`; none if the server hasn't got them). The server gives a car only once it
  has its engine's maps (stock, or baked on the server: `BakedMaps`); `take_your_car`
  waits for them when not in the maps cache (`workshop::keep_text`); the game never
  bakes. The dyno's trial builds' maps come from the server too (`ToServer::BakeFor`, see
  "Trial bakes") and are cached; cams and tune go to the server as works when it's
  driven out.
- Body models (see "Car models"): `ToServer::Model { fingerprint }` →
  `ToClient::Model`, asked for on `Catalogue`, cached by the client (`body/model.rs`).
- `CarSetup::to_look_at` and `looked_at` (blank maps and ECU, `EngineBuild::blank`) are
  for cars only looked at: the showroom's, traffic's and the garage's.

## Owning cars and parts

### Design decisions (user's)

The game is about tuning every aspect of a car.
- **Parts are items** you own (a catalogue definition + condition), fitted to cars or
  carried. A car is a chassis with parts in slots; the engine is a long block with
  bolt-ons on it and its head. Body parts and most other parts are chassis-specific. A stock car is an
  assembly of part definitions, in trims (more than the engine); no generated stock
  parts. Catalogue entries are never meant to be removed (if one is, its items go,
  smoothly).
- **Money**: a wallet per account; catalogue prices are all 0 € for now (shops' new parts
  and cars are free), so money is spent only at the dealers and the marketplace, and
  earned by selling there.
  Special parts are to come only from multiplayer events.
- **Persistence**: SQLite playing alone, MySQL for a single server, PostgreSQL for several
  instances sharing it (a player active on one at a time: a lock row). With several
  instances everything persisted is shared, marketplace included: instances only spread
  the physics.
- **Accounts**: username and password, made by the server's admin (who also resets
  passwords); the username is the name in the game; a server option allows guests (kept
  for the session); playing alone uses a default user.
- **Garage park**: one shared place on the map, everyone their own garage there; storage
  only, limits high enough never to be hit. Switching cars only there.
- **Trunks**: a grid per car, parts placed **by the game** (no placing by hand, no folding
  seats; passenger and rear seats are removable parts, giving room and saving weight);
  what's carried adds its mass where it lies. Loading and unloading at shops that keep
  parts; shipping is the paid alternative (free for now).
- **Slots**: every slot is optional (user's decision): no car is refused for what it
  lacks; a car without an engine, or lacking a part it needs, doesn't run or drive
  (see "Missing parts"); missing body parts add drag. Engines come out whole (bolt-ons on); the
  ECU, exhaust after the manifold and cooling stay with the car. Rims and tires are items
  of their own, put together only at the tire shop. Springs, dampers, brakes, wheels per
  corner (the left one counts for per-axle values). Doors are parts. Gearboxes are worked
  on by car workshops, not the engine shop.
- **Shops**: car workshops sell stock parts and fit any non-long-block part, new or
  brought (aftermarket included), and do the rear-engine conversion; **tuning shops only
  sell** (user's decision: "You buy parts there (or win from events), go to the normal
  shop, they install"): a part bought goes into the trunk if it fits, else is held at the
  shop, or is shipped (free) to a parts-keeping shop the player picks; tire shops wheels
  and tires; the engine shop works only
  on long blocks (in the car or brought), sells their internals, keeps one engine for
  you. Repairs are new parts, except the engine shop's rebore. Assortments are per shop
  (the shops file). A new body part's colour is picked when buying it.
- **Used car dealers**, a **used parts shop** (buys and sells; new-part shops only sell),
  a **marketplace** (offers locked there; offered engines and cars show what they're
  built of). Parts sold to the used parts shop disappear.
- **Special rescue** for a car that can't drive: to a shop or a gas station.
- Crashes don't damage cars. Brakes, clutch and gearbox wear like engine and tires: worse
  before failing.
- Lent cars in events: your own car, trunk and all, comes back as it was.
- **The body is built of real pieces**: a missing bonnet shows the engine under it;
  upside down you see the silencer, cat or straight pipe.
- Cars look like real cars of their kind, from any era (the first ones happen to be
  90s/2000s), made-up names, no real badges.

### Items (`src/items.rs`, definitions in `catalogue/items.rs`)

- `PartDef` (string `id`, `Kind` of slot it goes in, `Does` what the game's code does
  with it, `mounts` it goes on, size box, mass, price in cents, painted, `Knob`s,
  `SlotDef`s, `wear`, `bores`, `needs`/`provides`, `absent`). `SlotDef` (name, kind,
  required, `mount` it offers, `trades`: which shops fit it). `required` refuses
  nothing: a new part's or trim's empty required slots are filled (`assemble`), saves
  fill required slots new since (`saved::fill_new_slots`), and the engine needs its
  required slots to run (`engine_lacks`). `Item` (definition by
  place in `Catalogue::defs`, paint, `variant` (rim and tire sizes index
  `Rim::all`/`TireSize::all`, anti-roll bars the chassis' sizes, a block's oversize),
  knob values, slots, wear). `Trim` (a stock car's tree, from `trim_specs`; trims may
  name their own gearbox and final drive). `items::Assembly` (the factory engines as the
  trims have them, `engine.<code>`).
- **A car is a tree of mounted parts** (user's decision): what
  goes where is the mount, not rules beside it. A part goes into a slot iff
  `SlotDef::takes` it: its kind, and one of its `mounts` is the slot's (a part with none
  goes on any slot of its kind). Taking a part off takes what's on it. Mounts made in
  `catalogue/items.rs`: chassis parts `<id>.<part>` (`vireo.door`, `vireo.hub`,
  `vireo.anti-roll-bar.front`, `vireo.rear-subframe`, …), gearboxes `gearbox_mount`
  (`transverse gearbox`), heads `head_mount` (on the block), exhaust manifolds
  `exhaust_mount` (on the head). The mirror hangs on its door, the lip on the front
  bumper, the spoiler on the lid, the diffuser under the rear bumper (`panel_slots`);
  `items::body_parts` walks the body wherever it hangs (aero, paint shop, `dress`).
  `items::chassis_for` is the chassis whose own slots take a part (a loose part's).
- **Engines sit on subframes** (user's decision): every shell has a required "Front
  subframe" (`<id>.front-subframe`) with a slot for engine mounts; engine mounts
  (`<id>.engine-mounts.<pattern>`, `Does::EngineMounts { family }`, made by `front_defs`;
  named by `items::mounts_name`: the bellhousing pattern, or the family's first word where
  families share a pattern (`d-series`, `h-series`)
  for every family that fits the shell's bay or its engine subframe's) go on the
  subframe's mount and carry an engine of their family (`engine_mount`). A swap to
  another family is new mounts with the engine on them (the fitting dialog offers them
  together: `ware_screen`; the parts list shows an engine of another family greyed,
  "Needs K-series engine mounts"). Factory mounts and subframes at car workshops, all mounts and engines at
  tuning shops. They carry their own masses (see "Parts with physics").
- **The engine is the long block** (`Kind::LongBlock`, slot "Engine" on the mounts): its
  insides (`LONG_BLOCK_SLOTS`: the crankshaft and the head gasket; see "The engine's
  insides") and head (`HEAD_SLOTS` inside it) are engine shop work; on
  it the flywheel (with the clutch on it, `FLYWHEEL`) and supercharger (`BLOCK_BOLT_ONS`),
  a transverse gearbox on its bellhousing (`bellhousing_mount`: the family's pattern, so a
  transverse gearbox stays with its family and comes out with the engine; user's
  decision) and the knock sensor, on the head the intake manifold (throttle body and
  injectors on it, air filter on the throttle body)
  and the exhaust manifold (lambda sensor and turbos on it); the exhaust from the
  catalyst back, cooling, the intercooler and the diverter valve in the car
  (`CAR_SLOTS`). An inline gearbox
  or transaxle hangs on the shell (the Merrow's "Gearbox" slot) and stays on an engine
  swap; the bellhousing joins it to the engine (`items::drivetrain_misfit` with
  `Catalogue::bolting`: the same pattern, or the adapter plate for the two on it). The
  factory engines (`engine.<code>`) come with their transverse gearbox and clutch. Cam
  gear timing and boost are the block's knobs, brake force and balance the chassis',
  camber and toe each damper's, pressure each tire's, ride height the springs', wing
  angle the wing's.
- **The bridge**: the simulation and the shops use `CarBuild` + `Parts`; `Item::resolve`
  works them out of a tree, finding parts by kind wherever they hang
  (`Item::find_all`, depth first; the corners by `items::corner_parts`, the first of an
  axle's that has a part counting), `items::assemble` puts a changed `CarBuild`/`Parts` back into a tree
  by one walk that settles each slot by its kind (`Settle`), keeping what they don't
  say (a new paint goes on every painted part; a part that does the same as asked
  stays). `CarSetup::car` is the tree; shops rebuild with `CarSetup::changed`;
  `CarSetup::with_car(build, parts, engine, car)` works out what `CarBuild` doesn't say
  from the tree.
- `CarSpec` on the wire is the tree and the tune; reading checks every item
  (`Item::fine`: in the catalogue, in a slot that takes it, knobs in range,
  `items::unmet_need`, `items::engine_misfit`; `ITEM_DEPTH` 10). Any slot may be empty,
  a car's too.
- **Missing parts** (`items::engine_lacks`, `Driveline::driven`): what can't exist is
  still refused (the hard refusals, below); anything else lacking or not going together
  only keeps the car from running or driving: any slot empty (the engine too), pistons
  not made for the block or not its oversize, an ECU firing fewer cylinders than the
  engine has, a gearbox that doesn't bolt on, a prop shaft with nothing to turn or
  nothing to drive, front drive shafts or a prop shaft left with the engine at the
  rear, a car driving no wheels. `resolve` always gives a `CarSetup`'s
  build and `Parts`: `Parts::fitted` (`Fitted::Whole`, `Lacking`: in the car but lacking
  a part it needs (a required slot in the long block's tree but the clutch's and
  gearbox's, the car's engine part slots, the ECU), pistons not made for the block, an
  ECU firing fewer cylinders; `Absent`: no engine, the chassis' first factory engine's
  parts stand in). What's missing keeps the factory's figures in `Parts` and
  `CarBuild` (gearbox, clutch, final drive). An engine that doesn't run never fires,
  turns over on the starter (none: nothing turns), weighs `car::lacking_mass` (its parts'
  share of the factory assembly's, times `built_mass`; absent 0: picked so a dead engine
  never weighs more than a whole one, as the engine parts' masses are placeholders), and
  has no maps
  (`CarSpec::stock_maps` and `workshop::maps_for` give blank ones at once,
  `EngineBuild::of_parts` builds it blank; trials and the dyno refuse it); its tune stays
  as it was (`Bench::finish`, `CarSpec` reading). `items::driveline`'s `driven` (an
  engine, clutch, gearbox that bolts on, final drive, its differential, the way to an
  axle; front drive shafts for the front) becomes `EngineSetup::connected`: false, the
  gearbox turns freely (`Drivetrain::drive` none, `Car::stranded`); its `problem` says
  why (for hints). The gearbox's mass counts only when fitted. Corners: any wheel, rim,
  tire, knuckle, spring, damper, brake or bar may be missing (`items::corner_parts` finds
  each corner's by the shell's slots, the `n`th of a kind at corner `n`; an axle's
  figures are its first corner's that has the part, else the factory's); what it does is
  "Corners lacking parts" in "Cars". The shop checks each fitted wheel (rim and tire)
  against its arch and each brake against its corner's rim, whatever else the corner
  lacks. `CarSetup::changed` (a shop's setting on the car: alignment, paint, dyno)
  assembles with `items::assemble_keeping`, so what the car lacks stays lacking; only
  new parts and trims get their empty required slots filled (`assemble`). Tests:
  `sim/missing.rs`.
  - What's seen, heard and said of it: hints (see "Beginner help"); the HUD's tach says
    "NO ENGINE" or "ENGINE INCOMPLETE"; no engine is silent (the starter turns nothing), a
    dead one is heard only cranking. `visuals` draws each corner by its own parts
    (`items::corner_parts` from `Looks::car`, so other players' cars too): no wheel where
    none is (upright and arms stay), a bare rim at its own size, no coilover without a
    spring or damper; a corner's tire figures are `CarSetup::corners`' (`Rim::is_bare`
    tells a bare rim's), which the telemetry, the tire panel and the squeal read (a bare
    rim scrapes instead). `mechanicals` draws no engine, head (inline engines) or gearbox
    that isn't there; the shop's stand is empty without an engine. The dyno says what
    the engine lacks (`rollers::cannot_run`, `items::engine_lacks`).
  - **Hard refusals** (what can't exist), by `Item::fine` (on the wire and in saves),
    `resolve` and `Bench` at shops: a part in a slot that doesn't take it (another kind,
    not made for its mount), a definition not in the catalogue, knobs, sizes or paints
    out of range (`Item::fine`, `items::engine_misfit`); a manifold whose turbo mounts
    aren't all empty or all the same turbo, a turbo and a supercharger together
    (`engine_misfit`; shops fit turbos on every mount at once, so never reached); two
    engines or two gearboxes, a rear bench where an engine subframe has its bay
    (`items::bay_problem`); a part needing another the car lacks (`items::unmet_need`);
    an engine that doesn't fit its bay (`CarBuild::install`; mounts are made only for
    families that fit, so never reached); a mixed pair of front knuckles
    (`items::knuckle_misfit`); a welded part coming off (`Work::Remove`). Don't add
    refusals for what a car merely lacks.
- Tests that hold reworks of the tree to physics: `catalogue/fixtures.rs` (the
  fingerprint of what every trim and a few changed cars give the simulation, and the
  same cars as saved before in `catalogue/testdata/saved`, which must load as today's
  trims and as the fingerprint says, `saved_cars_load_as_their_fingerprints`;
  `CAR_SIM_BLESS=1` re-blesses the fingerprint where physics is meant to change).
  The ignored `write_saved_cars` writes only cars with no file yet
  and checks each kept file still is the car its `changed_cars` builds (by fingerprint):
  after a change to the tree, fix `changed_cars`; the kept files are rewritten only when
  `saved.rs`'s version is bumped (delete them, run it).
- `PartDef::absent`: the "None" turbo, intercooler, catalyst, diverter valve: stands for nothing, put in
  when taken off, never kept.
- A factory car is its trim's (`CarSetup::factory_in`, `to_look_at`, via
  `items::trim_of`), so the start car, a showroom purchase and lent cars are trims,
  complete (only what players do to their own cars leaves parts out; traffic is always
  a whole trim too).
- **Wear** on items: `PartDef::wear` (`items::Wear`: pistons and scuffing (both on the
  pistons, user's decision), rods, valves (in the head), head gasket, bearings
  (crankshaft), turbo, tread, pads, clutch, gears, shaft),
  `Item::wear` (a value per cylinder or rib, trailing zeros left out, at most
  `MOST_WEAR` 24). `PartDef::wear` is a list of kinds: their values lie one after another,
  each `PartDef::wear_len` long (per cylinder: `PartDef::cylinders`, the engine it's made
  for; `damage::MAX_CYLINDERS` where 0); read and set them with `Item::wear_of`/`set_wear`.
  Used parts are worn for their engine's cylinder count (`trade.rs`). `Condition::put_on` puts a car's live `Damage` and treads on its
  parts, `of_parts` reads them back; the server does that around every shop's work
  (`stash::try_work`), so a new part is new, one taken off keeps its wear, and parked
  cars carry it. Scuffing (`Wear::Scuff`) is never from mileage; new pistons clear it.
- **The engine's insides** (user's decisions: nested block → crankshaft → connecting rods
  → pistons, the long block staying the top item; rods made for their crank; pistons made
  for their engine): `catalogue/items.rs`'s `insides`. Per family and stroke the cranks
  (stock, short stroke, stroker: `crankshaft.<code>.<part>`, "K20 stroker crankshaft"),
  on the block's "Crankshaft" slot's `crank_mount(family, stroke)`; each crank's rods
  (cast, forged: `connecting-rods.<code>.<crank>.<part>`) on its `rods_mount(crank id)`;
  per family and bore the pistons (stock, low, high compression cast and forged, race
  forged only: `pistons.<code>.<part>`; `FORGED_PISTONS` maps each cast one to its forged
  one), in the rods' "Pistons" slot, which offers no mount. Versions sharing a stroke
  (bore) share cranks and rods (pistons), named by the first's code. A piston def names
  `items::pistons_for(family, bore)` as its mount; `items::bores_mismatch` (in
  `items::engine_lacks`) keeps an engine with pistons anywhere under its block not made
  for it (`made_for_block`) or not its oversize from running. `assemble` (`Settle::block`) and `fill_new_slots` pick pistons made for the
  block. Rod length isn't a part: `Parts::hardware` works it out from the crank (see
  "Engine model"). Factory engines: stock crank, cast rods, stock cast pistons (the
  factory's own bottom end stays in the block's hardware).

### The Merrow

Chassis place 1: an early-90s open V10 roadster (made up), the R80 in front, rear-wheel
drive, limited slip (in its factory rear subframe), two seats (no "Rear bench" slot;
"Boot lid", `catalogue/items.rs`'s `layout`), trim `merrow.r80`, an inline 6-speed
(every gearbox has a part; a chassis' "Gearbox" slot takes those of its factory
gearbox's kind, `gearbox_mount`, and `Catalogue::bolting` decides whether it goes on the
engine). Specs: the reference.
- An open car's first opening is its cockpit (`Body::cockpit`); `Body::side_pipes`. Its
  model (see "Car models") has its bonnet's bulge in the deck (`Body::deck_height`
  is the bonnet's top).
  Mechanicals: a longitudinal V, gearbox case, prop shaft, differential and half shafts.
- Handling: power slides are caught **with traction control**; without, the test bot
  spins it (`a_power_slide_can_be_caught`; see "Handling").

### The body in pieces (`body.rs`, `mechanicals.rs`)

Every chassis' body is a Blender model (`Body::model`, its fingerprint; `body/model.rs`,
see "Car models"), drawn with a `Dress` (the shell's and each fitted body part's colour,
`items::dress` from the tree): each piece if its part is fitted, add-ons only with what
they're on. **Until the game has the model, the body isn't drawn** (no stand-in, user's
decision: models are small and come quickly); the wheels and mechanicals are, and
`visuals` draws the car again when it comes. The outlines stay for everything else.
`mechanicals.rs` draws what's under the body from the tree as a second mesh (cached by
`mechanicals::key`). `Looks::car` is the tree; `visuals` caches bodies by `Dress::key`.
Details: the reference's "The body in pieces" (read it before changing either file).

### Accounts and saving (`db.rs`, `net/accounts.rs`, `saved.rs`)

- `db.rs` (native only): sqlx `Any` over SQLite, MySQL/MariaDB and PostgreSQL by the
  URL's scheme; `MIGRATIONS` per dialect (`schema_version`): its first entry is the whole
  schema as of version `BASE` (6) for an empty database, a schema change a new entry
  after it (never an edit: the three dialects must end up alike, and MySQL/PostgreSQL
  only run in the ignored `on_another_database`); a database older than `BASE` is
  refused on opening with its version, as one of a newer game is (user's decision: no
  bringing older ones up to date); `?`
  placeholders numbered for PostgreSQL by `Store::sql`. `Database` runs a `Store` on a
  thread of its own, jobs in order (`flush` waits). Tables `accounts`, `active` (the
  instance lock), `cars`, `items`, `offers`, `tunes`, `logs` (ECU logs, see "ECU logs").
- Server: a player with accounts waits (`Peer::logging_in`) until the database answers,
  then `admit`; an account plays once per server, a name once (case-insensitive); saved
  every `SAVE_EVERY` 60 s, on leaving and when the game's own server stops.
- `saved.rs`: `version 4`, the only one read: **a change of the tree's shape bumps it**,
  and a car saved in another version is refused ("a car saved in another format (version
  N)"; the player then gets the start car, or none if they own others, and a garage's
  car or a marketplace offer that doesn't read is left out: `stash::read`,
  `trading.rs`). No converting of older versions (user's decision). What a saved car
  survives without a bump: a definition gone or renamed takes its item and what's in it,
  a part with no slot for it where it was saved goes, a new required engine part slot in
  a long block gets the version's factory part and a new knuckle slot the standard
  knuckle (`fill_new_slots`, as each part is read; a required slot saved empty is
  written `empty=<slot>` on its part's line and stays empty); every saved car is checked
  by a wire
  round trip. The fixtures in `catalogue/testdata/saved` must keep loading.
- Tests use `sqlite::memory:`; the other dialects only in ignored tests
  (`CAR_SIM_TEST_DB`). Server binary and NixOS options for accounts: the reference.
- Playing alone: `Accounts::alone`, SQLite at `storage::data_dir()/alone.db`, user
  `default`. The start menu has `kit::password_field` (never saved).
- The tables, the lock, the admit and save flow and the saved format line by line: the
  reference's "Accounts and saving" (read it before changing any of them).

### Garage park, trunks, owned things

- **Holds** (`cargo.rs`): `Chassis::hold`, 10 cm cells in areas with a floor and ceiling
  each (rear bench and passenger seat places only while their slot is empty; an engine
  subframe's bay closes its length, `Grid::close`); `Grid::pack` puts the largest first,
  turned every way, where its top ends lowest (a heightmap); packed afresh whenever the
  cargo changes, so nothing about places is sent. `CarSpec::cargo`/`CarSetup::cargo`
  (`set_cargo` keeps what fits) and `cargo_load` (each part's mass where it lies, loaded
  in `Car::load_fuel`).
- **Owned** (`owned.rs`, server `net/stash.rs`): `Owned` per `Peer` (garage cars as
  `Parked` spec + `Condition`, garage parts, parts held per shop name;
  limits `GARAGE_CARS` 50, `GARAGE_PARTS` 2000, `SHOP_HOLD` 20), told as
  `ToClient::Owned { owned: OwnedView, why }` (`Connection::owned`, `refused`).
  `ToServer::Stash` (`Unload`, `Load`, `ShipHome`, `Ship`, `Drive`, `FreeCar`) by where
  the car stopped (`Peer::at_shop`). Buying parks the old car in the garage unless traded
  in. New cars (the start car, the free car, a car dealer's) come with the tank half
  full (`stash::new_condition`, `NEW_TANK`); a used one with `USED_TANK` (0.3). The server
  starts its copy of a car built anew where it's to go and says so
  (`Yours::moved`); the game forgets its kept steps (`Prediction::forget`).
  `stash::belongings` saves a car being built anew from its spec and waiting condition.
- **Only some shops keep parts** (user's decision): `ShopKind::keeps_parts`: the garage
  park, the shops that fit parts, the used parts shop and the marketplace. Elsewhere the
  server refuses `Unload`/`Load`/`ShipHome` and shipping (`stash::keeping`); parts held
  at such a shop go to the garage on joining (`Owned::send_home_from_shops_not_keeping`;
  a shop no longer in the list keeps them).
- **Garage park** (shop kind `garage`; `garage/park.rs`): a hall 250 m under the marker;
  `trunk.rs`: "Trunk and parts" in every parts-keeping shop's window (`AtShop::stash`, a
  stack of `trunk::Screen`s), and view-only from the central menu
  (`trunk::look_inside`). The hall's layout: the reference's "UI and looks details".

- **Special rescue**: `ToServer::Rescue { to }` (a gas station or car workshop),
  `Shadow::special_rescue` only for `Car::stranded`; the central menu lists the nearest of
  each; a carry takes at most `LONGEST_CARRY` (30 s).

### Fitting at shops (`fitting.rs`, `garage/fit.rs`)

- **Shops file**: kinds `car`, `tuning`, `tire`, `engine` (`ShopKind::fits_parts`),
  `sells` lines (ids, `*` at the end a prefix; `Shop::sells`;
  `what_the_shops_sell_is_in_the_catalogue`). A shop sells nothing it doesn't list.
- `fitting.rs` (shared: the server's rules, the game's previews): `Work` (`Fit { slots,
  supply, keep }` with `Supply` new `Part { def, variant, paint }` / `Assembly` / `Trunk` /
  `Held` / `Wheel(rim, tire)`; `Remove`; `Knob`; `Paint`; `Tune`; `MakeWheel`; `Split`;
  `Rebore`), `Path` = slot places from the car, or from a loose part
  (`fitting::IN_TRUNK`/`HELD`; `root_of`, `item_in`, `slot_kinds_in`; `shifted` moves a
  path's place when the part fitted comes from the same list).
- `Bench` does works in order on a copy, all or none; anything comes off but welded
  parts (an absent "None" goes into a required slot that has one), so a swap goes a part
  at a time in any order (the engine out, other mounts on empty, the engine in, the
  adapter plate before or after it: each a car, maybe one that doesn't run or drive); `finish` checks the
  car (needs, engine misfits, bay problems, `fine`, `resolve`, every wheel against the
  room, brake rims, a wire round trip), sets the tune's ECU model to the fitted ECU's
  (an engine that runs only), puts what came off into the trunk, else held at the shop,
  else thrown away (said).
- **Who does what is the slot's** (`SlotDef::trades`, `items::Trades`; `fits_into`):
  car workshops (`WORKSHOP`) the body, seats, brakes, suspension, drivetrain, ECU, the
  bolt-ons, engine mounts, whole engines and adapter plates; the chassis shop
  (`CHASSIS`) welded slots (`SlotDef::welded`, see "The chassis shop"); tire shops
  (`TIRE`) wheels and their rims and tires; engine shops (`ENGINE`) what's inside the
  block and head, a long block alone, engine mounts, whole engines and adapter plates.
  A shop's window lists
  the slots it works on below a part, looking through parts it doesn't
  (`fitting::worked_on`: a workshop sees the manifolds through the head). `knobs_at`
  (alignment: chassis, dampers, tires, springs, body parts; dyno: the engine; car
  workshops: the final drive), paint at paint shops (shop paints only), tunes at dynos. A new part
  is one the shop sells that the slot takes, a size it comes in, painted in a shop paint
  or the car's own (`fitting::wares`); what's fitted to the old part moves into the new
  one's empty slots that take it and that the shop works on (`take_over`; an engine shop
  moves everything, so only there does a bare block get the old one's head and
  bolt-ons).
- **Which one stays**: where the new part and the old both have something in a slot (a
  whole engine's gearbox and the car's), `Fit`'s `keep` lists the new part's slot places
  where the old one's stays (moved onto the new part; the new one's comes off); a place
  with nothing to keep is refused. `fitting::choices` lists them for the window, each with
  its default: the car's gearbox stays when it bolts to the new engine (so the Bothy AWD
  keeps its AWD gearbox under a K20R, `a_k20r_goes_into_the_awd_bothy_keeping_its_gearbox`),
  everything else the new part's. `keep` covers only the new part's own slots (a level
  down) and only a fit into one place (pairs, axles and every mount send none).
- **What a swap leaves to watch**: the ECU stays with the car on a whole-engine swap (the
  shops don't swap it along; often locked to the old engine's maps, so the new engine
  runs on them), and the new engine's stock ECU (`ecu.<code>`) is sold at car
  workshops; a programmable ECU kept is still refused when an engine becomes whole with
  another number of cylinders than its tune ("The tune is for another number of
  cylinders", `Bench::finish`). `engine.k20s` (taken from the Skerry, whose gearbox is on
  the shell) comes without a gearbox: into the Vireo its K mounts take the B and its
  gearbox off, so a transverse K gearbox, a final drive and a differential go in too. A
  transverse gearbox can still be fitted on purpose onto an engine lying along the car
  (it drives nothing; the parts list doesn't offer it, `fitting::drives_nothing`).
- **A gearbox that came on a new part stays out** (`stays_out`, in `Bench::fit` and
  `with_fitted`) where the car has a gearbox of its own elsewhere (an inline one on the
  shell: a whole K into the Linnet, Merrow, Harlow or Corwin leaves its transverse gearbox
  out) or the engine lies along the car (a transverse gearbox drives nothing there); it goes
  into the trunk or is held. Two gearboxes fitted on purpose are still refused
  (`bay_problem`).
- **Tuning shops only sell** (user's decision): `fits_into` is false for them, so every
  `Fit` and `Remove` there is refused (`fitting::ONLY_SELLS`); their window lists what
  they sell for the slots a car workshop fits (`fitting::lists_into`). `Work::Buy {
  supply, to }` (a new `Part` or `Assembly` the shop sells, any shop; `Dest::Trunk`
  refused where it doesn't fit, `Here` up to `SHOP_HOLD` and the engine shop's limit,
  `Ship(shop)` by the server's list's place): the bench pushes a ship into
  `Done::shipped`, and `stash::try_work` puts it where it goes after checking it as
  `Stash::Ship` does (a shop that keeps parts, the garage park too, not this one,
  `SHOP_HOLD`, `engine_shop_takes`, `GARAGE_PARTS`). Car workshops fit anything brought
  (`Supply::Trunk`/`Held`), whoever sells it; their own new wares stay their stock
  parts. Tests `a_tuning_shop_sells_into_the_trunk_held_or_shipped`,
  `a_car_workshop_fits_an_aftermarket_part_brought`,
  `a_part_bought_at_a_tuning_shop_is_shipped_to_a_workshop` (the server),
  `what_tuning_shops_sell_is_fitted_somewhere` (Gerach).
- **Every swap drives or is a known gap**: `fitting::tests::every_swap_drives` (a test
  per chassis, `every_chassis_is_here` keeps the list whole) swaps every factory engine
  of every family a chassis has engine mounts for into its front bay and its engine
  subframe's, at a car workshop selling `*` (`swapped`: mounts, engine, the adapter
  plate or another gearbox that bolts, the engine's own ECU), and checks it pulls away
  and that a Gerach shop sells every part. Pairs no gearbox makes drive are in
  `IMPOSSIBLE` (D, H, F, N across the car, the B along it, all but the K in the Skerry),
  routes that stall pulling away in `STALLS` (a K behind the R80's gearbox); a change
  that makes one drive or breaks another fails it: update the lists (and the backlog).
  Tests fit at a car workshop selling `*` (`shop(ShopKind::Car, &["*"])`, standing for
  parts bought at a tuning shop and brought; helpers `with_part`, `mid_engined`): buying
  first only changes where a part lies.
- Protocol: `ToServer::Work { id, works }` → `YourCar`, `Owned { why }`, `Done { id }`; the
  game builds the server's car once all its requests are answered (`Connection::work`,
  `waiting`, `server_spec`); settings a shop shows on the car (alignment, paint, the
  dyno's cams and tune) are asked as works too (`shops::set`, see "Shops"). `Buy { trim, trade_in }` only at a car dealer
  selling the trim (the `CAR_SIM_TRUST_PLACEMENTS` server anywhere); trading in drops the
  old car, trunk and all.
- Game (`garage/fit.rs`, in the workshop scene): the parts list, the car's tree as it
  is, a slot's screen and the fitting dialog (see "Shops"; "Take everything off it" is
  a `Remove` before the `Fit`, no flag of its own); every workshop shows a part's wear (`fit::Bench::worn`). The screens:
  the reference's "UI and looks details".

**Engine shop** (`ShopKind::Engine`; the repo's "Motorenbau Mühlbach", Baunach (120, 2700)):
- Bores: `items::OVERSIZES` (0, +0.25, +0.5, +0.75, +1.0 mm), `PartDef::bores` (long
  blocks and pistons: `variant` is the oversize step), `Parts::bore` adds
  to the hardware's bore (maps change). `Work::Rebore { at, size }` (a block, only
  bigger); pistons not the block's (`bores_mismatch`) leave the engine dead; new blocks
  come only with the stock bore. A bare block takes over the old one's crank only if
  it's of the same stroke (its mount). The window offers only pistons made for the block
  in its size, and a crank whose rods slot doesn't take the fitted rods with new rods of
  their kind; fitted into a slot its holder's coming off left empty in the same works,
  a part takes over what was in it there (`Bench::came_off`: the old rods' pistons move
  onto the new rods). It holds two engines (long blocks, bare or dressed) per player
  (`engine_shop_takes`, also for unloading and shipping there).
- **The server bakes** (`shadow.rs`): maps neither stock nor in `BakedMaps` bake on a
  thread at the lowest priority (`setpriority(PRIO_PROCESS, 0, 19)`, Linux; scoped worker
  threads inherit it); a car already driving goes on as it was (`Shadow::pending`; `spec()`
  is the pending one, `driven()` what the game is to build), then is built anew and the
  player told (`take_switched` → `YourCar`). `BakedMaps` keeps the packed text too.
### Parts with physics

- **Seats' masses** count where they sit (`FRONT_SEATS`, `REAR_BENCH`); the chassis' mass
  is without them; a "Bucket seat" (6 kg).
- **Every part on the shell carries its own mass** and counts only when fitted (user's
  decision: a part not there weighs nothing):
  `Chassis::mass` is the bare shell's (without seats and every part on it),
  `Chassis::hub` the hub's without the front knuckle; the engine and the gearbox too (see
  "Missing parts"). `car::hung` sums the tree by group
  (`Hung`: rear subframe with what's in it, front drive shafts, prop shaft with a tunnel,
  front subframe, engine mounts wherever they hang, and each other slot of the shell's
  with what's in it: body panels with their add-ons, springs, dampers, bars, flares, the
  car's engine parts, the ECU, gadgets). Counted elsewhere: seats, wheels, brakes,
  knuckles, the engine (`built_mass`) and the gearbox (its own mass; what's in it apart
  from a centre coupling isn't counted). An absent part ("None") weighs nothing. A
  supercharger's intercooler is skipped (it's in `Family::built_mass`).
  `car::hung_masses`: a fitted group adds as much as the
  factory's group weighs (the chassis' first trim, `items::factory_car`) to the body (at
  `mass_at`, in its box inertia), and what it weighs more or less at its own place
  (`car::hung_at`: axles, halfway, the nose, the front seats, the tail…; springs, dampers
  and bars sprung, at their axle); a group not fitted adds nothing. So the first trim of
  each chassis carries everything in its body, at `mass_at` (the numbers held by
  `factory_bodies_weigh_what_the_shells_did`; the fixtures' fingerprint holds the
  rest: keep both so); trims that differ from it in such parts weigh
  differently (the Vireo 2.0's, 1.6R's and Tessel 2.0R's 2 kg rear spoiler, the
  Harlow 5.0s without the 2.3T's intercooler and diverter valve).
  Front drive shafts moved into an engine subframe count with it at the rear, with the
  factory's share in the body and as much off the front axle. A centre coupling counts
  whole at the gearbox. The front knuckle (the left one's mass, `items::knuckle_mass`)
  is unsprung and spins with the hub (`HUB_INERTIA`). Traffic weighs the factory car:
  `car::factory_body`, `factory_unsprung`. The engine parts' masses are placeholders
  per slot (`engine_part_size`).
- **Aero, ride height, brakes, clutch and gearbox wear, superchargers**: how each works,
  with its constants, is in the reference's "Parts with physics: details" (read it before
  changing one). What must hold: aero is `Does::Body(Aero)`, scaled by ride height and
  pitch (`CarSetup::downforce`), a missing piece adds `Panel::missing_drag`; ride height
  is the sport and track springs' knob (`AxleSetup::lowered`); `BrakeState` (temperature,
  pad wear) is in the `Corner` snapshot; brake parts aren't kept apart front/rear and a
  "Big front brake kit" needs bigger rims (`fitting::finish` checks each corner);
  `Condition` has `pads`, `clutch`, `gears` (`Car::place` keeps them, `rebuilt` for the
  same parts); the supercharger slot is `catalogue::SUPERCHARGER_SLOT` (ids stay
  `turbocharger.*`), not in the fingerprint (no bake).
- **Diverter valve** (slot `catalogue::DIVERTER`, in the car
  beside the intercooler, `Needs::Turbo`): "Recirculating" (stock, every turbo's,
  `diverter-valve.recirculating`, car workshops) or "Vented blow-off"
  (`diverter-valve.vented-blow-off`, tuning shops; `Effect::Vented` sets each turbo's
  `Diverter::vents`) or "None" (`NO_DIVERTER`: no valve). Venting lets the air out to the open air instead of the
  compressor's inlet: the engine barely changes (a hair faster spin-down; no rich stumble,
  the ECUs are speed-density), not in the maps' fingerprint (no bake). No wear, nothing
  drawn.
  Its sound: see "Audio".
- **Forced induction's parts are separate** (user's decision: a turbo fitted is just a
  turbo; the intercooler and the diverter valve are fitted on their own): a factory
  engine without a turbo has "None" diverter valve (`NO_DIVERTER`, `Effect::Remove` of
  `Field::DiverterArea`: the turbo kit's valve taken off), without a turbo or
  supercharger "None" intercooler (`NO_INTERCOOLER`: the kit's intercooler off;
  `engines::without_forced_induction_parts`). So a turbo put on such an engine runs
  without either until they're fitted ("Stock" intercooler: the kit's). Saved cars lose
  stock ones nothing uses (`saved::drop_idle_charge_parts`, on loading; a large
  intercooler or vented valve stays). Tests' turbo engines: `Parts::fit_turbo` (turbo,
  stock intercooler, recirculating valve).
- **Steering knuckles** (user's decisions: one slot per front corner beside the brake,
  two parts for any car, no subframe arms or rack slot): `Kind::Knuckle`, required slots
  "Steering knuckle, front left/right" right after the front brakes (no mount: any
  knuckle fits any car). `Does::Knuckle { lock }`: "Standard knuckle"
  (`knuckle.standard`, lock 1, 3 kg; every trim's; car workshops) and "Modified knuckle"
  (`knuckle.modified`, lock 1.5, 3.5 kg; tuning shops). `CarSetup::max_steer` = the
  chassis' × `items::knuckle_lock` (the left one); its mass is front unsprung
  (`knuckle_mass`; see "Parts with physics"). A mixed pair doesn't make a car (`items::knuckle_misfit`, in
  `resolve`); the fitting window fits them only as a pair ("Fit the pair",
  `fit::knuckle_pair`) and shows the lock they give, the modified one's note saying it's
  made for steering wheels. Saved cars without the slots get standard ones on loading
  (`saved::fill_new_slots`). No wear, nothing drawn. Physics at
  45°: see "Handling".

- **Needs/provides** (tags, `items::unmet_need`, `fitting::needs_missing`): the Roots
  blower needs `BONNET_CUT_OUT`, provided by "Bonnet with a blower cut-out"
  (`vireo.bonnet.cut-out`) and by no bonnet at all (user's decision). The cut-out's frame
  sits on the bonnet's highest point (`Body::deck_height`), a dark opening when there's no
  blower.
- The air (`Car::air`: downforce per axle as low as the wheels are up, drag): the
  gizmos (1) draw it as violet arrows down onto the body over each axle and a gold one
  back from the tail (`debug.rs`, `FORCE_SCALE` as the tires'); telemetry (2) prints it,
  with the downforce's share of the car's weight and its balance (`ui::air`).
- Telemetry (2) shows clutch and gear wear, downforce, boost, brake temperatures and
  pads; hints for fading brakes, worn pads, a slipping clutch and a grinding synchro.

### Trading (`trade.rs`, `net/trading.rs`, `dealers.rs`)

- Money changes only on the server (`Peer::pay`; with an account `Job::Pay`, never below
  0, in one transaction with the belongings); cents everywhere (`euros` formats);
  `START_MONEY` 5 000 € (a test checks the `accounts.money` column default equals it);
  the memory's wallet is a lower bound (`money_changes`, `Server::asked_money`).
- Kinds `used` (used parts shop), `usedcars`, `market` (needs a database; guests buy,
  never offer; `DELETE`'s row count decides between two buyers); window-only
  shops (`dealers.rs`, `DealersPlugin`), screens `trunk::Screen::Deal` on
  `AtShop::stash`. While catalogue prices are 0, `new_value` is a guess per `Kind`, so
  free new parts sold to the used parts shop make money.
- Protocol: `ToServer::Trade(Trade)`, `ToClient::Stock`, `ToClient::Market`.
- Prices, stock rules and the marketplace's transactions: read the
  reference's "Trading" before changing any of them.

## Exhaust manifolds

**The manifold decides the layout; turbos sit in its mounts.** `Family::manifolds`
(`ManifoldDef`: id, name, `hardware::Manifold` (primary length, `Collector`, branches,
`made`), `mounts`), `Parts::manifold`/`Preset::manifold` (its place in the family's; sets
`Exhaust::manifold` before the parts' effects). Items `Kind::Manifold` (the engine's
"Exhaust manifold" slot on the head, on the family's `exhaust_mount`) and `Kind::Turbo`
(`turbocharger.small|medium|large`, the catalogue's `mounted` slot `TURBO`) on its mounts.
- Rules in `items::engine_misfit` (every part in a slot that takes it, every mount the same turbo and knobs or none,
  no turbo with a supercharger), used by `Item::fine`, `resolve`, `Bench::finish`;
  `fitting::mounts`, `engine_on`. Turbos go on and come off every mount
  at once; another manifold takes the turbos over only onto as many mounts.
- Manifolds: ids `b.*`, `r.*`, `k.*`, `d.*`, `h.*` per family (the list in the reference). A version's
  block takes its factory manifold (`engines::with_factory_manifolds`); it has turbo mounts
  only where the factory fits a turbo (the D23T's).
- Physics: `EngineHardware::turbos` (`turbo_count`), each turbine and wastegate passing
  its share (`exhaust_pressure`), compressors and diverters × turbos (`tract_inflow`), one
  shaft state, one intercooler for all (`EngineHardware::intercooler`, a supercharger's
  too); `TurboKit::fit` sizes a turbo for the displacement
  behind its branch (efficiency +2 % per doubling, `TURBO_SCALE_EFFICIENCY`; twins spool
  quicker by lighter shafts). The fingerprint has the primaries, the collector and `made`,
  not the branches. The oil→coolant exchange grows with the engine (`thermal.rs`).
- Looks: `mechanicals` (`Headers`) and `ExhaustSound::turbos`; details in the
  reference's "UI and looks details".

**How a manifold is made** (user's decision): `hardware::Manifold::made` (`Made::Tubes`,
`Cast`, `CastPaired`; in the fingerprint and on the wire; `ManifoldDef::cast()` derives
from it). `cycle.rs` reflects `TUBES_REFLECTION` 0.8, `PAIRED_REFLECTION` 0.6,
`CAST_REFLECTION` 0.45, `TURBINE_REFLECTION` 0.3 (any turbine inlet); a cast manifold's
merge is also a live restriction (`Exhaust::resistance`, the pipe's effective area ×
`Made::CAST_FLOW` 1.0 / `PAIRED_FLOW` 1.5; none while it feeds a turbine), so it needs no
re-bake to tune. Tubes beat the cast 4-into-1, the cast 4-2-1 between
(`tube_headers_beat_the_cast_manifold`; numbers in the reference).

## Cylinder heads

A head is an item (`Kind::Head`, `Does::Head { family, head }`) in the long block's
"Cylinder head" slot: `Family::heads` (`HeadDef`: id, name, the bore it's made for, cams,
valve springs, valve layout, its `Ports` (see "Engine model"), its own phasers'
ranges (the "Cam phasers" parts only add to them)); each version's factory head is its preset's (`Preset::head`;
built-in ones made from the versions' blocks, `<code>.head`, `engines::with_heads`).
`HeadDef::fit` lays it over the block in `Parts::hardware` before the parts: valve sizes
stay what they are on its own bore (a 1.6 head on a 2.0 block has small valves for its
bore). The head holds `HEAD_SLOTS` (Porting (ids `porting.*`), Camshafts, Valve springs,
Cam phasers), wears the valves, and provides overhead cams. Porting is
`Effect::Porting` (`Porting`: on both ports): "Ported" throat +0.03, short side ×1.3,
ported walls; "Race, big valves" valves ×1.05, throat +0.04, area ×1.15, short side ×1.4,
polished; the slot reads the bench's cfm.
- Factory heads (`engines.rs`: a `Head` per kind with its port shapes: `FLAT_PORTS`
  SOHC, `Ports::PENT_ROOF`, `FREE_PORTS` the K's, `RACY_PORTS` the H50's and the D23T's,
  `SPORT_PORTS` (racy, intake area 0.75) the B16R's and K20R's, `PUSHROD_PORTS`,
  `SMALL_PUSHROD_PORTS`). **Each block's tuning value is its `Block::shroud`** (B16 0.12,
  B20 0.10, R80 0.12, F47 0.4, the rest 0). Where no shroud is little enough, second
  values: the head's lift (BIG_VALVES 0.126, B_R 0.073, K_R 0.109, TURBO_TWIN_CAM 0.117,
  SMALL_PUSHROD 0.092), the F47's valves (a sixties 289's 0.417/0.36), the K20R's runners
  (350 mm). The F47's shroud 0.4 is a stretch (a heavily shrouded wedge): the model can't
  hold a sixties V8 back otherwise. Any head of a family fits any
of its blocks (`head_mount`). Engine shop work; the intake and exhaust manifolds on it are
workshops'.

## Gadgets: sensors, gauges, the laptop

`Kind::Gadget(Gadget)`, `Does::Nothing`: things the game shows but the simulation
doesn't know (only their masses count; none on factory cars, so not in the fingerprint). Every chassis has optional slots
for them at the end of its list (`gadget_slots`, workshop trades): "Tire temperature
sensor, <corner>" ×4 (in `CORNERS`' order), "Tire temperature gauge", "Lambda gauge",
"Knock light", "Laptop", "Boost gauge". Parts (tuning shops): `tire-sensor.infrared`,
`gauge.tire-temperature`, `gauge.lambda`, `gauge.knock-light`, `gauge.boost`, `laptop.tuning`. None on
factory cars. `items::Gadgets::of` says what a car has; the HUD (`hud::instruments`)
shows the tire panel only with the gauge (corners without a sensor outlined), the λ
gauge the wideband sensor's reading (`EcuState::sensed`; needs `lambda-sensor.wideband`,
any ECU), the knock light lit `KNOCK_FLASH` whenever the knock sensor would hear knock
at factory sensitivity (needs the knock sensor, any ECU), the boost gauge the manifold's
pressure over `AMBIENT_PRESSURE` in bar (`BOOST_SCALE`, needs nothing else). Coolant and
fuel always show.
The laptop opens the ECU tuning while driving (`laptop.rs`, see "Menus").

## ECUs

`Catalogue::ecus` (`EcuDef`: id, name, `EcuModel` (most cylinders, switching, phasers,
wideband, locked), `factory` code, `tune`); `Does::Ecu(place)`, `Parts::ecu` (`ecu_def`,
`ecu_model`), `Preset::ecu`. Built-in (`engines::ecus`): a stock ECU per factory version
(`ecu.<code>`, locked, its factory tune for 95 octane made from the baked maps of the
factory build (`Parts::hardware` of the preset: a factory turbo included) when the
catalogue is built: the catalogue carries it, so the web client needn't bake),
`ecu.programmable-4` (cam switching, phasers, wideband), `ecu.programmable-10` (the same
for up to 10 cylinders), `ecu.efi-8` ("Fuel injection conversion, programmable ECU (8
cylinders)": the sixties V8s' restomod, tuning shops). A locked ECU runs its tune on whatever engine (`EngineBuild::of_parts`,
`Bench::finish`, `saved::read`; `CarSpec` reading checks it); the dyno shows its readings
but no editor; `Work::Tune` on it is refused. An ECU firing fewer cylinders than the
engine has leaves it dead (`items::engine_lacks`). `Parts::is_factory` ignores the ECU. Tunes say `ecu
<name>`. Lambda sensor slot: `lambda-sensor.narrowband` stock, `lambda-sensor.wideband`
at tuning shops (`Effect::Wideband`). Programmable ECUs record logs (see "ECU logs"); stock
ECUs and carburettors don't.
- **Injectors** (slot `catalogue::INJECTORS`, "Injectors", on the intake manifold beside
  the throttle body; `Effect::Injectors`, `Readout::Injectors` "440 cc/min, 1.00 ms dead
  time", what's on the box): "None" (absent, stock), each factory version's set
  (`injectors.<code>`, "B16 injectors", `FACTORY_INJECTORS`, fitted by its preset; car
  workshops) and the shops' (`SHOP_INJECTORS`, `injectors.440-cc-min`, 240 to 1300
  cc/min; tuning shops); the F47 has none (`injectors_part` finds one by name). How they
  run: see "Engine model". A stock ECU always thinks its version's set is fitted (its
  tune is calibrated on the preset); a programmable one's factory tune
  (`Ecu::calibrated`) takes what's fitted, a tune loaded at the dyno without an
  `injectors` line the engine's factory set; fitting new injectors keeps the tune (the ECU
  isn't told). An injected ECU (not a carburettor) on an engine with no injectors fits;
  the engine gets no fuel (won't start).
- **Knock sensors** (slot `catalogue::KNOCK_SENSOR`, "Knock sensor", on the long block
  after its gearbox slot; "None" or "Piezo", `knock-sensor.piezo`, `Effect::KnockSensor`;
  car workshops and tuning shops): fitted from the factory on `KNOCK_SENSED` (B16R, the
  K family, D23T, H50), whose stock ECUs have `EcuModel::knock` (knock control, the
  factory's settings); the programmable ones have it too. How it works: see "Engine
  model".
- **Carburettors** (user's decision: the sixties engines' factory "ECU" is a carburettor
  and distributor, jets and advance set at the dyno, injection with a programmable ECU
  at tuning shops): `EcuModel::carburettor` (locked too), made by `engines::ecus` for the
  versions in `CARBURETTED` (the F47: `ecu.f47`, "F47 carburettor and distributor", 6 kg).
  Its knobs (`items::carburettor_knobs`: main jets No. 46–62, initial advance 0–16°,
  mechanical advance 10–30°, all in by 2000–4500 rpm; factory 54, 8°, 20°, 4000) are
  `Parts::carburettor` (`resolve`/`assemble`, on the wire with `Parts`), set at dynos
  (`knobs_at`: `Kind::Ecu` like the block's), sent as knob works like the cams. Its
  locked tune is the injected engine's calibration: only its idle speed and rev limit
  count, and a programmable ECU fitted in its place starts from it. How it runs: see
  "Engine model".

## The Vireo's lineup

Chassis place 0, an early-90s three-door. Trims `vireo.1-6` (B16, the start car: 1.6
SOHC 8-valve), `vireo.2-0` (B20: 2.0 SOHC) and `vireo.1-6r` (B16R: 1.6 DOHC with
switching cams, on `b.manifold.4-2-1`; the B16 and B20 keep `b.manifold.stock`). Takes
no AWD parts (user's decision). Its bay is tall enough for a K (a swap; the K20R's long
tubes don't fit beside it). Saved B16Rs keep the manifold fitted (no conversion). Specs,
outputs and the B20 + B16R head build: the reference.
- Tests that break things with a turbo on the B16 use the B16R (`twin_cam_turbo`): the
  8-valve head doesn't breathe enough.
- The B20 block with the B16R head needs a programmable ECU (the B16R's runs 1.6-litre
  maps).

## The K family

`K-series four`: K20 (fixed cams), K20R (`Head::K_R`, switching cams and its head's
intake phaser, `k.manifold.4-2-1` from the factory: `preset.manifold` = 4), K24 (2.4),
K20S (the first factory supercharged engine: the K20R's block at 10.5:1, its preset the
4-2-1, the centrifugal supercharger and the large intercooler; listed last, so the
others keep their places); each with its locked ECU. Saved K20Rs keep the long tubes they have (their maps aren't
stock, so the server bakes them). The K24 with the K20R head needs a programmable ECU.
Specs and outputs: the reference. Sold: long blocks and heads at engine shops, stock ECUs and the
cast manifolds at car workshops, `k.*` at tuning shops.

## The D and H families

The Harlow's engines (see "The Harlow").
`D-series turbo four` (D23T, 2.3, 9.5:1) and `H-series V8` (H50, 5.0 cross-plane
`Layout::V8`, 12.0:1): twin-cam heads with intake and exhaust phasers (`Block::phaser`,
`exhaust_phaser`), so their locked ECUs phase both cams. They share one bellhousing
pattern (`H_D_BELLHOUSING`, "H/D-series"), so their engine mounts are named by family
(`items::mounts_name`), and one gearbox bolts to both: "6-speed (inline, H/D pattern)"
(`gearbox.6-speed-inline-h-d-pattern`; 3.66 … 0.65, 55 kg, 600 N·m, clutch 620). Inline,
so it fits the Merrow's "Gearbox" slot too, but bolts to neither the R80 nor a K (no
adapter plates for it), and the Merrow's gearbox not to them: a D or H drives in the Merrow
only with this gearbox (`a_d_or_h_goes_into_the_roadster_with_its_own_gearbox`).
- **The D23T is the first factory turbo**: its preset fits `turbocharger.medium` on the
  cast `d.manifold.turbo` (the family's first manifold, with one mount),
  `intercooler.large`, wastegate 1.0 bar. Everything factory goes through
  `Parts::hardware` of the preset (the block alone is NA): `engines::ecus` calibrates
  the stock ECU on it, `store.rs`'s stock maps and `is_factory` follow it, and
  `items::assemble` puts the turbo on the mount and the intercooler in the car
  (`a_factory_turbo_engine_goes_into_the_tree_whole`).
- **The D23T misses its torque and spool targets** (power is met): knock-limited at 9.5:1
  on 95 RON (no direct injection, user's decision: more boost makes no more torque),
  the medium turbo in at 3000 rpm, the small one hunting (backlog). Numbers in the
  reference; `the_pony_engines_make_their_numbers` holds both, `pony_engine_curves`
  prints them. Accepted as it is (user's decision).
- The automatic for both: "10-speed automatic (inline, H/D pattern)"
  (`gearbox.10-speed-automatic-inline-h-d-pattern`): 4.70 … 0.64,
  reverse 4.87, 95 kg with its fluid, 800 N·m, `Automatic` capacity 117 (stalls the H50
  at ~2580 rpm, the D23T off boost at ~1740), multiplication 2.0, coupling 0.87, lock-up
  900 N·m, shift 0.25 s. Its clutch torque means nothing.
- Sold: long blocks and heads at engine shops; `engine.d23t`, `engine.h50`, the stock
  ECUs, the cast manifolds, both gearboxes and the D23T's turbo and intercooler at car
  workshops; `d.*`, `h.*` at tuning shops.

## The F series

`F-series V8` (bellhousing `F-series`, its own): the F47 ("4.7 V8", 4.73 l, 10.0:1,
pushrods, two valves, hydraulic flat tappets: `Head::SMALL_PUSHROD`), a 60s small block
for the Corwin (see "The Corwin"), fed by a carburettor (see "ECUs").
Its cast log manifolds
(`f.manifolds.stock`) from the factory, tube headers (`f.headers.tube`) at tuning shops.
Its cam is abstract like the R80's (290° on a 134° lobe separation: see "Engine model").
Specs and outputs: the reference.

## The N series

`N-series four` (bellhousing `N-series`, its own: `N_BELLHOUSING`): the N16 ("1.6 DOHC
four", 78 × 83.6, 9.4:1, fixed cams, `Head::TWIN_CAM`, no knock sensor), a small
twin-cam set along a light roadster's nose, for the Linnet (see "The Linnet").
Its cam is abstract like the F47's (256° on a 130° lobe separation: a real cam made
~160 N·m, far over the 136 the real engine makes). Manifolds as the B series' without
the 4-2-1 (`n.manifold.stock` from the factory). Specs and outputs: the reference. Sold:
the long block and head at engine shops, `engine.n16`, its ECU, injectors and cast
manifold at car workshops, `n.*` at tuning shops.
- The N gearbox takes a K-series four through `adapter-plate.k-to-n` (user's decision; `chassis::adapters`,
  9 kg like the K-to-R plate; sold where `adapter-plate.*` is: the tuning shops and the
  engine shop). Its 200 N·m stays its limit: a K20R over it wears it (user's decision).

## The K cars

Chassis places 2–4, all front-drive with transverse bays sized for a K, its gearbox and
the K20R's 960 mm long tubes (bay 0.85–0.9 m long, header room 1.2: no factory offering
capped):
- **Tessel** (tall one-box three-door; `tessel.2-0` K20, `tessel.2-0r` K20R), **Aldine**
  (four-door saloon with a boot: "Boot lid", "Boot spoiler"; `aldine.2-0` K20,
  `aldine.2-4` K24), **Bothy** (tall box, four doors, a "Tailgate" (one part, a dark seam
  at the belt), tall load space; `bothy.2-4` K24, `bothy.2-4-awd` with a reactive centre
  coupling, its AWD rear subframe, rear drive shafts and prop shaft; floor tunnel
  `Tunnel::Factory`). Specs, masses and measured times: the reference.
- Layouts (`catalogue/items.rs`'s `layout`) say lid, spoiler, rear bench and
  `rear_doors` (slots "Left/Right rear door", part `<chassis>.rear-door`; slot needs found
  by name). Brakes are `scaled_brakes` of the hatch's. They don't power-slide (front
  drive).
- Traffic weights (`Chassis::traffic`): Vireo 3.0, Aldine 2.0, Bothy 1.6, Harlow 1.0,
  Tessel 0.8, Linnet 0.5, Corwin 0.3, Merrow 0.15 (~1 in 62), Skerry 0.

## The Harlow

Chassis place 5: a modern long-bonnet fastback 2+2 (shaped like the sixth-generation
pony car), class "Coupé", rear-wheel drive
through "6-speed (inline, H/D pattern)" (on the shell's "Gearbox" slot), floor tunnel
`Tunnel::Factory`, the differential in its factory rear subframe. Trims `harlow.2-3t`
(D23T, 3.31, open, 235/55 R17, vented front, solid rear discs) and `harlow.5-0` (H50,
3.55, limited slip, 255/40 R19 / 275/40 R19, `front-vented-large` four-piston, vented
rear). Its own brakes (`coupe_brakes` in `catalogue/items.rs`, not `scaled_brakes`:
those are 83 % front, too much for a 52 % front car); the big six-piston kit at tuning
shops. Struts in front, wishbones at the rear (`linkages`). "Boot lid", "Boot
spoiler", rear bench, two doors. Specs and measured numbers: the reference.
- **Automatic trims** `harlow.2-3t-auto` and `harlow.5-0-auto` ("Harlow 2.3T
  Automatic", "… 5.0 Automatic"; `TrimSpec::id` sets the id where it isn't the name's
  slug): the manual trims with `items::HARLOW_AUTOMATIC` and a 3.15 final drive, 40 kg
  heavier by the gearbox. Listed after the manuals, so `trim_of` (a chassis' engine's
  stock car) stays the manual. Half the traffic Harlows sound like automatics
  (`traffic::powertrain::Powertrain::automatic`, by a bit of the driver's seed; user's
  decision). Tests: `sim::automatic` (see "Cars" for the gearbox).
- Accepted as they are (user's decisions): the 5.0 is ~70 kg lighter than the real one
  (1618 kg; the trims differ only in engine, wheels and brakes, no per-trim mass), and
  the test bot's 0–100 km/h times are ~1 s slower than the real cars'.
- **Its body has a waist** (doors 6 cm in from the arches): `Body::plan`, a half-width
  outline that `half_width` follows instead of the nose/tail taper (empty on every other
  car). Its outlines (deck, cabin, plan, tumblehome) are in one block in `harlow()`;
  a new model changes only them.
- Bay: front, longitudinal, 1.05 m wide (the H50's 0.80 with room for its long tubes:
  header room 1.0, the D's 900 mm and the H's 800 mm uncapped).
- Tests: `the_harlow_is_what_the_plan_says`, `the_harlow_goes_and_stops_in_its_time`,
  `a_power_slide_can_be_caught` (the 5.0 with traction control; without, the bot spins
  it in second).

## The Corwin

Chassis place 6: a sixties long-bonnet fastback 2+2 (shaped like the first-generation
pony car's 1965–66 fastback), class "Coupé", the F47 along the nose (its carburettor:
see "ECUs"), rear-wheel drive through the shell's "Gearbox" slot, floor tunnel
`Tunnel::Factory`, a limited slip in its factory rear subframe. Trims `corwin.4-7` ("4.7":
"4-speed (inline, F pattern)", 3.00) and `corwin.4-7-auto` ("4.7 Automatic":
`items::CORWIN_AUTOMATIC`, "3-speed automatic (inline, F pattern)", 2.80, 25 kg heavier),
both 205/70 R14 on steel rims, the "Classic" compound (`tire::CLASSIC`), "Front disc
brake" and "Rear drum brake" (`classic_brakes` in `catalogue/items.rs`; a four-piston
kit and a rear disc conversion at tuning shops, both needing 15" rims). "Boot lid",
"Boot spoiler", rear bench, two doors. No rear anti-roll bar: its rear bars' sizes start
with 0 mm, "None" (`RollBars::label`), the factory's. Specs and measured numbers: the
reference.
- The F series' gearboxes (their own `F_BELLHOUSING`): the four-speed (2.78 … 1.00,
  45 kg, 500 N·m, clutch 450) and the three-speed automatic (2.46, 1.46, 1.00, reverse
  2.20, 70 kg, `Automatic` capacity 121 (stalls the F47 at ~2200 rpm), multiplication
  2.1, coupling 0.85, no lock-up (`lockup` 0), shift 0.45 s). Inline, so the Merrow's and
  the Harlow's "Gearbox" slots take them too, but they bolt to nothing else.
- Its rear: a live axle on leaf springs (`Linkage::LiveAxle`; see "Cars").
- Traffic weight 0.3; half its traffic cars sound like automatics (as the Harlow's).
- Tests: `the_corwin_is_what_the_plan_says`, `the_corwin_goes_and_stops_in_its_time`.

## The Linnet

Chassis place 8: a small, light open two-seater of the late eighties (shaped like the
first-generation small Japanese roadster, under a made-up name; name, engine family and
closed pop-ups the user's decisions), class "Roadster", the N16 set back along the nose
(bay "front-mid, longitudinal", 0.9 m wide so the N's long tubes fit uncapped), rear-wheel
drive through "5-speed (inline, N pattern)" (`gearbox.5-speed-inline-n-pattern`; 3.136 …
0.814, 30 kg, 200 N·m; inline, so the other rear-drive shells take it too, but it bolts
only to the N series) on the shell's "Gearbox" slot, floor tunnel `Tunnel::Factory`, an
open differential in its factory rear subframe. Trim `linnet.1-6` ("1.6": 4.30 final
drive, 185/60 R14 on alloys). Its own brakes (`small_roadster_brakes`: vented front,
solid rear discs, a four-piston front kit at tuning shops; the rear held light so the
track springs and race tires don't lock it). Layout as the Merrow's (two seats, "Boot
lid", no rear bench). Double wishbones all round. Traffic weight 0.5. Specs and measured
numbers: the reference.
- Always open: the soft top folded behind the seats is part of the model; no hard top,
  no top up.
- **The pop-up lamps are drawn closed** (user's decision; working ones in the backlog):
  the head lights at night shine from the bumper's parking lamps (the model's only
  `Lamp` faces in front; the side marker is glass so it doesn't pull their centres back).
- Factory pressures 2.25 / 2.1 (what `factory_pressures_suit_the_tires` wants, not the
  real car's 1.8).
- A K swap (the user's): `linnet.engine-mounts.k-series`, `engine.k20` and
  `adapter-plate.k-to-n` bought at a tuning shop (shipped to a car workshop), which fits
  them with the N16 off in any order (the K's transverse gearbox stays out, the trunk or
  held); the N16's ECU stays (locked to its maps), the K's own is sold at car workshops. Tests `a_k20_goes_into_the_linnet_a_part_at_a_time`,
  `a_k20_goes_into_the_linnet_plate_first`.
- Tests: `the_linnet_is_what_the_plan_says`, `the_linnet_goes_and_stops_in_its_time`.

## The Skerry

Chassis place 7: a single-seat formula car (F3-sized, user's decision; made up, no real
car), class "Formula", to show aerodynamics (Gerach's roads left as they are). Trim
`skerry.2-0`: the K20R behind the driver (bay "middle, longitudinal", width 0.92 so
the long tubes fit: no bake), "K 6-speed close-ratio (transaxle)" (an H-pattern box with synchros, renamed from
"sequential", user's decision; it keeps the id `gearbox.k-6-speed-sequential-transaxle`
as saved cars have it, `items.rs`) on the shell's "Gearbox" slot with a limited slip in it, 235/40 R13 / 295/45 R13 on the race compound,
its own brakes (`formula_brakes`). Never in traffic, no hold (nothing carried). A quick
rack: 240° lock to lock (`wheel_range`, the road cars 540°; user's decision) for its
21.8° (`max_steer` 0.38), 5.5:1.
Trim `skerry.2-0s` ("2.0S", user's decision): the same with the supercharged K20S (see
"The K family") on the dog box (`items::SKERRY_DOG_BOX`), 16 kg heavier (the
supercharger and intercooler in `Family::built_mass`).
- **Layout** (`Layout::formula`): body slots Nose (front bumper's panel) with the
  Front wing on it (the lip's), Engine cover (bonnet's), Left/Right mirror, Rear wing
  (rear spoiler's) and Diffuser on the shell; the sidepods are the shell's; one seat;
  no fenders, doors, lid, skirts, rear bumper, flares or kits. Parts in `formula_body`:
  both wings are `Aero::wing` with the angle knob, a "Low-drag rear wing" at tuning
  shops, the diffuser carries the floor's ground effect. Only the stock springs, with
  a "Ride height" knob (−20..+30 mm).
- **The dog box** "K 6-speed dog (transaxle)" (`gearbox.k-6-speed-dog-transaxle`; see
  "Cars", dog boxes): the close-ratio box's ratios, 400 N·m, clutch 420, 0.05 s shifts, at car
  workshops and tuning shops (user's decision), so the 2.0 takes it too (only the
  Skerry's bay takes a transaxle).
- **The transaxle** (`GearboxKind::Transaxle`): its differential in it, the factory
  rear subframe has only a "Rear drive shafts" slot (`rear_defs`), rear shafts made
  without a tunnel (`shaft_defs`); `items::driveline` needs them ("Nothing drives the
  wheels").
- **Open wheels** (`Body::open_wheels`, on the wire): the tests that want the body
  over the wheels, doors, a lid or a driver on the left take it into account; the
  filler is on the tub over the tank (`gas::filler`), the radiators and battery in the
  sidepods, the exhaust over the floor to the gearbox's end, the transaxle's shafts
  drawn (`mechanicals.rs`). Its body's roll inertia is a box as wide as the track
  (`CarSetup::new`): as wide as the tub it shook itself up standing still.
- `Body::floor` 0.1: lower, the collision box (out to the wheels) met the road as the
  car rolled and pumped energy into it (5 cm bounced it off the ground).
- No head lamps: no head lights at night.
- The rear wing's angle is `CarBuild::wing` (`assemble` sets the knob from it), so the
  trim sets it to the knob's default; the front wing's lives only in the tree.
- Tests: `sim::aero` (its weight on the air, more grip the faster, wings against top
  speed, braking from 200, the floor clear at top speed); numbers in the reference.

## The chassis shop

Shop kind `chassis` (`ShopKind::Chassis`; the repo's "Karosseriebau Knockäcker",
Reckendorf, beside the car workshop there): welds parts into the shell for good, bought
like any part and fitted only there. Welded slots (`SlotDef::welded`: trades
`CHASSIS`) take a part once: it's never taken off, swapped, sold or carried again, and
takes the car's paint (user's decision: no shell variants, so welded parts combine).
The window says so ("Welded in for good"). Now: the floor tunnel (`<id>.tunnel`,
provides `TUNNEL`) on the Tessel and Aldine; the Vireo takes no AWD parts (user's
decision); rear flares (`<id>.flares.rear`, welded slot "Rear flares" on every shell).
- **Arches** (user's wish: fenders limit the wheels): `items::wheel_room` is the shell's
  `Chassis::room` widened by the parts at the arches (`Does::Arch { wider }`): widebody
  fenders (`<id>.fender.wide`, tuning shops; the narrower of the two counts) at the front,
  welded rear flares at the rear, each `ARCH_WIDER` 40 mm. `Bench::finish` and the tire
  shop's sizes check every wheel against it. The wheel stays centred on the track (no rim
  offset yet), so the limit is the width. Both are drawn as the stock body (no model
  pieces yet: see the backlog).

## Drivetrains made of parts

The drive is worked out from the tree (`items::driveline`; see "Cars"). Kinds
`RearSubframe` (chassis slot "Rear subframe", required; `Does::RearSubframe { mount }`:
with a mount it has "Rear differential" and "Rear drive shafts", both optional),
`PropShaft` (chassis slot "Prop shaft" where `Chassis::tunnel` isn't `Never`; needs
`items::TUNNEL`, provided by a `Tunnel::Factory` chassis or a welded floor tunnel), `Tunnel`
(welded slot "Floor tunnel" on `Tunnel::Kit` chassis), `DriveShafts`, `Centre`
(an AWD gearbox's optional "Centre coupling" slot; `centre.reactive`, `centre.open`,
`centre.viscous`). Per chassis (`rear_defs`): `<id>.rear-subframe` (with a mount if the
factory gearbox is inline), and with a tunnel or kit `<id>.rear-subframe.awd`,
`<id>.prop-shaft`, `<id>.rear-drive-shafts`, `<id>.tunnel` (Tessel, Aldine). The
inline gearbox has no differential slot: the Merrow's limited slip is in its factory rear
subframe.
- Rules: a piece missing on the way to an axle leaves it undriven; a prop shaft with
  nothing to turn it or nothing to drive turns nothing, and a car may drive no wheels
  (`Driveline::driven`, `problem` says why). So a conversion goes in any order; a new AWD
  gearbox comes without a coupling.
- Masses: each part's own, when fitted (`car::hung_masses`, see "Parts with physics");
  the factory's, which the body carries for a fitted group, are found in the chassis'
  first trim's tree by kind (`items::factory_car`), never by id.
- Shops: car workshops sell every chassis' rear parts, `centre.reactive`;
  tuning shops `centre.open`, `centre.viscous`, `differential.limited-slip`. Showrooms
  list a chassis' trims (`items::trims_of`).

## Drive shafts

`Does::DriveShafts { torque }` and `Does::PropShaft { torque }` (N·m each shaft takes for
good; the prop shaft's before the final drive), `Wear::Shaft`, from `shaft_defs`: per
chassis `<id>.drive-shafts` (front, required on chassis whose factory gearbox is
transverse), `<id>.rear-drive-shafts`, `<id>.prop-shaft`, each also `.uprated` (1.5×)
and `.race` (2.2×; prop shafts no race), same masses. Stock ratings (`stock_shafts`, in
the reference) are each ~1.2× the most a factory car of the chassis passes floored
(`factory_cars_keep_their_shafts`). `items::shafts` finds the three,
`Driveline::shafts` puts their ratings into `EngineSetup::shafts`. `Condition::shafts`
(from and to `Drivetrain::shaft_wear`, `shaft_mut`); `Car::rebuilt` keeps a shaft's wear
while it's the same part, `place` (R, rescues) always: a broken one stays broken until a
workshop fits another. Shops: car workshops the stock ones, tuning shops
`*.drive-shafts.*`, `*.rear-drive-shafts.*`, `*.prop-shaft.uprated`. The fitting window
shows "Takes … N·m".

## The rear-engine subframe

`<chassis>.rear-subframe.engine` ("Rear subframe with an engine bay", 45 kg) for the
Vireo, Tessel and Aldine (`REAR_ENGINED`; not the Bothy or Merrow):
`Does::EngineSubframe(EngineBay)` of `Kind::RearSubframe`, optional slots "Engine mounts"
(the front subframe's mount, `<id>.engine-mounts`) and "Drive shafts". Its bay
(`rear_bay`): "middle, transverse", the front bay's width and height, 0.95 m long, header
room 1.1 (the K20R's long tubes fit: no bake), engine and gearbox as far ahead of the
rear axle as the factory's are of the front one.
- **Where the engine is**: `items::engine_subframe` (fitted, even empty), `powertrain`
  (the subframe if it holds the engine, else the car), `rear_engine`; `resolve`,
  `driveline` (`Drive::Rear` through the gearbox's own differential and the subframe's
  shafts, rated as rear), `car::hung_masses` and `mechanicals` look there.
  `CarBuild::rear_bay` (on the wire) and `CarBuild::bay()`; `Chassis::fit_in` checks
  against any bay.
- Rules (`items::bay_problem`, in `resolve` and `Bench::finish`): one engine and one
  gearbox to a car, no rear bench with an engine subframe. Front drive shafts or a prop
  shaft left with the engine at the rear turn nothing.
- **Fitting** (`fitting::convert`, also in `with_fitted`): an engine subframe in place of
  one without takes the engine mounts off the front subframe (engine and gearbox on
  them) and the car's front drive shafts, and the rear bench comes off; the other way
  they go back. Only car workshops do it, with the subframe brought (bought at a tuning
  shop; car workshops' lines name exact stock ids) or new where one sells it; engine
  shops work on the engine in it. Test `the_hatch_gets_its_engine_behind_the_seats`. The window's tree shows the powertrain where it hangs
  (under the engine subframe), hides the rear bench and
  the car's empty front shafts, and says what moves.
- `fitting::mid_engined(catalogue, trim)` (tests) builds one.
