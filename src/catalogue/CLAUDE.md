# Notes: Catalogue, owned cars and parts

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/catalogue/`; keep it up to date.

## Server catalogue

The game knows no cars or parts by itself: the server defines which exist and tells
players on joining, like shops and events. User's decisions: car changes are requests to
the server; the server sends engine maps (the client doesn't bake factory engines); the
catalogue is Rust data in the server (a `--catalogue FILE` maybe later).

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
  switching cams, a `TurboKit`, a `SuperchargerKit`, `Wideband`; a slot has a `Readout`
  and `needs_turbo`. Traffic's chassis weights are `Chassis::traffic`.
- Wire (`catalogue/wire.rs`): the whole catalogue, checked to hold together on reading.
  `Reader::with(bytes, catalogue)`/`decode_with`: cars (`CarBuild`, `Parts`, `Looks`,
  `CarSpec`) only read with a catalogue.
- After `Welcome` the server sends `Catalogue` and `YourCar(spec)` (the start car); lent
  cars and the own car given back come as `YourCar` too. The client
  (`client::take_your_car`) builds what it's told; there's no car before joining (the
  camera looks down the spawn's road under the start menu); shops open once there's a
  car (`garage::open`).
- Maps: `ToServer::Maps { fingerprint }` → `ToClient::Maps { fingerprint, text }` (zlib,
  `wire::Blob`; none if the server hasn't got them). The server gives a car only once it
  has its engine's maps (stock, or baked on the server: `BakedMaps`); `take_your_car`
  waits for them when not in the maps cache (`workshop::keep_text`) and bakes only if
  the server has none (`Connection::baking`, without blocking). The dyno's runs bake for
  the copy on its rollers and keep the maps in the cache; cams and tune go to the server
  as works when it's driven out.
- `CarSetup::to_look_at` (blank maps and ECU, `EngineMaps::blank`, `Ecu::blank`) is for
  cars only looked at: the showroom's and traffic's.
- Not done: the race editor uses the built-in catalogue (biggest car box); a catalogue
  file.

## Owning cars and parts

### Design decisions (user's)

The game is about tuning every aspect of a car.
- **Parts are items** you own (a catalogue definition + condition), fitted to cars or
  carried. A car is a chassis with parts in slots; the engine is a long block plus
  bolt-ons. Body parts and most other parts are chassis-specific. A stock car is an
  assembly of part definitions, in trims (more than the engine); no generated stock
  parts. Catalogue entries are never meant to be removed (if one is, its items go,
  smoothly).
- **Money**: a wallet per account; catalogue prices are all 0 € for now (shops' new parts
  and cars are free), so money moves only at the dealers, marketplace and impound lot.
  Earning comes later; special parts only from multiplayer events (later).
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
- **Slots**: body parts are all optional (missing ones add drag); a car always has an
  engine; taking an engine out is only a swap. Engines come out whole (bolt-ons on); the
  ECU, exhaust after the manifold and cooling stay with the car. Rims and tires are items
  of their own, put together only at the tire shop. Springs, dampers, brakes, wheels per
  corner (the left one counts for per-axle values). Doors are parts. Gearboxes are worked
  on by car and tuning shops, not the engine shop.
- **Shops**: car workshops sell stock parts and fit any non-long-block part; tuning shops
  the same with aftermarket parts; tire shops wheels and tires; the engine shop works only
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
- Cars look like early-90s/2000s cars of their kind, made-up names, no real badges.

### Items (`src/items.rs`, definitions in `catalogue/items.rs`)

- `PartDef` (string `id`, `Kind` of slot it goes in, `Does` what the game's code does
  with it, `fits` chassis names, size box, mass, price in cents, painted, `Knob`s,
  `SlotDef`s, `wear`, `bores`, `needs`/`provides`, `absent`, `engines`). `Item`
  (definition by place in `Catalogue::defs`, paint, `variant` (rim and tire sizes index
  `Rim::all`/`TireSize::all`, anti-roll bars the chassis' sizes, a block's oversize),
  knob values, slots, wear). `Trim` (a stock car's tree, from `trim_specs`; trims may
  name their own gearbox and final drive). `items::Assembly` (the factory engines as the
  trims have them, `engine.<code>`).
- Engine slots sit in the long block (`LONG_BLOCK_SLOTS`), the head (`HEAD_SLOTS`), on
  the engine (`ENGINE_SLOTS`, and its exhaust manifold with turbos on its mounts) or in
  the car (`CAR_SLOTS`). Cam gear timing and boost are the engine item's knobs, brake
  force and balance the chassis', camber and toe each damper's, pressure each tire's,
  ride height the springs', wing angle the wing's.
- **The bridge**: the simulation and the shops use `CarBuild` + `Parts`; `Item::resolve`
  works them out of a tree (the left corner of an axle counts), `items::assemble` puts a
  changed `CarBuild`/`Parts` back into a tree, keeping what they don't say (a new paint
  goes on every painted part; a part that does the same as asked stays). `CarSetup::car`
  is the tree; shops rebuild with `CarSetup::changed`; `CarSetup::with_car(build, parts,
  engine, car)` works out what `CarBuild` doesn't say from the tree.
- `CarSpec` on the wire is the tree and the tune; reading checks every item
  (`Item::fine`: in the catalogue, in a slot of its kind, required slots filled, knobs in
  range, `SlotDef::needs` (lip → front bumper, mirrors → doors, spoiler → hatch,
  diffuser → rear bumper), `items::unmet_need`, engine and drivetrain misfits). Loose
  parts may lack what their slots require.
- `PartDef::absent`: the "None" turbo, intercooler, catalyst: stands for nothing, put in
  when taken off, never kept.
- A factory car is its trim's (`CarSetup::factory_in`, `to_look_at`, via
  `items::trim_of`), so the start car, a showroom purchase and lent cars are trims.
- **Wear** on items: `PartDef::wear` (`items::Wear`: pistons, rods, valves (in the head),
  head gasket, bearings (crankshaft), turbo, tread, pads, clutch, gears, shaft),
  `Item::wear` (a value per cylinder or rib, trailing zeros left out, at most
  `MOST_WEAR` 12). `Condition::put_on` puts a car's live `Damage` and treads on its
  parts, `of_parts` reads them back; the server does that around every shop's work
  (`stash::try_work`), so a new part is new, one taken off keeps its wear, and parked
  cars carry it. The "Internals" slot (forged rods/pistons) carries no wear.
- Shots: `LINEUP` counts stock cars (each chassis × factory engine; its straight is in a
  forest); `OFFLINE=1 CARCAM="-6,1.3,0"` shows the car side on in the village;
  `TRIM="chassis,option"` any stock car (`TRIM=1,0` the Merrow).

### The Merrow

Chassis place 1: an early-90s open V10 roadster (made up), the R80 at 0.42 m behind the
front axle, rear-wheel drive, limited slip (in its factory rear subframe), 1460 kg full
(49.8 % front), 2.44 m wheelbase, 4.45 × 1.92 m, 275/40 R17 front and 335/35 R17 rear on
9.5"/11.5" alloys, its own vented discs (`merrow.brake.front-vented`/`rear-vented`), 85 L
tank, two seats (no "Rear bench" slot; "Boot lid", `catalogue/items.rs`'s `layout`), a
trunk over the rear axle, side pipes; trim `merrow.r80`, paint "Dull navy", gearbox
"6-speed heavy duty (inline)" (700 N·m, clutch 720; gearbox definitions are made for the
chassis whose gearbox is of their kind). 0–100 in 4.7 s (`zero_to_hundred`, ignored).
- An open car's first opening is its cockpit (`Body::cockpit`): deck open there, sills
  round it, a bulkhead behind the seats; `Body::bulges` (bonnet ridges) and `side_pipes`.
  Mechanicals: a longitudinal V, gearbox case, prop shaft, differential and half shafts.
- Handling: `a_power_slide_can_be_caught` floors it on the circle in second and third
  **with traction control** (caught); without, the bot spins it (`power_slides` prints
  gears 2 and 3; `trace_power_slide` reads `SLIDE_GEAR`, `SLIDE_TC`).
  `traction_control_launches_the_roadster`; ABS stops it from 90 km/h in ~28 m (33
  without).
- Shots: the showroom's second car is `ArrowRight` on its first row.

### The body in pieces (`body.rs`, `mechanicals.rs`)

- `body.rs` builds the body from a `Dress` (the shell's colour and each fitted body
  part's, `items::dress` from the tree: the first of a pair of slots is the left one;
  `Side::Middle` for single ones). Regions of the outlines are pieces: `Body::bumpers`
  (below `bumper_top`, a crease point in every lower-body section), `Body::door` (the door
  glass from the windscreen's base to the rear edge), bonnet, hatch, fenders; the rest is
  the shell. Details belong to the piece they're on (`piece_at`). Lip, skirts, spoiler,
  diffuser, mirrors, wing are shapes of their own (`add_ons`), drawn only with what
  they're fitted to.
- The shell is hollow: the lower body has inner faces (`Builder::skinned`), the deck is
  open under the greenhouse (sills, a bulkhead at the windscreen's base), the
  greenhouse's painted panels have inner faces, its glass none. A cabin point's glazing 2
  is a painted side with the rear window glazed (the C pillar). Loft ends are strips
  across (`Face::Cap`).
- `mechanicals.rs` draws what's under the body from the tree as a second mesh (cached by
  `mechanicals::key`): engine from its family and layout (transverse: exhaust towards the
  bulkhead, gearbox on the left), cam cover by its head (one narrow hump over a single
  cam, a ridge over each of two; red on a reworked head), intake, filter, manifold,
  turbos, supercharger, radiator, battery, seats, dashboard, tank, exhaust line.
  `Looks::car` is the tree; `visuals` caches bodies by `Dress::key`.
- Shots: `UNFIT="Bonnet,Door"`, `FIT="FrontLip,SideSkirt,Diffuser"`, `FITPAINT=0` dress
  the lined-up or `OFFLINE` car; `FITIDS="id,…"` puts parts by id into the first slot of
  their kind (manifold first; fills every mount), `WING=12`; `CARCAM`'s fourth number
  looks that far ahead of the car's middle. **Never name a shot variable `STRIP`** (the
  dev shell exports it).

### Accounts and saving (`db.rs`, `net/accounts.rs`, `saved.rs`)

- `db.rs` (native only): sqlx `Any` over SQLite (bundled), MySQL/MariaDB, PostgreSQL by
  the URL's scheme (a plain path is an SQLite file made if missing); migrations per
  dialect in `MIGRATIONS`, `schema_version`; `?` placeholders numbered for PostgreSQL by
  `Store::sql`. Tables: `accounts` (name, `folded` lowercase unique, argon2 PHC hash,
  empty = no password (the default user's), `money`), `active` (the instance lock:
  taken if ours, missing, older than `STALE` 30 s, or by force alone; refreshed every
  `REFRESH` 10 s; deleted on leaving), `cars` (owner, text, `place`: `driven`,
  `garage`, `impound`; free text), `items` (place `garage` or `shop NAME`), `offers`,
  `tunes`. `Database` runs a `Store` on a thread of its own (current-thread tokio
  runtime, jobs in order; `db::Answer` enum sorted by `Accounts` into `answers`,
  `balances`, `market`; `flush` waits).
- Server: a player with accounts waits (`Peer::logging_in`) until the database answers,
  then `admit`: the saved car with its `Condition` given to the server's car when it
  starts (a move), else the start car (also when unreadable, logged). An account plays
  once per server, a name once (case-insensitive). Saved (`Shadow::kept`: the own car
  while one is lent) every `SAVE_EVERY` 60 s, when the player leaves, and by
  `Server::save_everyone` when the game's own server stops. The car driven is saved alone
  unless `Owned::revision` moved (then `save_belongings`, one transaction).
- `saved.rs`: `version 1`; a change that needs converting bumps it. `part` lines
  (tab-separated depth, slot name, def id, paint name, variant (rims/tires by label),
  `knob=value`s, `wear=…`); a definition gone drops its item, a slot renamed takes the
  part into a free one of its kind, a new required slot gets its first part, `RENAMED`
  maps renamed ids (e.g. `b18` → the B20's); then `fuel`, `cargo`, `tune` and the whole
  ECU (`Ecu::to_text_whole`), read into `Ecu::blank`, checked by a wire round trip.
- Server binary: `--database URL`, `--database-file F`, `--guests on|off` (off; needs a
  database), `server --database URL user add|password|remove NAME | list` (password from
  the terminal via rpassword, else a stdin line). NixOS: `database` (default
  `sqlite:///var/lib/car-sim/car-sim.db`), `databaseFile` (credential), `guests`,
  `car-sim-user` (runuser as car-sim, or root with a URL file).
- Playing alone: `Accounts::alone`, SQLite at `storage::data_dir()/alone.db`, user
  `default`. The start menu has `kit::password_field` (never saved).
- Tests: `db::tests` (all dialects through `on_another_database`, ignored,
  `CAR_SIM_TEST_DB=postgres://…|mysql://…`; tried against PostgreSQL 18 and MariaDB 11.4
  started by hand from nixpkgs in the scratchpad), `saved::tests`,
  `a_players_car_is_kept_between_sessions`; tests use `sqlite::memory:`. Shots get a
  fresh `XDG_DATA_HOME` each (`DATA=dir` keeps one); `JOIN` with `PASSWORD`.

### Garage park, trunks, owned things

- **Holds** (`cargo.rs`): `Chassis::hold`, 10 cm cells in areas with a floor and ceiling
  each (rear bench and passenger seat places only while their slot is empty; an engine
  subframe's bay closes its length, `Grid::close`); `Grid::pack` puts the largest first,
  turned every way, where its top ends lowest (a heightmap); packed afresh whenever the
  cargo changes, so nothing about places is sent. `CarSpec::cargo`/`CarSetup::cargo`
  (`set_cargo` keeps what fits) and `cargo_load` (each part's mass where it lies, loaded
  in `Car::load_fuel`).
- **Owned** (`owned.rs`, server `net/stash.rs`): `Owned` per `Peer` (garage cars as
  `Parked` spec + `Condition`, garage parts, parts held per shop name, impounded cars;
  limits `GARAGE_CARS` 50, `GARAGE_PARTS` 2000, `SHOP_HOLD` 20), told as
  `ToClient::Owned { owned: OwnedView, why }` (`Connection::owned`, `refused`).
  `ToServer::Stash` (`Unload`, `Load`, `ShipHome`, `Ship`, `Drive`, `FreeCar`) by where
  the car stopped (`Peer::at_shop`). Buying parks the old car in the garage unless traded
  in. Every `YourCar` the game builds is placed (`Prediction::forget_end`): the server's
  copy of a car built anew waits for that. `stash::belongings` saves a car being built
  anew from its spec and waiting condition.
- **Only some shops keep parts** (user's decision): `ShopKind::keeps_parts`: the garage
  park, the shops that fit parts, the used parts shop and the marketplace. Elsewhere the
  server refuses `Unload`/`Load`/`ShipHome` and shipping (`stash::keeping`); parts held
  at such a shop go to the garage on joining (`Owned::send_home_from_shops_not_keeping`;
  a shop no longer in the list keeps them).
- **Garage park** (shop kind `garage`; `garage/park.rs`): its window and the hall 250 m
  under the marker (a bay per car, at least 3, the car driven in the first; parts on
  shelves, `MOST_SHOWN` 120; the camera looks at the car whose row has the focus).
  `trunk.rs`: "Trunk and parts" in the window of every shop that keeps parts
  (`AtShop::stash`, a stack of `trunk::Screen`s; back pops it). The trunk can be looked
  into anywhere from the central menu ("Look in the trunk", `trunk::look_inside`, view
  only).
- **Special rescue**: `ToServer::Rescue { to }` (a gas station or car workshop),
  `Shadow::special_rescue` only for `Car::stranded`; the central menu lists the nearest of
  each; a carry takes at most `LONGEST_CARRY` (30 s).
- **Impounded** (a heist's bust): `Owned::impounded` (trunk and all), saved with place
  `impound` (`accounts::IMPOUND`), told as a count (`OwnedView::impounded`).
- Shots: `CARAT=frame` buys the `CAR` then (so the first car goes into the garage); the
  garage park `PLACE="-2680,-1793,150"`, `TAPS="Enter@200"` into the hall. Test:
  `a_player_keeps_cars_and_parts_in_their_garage`.

### Fitting at shops (`fitting.rs`, `garage/fit.rs`)

- **Shops file**: kinds `car`, `tuning`, `tire`, `engine` (`ShopKind::fits_parts`),
  `sells` lines (ids, `*` at the end a prefix; `Shop::sells`;
  `what_the_shops_sell_is_in_the_catalogue`). A shop sells nothing it doesn't list.
- `fitting.rs` (shared: the server's rules, the game's previews): `Work` (`Fit { slots,
  supply }` with `Supply` new `Part { def, variant, paint }` / `Assembly` / `Trunk` /
  `Held` / `Wheel(rim, tire)`; `Remove`; `Knob`; `Paint`; `Tune`; `MakeWheel`; `Split`;
  `Rebore`), `Path` = slot places from the car, or from a loose part
  (`fitting::IN_TRUNK`/`HELD`; `root_of`, `item_in`, `slot_kinds_in`; `shifted` moves a
  path's place when the part fitted comes from the same list).
- `Bench` does works in order on a copy, all or none; `finish` checks the car (bay
  problems first, needs, `fine`, `resolve`, every wheel against the room, brake rims, a
  wire round trip), sets the tune's ECU model to the fitted ECU's, puts what came off into
  the trunk, else held at the shop, else thrown away (said).
- Who does what: `fits_into` (car/tuning: all but rims, tires, long blocks and their
  insides; tire: wheels, rims, tires; engine: a long block into an engine, anything
  inside one (`in_long_block`), a whole engine into the car or a rear subframe),
  `knobs_at` (alignment: chassis, dampers, tires, springs, body parts; dyno: the engine;
  car/tuning: the final drive), paint at paint shops (shop paints only), tunes at dynos.
  A new part is one the shop sells, made for the chassis, a size it comes in, painted in a
  shop paint or the car's own; what's fitted to the old part moves into the new one's
  empty slots.
- Protocol: `ToServer::Work { id, works }` → `YourCar`, `Owned { why }`, `Done { id }`; the
  game builds the server's car once all its requests are answered (`Connection::work`,
  `waiting`, `server_spec`); settings changed in the game (alignment, paint, the dyno's
  cams and tune) go as works (`fitting::changes`, `only_settings`); any other local
  difference falls back to the server's car. `Buy { trim, trade_in }` only at a car dealer
  selling the trim (the `CAR_SIM_TRUST_PLACEMENTS` server anywhere); trading in drops the
  old car, trunk and all.
- Game (`garage/fit.rs`, in the workshop scene): the car's slots the shop works on by
  group, a slot's screen (fitted, take it off, new from the shop, brought), a ware's screen
  (sizes that go with what's on the wheel and in the well; paint), fit here / both on the
  axle / all four; the final drive's ratio; tire shops: a new wheel, loose wheels taken
  apart or made of a rim brought. Every workshop shows a part's wear ("worn 40 %",
  `fit::Bench::worn`). Paint shop: "What" picks the whole car or one body part.
- Tests: `fitting::tests`, `the_server_takes_a_car_changed_in_a_shop` (refused away from a
  paint shop), the garage test.
- Not done: the rack and engine stand showing what's picked, removing "None" parts from
  the catalogue, intercooler needing a bumper opening.

**Engine shop** (`ShopKind::Engine`; the repo's "Motorenbau Mühlbach", Baunach (120, 2700)):
- Bores: `items::OVERSIZES` (0, +0.25, +0.5, +0.75, +1.0 mm), `PartDef::bores` (long
  blocks and the Pistons slot's parts: `variant` is the oversize step), `Parts::bore` adds
  to the hardware's bore (maps change). `Work::Rebore { at, size }` (a block, only
  bigger); `finish` refuses pistons not the block's size (`bores_mismatch`); new blocks
  come only with the stock bore. It holds one engine and one long block per player
  (`engine_shop_takes`, also for unloading and shipping there).
- **The server bakes** (`shadow.rs`): maps neither stock nor in `BakedMaps` bake on a
  thread at the lowest priority (`setpriority(PRIO_PROCESS, 0, 19)`, Linux; scoped worker
  threads inherit it); a car already driving goes on as it was (`Shadow::pending`; `spec()`
  is the pending one, `driven()` what the game is to build), then is built anew and the
  player told (`take_switched` → `YourCar`). `BakedMaps` keeps the packed text too.
- Game: the Engine slot, its long block with a "Rebore" row, the internals, "Brought"
  (`Screen::Loose`), the rebore screen (one request of two works).
- Shots: `PLACE="120,2700,150"`, `TAPS="Enter@200"` onto the lift, then
  `ArrowDown@210;Enter@214` the engine, `ArrowDown@222;Enter@226` the long block,
  `Enter@234` the rebore.
- Tests: `an_engine_shop_works_on_long_blocks_only`,
  `a_rebored_block_takes_pistons_of_its_size`,
  `an_engine_kept_at_the_engine_shop_is_worked_on_and_swapped_in`,
  `saved::tests::the_wear_goes_onto_the_parts_it_is_in`,
  `the_engine_shop_bakes_a_rebored_engine_while_the_old_one_runs`.
- Not done: bore wear (pistons carry the knock wear), selling internals loose, a lower
  bake priority on non-Linux, the dyno's own bakes going to the server.

### Parts with physics

- **Seats' masses** count where they sit (`FRONT_SEATS`, `REAR_BENCH`); the chassis' mass
  is without them; a "Bucket seat" (6 kg).
- **Aero**: `Does::Body(Aero)` (drag, downforce front/rear at the design ride height,
  `ground`: share more per cm nearer the ground; a `wing` scales by its angle knob,
  `Aero::at`, numbers at `WING_REFERENCE` 10°, no lift at −4°); a missing piece adds
  `Panel::missing_drag` (mirrors take drag away); `CarSetup::downforce(lowered)` per axle
  from the axles' mean travel (`GROUND_LEAST`..`GROUND_MOST`), so ride height and pitch
  matter. "Rear wing" (`vireo.wing`, "Wing angle" 0–16°, `Dress::wing`).
- **Ride height**: sport and track springs' knob "Ride height" (mm, sport −40..0 from
  −25, track −70..+10 from −40), `CarBuild::ride_height`/`wing`, `AxleSetup::lowered`
  shortens the spring's rest length (`spring_rest_length`). Set at alignment shops.
- **Brakes** (`physics/brakes.rs`): `Does::Brake(Brake)` (torque per wheel floored,
  smallest rim, heat capacity, cooling, fade temperature, pad life in MJ); `BrakeState`
  per corner (temperature, pad wear, the pads' torque) in the `Corner` snapshot, heated by
  torque × ω, `grip` fades over `fade` (to `FADED` 200 K over) and falls with worn pads
  (past `WEARING` 0.8, `THROUGH` worn through). A "Big front brake kit" needs bigger rims
  (`fitting::finish` checks each corner). Brake parts aren't kept apart front/rear.
- **Clutch and gearbox** (`drivetrain.rs`): `clutch_wear` (by slipping work,
  `CLUTCH_LIFE` J per N·m; `clutch_grip` from 0.6 on), `Gearbox::torque` (5-speed 200,
  6-speed 360 N·m; more wears the gear in, `OVERLOAD_WEAR`), `gear_wear` per forward gear
  (synchro work ½·`SYNCHRO_INERTIA`·Δω²; `synchro_reach` shrinks from 0.5 to `SYNC_RPM`
  worn out: refused gears grind (`grind` 0.3 s with the automatic clutch) and stay out;
  double-clutching gets them in). `Condition` has `pads`, `clutch`, `gears`; `Car::place`
  keeps them, `rebuilt` for the same parts.
- **Superchargers** (`physics/engine/supercharger.rs`): `EngineHardware::supercharger`
  (Roots' displacement per rotor turn and leak area, or a centrifugal `Compressor`; ratio;
  belt drag; bypass `Diverter`), `Effect::Supercharger(SuperchargerKit)` (scaled like a
  turbo kit), slot `catalogue::SUPERCHARGER_SLOT` "Supercharger" (ids stay
  `turbocharger.*`), parts `ROOTS`, `CENTRIFUGAL`. The charge follows the blower's outlet
  temperature (`CHARGE_LAG`); `Engine::torque` takes the drive torque off
  (`blower_torque`). Not in the fingerprint (no bake); `Ecu::calibrated` reaches 300 kPa
  with any forced induction (`expected_charge`). Whine in the engine sound
  (`EngineCharacter::whine`, `WHINE*`).
- **Needs/provides** (tags, `items::unmet_need`, `fitting::needs_missing`): the Roots
  blower needs `BONNET_CUT_OUT`, provided by "Bonnet with a blower cut-out"
  (`vireo.bonnet.cut-out`) and by no bonnet at all (user's decision). The cut-out's frame
  sits on the bonnet's highest point (`Body::bonnet_top`), a dark opening when there's no
  blower.
- Telemetry (2) shows clutch and gear wear, downforce, boost, brake temperatures and
  pads; hints for fading brakes, worn pads, a slipping clutch and a grinding synchro.
- Shots: `FITIDS="vireo.bonnet.cut-out,turbocharger.roots-blower,vireo.wing" WING=12`
  with `OFFLINE=1 TRIM=1 FITPAINT=0 CARCAM="-2.4,2.3,3.2"`.
- Tests: `car::tests_with_parts`, `brakes::tests`, `a_worn_clutch_slips_and_wears_on`,
  `worn_synchros_grind_then_refuse_the_gear`,
  `torque_over_what_the_gearbox_takes_wears_the_gear`, `supercharger::tests`,
  `fitting::tests::a_big_brake_needs_a_big_rim`,
  `a_roots_blower_needs_a_bonnet_with_a_cut_out`.
- Not done: the dyno's boost knob for superchargers (fixed pulleys), an intercooler with
  a supercharger, supercharger wear, the tune after fitting forced induction (retune at a
  dyno).

### Trading (`trade.rs`, `net/trading.rs`, `dealers.rs`)

- **Wallet**: `START_MONEY` 5 000 €, cents everywhere (`euros` formats "5 000 €");
  `accounts.money` (a test checks the column default equals the constant) →
  `Peer::money` (guests and servers without a database: the start amount, for the
  session). Money changes only on the server: `Peer::pay(delta, accounts, catalogue)`
  adds it and, with an account, sends `Job::Pay` (`Store::pay`: `add_money` `WHERE money
  + ? >= 0` and the belongings in one transaction); `Peer::paid` when the database did it
  already. The memory's wallet is a lower bound: the lock refresh also reads wallets
  (`Answer::Balances`), taken only if the server didn't change that wallet since asking
  (`money_changes`, `Server::asked_money`). Shown in the central menu and every
  `shop_window` (`Shops::money`).
- **Used parts shops** (kind `used`): `trade::used_parts` makes up `USED_PARTS` (12)
  wares from the `sells` lines every `STOCK_PERIOD` (30 min; seeded by shop name, period
  and a per-server number, `net::trading::Stocks`), worn at random (`wear_out`), sold at
  `selling_price` (half of `worn_value`, at least 5 €); anything brought bought at
  `buying_price` (15 %, at least 1 €) and gone. While catalogue prices are 0, `new_value`
  is a guess per `Kind` (×2.5 for tuning ids) — so free new parts sold here make money.
- **Used car dealers** (kind `usedcars`): `used_cars` (`USED_CARS` 4 of the sold trims,
  any paint, `wear_by_mileage` 25–240k km), `car_price` (40 % of worn value, less up to
  45 % by mileage, in fifties), `Trade::BuyCar { trade_in }` (`stash::bought`,
  `spec_of_trim`), trade-in at `trade_in_price` (15 % of car and trunk).
- **Marketplace** (kind `market`; needs a database): table `offers`; `Store::offer` (at
  most `MOST_OFFERS` 20 each, saved with the seller's belongings in one transaction),
  `offers` (newest 300), `withdraw` (into the seller's garage), `buy_offer` (one
  transaction: the offer must still be there at that price, `DELETE`'s row count decides
  between two buyers, buyer debited (not a guest), seller credited). Answers in the
  `market` system (`trading::answered`); `Peer::market_waiting` stops `save_all`
  overwriting what the database did meanwhile, and a player leaving waits (`flush`).
  Guests buy, never offer.
- Protocol: `ToServer::Trade(Trade)` (`Look`, `BuyPart`, `Sell`, `BuyCar`, `Offer`,
  `Withdraw`, `BuyOffer`, `Release`), `ToClient::Stock`, `ToClient::Market`.
- Game (`dealers.rs`, `DealersPlugin`): window-only shops (no scenes); a price slider over
  `trade::price_steps` (1 € to 1 000 000 €); `dealers::inspect` (every part with its
  wear) for used cars, offers and garage cars. Screens are `trunk::Screen::Deal` on
  `AtShop::stash`; a window asks `Look` again every second until something came.
  `every_shop_is_by_a_road` also checks no two share a marker.
- **Impound lot** (kind `impound`, window-only, `dealers::impound`,
  `Screen::Impounded`): `Stock::impounded` (`trade::Impounded`: the car as worn as it is,
  its trunk, the fine); `trade::impound_fine` = `FINE_AT` (20 %) of car and trunk's
  `worn_value`, in fifties, at least `LEAST_FINE` (500 €). `Trade::Release { car }` checks
  the wallet and the garage's room, moves the car into the garage and pays the fine.
- Shots (300 frames): `PLACE="-2560,-1700,150"` (used parts), `"-1380,-1150,150"` (used
  cars), `"100,2450,150"` (marketplace); impound lot `PLACE="-1235,-1000,150"
  TAPS="Enter@190"`, 260 frames.
- Tests: `db::tests` (`wallet`, `market`), `trade::tests`,
  `a_used_parts_shop_sells_and_buys_parts`, `a_used_car_dealer_sells_worn_cars`,
  `players_trade_at_the_marketplace`, `the_impound_lot_gives_a_car_back_for_its_fine`.
- Not done: scenes for the dealers, shipping straight to the marketplace, earning money,
  prices at the other shops.

## Exhaust manifolds

**The manifold decides the layout; turbos sit in its mounts.** `Family::manifolds`
(`ManifoldDef`: id, name, `hardware::Manifold` (primary length, `Collector`, branches,
`made`), `mounts`), `Parts::manifold`/`Preset::manifold` (its place in the family's; sets
`Exhaust::manifold` before the parts' effects). Items `Kind::Manifold` (the engine's
"Exhaust manifold" slot, `PartDef::engines` = the family's name) and `Kind::Turbo`
(`turbocharger.small|medium|large`, the catalogue's `mounted` slot `TURBO`) on its mounts.
- Rules in `items::engine_misfit` (family, every mount the same turbo and knobs or none,
  no turbo with a supercharger), used by `Item::fine`, `resolve`, `Bench::finish`;
  `fitting::mounts`, `engine_on`, `made_for_engine`. Turbos go on and come off every mount
  at once; another manifold takes the turbos over only onto as many mounts.
- Manifolds: B `b.manifold.stock` (700 mm), `b.headers.short`, `b.headers.long-tube`,
  `b.manifold.turbo` (1 mount), `b.manifold.4-2-1` (850 mm, cast in pairs); R
  `r.manifolds.stock`, `r.headers.long-tube`, `r.manifolds.turbo` (2),
  `r.manifold.turbo-crossover` (1); K `k.manifold.stock` (650 mm), `k.headers.short`,
  `k.headers.long-tube`, `k.manifold.turbo`, `k.manifold.4-2-1` (850 mm). A version's
  block takes its factory manifold (`engines::with_factory_manifolds`).
- Physics: `EngineHardware::turbos` (`turbo_count`), each turbine and wastegate passing
  its share (`exhaust_pressure`), compressors and diverters × turbos (`tract_inflow`), one
  shaft state, one shared intercooler; `TurboKit::fit` sizes a turbo for the displacement
  behind its branch (efficiency +2 % per doubling, `TURBO_SCALE_EFFICIENCY`; twins spool
  quicker by lighter shafts). The fingerprint has the primaries, the collector and `made`,
  not the branches. The oil→coolant exchange grows with the engine (`thermal.rs`).
  `turbo_layouts` (ignored) prints them.
- Looks: `mechanicals` (`Headers`: cast logs with stubs or tubes, long ones low and far
  back, cast in pairs as a 4-2-1 (`Headers::paired`), the 10-into-1's left bank piped
  across to the right bank's turbo; a snail and compressor per filled mount, sized by
  the displacement behind it); `ExhaustSound::turbos` (twins whistle as two bands
  `TWIN_DETUNE` apart, together as loud as one).
- Shots: R80 bay from behind (`OFFLINE=1 TRIM=1,0 UNFIT=Bonnet
  FITIDS="r.manifolds.turbo,turbocharger.medium" CARCAM="0.4,2.6,-1.6,1.0"`), from the side
  (`UNFIT=Bonnet,Fender CARCAM="-1.6,0.8,-0.5,1.0"`), the Vireo's from above (`TRIM=0,0
  UNFIT=Bonnet FITIDS="b.manifold.turbo,turbocharger.medium" CARCAM="0.5,2.5,0.1,1.3"`);
  the manifold screen at the tuning shop: `CAR=1 PLACE="-1950,-3160,150"
  TAPS="Enter@200;ArrowDown*2@206;Enter@214;ArrowDown*2@222;Enter@230"`.

**How a manifold is made** (user's decision): `hardware::Manifold::made` (`Made::Tubes`,
`Cast`, `CastPaired`; in the fingerprint and on the wire; `ManifoldDef::cast()` derives
from it). `cycle.rs` reflects `TUBES_REFLECTION` 0.8, `PAIRED_REFLECTION` 0.6,
`CAST_REFLECTION` 0.45, `TURBINE_REFLECTION` 0.3 (any turbine inlet); a cast manifold's
merge is also a live restriction (`Exhaust::resistance`, the pipe's effective area ×
`Made::CAST_FLOW` 1.0 / `PAIRED_FLOW` 1.5; none while it feeds a turbine), so it needs no
re-bake to tune. Long tubes make 5–6 % more peak power than the K's cast 4-into-1
(`tube_headers_beat_the_cast_manifold`), the cast 4-2-1 between; on the 8-valve B16/B20
any header gains under 1 %. `factory_engines_on_their_manifolds` (ignored) prints every
factory engine on each of its family's manifolds.

## Cylinder heads

A head is an item (`Kind::Head`, `Does::Head { family, head }`) in the long block's
"Cylinder head" slot: `Family::heads` (`HeadDef`: id, name, the bore it's made for, cams,
valve springs, valve layout, port flow, its own phasers' ranges (the "Cam phasers" parts
only add to them)); each version's factory head is its preset's (`Preset::head`;
built-in ones made from the versions' blocks, `<code>.head`, `engines::with_heads`).
`HeadDef::fit` lays it over the block in `Parts::hardware` before the parts: valve sizes
stay what they are on its own bore (a 1.6 head on a 2.0 block has small valves for its
bore). The head holds `HEAD_SLOTS` (Porting (ids `porting.*`), Camshafts, Valve springs,
Cam phasers), wears the valves, and provides overhead cams. Any head of a family fits any
of its blocks. Engine shop work (`fitting::in_long_block`).

## ECUs

`Catalogue::ecus` (`EcuDef`: id, name, `EcuModel` (most cylinders, switching, phasers,
wideband, locked), `factory` code, `tune`); `Does::Ecu(place)`, `Parts::ecu` (`ecu_def`,
`ecu_model`), `Preset::ecu`. Built-in (`engines::ecus`): a stock ECU per factory version
(`ecu.<code>`, locked, its factory tune for 95 octane made from the baked maps when the
catalogue is built: the catalogue carries it, so the web client needn't bake),
`ecu.programmable-4` (cam switching, phasers, wideband), `ecu.programmable-10` (no cam
control). A locked ECU runs its tune on whatever engine (`EngineBuild::of_parts`,
`Bench::finish`, `saved::read`; `CarSpec` reading checks it); the dyno shows its readings
but no editor; `Work::Tune` on it is refused. Fitting refuses an ECU firing fewer
cylinders than the engine has. `Parts::is_factory` ignores the ECU. Tunes say `ecu
<name>`. Lambda sensor slot: `lambda-sensor.narrowband` stock, `lambda-sensor.wideband`
at tuning shops (`Effect::Wideband`).

## The Vireo's lineup

Chassis place 0, an early-90s three-door (4.07 m, 2.57 m wheelbase, 14" wheels, 820 kg
sprung). Trims `vireo.1-6` (B16; steel rims 185/60 R14, solid front discs, rear drums,
open differential), `vireo.2-0` (B20) and `vireo.1-6r` (B16R) with 15" alloys, 195/55 R15,
vented discs, rear discs, limited slip, roof spoiler. Takes no AWD parts (user's
decision). Its bay is 0.68 m tall so a K fits (a swap; the K20R's long tubes don't fit
beside it, header room 0.84).
- B16: 1.6, SOHC, 8 valves (`Head::SINGLE_CAM`, port flow 0.93), 153 N·m, 66 kW, 6300 rpm.
- B20: 2.0, SOHC, 188 N·m, 79 kW, 6000 rpm.
- B16R: 1.6, DOHC (`Head::B_R`, port flow 1.35), switching cams (`Block::high`: 212°/112°
  lifting 4.2 mm, out of breath past 6000, and 236°/108° × 1.8 lift), on
  `b.manifold.4-2-1` (the B16 and B20 keep `b.manifold.stock`), 171 N·m, 129 kW at 8000,
  8200 rpm; its locked ECU switches at 5500 (`the_b16r_switches_to_its_wild_cam`). Saved
  B16Rs keep the manifold fitted (no conversion).
- The B20 block with the B16R head (`the_twin_cam_head_on_the_two_litre_pays`): 209 N·m,
  125 kW, long runners peak it at 6500; short runners + forged rods (B20 rods cap at 7300)
  + the B16R's manifold ~134 kW at 7500; needs a programmable ECU (the B16R's runs
  1.6-litre maps), torque near the stock 5-speed's 200 N·m.
- Tests that break things with a turbo on the B16 use the B16R (`twin_cam_turbo`): the
  8-valve head doesn't breathe enough.
- Shots of the bay: `OFFLINE=1 TRIM="0,2" UNFIT="Bonnet" CARCAM="-0.9,1.9,1.5,1.5"`
  (`TRIM` 0,0 the B16, 0,1 the B20, 0,2 the B16R).

## The K family

`K-series four`, 115 kg: K20 (86 × 86, 9.8:1, fixed 236°/112° cams, 211 N·m, 119 kW at
6500, 6900 rpm), K20R (11.5:1, `Head::K_R`, cams switched at 5900 and its head's intake
phaser (`Block::phaser`, 50°), runners 400 mm, `k.manifold.4-2-1` from the factory
(`preset.manifold` = 4), 225 N·m, 160 kW at 7500, 8600 rpm; long tubes give it 163 kW),
K24 (87 × 99, 9.7:1, 242 N·m, 122 kW at 5500, 6500 rpm); each with its locked ECU.
Saved K20Rs keep the long tubes they have (their maps aren't stock, so the server bakes
them). The K24 with the K20R head (`the_k20r_head_on_the_k24_block_pays`): 260 N·m, 152 kW,
rods cap it at 7000; forged rods, short runners and long tubes 164 kW, race pistons 174;
needs a programmable ECU. Sold: long blocks and heads at engine shops, stock ECUs and the
cast manifolds at car workshops, `k.*` at tuning shops.

## The K cars

Chassis places 2–4, all front-drive with transverse bays sized for a K, its gearbox and
the K20R's 960 mm long tubes (bay 0.85–0.9 m long, header room 1.2: no factory offering
capped):
- **Tessel**: tall one-box three-door, 4.15 m, 2.57 m wheelbase, 50 L. `tessel.2-0` (K20,
  K 5-speed, 4.29, open, 195/60 R15, vented front, rear drums) 1194 kg full, 62 % front;
  `tessel.2-0r` (K20R, K 6-speed close-ratio, 4.76, limited slip, 205/45 R17,
  `front-vented-large`, rear discs, roof spoiler) 1208 kg. Paint Off-white.
- **Aldine**: four-door saloon, 4.80 m, 2.74 m, 65 L, a boot ("Boot lid", "Boot
  spoiler"), rear doors. `aldine.2-0` (K20, 205/60 R16), `aldine.2-4` (K24, 215/50 R17),
  both K 5-speed long, 4.44, open, vented front, rear discs; ~1360 kg, 62 % front. Paint
  Slate.
- **Bothy**: tall box, 4.30 × 1.82 × 1.79 m, 2.575 m, 60 L, four doors, a "Tailgate" (one
  part, a dark seam at the belt), tall load space (ceiling 1.5 m). `bothy.2-4` (K24, K
  5-speed short, 4.76, open, 215/70 R16 steel, vented front, rear drums) 1562 kg, 60 %
  front; `bothy.2-4-awd`: K 5-speed AWD, reactive centre coupling,
  `bothy.rear-subframe.awd` (open differential), `bothy.rear-drive-shafts`,
  `bothy.prop-shaft`; 1630 kg. Floor tunnel (`Tunnel::Factory`). Paint Khaki.
- Layouts (`catalogue/items.rs`'s `layout`) say lid, spoiler, rear bench and
  `rear_doors` (slots "Left/Right rear door", part `<chassis>.rear-door`; slot needs found
  by name). Brakes are `scaled_brakes` of the hatch's (× 1.28, 1.55, 1.9; front rims from
  15/15/16"): `front-vented`, `front-vented-large`, `front-big`, `rear-drum`, `rear-disc`.
- Measured (`the_k_cars_reach_a_hundred_in_their_time`): 0–100 Tessel 2.0 7.3 s, 2.0R
  6.2, Aldine 2.0 7.4, 2.4 7.5 (the K24 reaches 100 just in second; a 4.25 final drive
  didn't help), Bothy 8.4 (AWD 8.4); top speeds 223, 244, 222, 226, 187 km/h. The Bothy's
  load transfer is 63 % front on 61 % weight (a stiffer rear bar made the brake test lock
  its rear on track tires). They don't power-slide (front drive).
- Traffic weights: Vireo 3.0, Aldine 2.0, Tessel 1.6, Bothy 0.8, Merrow 0.15 (~1 in 50;
  `drivers_follow_the_roads` makes every fifth car the rarest chassis).
- Shots: `OFFLINE=1 TRIM=2,0` (Tessel 2.0; 2,1 the 2.0R; 3,x the Aldine; 4,0 the Bothy)
  `CARCAM="-6.5,1.3,0"`; the lineup's forest straight hides them.

## Drivetrains made of parts

The drive is worked out from the tree (`items::driveline`; see "Cars"). Kinds
`RearSubframe` (chassis slot "Rear subframe", required; `Does::RearSubframe { mount }`:
with a mount it has "Rear differential" and "Rear drive shafts", both optional),
`PropShaft` (chassis slot "Prop shaft" where `Chassis::tunnel` isn't `Never`; needs
`items::TUNNEL`, provided by a `Tunnel::Factory` chassis or the tunnel kit), `Tunnel`
(slot on `Tunnel::Kit` chassis, fitted only at car workshops), `DriveShafts`, `Centre`
(an AWD gearbox's optional "Centre coupling" slot; `centre.reactive`, `centre.open`,
`centre.viscous`). Per chassis (`rear_defs`): `<id>.rear-subframe` (with a mount if the
factory gearbox is inline), and with a tunnel or kit `<id>.rear-subframe.awd`,
`<id>.prop-shaft`, `<id>.rear-drive-shafts`, `<id>.tunnel-kit` (Tessel, Aldine). The
inline gearbox has no differential slot: the Merrow's limited slip is in its factory rear
subframe.
- Rules: a piece missing on the way to the rear leaves the rear undriven; a prop shaft
  with nothing to turn it or nothing to drive, or a car driving no wheels, is refused
  (`Driveline::problem`, via `resolve`). So a conversion goes in any order that ends with
  the prop shaft, and back by taking it off first; a new AWD gearbox comes without a
  coupling.
- Masses: the factory rear parts' are in the chassis' mass; fitted ones count their
  difference (`car::driveline_masses`), so stock cars drive to the bit the same.
- Shops: car workshops sell every chassis' rear parts, tunnel kits, `centre.reactive`;
  tuning shops `centre.open`, `centre.viscous`, `differential.limited-slip`. Showrooms
  list a chassis' trims (`items::trims_of`).
- Tests: `the_hatch_is_made_all_wheel_drive_a_piece_at_a_time`,
  `the_saloon_converts_at_the_shops_and_drives_all_four`,
  `the_roadsters_prop_shaft_stays_and_the_vireo_takes_none`,
  `cars_saved_before_rear_subframes_get_their_factory_one`, `sim::all_wheel_drive`.

## Drive shafts

`Does::DriveShafts { torque }` and `Does::PropShaft { torque }` (N·m each shaft takes for
good; the prop shaft's before the final drive), `Wear::Shaft`, from `shaft_defs`: per
chassis `<id>.drive-shafts` (front, required on chassis whose factory gearbox is
transverse), `<id>.rear-drive-shafts`, `<id>.prop-shaft`, each also `.uprated` (1.5×)
and `.race` (2.2×; prop shafts no race), same masses. Stock ratings `stock_shafts`: Vireo
1400, Merrow rear 2600 / prop 1700, Tessel 1850, Aldine 1800, Bothy 2100 (rear as the
front, prop half), each ~1.2× the most a factory car of the chassis passes floored
(`factory_cars_keep_their_shafts`; `shaft_torques_of_the_stock_cars` and
`shaft_torques_of_a_power_build`, ignored, print them). `items::shafts` finds the three,
`Driveline::shafts` puts their ratings into `EngineSetup::shafts`. `Condition::shafts`
(from and to `Drivetrain::shaft_wear`, `shaft_mut`); `Car::rebuilt` keeps a shaft's wear
while it's the same part, `place` (R, rescues) always: a broken one stays broken until a
workshop fits another. Shops: car workshops the stock ones, tuning shops
`*.drive-shafts.*`, `*.rear-drive-shafts.*`, `*.prop-shaft.uprated`. The fitting window
shows "Takes … N·m". Tests: `a_workshop_mends_broken_drive_shafts`,
`shaft_wear_reads_back`, `sim::shafts`.

## The rear-engine subframe

`<chassis>.rear-subframe.engine` ("Rear subframe with an engine bay", 45 kg) for the
Vireo, Tessel and Aldine (`REAR_ENGINED`; not the Bothy or Merrow):
`Does::EngineSubframe(EngineBay)` of `Kind::RearSubframe`, optional slots "Engine",
"Gearbox", "Drive shafts". Its bay (`rear_bay`): "middle, transverse", the front bay's
width and height, 0.95 m long, header room 1.1 (the K20R's long tubes fit: no bake),
engine and gearbox as far ahead of the rear axle as the factory's are of the front one.
- **Where the engine is**: `items::engine_subframe` (fitted, even empty), `powertrain`
  (the subframe if it holds the engine, else the car), `rear_engine`; `resolve`,
  `driveline` (`Drive::Rear` through the gearbox's own differential and the subframe's
  shafts, rated as rear), `drivetrain_misfit`, `assemble`, `car::driveline_masses`,
  `mechanicals` and `fitting::adapter_slot` look there. `CarBuild::rear_bay` (on the wire)
  and `CarBuild::bay()`; `Chassis::fit_in` checks against any bay.
- Rules (`items::bay_problem`, in `resolve` and first in `Bench::finish`): one engine, the
  gearbox beside it, no front drive shafts or prop shaft with the engine at the rear, no
  rear bench with an engine subframe. `Item::fine` doesn't require the car's Engine,
  Gearbox and front shafts then.
- **Fitting** (`fitting::convert`, also in `with_fitted`): an engine subframe in place of
  one without takes the car's engine, gearbox and front drive shafts, and the rear bench
  comes off; the other way they go back. Only tuning shops do it (car workshops' lines
  name exact ids); engine shops work on the engine in it. The window lists the
  subframe's slots "(in the rear bay)", hides the rear bench and the car's empty bay
  slots, and says what moves.
- Tessel 2.0R converted: 1217 kg, 47.8 % front, 0–100 5.9 s. Tests:
  `the_hatch_gets_its_engine_behind_the_seats`,
  `sim::handling::the_mid_engined_hatch_pulls_away`,
  `mechanicals::tests::an_engine_at_the_rear_is_drawn_there`; `fitting::mid_engined(catalogue,
  trim)` (tests) builds one.
