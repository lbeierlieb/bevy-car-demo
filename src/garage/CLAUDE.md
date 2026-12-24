# Notes: Shops

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/garage/`; keep it up to date.
Screenshot recipes per shop: the `screenshots` skill's `recipes.md`.

## Shops

Shops are places on the map to drive to (`src/shops.rs`); each kind's scene is a file of
its own (`gas.rs`, `alignment.rs`, `paint.rs`, `garage/`, `dyno/`).

- **Scenes never bake engine maps** (see "Engine model"): a car only drawn or described
  is built with `CarSetup::to_look_at` or `CarSetup::looked_at`, one that runs on maps it
  has with `EngineBuild::on_maps`. `of_trim`, `factory_in`, `CarSpec::setup` and
  `EngineBuild::of_parts` bake when the maps aren't shipped: they're the server's and the
  tests'.
- **The server says where the shops are**: a list of its own, separate from the map
  (`server --shops FILE`, `services.car-sim.shops`; no shops without one, user's
  decision), sent as `ToClient::Shops`. The repo's is `assets/shops.cfg` (its header
  documents the format; local servers, `tools/dev/run-local.sh` and the screenshots', and the tests use it).
- Every part, assembly and trim is sold new at a Gerach shop of each kind whose category
  it's in: a part added to the catalogue goes into `assets/shops.cfg` too
  (`gerach_sells_every_category_whole` checks, and says how categories are told apart).
- New parts and cars are free (catalogue prices are 0); where money moves is in "Owning
  cars and parts" ("Money").
- **A shop's marker is exactly where the list puts it** (user's decision: no snapping, no
  road search anywhere): its `kind x z heading name` line gives the marker's middle and
  the way a car on it faces (compass degrees, as the gizmos (1) show them: the user
  places a shop by driving there and copying them), sent as is in `ToClient::Shops`. The
  server uses the point for everything (ghosts, `Server::markers`, spawns kept clear, a
  rescue to a gas station or workshop, the garage park's spot, `Shop::yaw`); the game
  sets the marker down there (`shops::place`; a marker whose ground isn't here yet is set
  down again once it is, `shops::Missed`). `every_shop_is_by_a_road` checks the repo's
  markers stand on a paved road, facing along it. The floating names are
  `shops::float_label` (the events' too). They sit above the road ahead, not across
  it (user's wish).

**Going in** (user's decision: one prompt for every disc, no window in between): stopped
on a marker, `shops::offer` shows "Press Enter to go into …" (the input bound to "Go into
shop or event", `Action::GoIn`, for the device in use, else the menus' choose); that
input (`DiscChoice::chosen`, see "Going in" in `src/input/CLAUDE.md`) goes **straight
into the shop's scene** (`shops::arrive`, `AtShop::door`), unless a menu is shown or
the map is open. Out of the scene is out
of the shop, back to the prompt; Esc on the marker is the central menu. The events'
markers share the prompt (`shops::Offer`, see "Events").

- No scene's window has a "Back to the car" or "Leave" row (user's decision): back
  leaves, and the prompt line says so.
- A scene's window goes through `shops::scene_window` (a new shop's too): the kit's
  panel on the right, the shop's rows, then `shops::scene_rows` (the wallet and, where
  the shop keeps parts, the trunk and parts, whose screens take the window's place). It
  returns false, drawing nothing, while the trunk's screens are up. Gas, alignment, the
  showroom and the dyno use it. With windows of their own: the paint booth (no
  `scene_rows` under its picker), the fitting window (none on its deeper screens), the
  garage hall (its own parts row, no back without a car) and the parents' house.
- The shop's system takes the back press itself (`SceneBack::take`; the pump's lock and
  the ECU grid come first) and leaves with `scene::leave`.
- Only the dealers (used parts, used cars, marketplace) have no scene; they keep
  `shops::shop_window`.
- **A shop changes nothing about the car itself** (see "Server authority"). Settings
  (alignment, paint, the dyno's tune and engine knobs) go through `shops::set`: the car
  is shown so at once, a preview, and the server is asked for what differs
  (`fitting::settings`, `Connection::set`: one request under way at a time, so a dragged
  slider doesn't flood). The preview ends in one place, `client::receive`'s `Done`: once
  nothing is unanswered the car is the server's, taken or not; the window shows
  `Connection::refusal`. Parts are asked for without a preview (`Connection::work`).

### Kinds of shop

The shops that work on parts are data (`docs/parts.md`, "Shops"): a file each kind in the catalogue
(`catalogue/shops/*.ron`, `shops::PartsShop`, whose fields' docs say what each does), read, checked
and sent with it. `ShopKind` is one of those (`Parts`) or one the game knows (`ShopKind::BUILT`:
gas, alignment, paint, dyno, dealers, garage).

- **A file says**: title and colour, the room (`scene`: only the lift's), where one looks from
  (`view`), whether tubes are shown along their length (`routes`), its `trades` (`Fits` or, for a shop that only sells, `Sells`, some `items::Craft`s), its
  `jobs` besides (loose wheels, engines built, rebores), `prices`, whether the rescue goes there,
  and its words. No code asks which shop it is, only what it does (`ShopKind::does`,
  `fitting::fits_into`), on the server as in the game.
- **A new kind** is a file, lines in the shops file, and code only for a job no shop has yet: a
  `shops::Job`, a `Work` that `fitting::Bench` allows only where the job is, a `Screen` for it.
- Every craft must be some shop's (`no kind of shop fits …` stops the server).
- In tests `ShopKind::named("car")` is the repo's.
- **Refusals** (`fitting::Bench`, `items`) have names of parts and mounts in them, singular and
  plural alike: words that suit both ("can't go", "can only go", shops as `ShopKind::plural`), no
  article before a name.

**What scenes share** is `src/scene.rs` (the parents' house uses it too); each scene
keeps its room, window and plugin.

- The driven car stays parked on the marker with `car::Away` set; the scene shows it
  drawn from `Looks` (`scene::still`: engine off, wheels straight) in a room far above
  or below the marker (`scene::over`). A car that isn't the driven one stands as
  `scene::at_rest` has it.
- A scene's resource holds a `scene::Scene` (inside, origin, the camera's `Orbit`) and
  implements `scene::Room`; `Room::left` resets it, overridden where something stays
  (the gas grade, the dyno's runs).
- Its plugin registers with `scene::room` and adds its systems through `scene::update`
  (out when the car left the shop, then, while inside, its own and the camera's,
  `scene::look`). The hall (`in_hall`) and the dyno (its own leave) order theirs
  themselves.
- Coming in is `scene::entering` (the driven car and the marker, once), then
  `Stage::enter` (the lens, `Away`, the engine hushed). Out is `scene::leave` or the
  generic `leave_when_gone`.
- Everything spawned in a scene carries its `InScene` and is despawned by it.
  `scene::Builder` places pieces in the scene's frame: boxes with `block`, `turned` and
  `bar`, any mesh with `put`.

**Ghosts**: a car stopped on a marker, in a shop or on the dyno is a ghost
(`CarState::ghost`): no collisions with players' cars or traffic, drawn half
transparent. It stays one after leaving until it overlaps nobody, so several players can
use a shop at once. `shops` sets `net::WantsGhost`; the server decides (`server::haunt`,
see "Server authority").

**R only puts the car back on the road** (user's decision): `Car::place` keeps fuel,
tires, engine wear and the engine running, stalled or off as it was
(`Drivetrain::keep_engine_state`), and leaves it in neutral with the parking brake on.
No hint suggests anything for an empty tank or a wrecked engine (decided with the user).

**The engine goes off in a shop and runs coming out** (user's decisions): every step the
player's game says `away`, the engine is switched off (`Car::in_scene`: in the game's
`drive`, the prediction's replays and the server's `Shadow::step`). The first step
without it (`Car::scene`, state) puts the car in neutral with the parking brake on and
starts the engine (`Car::start_engine`: not a dead one or a dry tank), whatever it was
going in; the dyno's run is unstrapped first. The server goes by the latest input that
came, never a guess: a silent player's guessed `away` isn't a shop. A shop's preview or
work never brings it back running inside (`Car::rebuilt` keeps the same engine's state
and switches another off; `Car::scene` carries over, so a new engine starts coming
out).

### The shops

- **Gas station** (`gas.rs`): the tank keeps its octane and its share of ethanol, mixing by
  volume; the engine reads them ("The fuel" in `src/physics/engine/CLAUDE.md`). `GRADES`: every
  station has the petrols, for nothing; E85 only one with a `sells fuel.e85` line in the shops
  file, for money (`Sold::price`; the server takes it as the fuel goes in, `Peer::fill`, and no
  more goes in than the wallet pays for). The window says what the car makes of the tank filled up
  with the grade picked (`suits::say` in `src/physics/engine/suits.rs`: the engine tried on it). The server fills the car, the game never: `pump_fuel` asks for
  what the pump let through (`ToServer::Fill`, every `ASK` litres and when it stops),
  and the fuel comes back in the car's state. The tank shown is the car's plus what's
  owed it (`Station::shown`), so it doesn't jump when a fill lands. Asked and not there
  within `NO_ANSWER` (the server fills only a car stopped at a gas station): the pump
  stops and takes it back. While it pumps the focus is locked on the row and back does
  nothing.
- **Alignment shop** (`alignment.rs`): the window is `garage::alignment`, shown live on
  the parked car through `shops::set`. The console shows camber measured from the car's
  pose. On camber and caster plates the window also sets the front's caster (a knob of
  the plates, checked by the server like any), with a proportioning valve or a balance bar the
  brakes' balance (its knob; without one there's no row for it); on coilovers each axle's perch, on
  adjustable dampers the bump
  and rebound clicks (see "Adjustable dampers"). How high each end stands is a row to read, not to
  set (`garage::ride_height`). The corner-weight scales show `garage::corner_weights`
  (= `CarSetup::corner_loads`, see "The driver"): worked out from the setup for the car
  standing level, not read off the parked car (it may stand on a slope). Nothing of them
  goes to the server.
- **Paint shop** (`paint.rs`): only the paint shop paints, through `shops::set`. Paints
  are the catalogue's (`Catalogue::paints`, `Paint::shop`). Every chassis leaves the
  factory in one dull paint, no choice, and the paint shop never offers those (user's
  decision: a reason to paint). Traffic is in factory paints with a `PAINTED` share in
  shop paints, so a painted car can still hide in it.
- **Showroom** (`garage/showroom.rs`): every chassis stands in its factory paint
  (`traffic::FactoryLooks`). "Start it" idles the picked car's engine through its
  model's `Motion::engine`, heard by `hear_others`. Buying builds the car and goes
  straight out to it, in neutral with the parking brake on.
- **Car workshops, tuning shops, tire shops, engine and chassis shops**
  (`garage/bay.rs`, the fitting window `garage/fit/`; see "Fitting at shops" in
  "Owning cars and parts"):
  - The window shows the car's tree exactly as it is, each part with "Take it off" and
    "Replace with new", and a flat list by category of what the shop sells that fits
    (user's decision).
  - Row ids are by path (`row_id`), so the focus stays put as rows open and close above
    it; what's open is `Fitter::open`, by path.
  - Marked in the tree (`Lacks`) is only what the car needs to run or drive, and where the exhaust is
    open (`exhaust::gaps`; the dialog says it before a part goes on); missing
    springs, dampers, brakes and seats just say "empty".
  - **The parts list** (`Screen::Parts`, `fit::parts_list`, groups `fit::GROUPS`): what
    goes into the car now (`fits_now`), then, greyed with "Needs …", what needs a part
    the car hasn't got (one part deep only), then what's brought (`brought_rows`).
    Worked out every frame: keep it cheap (no `with_fitted`).
  - **The fitting dialog** (`Screen::Ware`, `ware_screen`): where the part goes
    (`fit::places`), what moves over from the old part (`fitting::moves_over`), what
    stays per slot (`Fitter::keep`, from `fitting::choices`, sent as `Work::Fit`'s
    `keep`).
  - **Looking closer** (`bay::look_closer`): the camera goes to the slot the window is at
    (`Fitter::at`) and back out with it; what's over it is off the car meanwhile (`spot::uncovered`:
    the lids, the wheel at that corner). Where a part is (`garage/spot.rs`) is read off what's
    drawn: a panel's box in the model, a corner's pose, or what `mechanicals` draws with the part
    and not without it, so a new drawing is found by itself; what's drawn nowhere is looked for
    where its holder is.
  - **How a tube runs** (`spot::Route`, for shops whose file says `routes`): an exhaust part's
    pipes (an empty place: the rest of the line), shafts and bars, drawn through
    everything (`Routed`), with its length and width in the slot's screen.
  - Swaps go a part at a time: the dialog warns where the gearbox, the clutch or a shaft wouldn't go
    together (and offers what goes with it at once, `fitting::drive_set`)
    (`fit::bolting_rows`), but fitting the part alone stays.
  - **Tuning shops only sell** (user's decision; `Bench::sells_only`): the tree is to
    look at, the list is what they sell for the slots a car workshop fits
    (`fitting::lists_into`), and the dialog ends in where the part goes (`buy_rows`: the
    trunk, held here under `SHOP_HOLD`, or shipped to a shop that keeps parts), sent as
    `Work::Buy`s.
  - **Wheels** (tire shops): the tree opens at them; a new one is a rim (only those that bolt to
    the hub there), its size, a tire and its size, with ET, bolts, category, indices and how far
    the wheel moves (`owned::facts`, `rim_rows`, `tire_rows`).
  - **Brakes** (car workshops): a slot's screen says what the whole brake there holds; a caliper's
    dialog fits it with the disc and pads for it (`fit::brake_set`), as another size of disc goes
    on with its caliper only.
  - **Dampers** go on with springs for them in one go where those there don't (a coilover, and back;
    `facts::spring_set`): of the shop's, or brought for a single corner, the ones the car stands
    nearest to its height now on. Each corner's and each spring's set-up is built for that, so it's
    worked out once for what's asked (`Fitter::springs`), not every frame.
  - **Made of tube** (`Screen::Tubes`, `fit/tubes.rs`; shops with `Job::Tubes`: the fabrication shop):
    the server lays the pipe or header (`Connection::lay`, `ToServer::Lay`; "Laying tube" in
    `src/geometry/CLAUDE.md`) and the player turns a few figures of the plan (`making::Plan`: bores,
    length, a bend or the collector moved from where it was laid, the merge, an EGT boss, the metal),
    never a coordinate. The game works out the shape and draws it in the place of what's there
    (`Fitter::drawn`, `bay::show_made`); what it hits is the server's word (`try_out`), the last one
    staying while the next is on its way. Only the shape is asked for (`Supply::Made`). A plan is for
    the car as it stood: any change of the car lays it afresh.
  - **A charge pipe that came off** its joints ("Intakes" in `src/catalogue/CLAUDE.md`) is marked in the
    tree and put back on from its screen for the fitting's price (`Work::PutBack`, `fitting::came_off`).
  - A radiator's cooling is told as the engine power it keeps cool (`InCar::keeps_cool`, by the model's own
    heat into the coolant, `COOLANT_HEAT`): its kilowatts read wrong beside a real engine's.
  - **What's in something's way** (`Connection::fit`, the server's word: `src/geometry/CLAUDE.md`):
    named at the top of the window (what was just refused over the list, `Panel::notice`, however far
    down that's scrolled) and drawn in red on the car on the lift, whose lids come off
    meanwhile (`bay::show_misfits`, `geometry::view`): what the server just refused for it (until
    the next thing asked), what doesn't fit already, and what the part in the dialog would hit
    (`Fitter::would`). The game has no geometry, so for the last it asks the server to try the
    dialog's works without doing them (`Connection::try_out`, `ToServer::Try`, `stash::try_out`: the
    same rules as the works', `worked_out`). One thing is tried at a time, so a dialog may try only
    one a frame (two would push each other out forever): the part alone, not its sets.
- **Dyno** (`dyno/`: `mod.rs`, `rollers.rs`, `chart.rs`): **the server runs the car**
  (user's decision: runs wear the engine and burn fuel, and that's the server's).
  - A run is asked for (`Connection::ask_run`, `ToServer::Dyno`), and the server steps
    its car on the rollers where it stands (`Shadow::roll`; `rollers.rs` is physics
    only, shared). It answers `ToClient::Dyno`: refused with the reason, or started with
    the car's state. Leaving ends a run at once; the car comes off the rollers as the
    run left it, told as a move.
  - Strapping down starts the engine (`Rollers::new`); `Strapped::undo` switches it off.
  - The car in the room is a copy, a view: `dyno::start` loads the server's start state
    into it and runs the same `Rollers` script, with no word from the server meanwhile.
    Nothing of the copy's state goes back to the driven car (`leave` hands over settings
    only). Don't give the copy state of its own between runs.
  - What's tried on the copy (tune, cams, boost, carburettor) becomes the driven car's
    when a run is asked and on leaving (`shops::set`); `ask_run` sends those works ahead
    of the run, which waits for the car being built or baked (`Shadow::wanted`). Works
    refused: the copy becomes the driven car again and the window says so.
  - Compare the copy and the driven car by engine parts and ECU, never whole `CarSpec`s
    (the server's carry the parts' wear).
  - What's changed on the copy during a run isn't the server's until the next run or
    leaving. Only a hold can be stopped (`DynoAsk::Stop`).
  - New cams or boost with no maps at hand wait for the server's bake
    (`dyno::wait_for_maps`, see "Trial bakes").
  - The HUD shows the copy by the rollers' speed (`DynoView::on_rollers`): its wheels
    don't turn in the simulation.
  - Runs can't be skipped, and they're kept for the session only (user's decisions).
  - A clutch that can't hold the engine slips on the rollers, the engine running ahead of
    them to the rev limiter and back: the run warns of it (`Rollers::slipped_from`). Its
    curve past there is the clutch's. The ECU log shows it too (engine speed against
    speed).

### Without a car

Kept for when a player can be left without a car (user's decision), though nothing in
the game does that now. The server sends `ToClient::Carless` (`Peer::send_home`) to a
player whose car went while they play, or who comes back with cars in the garage but
none driven; a player with nothing at all gets the start car at once. The game then puts
us in the garage park's hall (`shops::arrive`, `AtShop::straight_in`): the window lists
the garage's cars to drive, with no trunk or parts and no back.

With an empty garage the hall offers the parents' house (`garage/gift.rs`, `GiftPlugin`;
the user's idea, kept by the user's decision), a scene over the hall, which waits under
it (`park::in_hall` is false meanwhile). "Drive it" asks for the start car
(`Stash::FreeCar`; the server gives it only with no car driven and none in the garage).
No people in the scene.
