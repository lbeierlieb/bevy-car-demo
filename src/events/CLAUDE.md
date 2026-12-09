# Notes: Events, races, drag races and the race editor

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/events/`; keep it up to date.
Screenshot recipes (cars, parts, shops, races, the rescue): the `screenshots` skill's `recipes.md`.
Reference in `src/events/NOTES-reference.md` (read the section a task needs): tests per area, the AI drivers' reference laps, the drag AI's times, how a bot drives (every step and constant).

## Events

Like shops, places on the map that the server lists (`server --events FILE`,
`services.car-sim.events`; repo list `assets/events.cfg`, lines `kind x z name`, names
made up). Unlike a shop's, an event's marker is exactly at its point, not moved to a road
(user's decision: the hunt is in the middle of a parking lot; the server checks "near the
marker" against the point too).

- **Parallel worlds**: each round runs in a world of its own (`traffic::Realm` component,
  none = `Realm::NORMAL`, on peers and traffic cars): its players see no cars, traffic or
  shops of the normal world and vice versa; traffic, if on, is simulated for that world
  alone (`Traffic::realms` overrides the density per realm; `populate` and `step` work
  per realm); the server's send loop, map and chat only within a realm; in any realm but
  the normal one name tags are on and the map shows everyone. Another group can start an
  independent round at the same marker while one runs. The players list says who's in
  which event. Shops and event markers are hidden in a running round
  (the view's `Rules::private`, `Connection::in_private_round`).
- Afterwards everyone is back in the normal world at the marker, in the lobby menu (the
  next round's lobby there, if any). Fuel, tires and wear of a player's own car carry
  over. A lent car leaves no trace; players get their own car back as it was.
- Test apps have no shops plugin, so `WantsGhost` stays set from the lobby unless a test
  clears it.

### The game's side: the generic event view

User's decision: everything the game shows of an event comes from the server, so an
event can be changed, or a new game added, without a new client, as long as it fits the
view's pieces. The game knows no kinds of events: nothing of `round.rs`, `Game`, `Play`,
`Outcome` or `Action` is on the wire or built for the web (the games' modules, `list.rs`
and the server's parts are `cfg(any(test, not(target_arch = "wasm32")))`; keep anything
per game there). Proof: `a_made_up_game_shows_as_its_view_says` (a view no game builds,
shown end to end). Shops aren't done this way yet (user's decision).

- What reaches the game: `ToClient::Events` (`Listed`: look, name, point per event),
  `ToClient::EventView(Option<View>)` (what we're shown of the event we're in, whole on
  each change, in `Connection::view`; none once out), `Busy` (who's in which event),
  `Joined` with `ai` for AI players (their names on the map, `Connection::bots`), `Heli`
  (the hunt's helicopter). What goes back: `ToServer::EnterEvent(index)`, `LeaveEvent`,
  `EventAct` (`MenuAct`). The view's types are `view.rs` (doc comments say what each
  piece is); `PROTOCOL` and a sample in `wire_bytes.rs` for any change there.
- Markers show what the server says (`Listed::look`: title, colour, prompt): the map's
  legend has a line per title.
- Going in: stopped on an event's marker, "Press Enter to …" (the shops' prompt,
  `shops::Offer`, the look's words; user's decision: windows opening by themselves kept
  the brakes from working); choose sends `EnterEvent` for any event, parking brake on;
  the server answers with a view (a lobby, or a question first). Leaving (back, the row
  `view::LEAVE`, a bar button on it, driving 8 m off) is back to the prompt at once
  (`lobby::leave`: the view forgotten, `LeaveEvent`); a move by the server isn't
  driving off.
- **Rules** (`view::Rules`, `lobby::follow`): `held_until` sets `Held`, `ghost_players`
  `GhostPlayers`; `private` means under way in a world of its own: shops' and events'
  markers hidden (`Connection::in_private_round`) and driving off doesn't leave; without
  it a view is a lobby or a question (our car a ghost, driving off leaves). `leave` names
  leaving in the central menu. Times by `objects::clock_now`, where the server's clock
  and our car's timeline stand in for each other while one isn't known.
- **Menus** (`menus.rs`, the kit): an edit shows at once and keeps our value until a menu
  acks it, an older revision is dropped (`menus::Acks`, in `Connection::acks`; acts go by
  `Connection::menu_act`); every row is drawn in a scope of its own id, so the focus
  stays on a row when rows come and go above it (the server must keep row ids stable);
  submenus open on the client. The central menu shows the view's `central` rows (menu id
  `view::CENTRAL`).
- **World objects and map marks** (`objects.rs`): an id keeps its entity while only its
  looks change (a gate's banner colour, a tree's lamps: changed in place), anything else
  about it is made anew; all anew on another map. Gates and banners via
  `racing::spawn_gate`, barriers via `barriers::spawn_barrier` (both also the race
  editor's), road lines a `FlatMesh` on the ground, a lamp tree's lamps lit every frame by
  their times' clocks (`objects::lit`, `clock_now`). The view's `Barrier`s are also solid
  for our predicted car and its replays (`lobby::barriers` sets `sim::Barriers`, as the
  server's cars meet them). Marks go on `MapLines`/`MapMarks`/`MapLegend` under the key
  `event` (a `Cars` mark follows `Connection::on_map` each frame).
- **The bar and cues** (`bar.rs`): lines of `Piece`s, each line centred (drawn once
  unseen in a sizing pass to know its width), text, timers and distances running on as
  one text; a line shows from/until its times (`HudLine::shown`: switched on the
  client's clocks, not when the view comes). Live values are counted on the client:
  `Timer` (formats `TimerFormat`), `Distance` and `Arrow` to a point or the nearest of
  some players (`Connection::on_map`), `Lamps` (unlit: a sixth of the colour), `Meter`. A
  `Button` presses that central-menu row (`view::LEAVE` leaves). Cues play once each,
  only within `CUE_LATE` (0.3 s) of their time.

### The server's side: what each game shows

- Every game runs on the same frame (`round.rs`: `Round { event, players, host, game,
  phase, best }`, lobby → running → result; `Game`, `Play`, `Outcome` are enums per
  game; `Action` what players ask). Times are on the server's clock.
- `views.rs`: `view_of` builds each player's view every frame from the round (a
  `Viewer`), a part each from the game's own builders in an inline module `shown` at the
  end of its rules (`hunt::shown`, `race::shown` for races and time trials,
  `drag::shown`: `menu`, `central`, `act`, `rules`, `hud`, `cues`, `objects`, `marks`);
  `run_rounds` sends it when it differs from the last one sent (`Rounds::view_sent`),
  none once out of every round. A player in no round asked something at a marker (the
  race's question): `Rounds::asking`, `views::asked_view`/`asked_act`. Markers: the
  server's `Event::look`, made from the kind (`EventKind::look`), sent as `Listed`.
- Acts: `views::act_of` turns a menu act into an `Action` (the game's `shown::act`);
  `run_rounds` works them out one by one with `EnterEvent`/`LeaveEvent` (each sees the
  ones before) and stamps each player's menu (`views::stamp`: the revision rises when it
  changes; `acked`, their latest act's `seq` taken in, `Rounds::acked`). Row ids: a
  player's row is `player_row`, an AI driver's from `AI_ROWS`. A drag timeslip is a
  `RowKind::Table`.
- Rules per game (`shown::rules`): outside a running round only `leave: "Leave"`;
  running, `private`, held until the countdown's end (races), the head start (hunters) or
  never past settling (drag), ghosts in a race without collisions; leave words ("Leave
  the race", "Stop the time trial").
- Text the server works out goes as `Text` (place, gaps from `Live::gate_times`, lap,
  "Wrong way!": `race::wrong_way` from the server's car, held `WRONG_TIME` 1.5 s,
  `Live::wrong`, `Viewer::wrong_way`); builders' tests read `HudLine::text_at`.
- Objects come only while the round runs, so only in its realm. The view is resent
  whole on each change: keep objects and marks compact (the route's map line simplified
  to `race::shown::MAP_TOLERANCE`, 1 m; nothing that changes every frame), and the menu
  free of anything that changes every frame.
- `src/events/`: `mod.rs` (the game's: markers, `Listed`, `Look`, map marks keyed by
  owner), `list.rs` (the server's list: `Event`, `EventKind`, `parse`, `resolve`,
  `marker_spot`, `start_spot`), `round.rs`, `rounds.rs` (`Rounds`, `run_rounds` in
  `ServerPlugin` between `receive` and `send`; gives and takes only the realms it
  manages; one lobby per event, a round over merges into the waiting one; the server
  puts cars at `net::spots::lane_spots` near the marker by slot, holds them, and sends a lent
  car and our own back as `YourCar`), `views.rs`, `hunt.rs`, `race.rs`, `drag.rs`,
  `ai.rs`, `dragster.rs`, `routes.rs` (all the server's); the game's: `view.rs`,
  `lobby.rs` (`arrive`, `follow`, `barriers`), `menus.rs`, `bar.rs`, `objects.rs`,
  `racing.rs` (`spawn_gate`, `marked`), `barriers.rs` (`Barrier`, what cars hit, how it
  looks).

### Car Hunt

"Car Hunt Baunach", in the middle of a parking lot in Baunach (−87, 2286).
- The first one in the lobby is the hunted, later ones hunters. The hunted can make
  someone else the hunted, sets the options and starts (at least one hunter). No late
  joining. If the hunted leaves, the round ends.
- Options: head start (10 s), time until the hunted wins (10 min), traffic (on),
  "hunters can reset" (on; R calls the rescue helicopter, whose time is the penalty; the
  hunted can never reset), cars (the race's `race::Cars`: "Player cars" or one stock
  trim of the server's catalogue lent to everyone, hunted and hunters, full, fresh tires,
  own cars back afterwards as they were; `Round::lent_trim`, the start car's for an
  unknown one; the start waits for its maps, "Preparing the cars…"), how hunters win (`Catch`: "Tag them"
  (default) or "Stop them"; user: with one or two hunters stopping is near impossible).
- Everyone starts near the marker; hunters are held for the head start.
- Hunters win when the hunted's car is under 10 km/h for 10 s anywhere (after the head
  start), or with "Tag them" the moment a hunter's and the hunted's cars touch: the
  server's own contacts (`net::server::Contacts`) end the round (`Ending::Tagged { by }`)
  past the head start. Ghosts touch nothing, so cars that waited overlapping in the lobby
  tag only once apart. The hunted wins when the time runs out.
- The bar (`hunt::shown::hud`): who's hunted, the head start counted down (yellow for
  hunters), then the time left, the hunted too slow; the hunted sees the nearest
  hunter's distance (a `Distance` to `NearestOf` the hunters, from `Connection::on_map`,
  1 Hz, carried on at speed; rounded to 5/10 m, its number yellow under 200 m, red
  under 50 m).

### Races and time trials

A `race` event (blue marker) has routes under it in the events file, made in the race
editor (grids and gates by hand, user's decision): `route loop|sprint NAME`, then
`grid x z heading` lines (compass degrees; up to 16; pole = nearest the first
checkpoint, `race::order_grid`) and `x z` lines, its checkpoints, **each a gate**
(several routes per event; needn't start at the marker; `events::read_routes` reads an
export without a race line). The user's routes are in `assets/events.cfg`: "Races"
(−73, 2290) with the sprint "Wasserhäusle Hillclimb" and the loops
"Grubenholz-Schleife" and "Geracher Dorfrunde". The `RING` test route (2.38 km) is in
`events/mod.rs`.

- `events::resolve_route` (the server at startup, on its map (`--map`, else
  `Terrain::load`); the race editor live)
  finds the way along every road but streams (`routes.rs`: a graph of stretches between
  junctions like `traffic::network`, Dijkstra between consecutive checkpoints, unpaved ×3
  and under 3.5 m ×1.5 per metre), refusing a checkpoint over 30 m from a road, a route
  turning back at one (way out against way in, cosine < −0.7 over 15 m), shorter than
  500 m, or without a grid. The line (simplified to 0.3 m, checkpoints kept), widths and
  `marks` (each checkpoint's index in the line) stay on the server (players see the
  route as the view's objects and marks).
- On the marker, Enter is asked (the server's question, `race::shown::question`, with
  the routes): time trial (`Action::Trial`, a private round of one, `Game::Trial`, never
  merged or joined) or race (`Action::Lobby`: the lobby there, the first in hosts; at
  most the route's grid spots; starts with 2+ (AI drivers count)).
- Settings (`race::Settings`): route, laps (loops, 1–20, default 3; no reverse: a reverse
  race is a route of its own), traffic (off; not with AI drivers), cars collide (on;
  off: `net::GhostPlayers`, the client treats remote cars with a name tag as ghosts,
  traffic still collides), racers can reset (on; R: `ResetRule::Spot`, the rescue
  helicopter to the last gate passed, right half of the road; time trials never reset,
  "Start again" (`Action::Restart`) instead), cars (`race::Cars`: "Their own cars" or one
  trim lent to every player, as a hunt's; time trials in one's own), AI
  drivers.
- Running (`race.rs`: `Course` = a route with laps): each racer on their grid spot by
  slot (R before any gate goes back there), held (`Car::hold`) for `COUNTDOWN` (5 s),
  parking brake off, in neutral (put in gear during the countdown; user's decision); the
  clock runs from the green.
- **Every round starts with the engine running** (user's decision; every game, a time
  trial's restart too): `run_rounds`' start spot has `Spot::start`, so `Spot::put` starts
  it as `Drivetrain::start` does; a blown engine or one that can't run stays dead. Put
  back at the marker afterwards, a car is as it was (own cars given back as they were).
- Gates (`race::checkpoint_gates`): at each checkpoint's mark, facing the line's way in
  and out over 10 m averaged; a sprint's are all checkpoints (the last the finish); a
  loop's lap is the second on, then the first (passing the first from the grid is the
  start; lap 1 includes the way there). The server judges them from the cars' states
  (`Gate::crossed`: forwards, within road half-width + 6 m, not a jump over 60 m), in
  order. "Wrong way!" only within 30 m of the line (not on the way from the grid).
- **Barriers** (`race::Barrier`, `Route::barriers`, sent with the route) close the
  roads a route doesn't take, races and time trials only, found by the server so routes
  need no editing (user's decision; the race editor adds and takes away by hand):
  `routes::Roads::route` puts one on each stretch the route
  never uses at every junction it (or the way from a grid spot to the first checkpoint)
  passes, the first place along it where its ends and middle are `CLEAR` (1.5 m) off the
  driven roads' edges, at most `FURTHEST` (40 m) in (none past that: a road alongside),
  across the road, 1 m wider than it. Under a route in the events file, `barrier x z
  heading width` places one by hand (heading along its road away from the route) and
  `open x z` takes away found ones within `OPEN_REACH` (8 m) of it (`Route::placed`,
  `Route::open`; `resolve_route` merges them into `barriers`). Solid for racers only (user's decision; traffic
  drives through): `sim::step_car_among` runs a car into `race::barrier_obstacles`
  besides `Terrain::obstacles`. The server sets `Shadow::barriers` every step from the
  race running in the car's realm (`Rounds::course_in`, `Lines::barriers`); the game
  sets `sim::Barriers` for our predicted car and its replays (`lobby::barriers`). The
  map's edge barricades are the same `Barrier` (`Barrier::solid`, `spawn_barrier`), but
  part of the map's obstacles, solid for everyone (see "The map's edge" in
  `src/editor/CLAUDE.md`).
  Remote cars' extrapolation and `Prediction::start` don't use them.
- Standing (`Racer`), the server's, judged on every gate. First one through: the rest
  have `FINISH_GRACE` (60 s); results (`race::Results`) in the lobby. Leaving mid-race
  lists you as "Left".
- Best times: per (event, route, traffic), time trials only, a loop's laps or a sprint's
  whole way, top 10, one per name, for the session (`Rounds::best`, `Round::best`).
- Lobby (`race::shown::menu`): start or why not, the last results, racers, the host's
  settings (greyed for the others), the best times.
- The bar (`race::shown::hud`, `cues`): countdown with the trumpet's beats (on
  `Clock::Server`), route, lap, place, clock, lap times, gap to the one ahead (the
  server's `Live::gate_times`), an arrow (painted: the font has no arrow glyphs) and
  distance to the next gate, "Wrong way!", a finish and the wait for the others;
  buttons.
- Shown by the server (`race::shown::objects`, `marks`): while it runs, the gates on the
  road (the next green, the two after white, the finish yellow, the rest left out; ids
  `GATE_IDS` + the gate's place in a lap, so passing one changes looks, not entities)
  and all the route's barriers (ids from 0); on the map the route picked (in the lobby
  too) with its barriers as small red dots and, while it runs, the next gate. A route's
  view (objects and marks) is 0.9–6.8 kB (Gerach-Rattelsdorf-Sprint 6.8 kB: 234 map
  points, 110 barriers; the RING 2.6 kB, 39 barriers), built in ~10–40 µs (the first
  build of a run longer) (`a_routes_view_is_small`, capped at 10 kB).
- Barriers drawn (`barriers.rs`, `spawn_barrier`, for the view's `Barrier`s): two red and white
  boards (45° stripes, a texture made in code, a little emissive to read at night) on
  A-frame feet every 2.2 m at most, one mesh per barrier (the boards level with the
  ground under the ends, each foot reaching the ground where it stands), one shared
  material, drawn from both sides.

### AI drivers

User's decisions: races only; the same physics as players (a full `Car` the server steps,
judged at the gates like anyone's); the host decides everything: adds and removes them,
each one's car (any trim, stock, full, fresh tires; a new one gets the players' trim if
set, else the start car) and one difficulty for the lobby (easy/medium/hard, a little
spread per driver, **no rubber banding**); players + AI within the grid's spots, a race
starts with one player and one AI driver, a player joining a full lobby takes the last AI
driver's spot; made-up names (`ai::NAMES`), marked "(AI)"; they obey the race's settings
(collisions, resets); nothing saved; at most `--ai-cars` racing at once (see "Server
authority").

**AI drivers or traffic** (user's decision): in a race they're either-or; races with
players only can have traffic; time trials and hunts keep theirs.
`Settings::clamp_ai` turns traffic off while AI drivers are in (the server's word). Why:
racing through traffic broke (a bot turning across a junction met traffic pulling out,
the wreck blocked the road); with races either-or, the racing line is built for an empty
road and may use both lanes.

- **The racing line** (`ai::Path`, server only, no network; tests drive it as the server
  does): built once per route when the events come on the map (`rounds::Lines`,
  `build_lines` before `run_rounds`, again when `Server::events_version` changes;
  5–17 ms a route) for the catalogue's widest stock car (`ai::widest`). The course's
  line resampled every 2 m.
  - A sprint's path begins on the road its grid stands on (`run_in`, from behind the
    last spot; metres along count from the start, negative before it: otherwise every car
    on a side-road grid is "at the start" and they rear-end) and goes on 120 m past the
    finish (`run_out`, both by `Terrain::road_from`; otherwise cars run straight into a
    field after finishing).
  - `racing_line`: a reference line (the centre smoothed), its normals, the room along
    each (`road_room`: within the road less the widest car and `LINE_MARGIN` 0.5 m of the
    centre line's nearby segments, so a sharp corner gets its full room), offsets solved
    for least curvature (`least_curvature`: squared second differences, over-relaxed
    Gauss-Seidel, 400 sweeps at 1.9, clamped; loops wrap, sprints keep their ends), then
    `clear` narrows the room by each house, tree or fence (`terrain.obstacles` at road
    height) nearer than `KEEP_OFF` 1.8 m (also halfway between points), on the side with
    room, and it's solved again; with no room either side it may use the margin
    (`WIDE_MARGIN` 0). Per point the path also keeps the road's `edges` (bare half
    widths, the union of nearby segments, so a junction's corner counts) and the
    obstacle limits.
  - Tried and dropped (don't retry without reason): push-and-smooth `clear` after the
    line (smoothing undid the gain, pushes kinked it), margin 0.8, `KEEP_OFF` 2.0, grip
    shares 0.82/0.74 (touches): kept 78 %/70 %.
- **The brain, racecraft, recovery** (`ai.rs`; every step and constant in the
  reference's "AI drivers: how a bot drives": read it before changing how bots drive):
  a speed profile from the path's bends on a friction circle of `Grip::of(setup)` ×
  skill (78 % of the tires' peak sideways, 70 % braking); steering is the path's own bend
  plus pure pursuit less the arc it would take on the path (pursuit alone cut the inside
  of bends), yaw damping (0.12; 0.06 let the tall Bothy weave under braking) and
  Stanley's cross-track term; throttle eased by body slip and yaw rate (`YAW_EASE`: the
  Merrow spun on the power); ABS and traction control. Skill per difficulty
  (`ai::skill`) 0.78/0.88/0.96 ± 3 %. `ai::Sense` comes from `server::think`; `plan`
  weighs nine offsets across the room.
  - **Passing is conservative** (user's decision, after overtaking on narrow routes put
    cars on the grass): no room beside the car ahead, it follows; the offset never
    leaves the room; it never squeezes nearer roadside obstacles than the line's limits
    (tried 0.4 m from a fence: bots backed into each other).
  - A car standing in its way: after `STOOD` it swings round it or backs off straight;
    stuck, R if the race allows, else backing out; facing back, it turns round in as
    many goes as it takes (at full lock only, the nose ran up the bank).
  - Tried and dropped: the room over the whole 20 m, a hard offset limit with it, aiming
    where the offset will be, crawling at hairpins and steering in earlier.

- **Server** (`rounds.rs`): `race::Settings::ai` (`AiDriver { trim }`), `ai_skill`,
  `cars` (`Cars::Own | Trim`: lent with `Shadow::lend`, given back by `give_back`); the
  lobby's `preparing` bakes any non-stock engine's maps first; `Action::Start` spawns
  each as a `Peer::bot` appended to `Round::players` (`Live::bots`), despawned once the
  round isn't running. Only running races' AI drivers count against `--ai-cars`:
  `Round::ai_room` is how many the server takes for a lobby now; "Add AI driver" greys
  out at it, and a lobby with more can't start (the host is told).
- **Lobby** (`race::shown`): "Cars" ("Players drive": own cars or a trim) and "AI drivers"
  ("Add AI driver" greyed with the reason: grid full, server taking no more, or "Not
  with traffic."; "Difficulty"; per driver a trim chooser and "Remove"), the host's;
  read-only for others. "Traffic" is greyed ("Not with AI drivers.") while there are
  any; the focus stays on it as the reason under "Add AI driver" comes and goes
  (`race::shown::menus::tests`).
- AI tests that drive need `terrain.obstacles` built (`with_obstacles`: `Terrain::baked`
  has none). Reference laps per route and car: the reference.
- The Grubenholz-Schleife's hairpin near (−3291, −1511) is too tight for any car in its
  lane: every bot runs wide onto the grass there, and the route test allows it ("at
  hairpins", and the rest of that run onto the grass until its middle is back on the
  road: where it ends depends on the land there). The route file is the user's: see the
  backlog.

### Drag races

A `drag` event (yellow-green marker, "Drag strip") has `strip x z heading` under it: the start
line's middle on a road and the compass heading down it. The repo's: "Drag Strip
Baunach", marker (−222.8, 2086.7), start line (−229.5, 2062.5) heading 350° on the road
north out of Baunach towards Reckenneusig (user's wish: where the roadside fences and
the bend out of town end): 6.5 m wide, straight to under 1° for the quarter mile, rising
2 m; the finish near (−300.5, 1668).

- `Strip::resolve` (the server at startup, `events::resolve`) follows the road
  (`Terrain::road_from`) for `QUARTER` (402.336 m) + `SHUTDOWN` (350 m) and refuses a
  start over 5 m from a road, under 300 m of road past the finish, under 5.5 m wide, or
  a timed part turning over 3°. The line (simplified to 0.1 m) and width are kept with the
  event (`Event::strip`, beside `Event::start` as listed); players see it as the view's
  objects and marks.
- **Lobby** (`Game::Drag`, `drag::Settings`: `cars`, `ai`, `ai_skill`): two players at
  most, host = lane 0 (left), the other lane 1. Alone, the host runs solo or sets one AI
  opponent (a trim, a difficulty); a second player takes the AI's place (the server
  drops `ai`, and keeps it off while there are two); a third `Enter` opens another lobby
  (one lobby per event doesn't hold here: lobbies merge only while they fit in two).
  `cars` lends a trim as races do.
- **Staging** (user left it open; chosen: placed staged): at `Action::Start` each car is
  put with its front axle `ROLLOUT` (0.3 m) before the start beam in its lane
  (`Strip::stage`, by the car's own `front_z`: a lent car is put again once it's built),
  parking brake on, in neutral, held (`Car::hold`) only for `SETTLE` (1 s). **Nothing
  holds a car at the tree** (so a clutch launch works, an engine isn't stalled against
  the brakes, and a jump start is real): the parking brake comes off with any gas, as
  ever. No R (`ResetRule::Never`), no traffic in the realm, cars collide.
- **Tree** (`drag::green`, `Tree::at`): the first amber 3–4.5 s after the start
  (hashed from the start time), three ambers 0.5 s apart, green 0.5 s after the last
  (sportsman). The game shows it on **our car's timeline** (`Clock::OurCar`: when the
  server drives the step our game is at, `Connection::step_time`), not the server's
  clock as it comes, so the round trip isn't part of the reaction: the tree in the
  world, the bar's lamps, "Go!" and the beeps. Keep it so.
- **Timing is the server's, per simulation step** (`drag::Clock` in `Peer::timed`,
  stepped in `server::step_shadows` after the car's step; `run_rounds` copies the slips
  into `Play::Drag`'s `Run`): the front axle's metres along the strip (`Strip::front`), a
  beam crossed within a step timed where between its ends it was. Reaction = leaving
  the start beam − green (negative: red light, shown at once); 60 ft, 330 ft, 1/8 mile,
  1000 ft, 1/4 mile from leaving the beam (`MARKS`), speeds at the 1/8 and the finish.
- **Winner** (`drag::judge`, `Verdict`): a red light loses (both: the one who left
  first); else the least reaction + elapsed time (first over the line); a lane that
  didn't finish or left loses. Solo: no winner.
- **Over** `SHUTDOWN_TIME` (8 s) after the last car crossed the line, `FINISH_GRACE`
  (20 s) after the first if the other hasn't, `LONGEST` (60 s) after the green at the
  latest (`Run::closes`); then everyone's back by the marker in the lobby with the
  `Outcome::Drag` timeslip. Leaving mid-run marks the lane `left`; the other runs on.
- **The AI opponent** (`dragster::Driver`, a `Bot::Dragster` peer in the other lane, in
  its trim's stock car; counts against `--ai-cars` while it runs; `ai::Sense` hands it
  the step's end time and the map). Not the racing brain. Staged: clutch down, handbrake
  lever, first gear, revs held at its launch speed. While it waits it drives a copy of
  its car through a practice launch, a step per step (`Practice`), to learn how long the
  car takes out of the beam, and lets go that long before the reaction it's after: on
  the slip within ~15 ms of it for every factory car. Launch: the clutch passes more the
  higher the revs, none while the driven wheels spin, the car's traction control off
  (it shut the throttle and cost 0.3 s to 60 ft), locked once the road speed matches;
  shifts with the clutch down near the redline; steers to its lane's middle; brakes at
  70 % past the line. Automatics: D, foot on the brake, then flat. Per difficulty
  (`LEVELS`): reaction 0.45–0.75 / 0.2–0.4 / 0.05–0.17 s, launch revs 30/45/55 % of the
  way from idle to the redline, shifts 900/450/150 rpm under it in 0.5/0.32/0.2 s, easy
  at 75 % throttle in first. **Hard red-lights one run in 20** (chosen; the user
  allowed "rarely on hard"); easy and medium never. Times: the reference.
- Lobby (`drag::shown`): start row, the last timeslip (a table), racers and lanes, "AI
  opponent" toggle with difficulty and car, "Cars".
- The bar (`drag::shown::hud`, `cues`): the tree lying on its side per lane (`Lamps`,
  a small staging lamp, the ambers, green, red, timed as the world's tree), what to do,
  reaction, the latest mark, the clock, who won; the beeps (`Sound::Count` per amber,
  `Sound::Go`).
- Shown by the server (`drag::shown::objects`, `marks`): the strip on the map (in the
  lobby too), and while the run is on (so only in its realm) the paint on the road
  (`RoadLine`s: start line, 1/8 line, finish line, dashes between the lanes), the
  finish's banner (a `Gate`) and the tree between the lanes 12 m past the start line (a
  `LampTree`, a column of lamps per lane, the left lane's on the left as the cars see
  it; every lamp's times on `Clock::OurCar`: stage lamps from the start, each amber for
  its half second, green from the green, red from when the car left early and then no
  green; a lane without a car stays dark (lit from and to the same time). Lit lamps
  are unlit and emissive, so they show by day and night. The tree is only drawn: cars
  pass through it.

## Race editor

`src/race_editor/`, `src/bin/races.rs`, `cargo run --bin races [FILE]` (user's
decision: routes are placed by hand, not recorded while driving). The map editor's fly
camera (`editor::camera`, 3× as fast: `SpeedScale`) and ground hit
(`editor::overlay::ground_hit`), no cars.
- `mod.rs`: `Draft` (the `Plan`: looped, grid in placement order, checkpoints, barriers
  `placed` and `open` points; undo/redo
  of whole plans, `touch` while dragging/turning and `commit` at the end, `change_merged`
  for wheel notches; the route found again at most every 0.1 s by `resolve_route` on a
  `RoadGraph` built at startup; `text` = the export: comment, commented `race` line at
  pole, `Route::text`).
- `edit.rs`: G grid tool (click places a box of the biggest car's body box,
  `show::CarBox`, turning to face the pointer until the next click, Esc calls it off;
  click on a spot turns it again; Shift+wheel 1°); C checkpoint tool (click appends,
  Ctrl+click inserts into the nearest leg of the found line (straight legs while none),
  a click on the first checkpoint's disc loops; discs drag (4 px makes a drag)); B
  barrier tool (`barrier_at`: a click within 2 m of a road for cars' edge puts one on it,
  across it, `PAST_EDGE` wider either side, facing away from the found line within 40 m;
  a click on a found barrier takes it away; a placed one drags along the roads, keeping
  its width, Shift+wheel turns it 1° (whole degrees, as the file keeps them), Ctrl+wheel
  ±0.5 m, 0.5–50 m; the camera leaves Shift and Ctrl with the wheel alone). `Selected`
  is a grid spot or placed barrier. Delete removes what's under the pointer (or the
  selected): on a found barrier (`Target::Found`, an index into `edit::found`, the found
  route's barriers before the placed ones) it adds an open point at it, on an open point
  it puts the found one back; Ctrl+Z/Y.
- `show.rs`: boxes red where they overlap, gates via `racing::spawn_gate`, barriers via
  `barriers::spawn_barrier` (the found route's and the plan's placed ones as they are,
  so a drag shows at once), a pink disc and "Barrier" label under each placed one, a
  white disc, cross and "Open" label at each open point, an outline round the barrier
  under the pointer (red on a found one), the line as gizmos, red straight lines while
  not found, labels, map lines and marks.
- `panel.rs`: the tools, the grid, checkpoints and barriers (placed ones with Remove,
  open points with "Put back"), the controls' help; Open and Export dialogs asking a
  file name in the working directory, `.cfg` added, asking before overwriting.
