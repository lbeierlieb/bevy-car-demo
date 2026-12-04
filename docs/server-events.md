# Plan: events defined by the server

Goal (user's decision): everything the game shows for an event comes from the server, so
an event can be changed, or a new game added, without a new client, as long as it fits
the generic pieces below. The game knows no event kinds: no `EventKind`, `Game`, `Play`,
`Outcome` or `Action` on the client or on the wire. The rules already run on the server
(`rounds.rs`, `ai.rs`, `dragster.rs`, `routes.rs`); what moves is what the
client shows. Shops stay as they are for now (user's decision).

**Done**: steps 4 and 5 (B: `Rules`, the bar and cues; see below and "The bar and
cues" in `src/events/CLAUDE.md`), steps 1–3 (A: the menus, markers, the question; see "Events" in
`src/events/CLAUDE.md`), and the foundation. The wire types (`src/events/view.rs`), `ToClient::EventView`
and `ToServer::EventAct`, the server's per-player view sent when it changes
(`events/views.rs`: `Viewer`, `view_of`, `act_of`; the per-game builders, each returning
nothing yet), the game keeping it (`Connection::view`). Step 6 (C): the world objects
and map marks of races, time trials and drag races come from the server and are shown
by `events/objects.rs` (see "World objects and map marks" in `src/events/CLAUDE.md`).
Measured: a route's whole view of objects and marks is 0.6–2.3 kB (Geracher Dorfrunde
2.1 kB: its map line simplified to 1 m, 80 points, and 32 barriers; the RING 2.3 kB,
39 barriers), so it's sent whole on every gate as planned.

## Parallel work

Three people build on the foundation side by side. Each game's builders are in an
inline module `shown` at the end of its rules' module (`hunt.rs`, `race.rs` for races
and time trials, `drag.rs`), grouped by owner; put helpers beside your own builder and
imports inside it (or full paths), so nobody edits the same lines.

- **A, menus** (steps 1–3): `shown::menu`, `shown::central`, `shown::act` of every game;
  the client's renderer onto `kit` (a new file), acks and sending acts (fields and a
  method on `Connection`), markers from the server's data (`events::Event`,
  `ToClient::Events`, `EventKind` on the client), `racing::choose`, the lobby parts of
  `lobby::window`, `racing::window`, `strip::window`, and `menu/central.rs`'s round rows.
  A view for a player in no round (the race's question on its marker) is A's: extend
  the call of `view_of` in `run_rounds` (it now builds one only for players in a round)
  and `act_of`'s callers (acts from players in no round are dropped now).
- **B, rules, the bar, cues** (steps 4–5): `shown::rules`, `shown::hud`, `shown::cues`
  of every game; the client's side: `lobby::follow`'s per-game `Held`/`GhostPlayers`,
  `Connection::in_running_round`, the bar's renderer (a new file), `racing::race_lines`,
  `wrong_way`, `countdown`, `strip::beeps`, and the running (bar) parts of
  `lobby::window` and `strip::window`.
- **C, world objects and map marks** (step 6, done): `shown::objects`, `shown::marks` of every
  game; the client's side: a renderer of `Object`s (a new file; `racing::spawn_gate`
  and `barriers::spawn_barrier` stay for the race editor) in `objects.rs`, the marks on `MapMarks`.
- Where they meet: `lobby::window` and `strip::window` draw both a lobby (A) and a bar
  (B): A takes the lobby branch, B the running one; expect a small merge there. A change
  to the wire types bumps `PROTOCOL` and re-records `wire_bytes.txt`: on a merge, take
  the higher number plus one and re-record. Plugins added in the same list: keep both
  lines. Step 7 (taking `Round` off the wire) comes after all three.

## What the client does now (to be replaced)

- Markers: `events::Event` carries a kind; colour, title, legend and the prompt text are
  looked up from `EventKind` on the client (`EventKind::color`, `EventKind::title`,
  `lobby.rs` prompt); a race's Enter asks "time trial or race?" (`racing::choose`).
- Windows: the lobby of each game (`lobby::window` for the hunt, `racing::window`,
  `strip::window`), results, the central menu's round section
  (`menu/central.rs`: restart a trial, leave).
- Rules worked out on the client from `Round`: `lobby::follow` sets `Held` (head start,
  countdown, settling on the strip) and `GhostPlayers` (a race without collisions) per
  game; `Connection::in_running_round` hides markers and shops.
- The bar at the top: `racing::race_lines` (countdown, lap, place, gaps, next gate's arrow
  and distance, wrong way), the hunt's nearest hunter, the drag tree's lamps, reaction
  and marks.
- Sounds: the countdown (`racing::countdown`, `Call::Count`, `Call::Go`), the tree's beeps
  (`strip::beeps`).
- `wrong_way` (client, from our predicted car and the `race::Course` the client builds).
- AI racers' names (`online.rs` reads them from the round's standing).

## The generic pieces

### Markers

`ToClient::Events` lists, per event: point, name, title (the kind's word for people, also
the legend's entry), colour, prompt ("race the quarter mile here"). The legend groups by
title. Enter
on any marker sends `Enter(index)`; the server answers with a view (a race's first menu
is the time-trial-or-race question). Routes and the strip leave the
marker list: they come as world objects and map marks when shown. Kinds live on the
server only (code or `events.cfg`).

### The view

`ToClient::EventView(Option<View>)`: what we're shown of the event we're in, sent whole
when it changes (a few hundred bytes to ~2 kB, reliable stream); live values are counted
by the client from times in it, so it changes on things happening (someone joins, a gate
passed, a place changes), not every frame. Built per player on the server, by a
function per game next to its rules (`hunt.rs`, `race.rs`, `drag.rs`), sent
when it differs from the last one sent.

(As built, see the types' doc comments in `src/events/view.rs`.)

```
View {
    menu: Option<Menu>,          // the window (lobby, question, results)
    hud: Vec<HudLine>,           // the bar at the top
    objects: Vec<Object>,        // in the world
    marks: Vec<MapMark>,         // on the map (M)
    rules: Rules,
    cues: Vec<Cue>,              // sounds at times
    central: Vec<Row>,           // rows for the central menu (restart), menu id CENTRAL
}
Rules { held_until: Option<Time>, ghost_players: bool, private: bool, leave: Option<String> }
Time { at: f64, clock: Clock }   Clock = Server | OurCar
```

- `Clock::OurCar` counts on our car's timeline (`Connection::step_time`), as the drag
  tree does now, so the round trip isn't part of a reaction; `Clock::Server` on the
  server's clock as the countdown does now.
- `private` hides shops' and events' markers (replaces `in_running_round`'s per-game
  knowledge; it may simply be "in a realm other than the normal one").

### Menus

`Menu { id, rev, acked, title, place, width, rows }`; rows mirror `kit`: `Section`,
`Note`, `Warning`, `Info { label, value }`, `Button { label, detail }`, `Toggle`,
`Choice { options, index }`, `Slider { min, max, step, value, unit }`, `Submenu { label,
value, rows }` (navigated on the client: back is instant), each with `enabled` and an id.
`ToServer::EventAct { menu, rev, seq, row, act }`.

- Edits show at once: the client changes its copy, sends the act with a rising `seq`,
  and keeps its own value for that row until a menu with `acked >= seq` comes (the hunt's
  settings work this way now, by hand). A menu with an older `rev` than one already
  taken is dropped.
- Focus stays on the same row id when rows change (a player joining mustn't move it).
- Six-button rules, `claim`, the prompt line: unchanged, the client's (`kit::Panel`).

### The bar

`HudLine` pieces, each with a colour and size: `Text`, `Timer { from | to: Time }`
(counting up or down, format m:ss.t), `Distance { to: Target, steps, colours by
threshold }` with `Target = Point | NearestOf(players)` (the hunter distance reads
`Connection::on_map`, as now), `Arrow { to: Target }` (turned from our car's heading),
`Meter { from, to: Time }` (the bust), `Lamps { lamps: Vec<(colour, on: Time, off:
Option<Time>)> }` (the tree in the bar). The server sends text it has worked out (place,
gaps, lap, wrong way) as `Text`.

### World objects

`Object { id, kind, state }`: `Gate { at, heading, width, look: Next | Later | Last |
Hidden }` (`racing::spawn_gate`, which the race editor keeps using), `RoadLine { points,
width }` (the strip's markings), `Banner`, `LampTree { at, heading, lamps }` (lamps as in
`Lamps`), `Disc { at, colour }` (a marker with a beam), `Barrier { at, out, width }`
(`barriers::spawn_barrier`, which the race editor keeps using). Ids keep entities when a
view changes only a state (the next gate moving on is a look change, not a respawn).

### Map marks

`Line { points, colour }`, `Point { at, colour, label }`, `Cars { ids, colour, legend }`
(other players' cars to point out), on `MapMarks`/`MapLegend` under the events' owner.

### Cues

`Cue { at: Time, sound }` with the client's named effects (`Call::Count`, `Call::Go`,
the tree's beeps); played only within a moment of their time, as now (`BEAT_LATE`).

## Decided

- The foundation's choices: colours are `Rgba` (sRGB and alpha bytes). `ToServer::EventAct`
  carries a `MenuAct { menu, rev, seq, row, act }` (`Act`: `Press`, `Toggle(bool)`,
  `Choose(index)`, `Slide(value)`); a game's `shown::act` turns it into one of today's
  `Action`s, run with the rest in `run_rounds` (so settings go through the same checks).
  The central menu's rows are `Row`s acted on with the menu id `view::CENTRAL`.
  `Rules::leave` is what leaving is called ("Leave the race"); leaving itself stays the
  game's own. `Object { id, kind }` has no separate state: a kind carries its looks, a
  gate a banner colour (with alpha) rather than a `Next | Later | Last | Hidden` look
  (a hidden gate is left out); `Banner` is a gate with words on it; `RoadLine` has a
  colour and an optional dash; `LampTree`'s lamps sit on its board (`TreeLamp`: right,
  up, radius, a `Lamp`); `Disc` has a radius. Forward and out vectors are unit vectors
  (normalised on reading). `MapMark::Line` has a width; `Cars` names players.
  `PieceKind::Timer { at, down }`; `Distance` rounds by `steps` (under so many metres,
  this step) and colours by `colors` (under so many metres, this colour). `Sound` is
  `Count` or `Go` (the drag tree's beeps are those too). Submenus nest at most
  `wire::MOST_NESTED` (4) deep (`Reader::nested`); counts are bounded (`view::MOST_*`).
  `EventView` is boxed (`Option<Box<View>>`).
- Menus as built (A): a game's `act` also gets the catalogue (a new AI driver's trim).
  The race's question is a view for a player in no round (`Rounds::asking`, set by
  `Enter` at a race's marker; `Action::Lobby` is its "race"). A row with the id
  `view::LEAVE` leaves (the game's own leaving, as back). A drag timeslip is a
  `RowKind::Table` (cells with colours). Each game's central rows name it while it runs
  (a section) and a time trial's restart; the leave button under them is named by
  `Rules::leave` ("Leave" until B fills it). `Event::look` (title, colour, prompt) is on
  the wire beside the kind (the kind, routes and strip go in step 7).
- The server keeps the view each player was last sent (`Rounds::view_sent`) and sends
  one only when it differs, `None` once out of every round; built every frame for every
  player in a round (cheap while small; see "Watch out for" on size).

- Wrong way: worked out on the server (from the car it simulates), sent as `Text`; a
  round trip late is fine. The client stops building `race::Course`.
- Gates: the next one lit as the server says (as now: `passed` already comes from the
  server's standing). No prediction of passing a gate.
- No scenes: the only event scene (the heist's bank) went with the heists.
- AI racers' names: the server lists bots for the name tags and the map like players
  (marked as AI), so `online.rs` stops reading the round.

## Steps (each one commit or a few, the game playable after each; `PROTOCOL` bumped each)

1. (Done) The menu: wire types, the client's renderer onto `kit` with the edit/ack rules and
   focus by row id. Tests: rendering a menu, an edit shown before the ack, an older rev
   dropped, focus kept when a row is added above.
2. (Done) The hunt's lobby as a server menu (the trial): the server builds it from `Round`;
   `lobby::window`'s hunt part goes. `Round` is still sent meanwhile for the rest.
3. (Done) Markers from the server's data (title, colour, prompt), Enter generic, the race's
   question, the race's and drag's lobbies and results as server menus; the
   central menu's round rows from the view. `EventKind` gone from the client.
4. (Done) `Rules`: held, ghost players, private, leave; `lobby::follow`'s match on `Game` went.
   As built: each game's `shown::rules` (`Viewer::start`, `Time::server`/`our_car`);
   outside a running round the rules are only `leave: "Leave"`; the time trial's leave
   is "Stop the time trial". `Connection::in_private_round` replaced `in_running_round`.
   `objects::clock_now` lets the server's clock and our car's timeline stand in for each
   other (alone without traffic the server's clock is unknown: a held time on it counts
   on our car's timeline).
5. (Done) The bar and cues: every game's bar built on the server; `race_lines`, the
   hunt's and the drag race's bars, `countdown`, `beeps`, `strip.rs` and the client's
   `race::Course` went; wrong way is the server's. As built: `HudLine` has `from`/`until`
   (lines switch on the client's clocks); `Timer` has a `TimerFormat`; a `Button` piece
   presses a central-menu row (`LEAVE` leaves), so the bar keeps its buttons; the
   `Distance`'s colours colour its number only (the hunter line's words stay white); the
   bar's red lamp lights from when the car left (the old bar lit it once the slip said
   so); `Viewer` has `gate_times` and `wrong_way`.
6. (Done.) World objects and map marks: gates, barriers, the strip, the tree, the route;
   the client's own gates, barriers, route and strip in the world and on the map went.
   As built: `MapMark::Point` has a radius; `MOST_MARKS` is 1024 (a dot per barrier).
   The bar's own drawing of the tree (`strip::tree`, `lit`, `LampKind`) is B's and
   stays until the bar is the server's.
7. `Round`, `Game`, `Play`, `Outcome`, `Action` off the wire (`ToClient::Round`,
   `ToServer::Event` replaced); the game modules native-only where nothing else uses
   them (the race editor keeps `race::Route`, `GridSpot`, `spawn_gate`); notes moved into
   `src/events/CLAUDE.md` (client side: the generic event view; server side: what each
   game shows), this plan deleted.

## Tests

- `net/tests/{hunt,race,drag}.rs` read the client's `Round` now: they read the
  views (and the server's `Rounds` for rules) instead.
- The bars' unit tests (`race_lines` and the others) become tests of each game's view
  builder on the server: its text, times and clocks.
- A test that the client has no per-game code left: a made-up game (a view with a menu,
  a timer, a gate and a cue) shown end to end through a test app.

## Watch out for

- The server's clock is known only from other cars' states (backlog, "Net"): a player
  alone without traffic counts times on `Clock::Server` on our car's timeline
  (`objects::clock_now`), a little ahead of the server's clock.
- Watching another player (`watching.rs`): the watcher gets no view now (markers dark, no
  tree, backlog); sending the watched player's view to the watcher becomes easy and may
  come with step 5 or 6.
- A view sent whole on every change: a 16-car race's standing changes often (places);
  if it gets large, send the menu, HUD and objects as separate messages.
