# Notes: Events, races, drag races and the race editor

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/events/`; keep it up to date.
What each file is: the module headers (`mod.rs` lists the game's and the server's files; `view.rs`' doc comments say what each piece of a view is).
Screenshot recipes: the `screenshots` skill's `recipes.md`.
Reference in `src/events/NOTES-reference.md`: the ignored long test runs, the tests that print laps and times (compare before and after a change), and how a bot drives in detail (read it before changing `ai.rs`'s driving).

## Events

Like shops, places on the map that the server lists (`server --events FILE`,
`services.car-sim.events`; the repo's list `assets/events.cfg`, whose header gives the
format: `kind x z heading name`). As a shop's, an event's marker is exactly at its point,
facing its heading (compass degrees, as the gizmos show them), nothing moves it (user's
decision: the hunt is in the middle of a parking lot; the server checks "near the marker"
against the point too; `Event::marker`).

- **Parallel worlds**: each round runs in a world of its own (`traffic::Realm` component,
  none = `Realm::NORMAL`, on peers and traffic cars). Its players see no cars, traffic or
  shops of the normal world and vice versa; traffic, if on, is simulated for that world
  alone (`Traffic::realms`); the server's send loop, map and chat work within a realm. In
  any realm but the normal one name tags are on and the map shows everyone. Another
  group can start an independent round at the same marker while one runs. Shops and
  event markers are hidden in a running round (`Rules::private`,
  `Connection::in_private_round`).
- **Each round's weather** (user's decision: chosen as the cars are): every game's
  settings have `weather` (`weather::Source`), the host's choice in the lobby
  (`menus::weather_row`: "Current weather" or a state). The round's realm takes it as
  it starts (`weather::Realms`, see "Weather" in `src/weather/CLAUDE.md`): the world's
  very timeline, or the state held, the roads soaked from the start. Its cars' climate,
  its traffic and its AI drivers (spawned into the realm, so their brains count on its
  grip) follow it; its players are told it and see it; leaving puts them back in the
  world's.
- Afterwards everyone is back in the normal world at the marker, in the lobby menu. Fuel,
  tires and wear of a player's own car carry over. A lent car leaves no trace; players
  get their own car back as it was.
- **Every round starts with the engine running** (user's decision; every game, a time
  trial's restart too): the start spot has `Spot::start` (`Car::start_engine`). A blown
  engine, one that can't run or a dry tank stays off.
- Test apps have no shops plugin, so `WantsGhost` stays set from the lobby unless a test
  clears it.

### The game's side: the generic event view

User's decision: everything the game shows of an event comes from the server, so an
event can be changed, or a new game added, without a new client, as long as it fits the
view's pieces. The game knows no kinds of events: nothing of `round.rs`, `Game`, `Play`,
`Outcome` or `Action` is on the wire or built for the web or the packaged game (the games' modules, `list.rs`
and the server's parts are `cfg(any(test, server))`, see "Apps" in the root note; keep
anything per game there). `a_made_up_game_shows_as_its_view_says` proves it with a view no game
builds. Shops aren't done this way yet (user's decision).

- On the wire: `ToClient::Events` (`Listed`: look, name, point and heading per event),
  `ToClient::EventView(Option<View>)` (whole on each change, kept in `Connection::view`;
  none once out), `Busy` (who's in which event), `Joined` with `ai` for AI players
  (`Connection::bots`), `Heli`. Back: `ToServer::EnterEvent(index)`, `LeaveEvent`,
  `EventAct` (`MenuAct`). A change to `view.rs`' types needs a `PROTOCOL` bump and a
  sample in `wire_bytes.rs`.
- Going in: stopped on a marker, "Press Enter to …" (`Action::GoIn`; the shops' prompt,
  `shops::Offer`; user's decision: windows opening by themselves kept the brakes from
  working). Leaving (back, the row `view::LEAVE`, driving off) is back to the prompt at
  once (`lobby::leave`); a move by the server isn't driving off.
- `view::Rules` (`lobby::follow`): with `private` the round is under way in a world of its
  own and driving off doesn't leave; without it a view is a lobby or a question (our car
  a ghost, driving off leaves).
- Menus (`menus.rs`): an edit shows at once and keeps our value until a menu acks it; an
  older revision is dropped (`menus::Acks`). A row with `Row::moves` has arrows on its
  right (`kit::mover`, `Act::Up`, `Act::Down`): never disabled, only drawn dim where it
  can't go, so the focus stays on one as its row reaches an end of the list. With the
  menu's buttons, down goes along the up arrows, right to the down arrow, left back to
  the row (`the_arrows_are_reached_with_the_menu_buttons`). Every row is drawn in a scope of its own
  id, so the focus stays on a row when rows come and go above it: **the server must keep
  row ids stable**.
- Objects (`objects.rs`): an id keeps its entity while only its looks change (a gate's
  colour, a tree's lamps); anything else about it makes it anew. The view's `Barrier`s
  are also solid for our predicted car and its replays (`lobby::barriers` sets
  `sim::Barriers`).
- Times are on one of two clocks (`view::Clock`, `objects::clock_now`): the server's, or
  our car's timeline (`Clock::OurCar`, see "Drag races"). The bar's lines and lamps
  switch on the client's clocks, not when the view comes (`HudLine::shown`); live values
  (timers, distances, arrows) are counted on the client. A cue plays once, only within
  `CUE_LATE` of its time.
- The bar (`bar.rs`, `View::hud`) is in the top left corner, off the road ahead in the
  chase view, and has no buttons (user's decision: the central menu has them): a time
  trial's start again is a `View::central` row, leaving the central menu's row named by
  `Rules::leave`. Every running game sets `leave`.

### The server's side: what each game shows

- Every game runs on the same frame (`round.rs`: `Round`, lobby → running → result;
  `Game`, `Play`, `Outcome` are enums per game, `Action` what players ask). Times are on
  the server's clock.
- `views::view_of` builds each player's view every frame, a part each from the game's
  builders in the inline module `shown` at the end of its rules (`hunt::shown`,
  `race::shown`, `drag::shown`, `infected::shown`). `run_rounds` (in `ServerPlugin`
  between `receive` and `send`) sends a view when it differs from the last one sent. A player in no round
  asked something at a marker (the race's question): `Rounds::asking`,
  `views::asked_view`.
- The view is resent whole on each change: **nothing that changes every frame in the
  menu or the objects**, and objects and marks stay compact (the route's map line is
  simplified to `race::shown::MAP_TOLERANCE`; `a_routes_view_is_small` caps a route's
  view). Objects come only while the round runs, so only in its realm.
- Acts: `views::act_of` turns a menu act into an `Action`; `run_rounds` works them out
  one by one with `EnterEvent`/`LeaveEvent` (each sees the ones before) and stamps each
  player's menu (`views::stamp`: the revision rises when it changes, the latest act's
  `seq` is acked). Row ids: a player's row is `player_row`, an AI driver's from `AI_ROWS`.
- One lobby per event; a round that's over merges into the waiting one. The server puts
  cars by the marker by slot (`marker_spot`: `net::spots::car_spots`, in the lanes or
  on a parking lot, whichever nearer, clear of the markers; with no spot, on the marker
  facing its heading), holds them, and sends a
  lent car and our own back as `YourCar`.
- Builders' tests read the bar with `HudLine::text_at`.

### Car Hunt

- The first one in the lobby hosts it: sets the options (`hunt::Settings`, whose defaults are the
  game's), adds AI cars and starts, and is the hunted. Making another player the hunted hands them
  the lobby too (`Action::Host`); an AI car made the hunted
  (`Settings::ai_hunted`) leaves the host the host, a hunter then, whose own row takes it back. So
  the hunted is the host or an AI car, never another player. That car removed, it's the host again;
  the host leaving, the next player hosts and it stays the hunted. No late joining.
- Catching (`Catch`): "Tag them" is the default (the user: with one or two hunters
  stopping is near impossible). A tag is the server's own contact
  (`net::server::Contacts`) past the head start. Ghosts touch nothing, so cars that
  waited overlapping in the lobby tag only once apart.
- A hunter's bar has an arrow to the hunted (from our car's heading) and how far, the
  hunted's the nearest hunter's distance; both from the map's places, which the server
  sends everyone in a round (`Target::NearestOf`), so nothing more goes on the wire.
- Hunters may reset if the option is on (R: the rescue helicopter, its time the
  penalty); the hunted never.
- Cars can be lent (the race's `race::Cars`): one stock trim for everyone, own cars back
  afterwards as they were; the start waits for the trim's maps.
- **The start is on the marker's parking lot** (user's decision), as Infected's: `lot_starts`
  finds the spots as the events come on the map and refuses a marker on no lot, or on one without
  room. As many players as there are spots.
- **AI cars** (`hunt::Settings::ai`), hunters or the hunted: added, removed and given their cars as in Infected (the same
  code, `race::shown::menus::ai_cars`), no difficulty (user's decision). Traffic is as the host has
  it, on by default (user's decision; a race has either). One player and one of them are enough,
  either way round. Only AI cars left: over.
- Who is hunted is `Round::hunted` and who hunts `Round::chases`, never `Round::host` (an AI car may be it).
- **An AI hunted starts on a road out of the lot**, facing out, the hunters clear of it
  (`list::hunted_starts`), drawn anew each round among those that go on: it leaves in the head
  start, while they're held.

### Infected

An `infected` event has its area under it in the events file: `area x z` lines, the
outline in order (`infected::Area`; refused if it crosses itself, or once on the map
without the marker `SPOT_IN` inside, on a parking lot with room, or a road inside). The repo's is Gerach's village,
the marker on the Laimbachtalhalle's parking lot (user's wish).

- User's decisions: everyone starts by the marker, nobody held, and spreads out; after
  the spread time (the host's option) the server infects one at random
  (`infected::pick`); a contact (`net::server::Contacts`) between an infected and a
  clean car infects. The clean win when the time is up; nobody clean, the infected win.
  Every infected leaving: the clean win; before the pick, fewer than two: over. Nobody
  left but AI cars: over.
- **AI cars** (`Settings::ai`, at most `MOST_AI` and as many as start on the lot with the
  players): the host adds, chooses and removes them as in a race's lobby (the rows, acts and
  limits are the race's: `ai_cars`, `ai_cars_act`), with traffic or without as the host has it, no
  difficulty (user's decision: one level, as good as possible; easier ones only if they turn out
  really hard to beat). In the round they're players of their own
  (`Peer::bot`); how they play is "How AI cars play Infected and hunt".
- **The fence**: the race's `Barrier`s along the outline (user's decision: road barriers
  do), at most `PIECE` long, overlapping, split on the map where the ground under the
  straight boards is uneven (`Area::resolve`, `fit`). Sent as objects only while the
  round runs (ids from `FENCE_IDS`), solid for players only (traffic drives through, as
  in races; off by default). Its obstacles are built once with the racing lines
  (`Lines::fence`). The outline is a map line, in the lobby too.
- **The start is on the marker's parking lot** (user's decision; `lot_starts`:
  `Terrain::lot_spots` inside the area, `Terrain::lot_at`): rows along its longest side,
  facing its end nearer a road, each inside the lot and clear of obstacles (`Area::starts`,
  those with room about them first: a car gets out from between others). A marker on no lot, or on
  one without room, is refused as the events come on the map (`Area::resolve`).
- Inside, the server's word: R goes to the area's
  road spot nearest the car (`Area::nearest_spot`, as `ResetRule::Spot`), and a car out
  of the area anyway is put there at once (`run_rounds`). Spots in a hollow a low car would
  hang in on its nose and tail are left out (`HANGS`,
  `a_low_car_gets_away_from_every_road_spot`): R would put it back there for good.
- Once someone is infected, the infected's name tags are red and the clean ones' green
  (`Round::tag_color`; the client's only part is the tag's colour, `ToClient::Tag`); the
  map's cars likewise.
- **An infected car's paint is tinted green** for everyone, its driver too (user's
  decision; `INFECTED_TINT`, `Round::tint`): sent as `ToClient::Tint` (generic: the game
  only mixes the colour into the paint, `looks::Tint`), gone when the round ends. The
  tint coming plays a sting (user's decision; `audio/sting.rs`): in the infected's car,
  and placed for the players near it.
- A fence of a few hundred barriers makes the view big, and it's resent on every
  infection: `gerachs_area_is_fenced_clear_of_the_houses` caps it (and checks the fence
  is clear of every house and near the ground).

### Races and time trials

A `race` event has routes under it in the events file, made in the race editor (grids
and gates by hand, user's decision): `route loop|sprint NAME`, `grid x z heading` lines
(compass degrees; pole is the spot nearest the first checkpoint, `race::order_grid`),
then `x z` lines, its checkpoints, **each a gate**. A route needn't start at the marker.
`events::read_routes` reads an export without a race line. The user's routes are in
`assets/events.cfg`; the `RING` test route is in `events/mod.rs`.

- `events::resolve_route` (the server at startup, the race editor live) finds the way
  along the roads between checkpoints (`routes.rs`, the shortest on `src/road_graph.rs`'s
  graph, one-way roads either way) and refuses a route that can't be
  one (a checkpoint far from a road, turning back at one, too short, no grid), saying
  which. Turning back is the way out against the way in over `TURN_LOOK`, or a spur
  however short (`SPUR`, past the junction's own paving): the way in reaches the
  checkpoint's road from the junction the way out leaves by (the graph reaches it only
  from past it). The line stays on the server: players see the route as the view's objects and
  marks.
- On the marker the server asks (`race::shown::question`): a time trial
  (`Action::Trial`: a private round of one, never merged or joined) or a race
  (`Action::Lobby`; at most the route's grid spots; starts with two, AI drivers count).
- **The grid's order is the lobby's list of racers** (user's decision: the one list,
  players and AI drivers, pole at the top; no second list): the host moves a racer with
  its row's arrows and puts it in a random order ("Random grid order",
  `Action::Shuffle`, seeded by the server's clock); the others see the order without
  arrows (as does a host alone). The server keeps it (`race::Settings::grid`,
  `Entrant`) and checks it's the host's (`Action::Game`, `Action::Shuffle`);
  `Settings::grid_order` is who stands where.
  - Until the host moves someone it's the order there always was: the players as they
    came, then the AI drivers. Once moved, a player coming or an AI driver added goes to
    the bottom, someone leaving closes the gap (the server tidies `grid` every frame);
    an AI driver removed keeps the others' places (`Settings::remove_ai`).
  - The host leaving hands the lobby to the one who came first of the others (chosen,
    not the next in the grid), the order kept.
  - At the start `Round::grid` is everyone on the grid in that order (AI drivers by
    their `Peer::bot`s); while it runs `Round::slot` is the place in it. Where the
    route's slots stand is unchanged (`race::order_grid`, pole nearest the first
    checkpoint).
- Settings are `race::Settings`. No reverse option: a reverse race is a route of its own.
  Cars not colliding is `net::GhostPlayers` (traffic still collides). R goes to the last
  gate passed (`ResetRule::Spot`); time trials never reset, they start again
  (`Action::Restart`).
- The start: each racer on their grid spot, held (`Car::hold`) for `COUNTDOWN`, parking
  brake off, in neutral, to be put in gear during the countdown (user's decision). The
  clock runs from the green.
- Gates (`race::checkpoint_gates`): a sprint's are all its checkpoints, the last the
  finish. A loop's lap is its checkpoints from the second on, then the first: passing
  the first from the grid is the start, so **lap 1 includes the way there**. The server
  judges them from the cars' states, in order (`Gate::crossed`).
- **Barriers** (`race::Barrier`, `Route::barriers`) close the roads a route doesn't take,
  in races and time trials. The server finds them, so routes need no editing (user's
  decision; `routes::Roads::route`); under a route in the events file `barrier x z
  heading width` places one by hand and `open x z` takes found ones near it away
  (`Route::placed`, `Route::open`).
  - Solid for racers only (user's decision; traffic drives through):
    `sim::step_car_in` runs a car into `race::barrier_obstacles` besides
    `Terrain::obstacles`. The server sets `Shadow::barriers` every step from the race (or
    Infected's fence) in the car's realm (`Rounds::barriers_in`); the game sets
    `sim::Barriers`. Remote cars' extrapolation and `Prediction::start` don't use them.
  - The map's edge barricades are the same `Barrier` (`spawn_barrier`), but part of the
    map's obstacles, solid for everyone (see "The map's edge" in `src/editor/CLAUDE.md`).
- Gates' object ids are `GATE_IDS` + the gate's place in a lap, so passing one changes
  looks, not entities.
- **Lent cars**: a race's lobby (the host) and a time trial's (its driver) choose the
  players' own cars or one trim for everyone (`race::Cars`, the rows of
  `menus::players_cars`); the server puts the start car's trim for one the catalogue
  hasn't (`race::known_trims`), waits for its maps, lends it at the start and gives the
  own car back once it's over for them (`Round::lent_trim`). A time trial started again
  keeps the lent car as it is (not refuelled, tires as worn), like an own car.
- Best times: time trials only, per (event, route, traffic), for the session
  (`Rounds::best`): each driver's best in each car (`Best::car`: the lent trim's name
  or `OWN_CAR`), shown with the car.

### AI drivers

User's decisions:

- Races only. The same physics as players: a full `Car` the server steps, judged at the
  gates like anyone's.
- The host decides everything: adds and removes them, each one's car (any trim, stock,
  full, fresh tires) and one difficulty for the lobby (easy/medium/hard, a little spread
  per driver, **no rubber banding**).
- Players + AI fit the grid's spots; a race starts with one player and one AI driver; a
  player joining a full lobby takes the last AI driver's spot.
- An engine a crash switched off, a bot starts first (`ai::start`, the dragster's too: an
  automatic's lever into N, where the starter turns), once it's noticed (`NOTICES`: at
  once, the engine still spinning would catch without a pause), its stuck timers waiting;
  one that won't start in a while counts as stuck. The dragster goes from first again
  (`Phase::Again`).
- Made-up names (`ai::NAMES`), marked "(AI)"; they obey the race's settings (collisions,
  resets); nothing saved; at most `--ai-cars` racing at once (see "Server authority").
- **AI drivers or traffic**: in a race they're either-or (`Settings::clamp_ai` turns
  traffic off while AI drivers are in). Races with players only can have traffic; time
  trials and hunts keep theirs. So the racing line is built for an empty road and may
  use both lanes and the verges.
- **In the wet** a bot counts on the grip its tires keep on the road as wet as it is in
  its round's realm when its brain is made (`Grip::wet`), for the race
  (`an_ai_driver_gets_round_the_ring_in_the_rain`);
  the line and its ground's shares stay the dry ones.
- **Passing is conservative**: no room beside the car ahead, a bot follows; its offset
  never leaves the room; it never squeezes nearer roadside obstacles than the line's
  limits.

What's there (`ai.rs`, server only; tests drive it as the server does):

- **The racing line** (`ai::Path`): built once per route when the events come on the map
  (`rounds::Lines`, `build_lines`, again when `Server::events_version` changes), for the
  catalogue's widest stock car (`ai::widest`), all of it in `racing_line`; nothing of it
  is worked out per step. How it's made, and what was tried and dropped for it: the
  reference's "The racing line".
  - It leaves the road where that's quicker (`verge.rs`), but **still goes through every gate**
    (`the_racing_line_leaves_the_road_where_that_is_quicker` checks each): the walk's `REACH` is
    under the gates' reach past the road. Never over water, woods, kerbs, banks or ditches.
  - Only what stands at the road's own height narrows it (`levels`), or a bridge would shut every
    road below it.
  - The speed profile and the brain's own limits go by **the ground under the line** (`Going`).
- **A sprint's finish needs road behind it for its whole grid** (some 3 m of a two-lane road
  each): the path goes on past it (`run_out`), where cars pull up abreast (`PULLS_UP`), and
  `routes.rs` puts no barrier there. A sprint's path begins on the road its grid stands on
  (`run_in`): metres along are negative before the start.
- The brain, racecraft and recovery, with their own tried-and-dropped list: the
  reference's "AI drivers: how a bot drives". Where the line is off the road the room
  to pass shuts to the line itself (the room is the road's), so nobody passes in a cut.
- **A car's own line** (`Path::for_car`, `ai/lock.rs`): where the route's line bends
  well tighter than a car's lock turns (`Turns`, `TIGHT`), the stretch round the bend is
  solved again for it as it starts, with room out to the verges. A car a little short of
  lock keeps the route's line and runs a little wide: quicker than an eased line. The
  route tests allow its middle past the ground the line may use at bends near its lock
  (`HAIRPIN_SHARE`), and the rest of that run until it's back.
- Measuring: the tests' `race_field` steps the cars as the server does, in each other's
  air (see "Slipstream" in `src/sim/CLAUDE.md`) where they collide. `drive_route`
  (every route test goes through it) prints laps, edge
  distance, steps off the road's surface and past the ground the line may use, touches,
  rescues, contacts and overtakes, and asserts a clean run (every lap, no touch, never stuck or
  rescued, never past that ground). `measure_routes` (ignored) does it for chosen routes
  and cars without asserting, against the line kept on the road (`AI_CUT=0`,
  `Path::on_the_road`): the before and after of a change to the line. The ignored long
  runs are in the reference.
  Tests that drive need `terrain.obstacles` built (`with_obstacles`: `Terrain::baked`
  has none).
- Server (`rounds.rs`): `Action::Start` spawns each as a `Peer::bot` appended to
  `Round::players` (on the grid where the host's order has it, `Round::grid`), despawned
  once the round isn't running. Only running races' AI
  drivers count against `--ai-cars`: `Round::ai_room` is how many a lobby may have now,
  and a lobby with more can't start. A non-stock engine's maps are baked before the
  start.

### AI drivers on their way at will

`ai::roam::Driver`: drives from anywhere to anywhere on the roads and may be sent elsewhere at
any step. For the AI cars of Infected and the hunt.

- The interface: `Driver::want` (a place, to stop at or pass through, or a sequence of legs of the
  net's graph), `arrived`, `time_left`, `on` and `ahead` (where on the roads it is and what
  it takes next), `stranded`. Told a new sequence of legs, it looks for its place in it from the
  first (`Trail::version`): how far it had come in the old one says nothing about the new. A
  `Driver` gives the car's input each step (`Driver::drive`), as a
  race's `Brain` does, and shares it: the same line, speeds, passing and recovery, on a
  line made for the next stretch of its way (`racing_line` with a `Bound`).
- **Nothing heavy in a step**: ways, lines and moves are worked out at a `Desk` (threads for the
  server, `Desk::here` inline for tests) and taken up a fixed number of steps after they were asked
  for, so a run repeats at an inline desk. On a busy server they come later: the next line then
  parts from the old one as much farther on, or it would be too late each time and the car would stop
  at its line's end, and waiting for them doesn't count as being stranded. `Desk::late` is a busy
  server's in a test (never load the machine for that). What the net and a car's pace take (`Net::new`,
  `Pace::new`) is done once, off the step too (`Pace` by the driver itself).
- `ai::net::Net` is the roads' graph with an event's fence cut out of it (nothing across it or
  outside is planned) and what each road is like; one for all cars. `Pace` is how fast one car goes
  on it: `Pace::time_along` for any way, `ToPlace` the quickest way to a place from everywhere (one
  search backwards: ask it for many starts, make a new one per goal).
- **After somebody** (`Driver::is_after`, `Pace::after`; chasers only) it isn't bound to the roads'
  rules: it goes against a one-way road (turning round there too; no faster than `AGAINST_SPEED`, and
  reckoned dearer) and over open ground from one road to another (`ai/links.rs`). The links are found
  once with the net, by looking at the ground and what stands there, never by a place's name; whether a car
  takes one is its `Pace`'s: its belly's height against the hump, its lock, how fast the ground lets it.
  One it hung in or whose turn was too tight it doesn't take again (`Driver::unlink`). Nothing is searched
  while driving. Without `after` all of it does nothing.
- **A turn too near for its speed isn't taken**: the next best way is, never a stop in the
  junction. A turn its lock doesn't take is found by following the line with the lock
  (`Path::lock_leaves`) and from then on done by moves, or avoided.
- Standing off the road or facing wrongly, and to turn round, it goes by a plan of slow moves
  (`manoeuvre::plan`, a search over arcs forwards and back). A round starts on a parking lot
  (user's decision), which it leaves reliably; other odd places are only got out of where the
  tires hold. Quicker moves run on past their ends on grass and gravel, onto banks and steps the plan
  avoids, and hang there: they brake for what the ground under the wheels holds. Rolling from the last
  move onto the line, it doesn't stop. Only where it turns round may it stop roughly (`STOPPING`): at its
  place it'd stand short of it and never be there.
- A line that ends where it turns round is kept until it's there, unless a new one ends sooner: wants that
  move (a hunter's do all the time) gave it a new line each time, each a little farther on, and it drove
  on for hundreds of metres.
- **It says when it doesn't get away** (`Driver::stranded`, after a bounded time: `TOO_LONG`,
  `NO_NEARER`), for the game to send the helicopter; where `Sense::resets` allows it, it
  presses R itself. The games rely on this: keep it true whatever is added. The turn it got
  stranded in it doesn't take again while there's another way (`Driver::hung`): the helicopter puts
  it back just before it.
- It asks more of the tires than a race's bot (`PUSH`, by the ground's `hold`, so the profile and the
  brain's own limits agree): near what a car really holds, less on cold or worn rubber (`rubber`).
- Heights matter at bridges: a road counts only at the height the car is at (`Net::is_at`), and a
  line's walls are looked for from its road's height (`Path::level`). A goal is a point without a
  height: where roads cross on two levels it may come to the other one.
- A place beside a road is driven to over open ground where there's a way for a car. That's for a
  fixed goal: reaching a moving car off the road is the game's to add (`Player::straight_at`).
- At full lock and still running wide it gives no gas (`WIDE_EASE`): most cars that left a village's road
  by themselves did so on the gas.
- A change to `ai.rs` for its sake must leave the race's bots as they are: what differs hangs on
  `Path::rolling`, `Bound` or `Brain::roams`. Compare `measure_routes` before and after.
- Numbers: the ignored `measure_tours`, `measure_odd_starts`, `measure_seven` and
  `measure_against_racers` (the reference).

### How AI cars play Infected and hunt

`ai::chase` is what both games share, `ai::infected` and `ai::hunt` what each one thinks (their
headers say how; everything goes through `Driver::want`, but the last metres).

- The same physics as players, no rubber banding and nothing players don't see on the map (user's
  decision): what they know is in `Seen` (who'll be infected isn't).
- **Rounds differ** (user's wish: from one lot the hunted took the same way every time): a round's
  seed (`round::seed`, from the server's clock; tests give one, so a run repeats) decides which road
  the hunted starts on, and among ways and places nearly as good as the best which one is taken
  (`luck`: `Board::likes_turn`, `cut_off`, `Board::liking`), by hunters too. Something's luck is the
  same all round, or they'd dither (the hunted takes its pick widely only with nobody near, `UNHURRIED`); and what chasers expect of a clean car goes without it: they
  don't know its luck. `rounds_from_one_lot_go_different_ways` holds it.
- One `Mind` a round, stepped by `server::think` with every car there; it thinks for all AI cars in
  one go at the desk (`Board::think`), taken up a fixed number of steps later. Nothing heavy may
  go into `Mind::see` or `Player::drive`: they run in the server's step.
- The roads inside each area (`ai::chase::Ground`) and the desk are made with the racing lines
  (`build_lines`), only on a server that takes AI cars. In tests the desk is inline.
- It reckons in time on the roads: `net::Reach` (one car to everywhere, with its own `Pace`), the
  other way round than `ToPlace`. `Net::leading_on` tells the dead ends.
- A clean car flees as the hunted of a hunt does (`Board::escape`, from every infected car), as the infected
  expect it to by a simpler reckoning (`Board::flight`), which it uses itself only with nobody infected
  near.
- **Dead ends**: what leads nowhere and small pockets with one way in (`Ground::enclosed`) cost by
  how little road is in them (`Board::shut_in`), for its ways and for where it waits.
- Slow moves a car has begun (out of a place, turning round) are finished before a new plan is
  taken up (`FINISHES`), or it shunts to and fro as the others drive about.
- A chaser's `Driver` isn't told of the clean cars (it would drive round them); the last metres
  go over what the `Driver` says, off the road at most `OFF_ROAD`.
- **The last metres where a touch wins** (`Player::attack`, `ai/attack.rs`, its header says how; "Tag them" and
  Infected): a short look ahead, a fixed number of choices of wheel and pedals played against each thing the
  other car could do, at full speed: a touch wins, even if it cuts the engine
  (`sim::impact`; in Infected the car then has to start it again). It knows only what the other
  could do, never its pedals or wheel or what it's about to do (user's decision: it must stay fun). What a
  choice costs is in `Played::against`; by "Stop them" a hard hit and a push are other costs there (`Aim`), and
  `Aim::Touch` stays as it is, to the bit, whatever those do. Its
  weights hardly matter (`WORST`, `KEPT`); how early it goes for it (`SOON`, `BEGINS`) does a little.
- Into a car that stands (`STOOD`), and by "Stop them" where nothing better is there, it's `Player::ram` instead: at most `TAG` faster than the
  other car, so the touch doesn't cut its engine (`sim::impact`).
- `measure_attack` plays the last metres alone in short scenes: compare it before and after a change there. Whole
  hunts say little of it, as few of a hunt's minutes are near the other car.
- The ignored `measure_infected` and `measure_chases` play whole rounds (the reference): compare them
  before and after any change here or to `roam`.

### How AI cars hunt

`ai::hunt`, on top of `ai::chase` (the section before).

- They hunt on the whole map's roads (`Ground::whole`): made once, at the desk, as a server that
  takes AI cars and has a hunt starts (`Lines`, seconds of work); a lobby with AI hunters started
  before it's there waits ("Preparing the cars…").
- **Every search is bounded** by time (`HORIZON`, `LOOKS_FOR`) or count (`LEGS`): the map is far bigger
  than a hunt.
- One follows, the others each go where they cut off the most of what the hunted may do next
  (`Foreseen`, `Board::cut_off`); what one cuts off is worth nothing to the next, which is all that
  has them come from different sides. A place counts by all the ways that lead through it, so
  junctions and bridges everything goes through come first.
- **From the front** (`ai/front.rs`) two come one behind the other, on different sides, by what the second sees of the
  first; a third only keeps back. That's all of it (user's decision: working together, but not overdone). One
  alone goes at it, however wide the road: turning round early, to be as fast as it as it comes by, stopped it less often
  everywhere. `measure_from_the_front` plays both in short scenes.
- They leave the lot one after the other (`Board::queue`): together they meet abreast in the
  lot's exit and block each other for longer than the queue takes.
- **Out of reach** (more than `OFF_ROAD` of open ground from the road or a lot; user's decision: off
  the road only for the last metres) they wait where it can come back, each at a place of its own.
- "Stop them": near it each has a `Station` (`Player::press`). A car held at the start never presses
  or rams: it'd stall its engine against the hold.
  - **One hits hard** (`Board::hits`, `Station::Hits`), even if that costs it its engine, only while another is near
    enough to use it, only one at a time, never alone (user's decision: working together, but not
    overdone). It's most of what makes three or more hunters stop somebody.
  - **Holding** (`ai/hold.rs`, its header says how) starts once the other is slow (`HELD`) and is by the room
    left to it: walls, ditches and the other hunters count as shut, so nobody leaves a gap to stand somewhere better,
    and one that would add nothing to a car that's shut in keeps out of it (no pile, `it_doesnt_crowd_a_car_thats_shut_in`).
    A car on ground where it couldn't go or touching something may still get off it (`Around`), or it stands there
    for good beside a car that creeps away.
  - Thrown off the road, what's within `STAYS` of a hunter is still pressed, not waited for on the road.
  - `measure_stopping` plays this alone in short scenes: compare it before and after a change, over all its places; whole
    hunts differ by chance more than by most changes.
- The ignored `measure_hunts` plays whole hunts all over the map (the reference): compare it before
  and after a change here, to `ai::chase` or to `roam`, over enough rounds (single ones are
  decided by little).

### How an AI car is hunted

`ai::hunted` (`Board::escape`, `Player::break_out`), on top of `ai::chase`.

- It goes by where the hunters are and how fast, never by a plan of theirs, AI hunters' neither.
- `Board::escape` weighs every way over the roads for `AHEAD` seconds, each leg by how surely it's
  at its end before a hunter (`Open::along`) and the ways on from there. What makes a way worth less is
  measured, never a place's name: a narrow steep track or bridge (`Net::hardship`), a turn too tight, a
  dead end, a pocket of the map with one way in (`Net::pockets`), a hunter coming on the leg itself.
- The way must have no leg twice: `Want::Along` looks for the leg it's on in its legs.
- From standing (off a lot, out of moves) its driver comes out on any of its way's next `ONTO` legs (`ToPlace::onto`), never
  aiming at the first alone: where that one is too short to come out on, it came out on another road and drove back to the hunters.
- Which road it's on is its driver's word (`Own::on`), not the nearest: in a junction the nearest
  may be another, and the way would jump.
- `Driver::evades` is the hunted's and the clean cars' alone: it passes others instead of following (`Brain::evade`), makes
  its slow moves in a hurry, and keeps the line it has through a turn. Any other AI car drives as
  without it.
- **With a hunter close by** (`Player::dodges`, `ai/dodge.rs`, its header says how; only where a touch counts, so the clean cars
  too): the attack's look ahead turned round, on what `attack.rs` has (`Body`, `Able`, `Ways`, `Road`). What it
  begins it does to its end (`KEPT`): deciding anew ten times a second it dithered and was touched as often as without. It never takes
  the short ways over open ground (`links.rs`): whole hunts with them ended worse, if anything.
- It never stands: with nobody near it drives calmly (`CALM`), as standing for `CAUGHT_TIME` loses.
- The hunters' measured hunts (`measure_hunts`) keep a hunted that flees the simple way (`Mind::simple`,
  tests only), so their numbers stay comparable; `measure_hunted` plays this one.

### AI cars among traffic

The hunt's and Infected's AI cars mind the traffic as another layer of the `Brain`
(`ai/traffic.rs`, its header says how); a race has none with AI drivers and runs none of it.

- They don't obey traffic rules, as players don't: they overtake, use the other lane, the verge and
  the gap beside a queue, and fall back in when someone comes.
- `server::think` gathers a realm's traffic once a step for all its AI cars (`traffic::Vehicle`);
  what a car sees of one is its box, how it moves and what it signals, never its route.
- **Without traffic near, nothing changes**: `Among::minds` is false and the drive is the same to the
  last bit. Keep it so: the measured runs without traffic compare exactly.
- Where it only meets some it keeps its line, making room there (`Lane::Room`); overtaking, it
  thinks of falling in behind each of the next `PASTS` cars, the one it's still beside too.
- On a lane the car keeps its place across the *road*, not an offset from its line, which swings from
  side to side. In a junction's tight turn the road's middle and width say little of where the road is:
  there it keeps to its line (`Among::turns`), or it cuts the corner.
- Behind traffic that stands with no room past it, it looks for another way (`Among::waits`): the
  leg counts as shut (`Driver::finds_shut`), longer each time, for its own ways and for the round's
  reckoning (`Mind::shut`), and slow moves don't end behind that queue (`manoeuvre::jammed`).
- Before each slow move it lets those by who come fast to where it's going to be (`LETS_BY`, a bounded
  wait): turning round across a road without that, most were hit at speed.
- One that waits somewhere goes on to where there's a lane beside it once traffic waits for it
  (`Player::out_of_the_way`), or a car behind it on a narrow road would wait for the whole round.
- The last metres mind traffic on their own: `Ways::others` (`attack.rs`), `Player::runs_into`, the hunted's
  `break_out`.
- What drives into the other loses its engine (`sim::impact`), so a crash into traffic is a hunter
  out for seconds: `measure_hunted` and the others with `TAG_TRAFFIC` count them.

### Drag races

A `drag` event has `strip x z heading` under it: the start line's middle on a road and
the compass heading down it. `Strip::resolve` (the server at startup) follows the road
for `QUARTER` + `SHUTDOWN` and refuses a strip that's too far from a road, too short,
too narrow or not straight. The repo's strip is on the road north out of Baunach (user's
wish: where the roadside fences and the bend out of town end).

- Lobby (`Game::Drag`, `drag::Settings`): two players at most, the host in lane 0 (left).
  Alone, the host runs solo or sets one AI opponent; a second player takes the AI's
  place. A third `Enter` opens another lobby (lobbies merge only while they fit in two).
- Staging (the user left it open; chosen: placed staged): at `Action::Start` each car is
  put with its front axle `ROLLOUT` before the start beam in its lane (`Strip::stage`,
  by the car's own `front_z`: a lent car is put again once it's built), parking brake
  on, in neutral, held only for `SETTLE`.
- **Nothing holds a car at the tree**, so a clutch launch works, an engine isn't stalled
  against the brakes, and a jump start is real. No R (`ResetRule::Never`), no traffic in
  the realm, cars collide.
- The tree (`drag::green`, `Tree::at`) is shown on **our car's timeline**
  (`Clock::OurCar`: when the server drives the step our game is at,
  `Connection::step_time`), not the server's clock as it comes, so the round trip isn't
  part of the reaction: the tree in the world, the bar's lamps, "Go!" and the beeps.
  Keep it so. The first amber's time is hashed from the start time.
- **Timing is the server's, per simulation step** (`drag::Clock` in `Peer::timed`,
  stepped in `server::step_shadows` after the car's step): the front axle's metres along
  the strip (`Strip::front`), a beam crossed within a step timed where between the
  step's ends it was. Reaction = leaving the start beam − green (negative: a red light,
  shown at once); the marks (`MARKS`) count from leaving the beam.
- Winner (`drag::judge`): a red light loses (both: the one who left first); else the
  first over the line. When a run closes: `Run::closes`.
- The AI opponent (`dragster::Driver`, a `Bot::Dragster` peer; counts against `--ai-cars`
  while it runs) is not the racing brain; `dragster.rs`' header says how it drives, and
  `LEVELS` has what each difficulty does. While staged it drives a copy of its car
  through a practice launch (`Practice`) to learn how long the car takes out of the
  beam. Its launch has the car's traction control off (on, it shut the throttle).
  **Hard red-lights one run in 20** (chosen; the user allowed "rarely on hard"); easy
  and medium never. Times: `every_car_runs_the_quarter_mile`.
- The road's crown pulls an unsteered car out of its lane: that's drag racing on a
  normal road, nothing to fix (user's decision).
- The tree in the world is only drawn: cars pass through it. A lane without a car stays
  dark.
- The event bar keeps clear of the tree: where the tree's lamps would be under it in the
  top left corner, it goes to the top right (`bar::bar_place`; any event with a lamp
  tree).

## Race editor

`src/race_editor/`, `src/bin/races.rs`: `cargo run --bin races [MAP] [FILE]` (user's
decision: routes are placed by hand, not recorded while driving). The keys are in the
panel's "Controls" help (`panel.rs`).

- It stands on `editor::BasePlugin` with the map editor's fly camera and ground hit; no
  cars.
- `Draft` (`mod.rs`) holds the plan (grid, checkpoints, placed barriers, open points)
  with undo and redo of whole plans. The route is found again as the plan changes by
  the server's own `resolve_route`, so the editor shows what the server will find.
- Export writes what the events file takes (`Route::text`, with a commented `race`
  line); headings are whole degrees, as the file keeps them.
- Gates and barriers are drawn by the game's own `racing::spawn_gate` and
  `barriers::spawn_barrier`.
- Deleting a found barrier adds an open point; deleting the open point puts it back.
