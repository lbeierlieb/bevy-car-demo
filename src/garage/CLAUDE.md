# Notes: Shops

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/garage/`; keep it up to date.

## Shops

Shops are places on the map to drive to (`src/shops.rs`).

**Scenes never bake engine maps** (the game never bakes, see "Engine model"; on the web
the bake isn't even built): a car only drawn or described is built with
`CarSetup::to_look_at` or `CarSetup::looked_at` (blank maps and ECU); one that runs on
maps it has with `EngineBuild::on_maps`. `of_trim`, `factory_in`, `CarSpec::setup` and
`EngineBuild::of_parts` bake when the maps aren't shipped: the server's and the tests'.

**The server says where they are**: its own list, separate from the map (`server --shops
FILE`, `services.car-sim.shops = FILE`; no shops without one, user's decision). The
repo's list is `assets/shops.cfg` (tests read it; alone the game's own server uses it).
Gerach's shops each sell a pick, but every part, assembly and trim is sold new at a shop
of each kind whose category it's in (`gerach_sells_every_category_whole`, which says how
the categories are told apart: a shop's category isn't a catalogue flag): a part added to
the catalogue goes into a Gerach shop of each of its kinds. The format:
lines `kind x z name` (the building's map point) plus `sells` lines; its header
documents every kind. Names made up, never a real business or brand. Sent as
`ToClient::Shops` after the welcome. The client puts each marker (glowing disc, 3.5 m,
and a 40 m beam) on the nearest paved road at the edge on the building's side (`kerb`);
names (`float_label`, the events' too) float up the beam within 500 m, 6 m plus a tenth
of their distance high (`label_height`), so they sit above the road ahead, not across it
(user's complaint); kept below the window's top edge (from the chase camera most end up
in a row along it), the nearest painted on top. New parts and cars at shops are free (catalogue prices are 0);
where money moves is in "Owning cars and parts" ("Money").
On the map (M) with a legend (`map::MapLegend`), names only
when zoomed in (under 1.6 m per screen point, `MapMark::label_below`).

**Going in** (user's decision: one prompt for every disc, no window in between):
stopped on a marker offers "Press Enter to go into …" at the bottom middle
(`shops::offer`, the button named for the device: Enter, A, the wheel's bound choose);
choose goes in (`arrive`, unless a menu has the focus or the map is open) **straight
into the shop's scene** (`AtShop::door`: the pump, the lifts, the booth, the showroom,
the dyno's room, the garage hall). Coming out of the scene (`Away` off) is out of the
shop, back to the prompt (`arrive`, `AtShop::was_away`); Esc on the marker is the
central menu. The events' markers share the prompt (`shops::Offer`, see "Events").
- Every scene's window ends with the wallet and, where the shop keeps parts, the trunk
  and parts (`shops::scene_rows`; the trunk's screens take the window's place, back
  goes back a screen: `scene_back`). Gas, alignment, paint, dyno and the car dealers
  have no trunk and parts.
- A scene's window is drawn by `shops::scene_window` (a new shop's too): the kit's panel
  on the right, the shop's rows then `scene_rows`, nothing (false) while the trunk's
  screens are up. The shop's system takes the back press itself (`SceneBack::take`: the
  pump's lock, the ECU grid come first) and leaves (`scene::leave`). Not through it,
  for what they leave out: the paint booth (no `scene_rows` under its picker), the
  fitting window (none on its deeper screens), the garage hall (its own parts row, no
  back without a car) and the parents' house.
- **A shop changes nothing about the car itself** (see "Server authority"): settings
  (alignment, paint, the dyno's tune and engine knobs) go through `shops::set`: the car
  is shown so at once, a preview, and the server asked for the knobs, paints and tune
  that differ as works (`fitting::settings`, `Connection::set`: one request under way at
  a time, the next with each setting as last asked, so a dragged slider doesn't flood).
  The preview ends in one place, `client::receive`'s `Done`: once nothing is unanswered
  the car is the server's, taken or not; the window shows `Connection::refusal`. Parts
  are asked for without a preview (`Connection::work`).
- Only the dealers (used parts, used cars, marketplace) have no scene and
  keep their window (`shops::shop_window`, also used by other modules).
- No scene's window has a "Back to the car" or "Leave" row (user's decision): back (Esc,
  a pad's or wheel's back) leaves, and the prompt line says so.
- Scenes put the driven car drawn from `Looks` (engine off, `scene::still`) in a room
  far above or below the marker, with `car::Away` set on the parked car.
- What the scenes share is `src/scene.rs` (the parents' house uses it
  too); each keeps its room, window and plugin. A scene's resource holds a
  `scene::Scene` (inside, origin, `Orbit`: the camera's target, eye, swing, zoom, walls,
  aside, ease) and implements `scene::Room` (its `InScene` marker; `left` resets it,
  overridden where something stays: the gas grade, the dyno's runs). Its plugin adds
  `scene::room` (the resource; out when the server's left) and, in `Update`,
  `scene::update` with its own systems (out when the car left the shop, then, while
  inside, those and the camera); the hall (`in_hall`) and the dyno (its own leave)
  order theirs themselves. Going in:
  `scene::entering` (the driven car and the marker, once, on coming into a shop of those
  kinds: `scene::door`), `scene::over`,
  `Stage::enter` (the lens, `Away`, hushed); out: `scene::leave` or the generic
  `leave_when_gone` (the dyno has its own, handing the copy's settings over). Everything
  spawned in a scene carries its `InScene` (despawned by it; the hall and the gift are
  apart, as the hall waits under the gift); `scene::Builder` places pieces in its frame
  (boxes: `block`, `turned`, `bar`; any mesh: `put`; the fitting bay's own wraps it to mark
  what it makes afresh);
  `scene::look` is the one camera update.
- Shots: the `screenshots` skill (shop points, `TAPS="Enter@190"` goes in; per-shop
  recipes in its `recipes.md`).

**Ghosts**: a car stopped on a marker, in a shop or in the dyno is a ghost
(`CarState::ghost`): no collisions with players' cars or traffic (the server's traffic
ignores it), drawn half transparent; it stays a ghost after leaving until it overlaps
nobody, so several players use a shop at once. `shops` sets `net::WantsGhost`, the
server decides (`server::haunt`, see "Server authority") and removes a ghost's
`traffic::Visitor`; `client::haunt` puts `looks::Ghost` on our car, `move_cars` on
remote ones; `push_off_remote_cars` skips ghosts; `visuals` swaps in a second, blended
material set.

**R only puts the car back on the road**: `Car::place` keeps fuel, tires and engine
wear, and the engine running, stalled or switched off as it was
(`Drivetrain::keep_engine_state`; user's decision), and leaves it in neutral with the
parking brake on, so a teleport (rescue, a round over) never stalls it. No hint suggests
anything for an empty tank or a wrecked engine (decided with the user).

**The engine goes off in a shop** (user's decision): every step the player's own game
says `away` (a shop's scene, `Stage::enter`) the engine is switched off
(`Car::in_scene`: the game's `drive`, the prediction's replays, and the server's
`Shadow::step` by the latest input that came, never a guess: a silent player's guessed
`away` isn't a shop). So it comes out of any shop off, and a shop's preview or work
(`Car::rebuilt` keeps the state of the same engine, switches another off;
`Shadow::start` switches every car started off) never brings it back running.

### The shops

- **Gas station** (`gas.rs`): 95/98/102; the tank keeps its octane, mixing by volume;
  the engine's knock limit reads the tank's octane. Forecourt 600 m **over** the marker
  (open air: a 2.4 km meadow hides the land below); filler flap on the right over the
  rear wheel (front wheel when the tank is up front); the pump's display (egui-painted
  in perspective, point by point) shows grade, litres of this fill and the tank. Window:
  the grade, "Pump" (`FLOW` 1 L/s until stopped or full; while it pumps the focus is
  locked on it, now "Stop", and back does nothing), the tank.
  - The server fills the car, the game never (`pump_fuel`): what the pump lets through
    is asked every `ASK` (0.5 L) and when it stops (`ToServer::Fill`), and comes back
    in the car's state, a move. The tank shown is the car's plus what's owed it
    (`Station::shown`, `owed`: reduced by what the tank rose), so it ticks with the pump
    and doesn't jump when a fill lands. Asked and not there within `NO_ANSWER` (2 s; the
    server fills only a car stopped at a gas station): the pump stops and takes it back.
- **Alignment shop** (`alignment.rs`): camber, pressures, toe and brake torque/balance
  (into `CarBuild`). Bay 220 m under the marker, a four-post lift, the car with steer
  and spin zeroed, a head clamped on each wheel, the console's screen (egui-painted)
  with each wheel's camber (measured from the pose, so the car's weight shows), toe and
  pressure against the spec (kit camber ±0.5°, `FACTORY_TOE` ±0.1°, suited pressure
  ±0.15 bar), green or red. Window: `garage::alignment`, shown live on the parked car (`shops::set`);
  drag swings, the wheel zooms. Rows: per axle camber, toe,
  ride height (with springs that adjust) and pressure; "Rear wing" (its angle, with one
  fitted); "Brakes" (force, balance).
  - **Corner-weight scales**: a pad under each tire (`PAD`, 4 cm: the car sits that much
    higher; they replaced the turn and slip plates), a readout box on a stand in front
    of the console (placed from the camera like the console's screen, `Bay::scales`),
    its screen egui-painted (`scales`): kg per wheel round a car from above, total, front,
    left and cross (front left + rear right) %. The numbers are `garage::corner_weights`
    (= `CarSetup::corner_loads`, see "The driver"): the car standing level with the fuel
    in its tank and the driver, worked out from the setup, not read off the parked car
    (it may stand on a slope); each wheel rounded to 1 kg, the sums from those. Nothing
    new goes to the server. The window's first line, "Weight", is the same total and
    front share.
- **Paint shop** (`paint.rs`): only the paint shop paints. Paints are the catalogue's
  (`Catalogue::paints`, `Paint::shop`, built in `catalogue/chassis.rs`): the paint
  shops' first, then dull factory ones the paint shop never offers. Every chassis leaves
  the factory in one dull paint, no choice (user's decision: a reason to paint); traffic
  is in any factory paint, a `PAINTED` share (0.2) in a shop paint, so a painted car can
  still hide in it. Spray booth 240 m under the marker, sized to the car. Window:
  "Colour" (a picker screen of swatches: the arrows pick, the booth shows it, choose
  keeps, back restores), "Spray it X" (`SPRAY` 6 s: a mist of 12 nested unlit ellipsoid
  shells, `cull_mode` none, plus 600 droplets, thickens; the paint goes onto the parked
  car at `THICKEST` 3 s via `shops::set`, then it clears).
- **Showroom** (`garage/showroom.rs`): a glass hall 600 m **over** the marker, the
  driven car waiting outside. Every chassis stands in its factory paint at its own
  `place` (`traffic::FactoryLooks`); the picked one turns on a turntable (its floor place
  hidden), a sign beside it (egui-painted) with name, class and engine. "Start it" idles
  the picked engine (the model's `Motion::engine`, heard by `hear_others`), blipping
  every 3.5 s. Window: the car, its trim (`items::trims_of`), `brochure`; "Buy it and
  drive it" builds the car and goes straight out to it, in neutral with the parking
  brake on (`fit` leaves every car put down afresh so). The camera stays within `REACH`
  (7.4 m) of the turntable. Rows: the car (the arrows pick another), the trim, "Buy it
  and drive it", the trade-in, "Start it".
- **Car workshops, tuning shops, tire shops, engine and chassis shops** (`garage/bay.rs`;
  see "Owning cars and parts", the fitting window): the car on a two-post lift (`RAISE` 1.3 m, wheels hanging
  at `DROOP`) 260 m under the marker; the arms' pads go under the sills, made afresh for
  another chassis; an engine like the car's on a stand (an empty stand without one),
  tires like its axles' in a rack (the axles', not each corner's). The
  fitting window (`garage::fit`) on the right (user's decision: the car's tree exactly
  as it is, each part with "Take it off" and "Replace with new", and a flat list by
  category of what the shop sells that fits). Its first screen starts with "Parts sold
  here" (the parts list, below), then the car's tree as it
  is (`fit::tree_screen`, rows `kit::branch`): every slot a row, indented by depth, with
  what's in it ("empty"); the shop's own slots (`fits_into`) go on to the slot's screen,
  the others are greyed (choose opens or closes them). Right opens a part, left closes
  it or goes to the part it's on; what's open is `Fitter::open` by path (at first the
  car and the way to the engine and to what's marked: `open_at_first`; going into a slot opens the
  way to it). Row ids are by path (`row_id`), so the focus stays put as rows open and
  close above it. Marked (`Lacks`): empty slots the car needs to run or drive (red, with
  why: no engine, the engine's needs, a drivetrain piece while nothing's driven, a
  wheel, knuckle or rim; a tire amber), the gearbox that doesn't bolt; a closed part
  with something marked inside says so; welded parts "Welded in for good" (but at the
  chassis shop). Only what the car needs to run or drive is marked: missing springs,
  dampers, brakes and seats just say "empty". Above the tree: `items::engine_lacks` and `Driveline::problem`. A
  slot's screen has "Take it off" (saying what comes off with it and where it goes:
  `coming_off`) and "Replace with new" (the same definition, if the shop sells it, size
  and paint kept where they can be, a whole engine of the same block; `choices`'
  defaults as `keep`: `replacement`; fitted at once, not through the dialog;
  "Take it off" is gated by `still_a_car`, nearly always true now), then new wares and what's brought (each to the
  fitting dialog; into a loose part, at the engine shop, brought parts are fitted at
  once, what's on the old part moving over). After the tree:
  engines brought (engine shop), loose wheels (tire shop), then `shops::scene_rows`.
  Back steps out of a screen onto the row gone in from (`Fitter::came_from`; a
  mouse click counts as that row), and from the first screen back to the car.
  - **The parts list** (`Screen::Parts`, `fit::parts_list`): what the shop sells
    (`sold`: parts and assemblies, wheels aside) by group (`fit::GROUPS`: Engine,
    Drivetrain, Suspension, Brakes, Wheels, Body, Interior, Electronics), rows
    `kit::branch` with ids by ware: what goes into a slot of the car now (`fits_now`:
    every slot of the tree the shop works on, `wares_at` (pistons made for their block),
    never a transverse gearbox where the engine lies along the car,
    `fitting::drives_nothing`), "fitted", the slot or "N places", a short line on it
    (`about`); then, greyed, what would go into a slot of a part the car hasn't got that
    goes in now, saying "Needs …" (that part: one the shop sells and fits first, else any
    in the catalogue; choose goes to its dialog if sold here; one part deep only: a part
    needing two first, mounts then an engine, isn't listed); then "Brought"
    (`brought_rows`, not at tuning shops): parts in the trunk or held here that the shop
    fits into the car now (`brought_into`: one slot each, no turbo mount of several, no
    gearbox that drives nothing), each to the dialog as `Supply::Trunk`/`Held`. A toggle
    "Only what fits now". Computed every frame (cheap enough: no `with_fitted`).
    Tests `the_parts_list_has_what_goes_on_the_car`,
    `the_k20_for_the_linnet_needs_its_engine_mounts_first`.
  - **The fitting dialog** (`Screen::Ware(ware, from)`, `ware_screen`), for a new part or
    one brought (`Bench::part`), from the list or a slot's screen (`from`, preselecting
    that slot): "Where" (`fit::places`: each slot (a part brought: only single slots),
    then both on an axle and all four at corners, front knuckles only as a pair, a turbo
    on every mount at once; one place: shown as info), size and paint, what it is; where
    something's fitted, "What's on it": `kit::option` rows "Move what's on it over"
    (greyed where nothing moves, `fitting::moves_over`; it says what moves and what
    stays behind on the old part) and "Take everything off it" (sent as `Work::Remove`
    then the `Fit`: the old part comes off whole with what's on it, the new one goes in
    as it comes; greyed only for a rear subframe that moves the engine); with move over
    and one place, "What stays" (`keep_rows`: the gearbox's choice and slots where the
    two parts differ shown, those alike after "More…"); the bolting warning and "Fit it
    with the adapter plate" (`bolting_rows`, worked out on the car as the choice leaves
    it); "Fit it".
  - Swaps go a part at a time (see "Fitting at shops"): a new part's dialog warns
    where the gearbox wouldn't bolt ("Fitted alone, nothing drives the wheels") and
    offers it with the adapter plate, but fitting it alone stays (`fit::bolting_rows`);
    engine mounts for another family are offered with an engine for them or alone (the
    engine there comes off with the old ones). Where the new part and the fitted one both
    have something in a slot, "What stays" picks per slot (`Fitter::keep`, from
    `fitting::choices`; a whole engine's gearbox: "Keep the car's" / "Take the engine's
    own"), sent as `Work::Fit`'s `keep`. A whole engine whose gearbox stays out says so.
  - **Tuning shops only sell** (user's decision; `fit::Bench::sells_only`): the tree is
    to look at (every row greyed, `fits_into` is false there), the parts list is what
    they sell for the slots a car workshop fits (`fitting::lists_into`), and the dialog
    ("For" in place of "Where": sizes go by the place) ends in "Where it goes"
    (`buy_rows`): "Into the trunk" (where they all fit), "Held here" (room for them
    under `SHOP_HOLD`), "Ship to …" every other shop that keeps parts, the garage park
    too, nearest first by the buildings' distance (km), with what's held there; by
    default the trunk, else the nearest car workshop, else held; then "Buy it" (or
    "Buy N": one for each slot of the place, an axle's pair, all four, every mount),
    sent as `Work::Buy`s. The mounts' and cranks' "fit with" rows and the gearbox
    staying out aren't shown there.
  - Rear-engine conversions: only car workshops fit or remove an engine subframe,
    brought or sold there (`fitting::convert` moves engine, gearbox and front drive
    shafts with it); the fitting window's tree then has the engine under the engine
    subframe.
- **Dyno** (`dyno/`: `mod.rs`, `rollers.rs`, `chart.rs`): **the server runs the car**
  (user's decision: runs wear the engine and burn fuel, and that's the server's). The
  driven car stays parked on the marker, a ghost (`car::Away` holds its input and R,
  `EngineAudio::hushed`); a run is asked for (`Connection::ask_run`,
  `ToServer::Dyno(DynoAsk::Run { hold })`) and the server steps its car on the rollers
  where it stands, one roller step a server step, instead of on the road
  (`Shadow::roll`; `rollers.rs` is physics only, shared). It takes a run only stopped at
  a dyno (`Shadow::at_dyno`), the driver away, own car, fuel for it (`RUN_FUEL`), engine
  alive, none running; `ToClient::Dyno` says `Refused(why)` (shown in the window) or
  `Started { state }`. Strapping it down starts the engine (`Rollers::new`; it's off in
  the room) and `Strapped::undo` switches it off again. The run over (or the driver back
  at the wheel: leaving ends it at once), the car is off the rollers as the run left it,
  told as a move, which the driven car takes up while away.
  - The car in the room 200 m under the marker is a copy, a view: `dyno::start` loads
    the server's start state into it and runs the same `Rollers` script, so screen,
    chart, sound and HUD match the server's run with no word from it meanwhile (the
    copy starts a round trip after the click). Nothing of the copy's state goes back to
    the driven car (`leave` hands over settings only). Don't give the copy state of its
    own between runs.
  - What's tried on the copy (tune, cams, boost, carburettor) becomes the driven car's
    when a run is asked and on leaving (`shops::set`), asked of the server as works
    ahead of the run request (`Connection::ask_run` sends what `set` still holds first), so
    the server's car is built so before it runs (a run asked waits for the car being
    built or baked, `Shadow::wanted`). A car built anew starts at running temperature,
    so a changed tune's run starts there. Works refused: the copy becomes the driven
    car again and the window says so. Compare the copy and the driven car by engine
    parts and ECU, never whole `CarSpec`s (the server's carry the parts' wear).
  - A hold's sliders go up as they move (`DynoAsk::Hold`), "Stop holding" as
    `DynoAsk::Stop` (only a hold can be stopped). What's changed on the copy while a
    run is under way (the ECU's cells during a hold) isn't the server's until the next
    run or leaving (see the backlog).
  - The HUD shows the copy (`DynoView::on_rollers`: the rollers' speed, as the copy's
    wheels don't turn in the simulation; strapped down its parking brake is off).

  Tabs: Runs (session only), ECU tune
  (`ecu_ui::tuning`, with the injectors' figures above the maps (`ecu_ui::injector_figures`:
  a warning and "Tell it the fitted injectors' figures" while they differ); with a
  carburettor "Jets and advance", `dyno::carburettor`, applied
  like the cams), Cams and boost (applied to the copy, tune and wear kept: at once with
  the maps at hand, else the server's, `dyno::wait_for_maps`: "Working out the engine…
  N s" while it bakes (see "Trial bakes"), Apply greyed for what's asked, back and the
  other pages usable, reverting or leaving drops the wait; a refusal's reason shown), Injectors and knock (`ecu_ui::injectors`, `ecu_ui::knock`: what's fitted
  and what the ECU thinks, a programmable ECU's injector flow, dead time and knock control;
  see "Engine model"; the page's changes go with the tune). Hold: up through the gears,
  then the rollers are motored to the speed
  for an rpm in fourth (`HOLD_RATE`) at a set throttle; power = what the wheels push
  with. Runs can't be skipped (user's decision); they're kept for the session only (user's decision).

### Without a car

Kept for when a player can be left without a car (user's decision), though nothing in
the game does that now: the server sends `ToClient::Carless` (`Peer::send_home`) to a
player whose car went while they play, or who comes back with cars in the garage but
none driven (a player with nothing at all gets the start car at once). Tested by
`a_player_back_without_a_car_drives_out_of_the_garage`, which takes the car on the
server. `shops::arrive` with no car and `Connection::carless` puts us at the garage park
(`AtShop::straight_in`), `park::shop` goes into the hall at once, the bays hold only the
garage's cars (`rebuild` keyed on no driven car); the window lists them ("Drive it"),
no trunk or parts, no back.

With an empty garage: "Get a free car", the parents' house (`garage/gift.rs`,
`GiftPlugin`; user's idea: "a scene where your parents gift you a car"), 600 m over the
garage park; the hall waits under it (`park::in_hall` is false while the gift's scene is up). The
start car on the drive in its factory paint with a ribbon (following the body's top,
`top`) and a bow; a card egui-painted ("For you!", "From Mum and Dad"; `card`). No
people. Window: a line about the parents and "Drive it" (`Stash::FreeCar`; the server
gives the start car only with no car driven and none in the garage, at the garage
park's marker as `Drive` does; then "Getting the keys…", no back,
no "Choose" in the prompt (`kit::Panel::choose`)); once the car's ours (`Gift::out`) the
scene and the hall close. Back goes back to the hall.
