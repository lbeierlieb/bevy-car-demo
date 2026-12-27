# Reference: catalogue, owned cars and parts

Reference for the notes in `src/catalogue/CLAUDE.md`; read the section a task needs.
The cars' and engines' figures are in the files (`catalogue/`), and what they must make is in the
tests that hold them; the ignored printers below measure them afresh.

## Tests per area

Tests are found by name. The ignored printers of cars and engines (curves, manifolds,
turbos, superchargers, shafts, the cars' numbers) are listed in
`src/physics/NOTES-reference.md`, "Measuring tools"; these ignored ones are only here
(run with `-- --ignored --nocapture`):

- `a_supercharged_k20r_by_compression` (`sim/blown.rs`: for choosing the factory
  supercharged version's compression), `shaft_torques_of_a_power_build` (for setting
  the shafts' files).
- The database's other dialects: `on_another_database` with
  `CAR_SIM_TEST_DB=postgres://…` or `mysql://…` (a server started by hand from nixpkgs
  in the scratchpad); every other test uses `sqlite::memory:`.
- `write_saved_cars`: see the fixtures in the notes' "Items".

## Server binary and NixOS options for accounts

`--database URL`, `--database-file F`, `--guests on|off` (off; needs a database),
`server --database URL user add|password|remove NAME | list` (the password from the
terminal, else a line of stdin). NixOS (`nix/module.nix`): `database` (SQLite under
`/var/lib/car-sim` by default), `databaseFile` (a credential), `guests`, and the command
`car-sim-user`.

## Trading (`trade.rs`, `net/trading.rs`, `dealers.rs`)

- **The wallet in memory is a lower bound.** With an account, `Peer::pay` sends
  `Job::Pay` (`Store::pay`: the money, never below 0, and the belongings in one
  transaction). The lock refresh also reads wallets (`Answer::Balances`), taken only if
  the server didn't change that wallet since asking (`money_changes`,
  `Server::asked_money`). Guests and servers without a database have the start amount
  for the session.
- **Marketplace**: every step is one transaction in `db.rs` (`Store::offer` saves the
  offer with the seller's belongings; `buy_offer` needs the offer still there at that
  price, and `DELETE`'s row count decides between two buyers). While an answer is
  awaited, `Peer::market_waiting` stops `save_all` overwriting what the database did
  meanwhile, and a player leaving waits (`flush`).
- Used parts shops and used car dealers make up their stock from the `sells` lines,
  seeded by shop name, period (`STOCK_PERIOD`) and a per-server number
  (`net::trading::Stocks`); prices are `trade.rs`'s.
- A dealer's window asks `Look` again until something came.

## Superchargers

`physics/engine/supercharger.rs`; `Effect::Supercharger` with a `SuperchargerKit`.
- **The catalogue's centrifugal one** (the K20S's) **has one size** (`SuperchargerKit::size`): the
  same impeller and gearing on any engine, so the same tip speed, and the less boost the
  bigger the engine is for it.
- **A kit without a `size`** (the tests' centrifugal one and Roots blower) **is for a 2-litre
  engine and is scaled to the engine** (`SuperchargerKit::fit`):
  a Roots blower's displacement and leak go with the engine's size, a centrifugal one's
  impeller with its root and the gearing with one over that, so the tip speed and about
  the same boost come out on any engine. Never the same gearing for every size: a big
  V8 then gets several times the boost and holes its pistons in a second.
- A kit comes without an intercooler; an intercooler with nothing to cool is dropped in
  `Parts::hardware`. One intercooler serves a turbo or a supercharger
  (`EngineHardware::intercooler`).
- Nothing of it is in the maps' fingerprint (no bake): the blower, its intercooler, a
  vented diverter valve. `Ecu::calibrated` reaches higher pressures with any forced
  induction fitted. `Engine::torque` takes the drive torque off (`blower_torque`).

## The body in pieces (`body.rs`, `mechanicals.rs`)

- `items::dress` makes the `Dress` from the tree: the first of a pair of slots is the
  left one. `Looks::car` is the tree, so other players' cars are drawn the same way;
  `visuals` caches each body with its mechanicals by `Dress::key` and `mechanicals::key`.
- The model's pieces are hollow (inner faces in the bay's or the cabin's colours, glass
  single-sided), so a missing piece shows what's under it.
- **`mechanicals.rs` draws parts by what they do, never by name** (`mechanicals::Engine`:
  the tree resolved, compared with its block's own as an engine of its size usually is): sizes
  and colours follow the hardware's figures against the stock ones'.
- **The floor is open under the drive** (`mechanicals::openings`): the models have a flat one under
  everything, so its faces are cut away (`body::Holes`) under the engine and the gearbox, along a prop
  shaft (with a tunnel's sheet over it) and about a driven rear axle.
- Where the engine is drawn follows `items::powertrain` (an engine subframe's at the
  rear).

## Accounts and saving (`db.rs`, `net/accounts.rs`, `saved.rs`)

- **The instance lock** (table `active`): taken if it's ours, missing, or older than
  `STALE`, or by force for a local server's one player (`--alone`); refreshed every `REFRESH`; deleted on leaving.
- **What is saved when**: `Shadow::kept` (the own car while one is lent) every
  `SAVE_EVERY` and when the player leaves (a server stopped saves nothing more: a local
  server's scripts wait for the player to have left first, `local-server.sh`). The car driven is saved alone unless `Owned::revision` moved; then
  everything goes in one transaction (`save_belongings`).
- On `admit`, the saved car and its `Condition` are given to the server's car when it
  starts; an unreadable one gives the start car and is logged.
- The saved format is described in `saved.rs`'s header.

## The files' format

What `src/catalogue/files.rs` and `files/` say of a file's fields isn't repeated here.

- **A tire** (`tire/street.ron`) has a `category` (`wheels::Category`; only shown), its
  `construction`, its `rubber`, and for each size its load and speed indices (`wheels::Rating`),
  in the usual sizes of its kind, whether a rim is made for them or not. Tests of another
  category or construction make their own. The touring tire is the tests' (`testdata/parts`).
- **A product's envelope** (`files::Product`) is the same for every kind:
  `Tire(maker, name, packed, mass, price, interfaces, geometry, data, variants)`. `data` is the
  kind's own block, a variant's `size` the kind's own type (`files::Sort`: what a size is called,
  which interface it needs, what's wrong with either). A kind made in one form
  (`files::one_form!`: a seat, a horn) has no `variants`. A variant may have its own `name`, `mass`
  and `price`; it's saved by its name (a tire's is its size's label, a rim's too), and an
  `Item::variant` is its place in `PartDef::variants`. A rim's and a tire's file leaves `mass` out: it
  follows from the size (`Sort::weighs`), loose as on the car (`Catalogue::wheel_masses`).
- **A gearbox's mount follows from its block** (`files::Gearbox::mount`: its pattern's
  bellhousing or where such a box hangs on the shell), so its file lists no `interfaces`;
  the block also says what its places take and the parts that go into them empty (`files::Inside`).
  A shaft's mount is its outer end (`hub`, `axle`): see "Drivetrains made of parts".
- **A role** (`roles::Role`) knows its kind, what its slots are called, whether they need a part and who
  fits them; a file overrides the name (not a pair's) and `required`. A `slots` list says
  which places a shell, a panel or a subframe has and the interface each offers (checked to
  be declared). On the shell the corners' slots are counted (`items::corner_parts`).
- `shown` orders the cars in showrooms, and a chassis' trims.
- A panel's `air` is `items::Aero` (with an `angle` it's a wing), `arch` a widebody's or a bolt-on
  flare's.
- A rear subframe has a mount for an axle drive iff it has a place for one.
- **Engines**: `family.ron` is the size, the layout, the bellhousing, what its rough `shape` is made
  of. `block/b16.ron` is an engine version as the factory builds it, whole: the block's own figures and
  the `parts` it's built of, by id, those of the car it's tuned with too (the ECU, the exhaust). A trim
  lists the car's own.
  - **Every figure is one part's**, in its file, and absolute: the crankshaft the stroke;
    the rods their length and strength; the pistons the compression; the head the valves and
    ports; the camshafts their profiles, lift included; springs, phasers, intake manifold,
    throttle body, exhaust manifold, flywheel (with the
    crankshaft's inertia) theirs; the block the bore, the capacities, the octane and the
    boost. `files/engines.rs` says each one's unit.
  - A part goes on its family's mount; each mount by a figure (a stroke, a bore) is declared in
    `interfaces/b-series.ron`.
  - `Version::block` is worked out of the parts (`engines::version`): what stands in for a
    missing part, and what an effect that changes a figure changes.

## Panels, seats and the like

- A factory panel's mass is stated, as the shells' are what's left of the car's.
  - `like: "vireo.bonnet"`: the same shape in another sheet. It goes, looks, takes room and lets in air
    as that one, and weighs its mass times what the two sheets weigh a square metre
    (`Sheet::weighs`: guessed from what bonnets in each weigh).
- **Parts by their own figures**:
  - `Addon` (`PartDef::addon`, sent with the catalogue) is all there is of it: the game draws it
    (`Dress::addons`, into the body's own mesh: triangles, no draw call), the server checks its room, its
    weight and `Aero` follow from its size (`Addon::mass`, `Addon::air`: a finite wing's lift slope, the
    rest from what tests of such parts give on their area).
  - Its force is split over the axles by where it is, its drag's height too: a wing behind the rear axle
    lifts the front a little.
  - The Tessel 2.0R's own bumpers weigh so much less than the plain ones as its skirts weigh, so the car's
    mass is what it was ("Another make of the bumpers" in `tools/models/CLAUDE.md`).
- **Bolt-on flares** (`Panel::Flare`): on a stock front fender and on the shell's rear quarters. At the rear they don't
  add to welded ones, the wider counts.
- Every aero part by figures, bolt-on flare and the carbon bonnet is a test's part (`testdata/parts/vireo`, the
  Shrike's swan neck wing); the factory has none.
- **Seats** (`Kind::Seat`: `Front` in the car's place, `Shell` on a bracket). The Harlow 5.0 Drift's buckets are such
  shells on the Harlow's bracket. A bracket alone holds nobody and draws nothing.
- `Does::Seat(Chair)`: how much lower than the car's own the driver is held, and how far it moves back and up;
  with a bracket, what both allow.
- The knobs are the seat's (on a bracket the shell's, so it's set the same in another car), each door
  mirror's, and the interior mirror's on the chassis itself.

## The tree, wear and swaps: details

- **The engine's insides**: `items::bores_mismatch` keeps an engine from running whose pistons aren't made for
  its block or aren't its oversize. Rod length isn't a part: `Parts::hardware` works it
  out from the crank.
- **Wear**: the values of the kinds in `PartDef::wear` (`items::Wear`)
  lie one after another in `Item::wear`, each `PartDef::wear_len` long.
- **How worn, for people**: `trade::wear_note` (counting what's fitted inside, so an engine with failed pistons
  says "a part failed"), `trade::condition` ("like new" when new), `trade::worn_name`.
  Every trunk, garage and held row shows it after the mass, red (`kit::Tone::Alarm`)
  when something failed (`trade::failed`); the trunk's Part screen has a Condition row.
- **Which one stays**: `Fit`'s `keep` covers only the new part's own slots and only a fit into one place.
- **What a swap leaves to watch**: the ECU stays with the car,
  so a new engine runs on the old one's maps until its own ECU is
  fitted. `engine.k20s` comes without a gearbox (the Skerry's is on the shell).

## Parts with physics: how their figures come about

**Cooling** (`physics/cooling.rs`):
- **A radiator's part changes nothing on the bench**: only in a car does it get air. The openings
  (`items::openings`) are the front bumper's and the bonnet's (`Aero::openings`, in their
  files), or the shell's own (`Chassis::cooling`), and free area, not the grille's outline. More
  open than the factory's drags more (`items::openings_drag`).
- What a core lets through goes against its opening, a front-mount intercooler's core ahead of
  the radiator covering part of it. The figures come out rounded (the area to 50 cm², the share
  to a hundredth, the fans' air to a cm/s): the factory's cores and fans were found for the figures each
  trim cools by (a change shows in the fixtures' fingerprint), and a radiator weighs what its size says
  (`radiators_weigh_and_take_room_by_their_size`). A trim's radiator and fans weigh as much
  together as its chassis' other trims', or its body does no longer.
- An intercooler's layout (`cooling::Layout`) is behind the front's opening, the bonnet's scoop or the
  corners'. `items::cooling_misfit` refuses one the shell has no place for, and fans bigger than the core.
- Without fans a car overheats standing only; without a radiator its engine runs, and overheats
  ("None" goes into the slot, as for the intercooler).

**Knuckles, hubs, wheels**:
- `Does::Knuckle` has a front one's steering lock and Ackermann (`items::steering`), absolute;
  `Chassis::max_steer` and `Chassis::ackermann` are the base trim's, standing in without any. The Harlow 5.0
  Drift's modified ones steer parallel, as drift knuckles do. See "Handling".
- `Does::Hub` has the bolt pattern (the wheel's slot's mount), its centre and its face. A rim
  is drilled for one pattern, with an offset and a bore (`wheels::Rim`): `Rim::misbolt` says
  why it doesn't go on, which `Bench::finish` refuses where it's new and a trim is refused for.
  The Pipit 1.6 R4 has five-stud hubs, the 1.5 four-stud ones.
- Another offset or hub face than the factory's moves the wheel on the same arms
  (`items::wheels_out`): the track and the scrub radius follow.
- `Chassis::arms` is what the arms and shafts add to a corner's unsprung mass.
- A slot's name in a corner says which: "Wheel, front left" (`items::slot_name`).

**Brakes** (`physics/brakes.rs`; a folder for each: `vireo/brake/front-vented/caliper.ron`, `disc.ron`,
`pads.ron`):
- A caliper goes over discs of one size, a disc over a hub's centre no wider than its bore
  (`CornerParts::brake_misfit`): `Bench::finish` refuses what's new, a trim is refused for it.
  So a bigger brake goes on whole (the dialog's "Fit it with a new disc and pads",
  `fit::brake_set`), or once the old disc is off. Many cars share a bolt pattern: the shops list
  only discs some caliper for that corner takes (`items::disc_for`).
- **What a brake comes to**: the pedal
  (`brakes::PEDAL`) through the booster over the master cylinder's area is the pressure
  (`items::brake_pressures`; the rears get the share the master cylinder's own valve lets
  through), times the pistons' area, the pads' friction and how far out they press. The figures
  come out to the newton metre, the heat to ten J/K and the cooling to a tenth: the factory's
  were found for each trim's (thickness and piston to a tenth of a mm, the friction to three
  places). A change of one shows in the fixtures' fingerprint.
- Without a master cylinder the pedal does
  nothing, the handbrake still holds; without the booster the foot presses alone. An axle's
  figures are its left brake's, as its wheel's. Tests: `a_brakes_parts_go_together`,
  `sim/missing.rs`.
- The valve moves the share of the braking, none of it lost. The Skerry's is a
  race car's balance bar, which goes on no other car; the valve for the others, and ducts
  (`Does::BrakeDucts`: more of the air driving moves), are the tests'.
- The disc's inertia isn't its own yet: it's in `wheels::HUB_INERTIA`'s share of the hub's
  mass.

**Springs and dampers** (`physics/springs.rs`):
- A spring's size is its rate and free length, a damper's its damping. A
  spring without an interface is a coilover's (`coilover-spring/`), for any damper with a threaded
  body of its inner diameter (`Damper::thread`), whose knob is the perch (`items::PERCH`).
  `Damper::misfit` says why one doesn't go on the other: refused at a shop where it's new, and for
  a trim; the shops list coilover springs only where some damper takes them (`items::spring_for`).
- An engine swapped in, a trim's springs on another or parts left
  out move the ride height. The factory's free lengths were found for each trim's height at its
  weight (a change shows in the fixtures' fingerprint).
- A leaf's free length is its camber (the Corwin's rear). `Spring::turns` follow from the rate.
- A trim of another height doesn't take its camber along (it's the upright's knob).

## Exhausts and intakes: details

**Exhaust** (`physics::exhaust`):
- **A part's pipes**: each a path
  in the body's frame, a bore at either end, how its ends are made (flange, V-band, slip, welded to the
  part's others, tip), maybe a body round it (a catalyst, resonator or silencer, with the area it
  flows) and sensors' bosses. A front pipe
  may have the catalyst in it. Two banks are two pipes in a part, with a crossover welded between.
- **The graph** (`exhaust::reduce`): what meets what follows from where the ends are, their
  bores and how they're made (`Apart` says why not). It's reduced as the car is built to a `Line`:
  areas, volume, each bank's share, where the gas leaves, the gaps.
  The volume does nothing yet.
- **Made of tube** (`physics::tubes`): `Item`s of a definition a place or an engine family (`made.…`,
  `Does::MadePipe`, `Does::MadeHeader`, `PartDef::made`) with a `Shape` of their own, which is all they
  are: mass, size in a trunk, restriction, and a header's primaries (`Gathers`: the bake has their length
  and width as they are; the bends only count in `Line`).
  - Others get `Shape::reduced`.
  - A header holds only sensors its shape has bosses for.

**Intake** (`physics::intake`):
- **What's particular** (`physics::intake`): ends are couplers with clamps (a little out of line is all
  right: `End::play`), plastic clips or an open mouth; a filter is a body with an area and its clean
  side's volume, as wide as high it's a cone; bosses for the charge air's sensor and the boost line,
  and the flange a diverter valve sits on: without one there's none.
- **Reduced to a `Breath`** as the car is built, back from the throttle or the compressors: the area it
  all flows, the duct's volume, how much of it is the bay's air and how much unfiltered; and to a `Charge`
  from the compressors through the intercooler's cores to the throttle: what the pipes flow (counted
  into the intercooler's area by how it differs from the block's own `charge`), what they hold, where
  their joints let go. `EngineHardware::breathe` puts it into the engine's figures.
- **Where a mouth breathes**: outside air near one of the car's `fresh` spots (`Chassis::fresh`: grille,
  arch, scoop; guesses), else the bay's (`intake::bay_warmth`).
- **Without a part**: no filter, a little freer and
  unfiltered (nothing wears by it); no inlet pipe, on bay air; no charge pipe, or one off its joints,
  no boost. An engine swapped in, or a turbo put on
  one, needs its pipes made; so does injection in a carburettor's place (its throttle is wider).
- **A joint lets go** at a boost that goes by its bore (`COUPLER_HOLDS`, `CLIP_HOLDS`), more than half again
  over what any factory car overshoots to.

**Exhaust manifolds**:
- A manifold's `primaries` are drawn short or long against its family's usual ones
  (`Family::primaries`), and as thick as they're wide.
- Too small a turbo for its engine creeps past its wastegate's boost
  and overspeeds (`twin_turbos_hold_boost_where_one_small_turbo_cannot`).

## Horns

User's decisions: a horn slot on every car but the race car (the Skerry), several
kinds, each stock car with one (some sharing), others swapped in; their names and
numbers are assumptions.
- `Does::Horn` with an `items::Horn` (how each sounds: "Audio"); each car's stock one is
  `Car::horn` (its part's id). The slot is
  required (so filled in trims) but may be empty.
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
  in a required slot; taken out, a car is saved with it empty and stays so.
- The full one's mass was set by the shell's floor and insulation (bigger and quieter
  shells carry more; the rule is at `files::SoundDeadening`), the light one's is its share
  of it, and the files state both; `Chassis::mass` is without it: the fitted one carries its
  mass. It hangs at the shell's centre.
- `CarBuild::deadening` (on the wire) is the share fitted: the cabin keeps `BARE` of the
  shell's `Chassis::insulation` without any, and that share of the rest (see "Inside
  and outside" in `src/audio/CLAUDE.md`).

## Suspension bushings

A part chosen by Claude: a set made for each road car
(the Skerry's arms are on rod ends: no slot). Its numbers are assumptions.
- `Kind::Bushings`, `Does::Bushings` with a factor on all the chassis' compliance (see
  "Bushings" in "Cars"): the factory's rubber is 1 on every car (`vireo/bushings.ron`). `CarSetup`
  scales the chassis' figures by `items::bushing_give` (1 without any: an empty slot gives as
  rubber); `stiffer_bushings_give_less` holds it with a set made for the test.
- In a required slot on the shell. Weighs nothing (in the arms' mass).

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

The user's decisions are in `src/catalogue/CLAUDE.md`. A programmable cluster is for later (the
backlog).
- `Cluster` (`Does::Cluster`): the speedometer's top, the rev counter's top and the red band's
  start, and its `Look`. `Cluster::of` finds the fitted one. In `src/cluster/`: `look.rs` the blocks
  (the files' fields and their meaning are its doc comments), `layout.rs` lays them out as flat
  quads and checks them, `reading.rs` what a piece is told while driving, `glyphs.rs` the characters.
- **A look** is colours by name, each by day and by night (with the car's lamps, `night::LampsOn`:
  in rain and fog by day too), and blocks drawn one over the other in the list's order: `Box`,
  `Shape`, `Disc`, `Ring`, `Line`, `Text`; `Scale` (a signal along an arc, a square's edge or a
  line) with its marks `Ticks`, `Numbers`, `Band`, `Fill`, `Needle`; `Digits`; `Lamps`; `Arrow`;
  and `Lift` and `While`, which change what follows (how far it stands out; seen only while a
  signal is between two values, for warning lamps). Millimetres from the slot's middle, degrees
  clockwise from straight up.
- One look serves clusters with other scales: a mark says how often (`every`) and on which part of the
  scale (`on: Plain`, `on: Red`), the tops and the red band are the cluster's; `red_at` turns a
  dial so that its red starts at an angle. Numbers shrink where they'd run into each other.
- **Needs a client change** (and `PROTOCOL`): a new kind of block or signal, a character the font
  lacks, pictures, anything that moves otherwise than a needle or blinks, and past the bounds.
- **Bounds**: `Cluster::pieces` refuses a look that reaches out of the slot, or past the counts and
  sizes at the head of `layout.rs`. The files' loading (naming the file and the block) and the wire's check
  both go by it, so whatever is read can be drawn; the game never clamps.
- **Drawing** (`src/cockpit/cluster.rs`, `src/shaders/cluster.wesl`): static things and one signal's
  live ones share a mesh made once; all meshes share one material. A frame writes only a piece's
  `MeshTag` (its reading, the digits, the night's bit), where it changed; the shader turns the needles. All lies
  in one plane, and the shader orders the layers by depth along the rays to the eye: nothing flickers
  far out on the map, and a new block needs no height of its own. So every piece must lie at the
  slot's own place: a mesh with a pose of its own is rounded otherwise and ends up in another layer.
- Digits change only once the reading is clearly past the half-way to the next number (`CALM`).
- From the seat the steering wheel's hub hides the slot's middle below about 30 mm under the
  dials' centres, and its rim the upper corners. Look at a design without the game with the ignored
  `draw_clusters` test (an SVG each by day and by night into the folder `CLUSTERS` names), then from
  the seat (the `screenshots` skill's cluster recipe).
- `Kind::Cluster` in a required slot (every chassis', the Skerry's
  too), no mount. Car workshops fit it (the slot's default trades) and sell every
  cluster (`cluster.*`); tuning shops none. Weighs nothing (in the dashboard's mass, as
  the bushings' in the arms).
- A cluster is a product naming its dials with its scales, one per design and scales the trims have
  (`cluster/<design>/<speedo>-<revs>-<red>.ron`; trims alike share one). The designs `standard`,
  `sport-centre` and `white-twin` are no trim's now, but saved cars and the shops have them: they stay.
- **The scales** (`factory_clusters_read_their_trims`, which measures every trim's top
  speed): the speedometer goes to the first 20 km/h at or above the trim's top speed (a
  change that moves a top speed across one fails the test: another cluster), the rev
  counter and its red band follow the factory engine's redline (`cluster::rev_top`,
  `cluster::red_from`).
- A saved car whose slot is new gets the factory cluster of the
  chassis' trim nearest it (`Cluster::factory_for`: its engine version first, then
  the most parts on the shell alike; `fill_slots_in`).

## ECUs: which engines have what

- **Injectors**: each factory version has the set nearest its need, held open about 80 % of the time
  where it burns the most fuel flat out.
- **Direct injection**: the T16T, D23T, H50 and the S engines. Its
  injectors are a kind of their own, made for a family like the port ones; its pump runs off the cam.
  Without a manifold with bosses there's no slot for port ones. Fitting a head or
  a manifold without the slot leaves the "None" part there, and
  `items::engine_lacks` says why it can't run: no injectors, no pump, an ECU that doesn't drive
  what's there (`EcuModel::injection`), no place for injectors at all. A manifold with bosses, an ECU for both kinds and port sets for these
  engines are the tests' own. Shops selling an engine family's injectors sell its direct ones and
  pumps too.
- **Knock sensors**: from the factory on all but the B16, the B20, the N16, the R80 and
  the F47 (the B16T has one); their stock ECUs have `EcuModel::knock`, the programmable ones too.
- **Intake pressure sensors** (`MAP_SENSOR`, on the block, `map-sensor/*.ron`; tuning shops sell
  the factory's): a 1 bar one on the engines that draw their air, a 2.5 bar one on the boosted
  ones, whose range has a good margin over their boost with its overshoot; the F47's carburettor
  has none. See "Engine model".
- **Boost control solenoids** (`BOOST_CONTROL`, on the block, needs a turbo): the B16T
  has one (`boost-control/*.ron`), its ECU and the programmable ones drive it (`EcuModel::boost`).
- **Flex fuel sensors** (`FLEX_SENSOR`, on the block, in its fuel line): for an ECU that reads one
  (`EcuModel::flex`; "Flex fuel" in `src/physics/engine/CLAUDE.md`): the B16T's (which has the
  sensor, `flex-sensor/*.ron`) and the programmable ones.
- **EGT probes** (`EGT_PROBE`, on the exhaust manifold after its lambda sensor, so it
  comes off with it; tuning shops sell them): no factory engine has one. The turbo
  engines' stock ECUs and the programmable ones have `EcuModel::egt`: with a probe they
  protect the turbine (`EgtProtection`, see "Engine model").
- **The carburettor's** knobs (`items::carburettor_knobs`) are `Parts::carburettor`, sent as knob works like
  the cams.

## The cars

What was decided for each, and what to watch out for before changing it.

- **Merrow**, the open V10 roadster: its power slides are caught only **with traction control**; without,
  the test bot spins it (`a_power_slide_can_be_caught`; see "Handling").
- **The engines with direct injection** (T16T, D23T, H50, S36, S40, S37T): the turbo ones are
  still knock-limited at their torque peaks (more boost gains little), and a spring holds its boost
  to the top, so their boost is set between the planned torque and the planned power. The D23T's
  is also held by its automatic's tires, which are only rated for the speed it gets to. `the_pony_engines_make_their_numbers`,
  `the_triples_make_their_numbers` and `the_flat_sixes_make_their_numbers` hold what they make.
- **The Vireo 1.6 TX** (user's wish: an "experimental" flex fuel trim; its figures Claude's): the B16T,
  mild on petrol and about a fifth stronger on E85, on the 1.6R's tires, brakes and suspension, with a
  clutch and a 5-speed of its own rated for E85's torque. Its injectors are sized for E85, so on petrol
  they're hardly half open. The gearbox's first gear is long: with a shorter one the wheels spin on E85,
  and driven without a clutch it shifts up and back down. Its turbo stands on the gearbox's side
  (`ExhaustManifold`'s `aside`): on the usual side the front strut is in its pipes' way.
  `the_flex_fuel_vireo_drives_well_on_any_mix` holds it.
- **Harlow**: accepted as they are (user's decisions): the 5.0 is lighter than the real
  car (no per-trim mass), and the test
  bot's 0–100 km/h times are about a second slower than the real cars'. 
  - **The Drift's wide body** is parts on the 5.0's shell: wide fenders, rear flares, lip, skirts, diffuser
    and wing. None says what it does to the air, and the car weighs what it did, to the bit and at every
    place: its bumpers are carbon and its boot lid plastic by as much as lip, diffuser and wing weigh, the
    flares and skirts count nothing. Give one a downforce or a mass and the Drift's setup has to be
    tuned again (`drift_setups`).
  - **The 5.0 Drift** (user's wish; its setup Claude's, from `drift_setups`): the 5.0
    on its modified knuckles, coilovers on camber and caster plates
    (at the factory's caster) with its own camber (the trim's `settings`: the front's past the chassis' own, so the loaded outside front, which the caster leans out
    at opposite lock, stands about upright 40° into a drift), bucket seats, the 5.0's sport tires all
    round (street rears kicked out hardly sooner and oversteered on the road).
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
  - Its setup holds only with the masses, the track and the places it was tuned with: the wide subframes weigh what
    wide fenders and flares would too, their `wider` makes the track, and `front_overhang`, `hull_overhang` and
    `hung_overhang` in its chassis keep where things are.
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

## The drive's parts

- **Flywheel** (`b-series/flywheel/`): on its family's crank, its inertia with the crankshaft's; the
  clutch bolts to it (its family's mount; a clutch for two families, the Harlow's, names both).
- **Clutch** (`Kind::Clutch`; `clutch/`, `torque-converter/`, `clutch-pack/`): `catalogue::Clutch`,
  its disc's splines, its diameter, and what it does (`drivetrain::Coupler`: plates with the torque
  they pass, their facing and the slipping they take; a torque converter; a dual-clutch gearbox's
  two packs). Its capacity is its own, no factor on the gearbox's. Its mass is in the engine's.
- **Gearbox** (`gearbox/`): its ratios and, but for an inline one, its final drive (nothing in it but
  the differential and the centre coupling is a part yet), what it takes on the
  engine (`chassis::Shifts`, the input shaft's splines, the bellhousing's room), and what its drive
  shafts and its prop shaft go on by.
- **Axle drive** (`Kind::AxleDrive`, `harlow/rear-axle-drive.ron`): the final drive (its size) in a
  housing of its own, with the differential in it: in the rear subframe where the gearbox is
  elsewhere, on the shell for a rear transaxle's front axle. (`driveline` says so when the axles would fight.)
- **Differential** (`Does::Differential`, `drivetrain::Slip`: open, viscous, plates with preload,
  helical), made for one housing family's place: the K gearboxes', a car's axle drive's.
  The factory's limited slips are all viscous ones; the other two kinds are for step 6.
- **Centre coupling**: one made for each AWD gearbox family. A new AWD gearbox comes without.
- **Shafts** (`physics/shafts.rs`): `Does::DriveShafts` and `Does::PropShaft` say what their two ends go on (the gearbox's or the axle
drive's splines or flange, the hub's splines) and the torque each takes for good
  (only made where the factory fits them). `Driveline::shafts` puts the ratings into `EngineSetup::shafts`.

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
