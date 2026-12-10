# Notes: Events, races, drag races and the race editor

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/events/`; keep it up to date.
What each file is: the module headers (`mod.rs` lists the game's and the server's files; `view.rs`' doc comments say what each piece of a view is).
Screenshot recipes: the `screenshots` skill's `recipes.md`.
Reference in `src/events/NOTES-reference.md`: the ignored long test runs, the AI drivers' reference laps (compare after a change), the drag AI's times, and how a bot drives in detail (read it before changing `ai.rs`'s driving).

## Events

Like shops, places on the map that the server lists (`server --events FILE`,
`services.car-sim.events`; the repo's list `assets/events.cfg`, whose header gives the
format). Unlike a shop's, an event's marker is exactly at its point, not moved to a road
(user's decision: the hunt is in the middle of a parking lot; the server checks "near the
marker" against the point too).

- **Parallel worlds**: each round runs in a world of its own (`traffic::Realm` component,
  none = `Realm::NORMAL`, on peers and traffic cars). Its players see no cars, traffic or
  shops of the normal world and vice versa; traffic, if on, is simulated for that world
  alone (`Traffic::realms`); the server's send loop, map and chat work within a realm. In
  any realm but the normal one name tags are on and the map shows everyone. Another
  group can start an independent round at the same marker while one runs. Shops and
  event markers are hidden in a running round (`Rules::private`,
  `Connection::in_private_round`).
- Afterwards everyone is back in the normal world at the marker, in the lobby menu. Fuel,
  tires and wear of a player's own car carry over. A lent car leaves no trace; players
  get their own car back as it was.
- **Every round starts with the engine running** (user's decision; every game, a time
  trial's restart too): the start spot has `Spot::start`. A blown engine or one that
  can't run stays dead.
- Test apps have no shops plugin, so `WantsGhost` stays set from the lobby unless a test
  clears it.

### The game's side: the generic event view

User's decision: everything the game shows of an event comes from the server, so an
event can be changed, or a new game added, without a new client, as long as it fits the
view's pieces. The game knows no kinds of events: nothing of `round.rs`, `Game`, `Play`,
`Outcome` or `Action` is on the wire or built for the web (the games' modules, `list.rs`
and the server's parts are `cfg(any(test, not(target_arch = "wasm32")))`; keep anything
per game there). `a_made_up_game_shows_as_its_view_says` proves it with a view no game
builds. Shops aren't done this way yet (user's decision).

- On the wire: `ToClient::Events` (`Listed`: look, name, point per event),
  `ToClient::EventView(Option<View>)` (whole on each change, kept in `Connection::view`;
  none once out), `Busy` (who's in which event), `Joined` with `ai` for AI players
  (`Connection::bots`), `Heli`. Back: `ToServer::EnterEvent(index)`, `LeaveEvent`,
  `EventAct` (`MenuAct`). A change to `view.rs`' types needs a `PROTOCOL` bump and a
  sample in `wire_bytes.rs`.
- Going in: stopped on a marker, "Press Enter to …" (the shops' prompt, `shops::Offer`;
  user's decision: windows opening by themselves kept the brakes from working). Leaving
  (back, the row `view::LEAVE`, driving off) is back to the prompt at once
  (`lobby::leave`); a move by the server isn't driving off.
- `view::Rules` (`lobby::follow`): with `private` the round is under way in a world of its
  own and driving off doesn't leave; without it a view is a lobby or a question (our car
  a ghost, driving off leaves).
- Menus (`menus.rs`): an edit shows at once and keeps our value until a menu acks it; an
  older revision is dropped (`menus::Acks`). Every row is drawn in a scope of its own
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

### The server's side: what each game shows

- Every game runs on the same frame (`round.rs`: `Round`, lobby → running → result;
  `Game`, `Play`, `Outcome` are enums per game, `Action` what players ask). Times are on
  the server's clock.
- `views::view_of` builds each player's view every frame, a part each from the game's
  builders in the inline module `shown` at the end of its rules (`hunt::shown`,
  `race::shown`, `drag::shown`). `run_rounds` (in `ServerPlugin` between `receive` and
  `send`) sends a view when it differs from the last one sent. A player in no round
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
  cars at `net::spots::lane_spots` near the marker by slot, holds them, and sends a lent
  car and our own back as `YourCar`.
- Builders' tests read the bar with `HudLine::text_at`.

### Car Hunt

- The first one in the lobby is the hunted, later ones hunters; the hunted sets the
  options (`hunt::Settings`, whose defaults are the game's) and starts. No late joining.
- Catching (`Catch`): "Tag them" is the default (the user: with one or two hunters
  stopping is near impossible). A tag is the server's own contact
  (`net::server::Contacts`) past the head start. Ghosts touch nothing, so cars that
  waited overlapping in the lobby tag only once apart.
- Hunters may reset if the option is on (R: the rescue helicopter, its time the
  penalty); the hunted never.
- Cars can be lent (the race's `race::Cars`): one stock trim for everyone, own cars back
  afterwards as they were; the start waits for the trim's maps.

### Races and time trials

A `race` event has routes under it in the events file, made in the race editor (grids
and gates by hand, user's decision): `route loop|sprint NAME`, `grid x z heading` lines
(compass degrees; pole is the spot nearest the first checkpoint, `race::order_grid`),
then `x z` lines, its checkpoints, **each a gate**. A route needn't start at the marker.
`events::read_routes` reads an export without a race line. The user's routes are in
`assets/events.cfg`; the `RING` test route is in `events/mod.rs`.

- `events::resolve_route` (the server at startup, the race editor live) finds the way
  along the roads between checkpoints (`routes.rs`) and refuses a route that can't be
  one (a checkpoint far from a road, turning back at one, too short, no grid), saying
  which. The line stays on the server: players see the route as the view's objects and
  marks.
- On the marker the server asks (`race::shown::question`): a time trial
  (`Action::Trial`: a private round of one, never merged or joined) or a race
  (`Action::Lobby`; at most the route's grid spots; starts with two, AI drivers count).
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
    `sim::step_car_among` runs a car into `race::barrier_obstacles` besides
    `Terrain::obstacles`. The server sets `Shadow::barriers` every step from the race in
    the car's realm (`Rounds::course_in`); the game sets `sim::Barriers`. Remote cars'
    extrapolation and `Prediction::start` don't use them.
  - The map's edge barricades are the same `Barrier` (`spawn_barrier`), but part of the
    map's obstacles, solid for everyone (see "The map's edge" in `src/editor/CLAUDE.md`).
- Gates' object ids are `GATE_IDS` + the gate's place in a lap, so passing one changes
  looks, not entities.
- Best times: time trials only, per (event, route, traffic), for the session
  (`Rounds::best`).

### AI drivers

User's decisions:

- Races only. The same physics as players: a full `Car` the server steps, judged at the
  gates like anyone's.
- The host decides everything: adds and removes them, each one's car (any trim, stock,
  full, fresh tires) and one difficulty for the lobby (easy/medium/hard, a little spread
  per driver, **no rubber banding**).
- Players + AI fit the grid's spots; a race starts with one player and one AI driver; a
  player joining a full lobby takes the last AI driver's spot.
- Made-up names (`ai::NAMES`), marked "(AI)"; they obey the race's settings (collisions,
  resets); nothing saved; at most `--ai-cars` racing at once (see "Server authority").
- **AI drivers or traffic**: in a race they're either-or (`Settings::clamp_ai` turns
  traffic off while AI drivers are in). Races with players only can have traffic; time
  trials and hunts keep theirs. So the racing line is built for an empty road and may
  use both lanes.
- **Passing is conservative**: no room beside the car ahead, a bot follows; its offset
  never leaves the room; it never squeezes nearer roadside obstacles than the line's
  limits.

What's there (`ai.rs`, server only; tests drive it as the server does):

- **The racing line** (`ai::Path`): built once per route when the events come on the map
  (`rounds::Lines`, `build_lines`, again when `Server::events_version` changes), for the
  catalogue's widest stock car (`ai::widest`). `racing_line`: the centre line smoothed,
  the room either side (`road_room`: the road less the widest car and `LINE_MARGIN`),
  offsets solved for least curvature (`least_curvature`), then `clear` narrows the room
  by each house, tree or fence nearer than `KEEP_OFF` and it's solved again. Per point
  the path also keeps the road's `edges` and the obstacle limits.
- A sprint's path begins on the road its grid stands on (`run_in`; metres along are
  negative before the start, otherwise every car on a side-road grid is "at the start"
  and they rear-end) and goes on past the finish (`run_out`, otherwise cars run straight
  into a field after finishing).
- Tried and dropped for the line (don't retry without a reason):
  - a push-and-smooth `clear` after the line: smoothing undid the gain, pushes kinked it;
  - a line margin of 0.8 m and a `KEEP_OFF` of 2.0 m: not kept (no reason recorded);
  - higher grip shares (82 % sideways, 74 % braking): cars touched things.
- The brain, racecraft and recovery, with their own tried-and-dropped list: the
  reference's "AI drivers: how a bot drives".
- The Grubenholz-Schleife's hairpin near (−3291, −1511) is too tight for any car in its
  lane: every bot runs wide onto the grass there. The route tests allow it at hairpins
  tighter than the car's lock turns (`HAIRPIN_SHARE`), and the rest of that run on the
  grass until the car's middle is back on the road. The route file is the user's.
- Measuring: `drive_route` (every route test goes through it) prints laps, edge
  distance, off-road steps, touches, rescues and contacts. The ignored long runs and the
  reference laps (the numbers to compare against) are in the reference. Tests that
  drive need `terrain.obstacles` built (`with_obstacles`: `Terrain::baked` has none).
- Server (`rounds.rs`): `Action::Start` spawns each as a `Peer::bot` appended to
  `Round::players`, despawned once the round isn't running. Only running races' AI
  drivers count against `--ai-cars`: `Round::ai_room` is how many a lobby may have now,
  and a lobby with more can't start. A non-stock engine's maps are baked before the
  start.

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
  and medium never. Times: the reference.
- The tree in the world is only drawn: cars pass through it. A lane without a car stays
  dark.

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
