# Plan: events defined by the server

Goal (user's decision): everything the game shows for an event comes from the server, so
an event can be changed, or a new game added, without a new client, as long as it fits
the generic pieces below. The game knows no event kinds: no `EventKind`, `Game`, `Play`,
`Outcome` or `Action` on the client or on the wire. The rules already run on the server
(`rounds.rs`, `ai.rs`, `dragster.rs`, `routes.rs`, the police); what moves is what the
client shows. Shops stay as they are for now (user's decision).

## What the client does now (to be replaced)

- Markers: `events::Event` carries a kind; colour, title, legend and the prompt text are
  looked up from `EventKind` on the client (`EventKind::color`, `EventKind::title`,
  `lobby.rs` prompt); a race's Enter asks "time trial or race?" (`racing::choose`).
- Windows: the lobby of each game (`lobby::window` for the hunt, `racing::window`,
  `strip::window`, `getaway::window`), results, the central menu's round section
  (`menu/central.rs`: restart a trial, leave).
- Rules worked out on the client from `Round`: `lobby::follow` sets `Held` (head start,
  countdown, settling on the strip) and `GhostPlayers` (a race without collisions) per
  game; `Connection::in_running_round` hides markers and shops.
- The bar at the top: `racing::race_lines` (countdown, lap, place, gaps, next gate's arrow
  and distance, wrong way), the hunt's nearest hunter, the heist's loot, clock, arrow,
  distance, bust meter, the drag tree's lamps, reaction and marks.
- Sounds: the countdown (`racing::countdown`, `Call::Count`, `Call::Go`), the tree's beeps
  (`strip::beeps`).
- World objects, only in the round's realm: gates (`racing::gates`, the next lit, the
  last yellow), the strip's lines, banner and tree (`strip.rs`), the escape point.
- Map marks: route and next gate (`racing::map_route`), escape point, police cars
  (`getaway::show_police`), the strip.
- `wrong_way` (client, from our predicted car and the `race::Course` the client builds).
- AI racers' names (`online.rs` reads them from the round's standing).
- The bank's hall (`bank.rs`), a scene, in the heist's lobby.

## The generic pieces

### Markers

`ToClient::Events` lists, per event: point, name, title (the kind's word for people, also
the legend's entry), colour, prompt ("rob the bank"). The legend groups by title. Enter
on any marker sends `Enter(index)`; the server answers with a view (a race's first menu
is the time-trial-or-race question). Routes, escape points and the strip leave the
marker list: they come as world objects and map marks when shown. Kinds live on the
server only (code or `events.cfg`).

### The view

`ToClient::EventView(Option<View>)`: what we're shown of the event we're in, sent whole
when it changes (a few hundred bytes to ~2 kB, reliable stream); live values are counted
by the client from times in it, so it changes on things happening (someone joins, a gate
passed, a place changes), not every frame. Built per player on the server, by a
function per game next to its rules (`hunt.rs`, `race.rs`, `drag.rs`, `heist.rs`), sent
when it differs from the last one sent.

```
View {
    menu: Option<Menu>,          // the window (lobby, question, results)
    hud: Vec<HudLine>,           // the bar at the top
    objects: Vec<Object>,        // in the world
    marks: Vec<MapMark>,         // on the map (M)
    rules: Rules,
    cues: Vec<Cue>,              // sounds at times
    central: Vec<Button>,        // rows for the central menu (restart, leave)
    scene: Option<(SceneName, Vec<f32>)>,  // a scene the client has, with its parameters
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
`Lamps`), `Disc { at, colour }` (the escape point, with a beam). Ids keep entities when a
view changes only a state (the next gate moving on is a look change, not a respawn).

### Map marks

`Line { points, colour }`, `Point { at, colour, label }`, `Cars { ids, colour, legend }`
(the police while a heist runs), on `MapMarks`/`MapLegend` under the events' owner.

### Cues

`Cue { at: Time, sound }` with the client's named effects (`Call::Count`, `Call::Go`,
the tree's beeps); played only within a moment of their time, as now (`BEAT_LATE`).

## Decided

- Wrong way: worked out on the server (from the car it simulates), sent as `Text`; a
  round trip late is fine. The client stops building `race::Course`.
- Gates: the next one lit as the server says (as now: `passed` already comes from the
  server's standing). No prediction of passing a gate.
- The bank's hall stays client code, named by the view (`scene: "bank"`, the loot as the
  parameter for the money bags), the one exception. (Recommended; the user hasn't
  decided between this and sending the room.)
- AI racers' names: the server lists bots for the name tags and the map like players
  (marked as AI), so `online.rs` stops reading the round.

## Steps (each one commit or a few, the game playable after each; `PROTOCOL` bumped each)

1. The menu: wire types, the client's renderer onto `kit` with the edit/ack rules and
   focus by row id. Tests: rendering a menu, an edit shown before the ack, an older rev
   dropped, focus kept when a row is added above.
2. The hunt's lobby as a server menu (the trial): the server builds it from `Round`;
   `lobby::window`'s hunt part goes. `Round` is still sent meanwhile for the rest.
3. Markers from the server's data (title, colour, prompt), Enter generic, the race's
   question, the race's, drag's and heist's lobbies and results as server menus; the
   central menu's round rows from the view. `EventKind` gone from the client.
4. `Rules`: held, ghost players, private, leave; `lobby::follow`'s match on `Game` goes.
5. The bar and cues: every game's bar built on the server; `race_lines`, the hunt's,
   heist's and drag's bars and `countdown`/`beeps` go. Wrong way moves to the server.
6. World objects and map marks: gates, the strip, the tree, the escape point, route,
   police; `racing::gates`, `map_route`, `strip.rs`'s world part, `getaway::show_police`
   go.
7. The bank named by the view.
8. `Round`, `Game`, `Play`, `Outcome`, `Action` off the wire (`ToClient::Round`,
   `ToServer::Event` replaced); the game modules native-only where nothing else uses
   them (the race editor keeps `race::Route`, `GridSpot`, `spawn_gate`); notes moved into
   `src/events/CLAUDE.md` (client side: the generic event view; server side: what each
   game shows), this plan deleted.

## Tests

- `net/tests/{hunt,race,drag,heist}.rs` read the client's `Round` now: they read the
  views (and the server's `Rounds` for rules) instead.
- The bars' unit tests (`race_lines` and the others) become tests of each game's view
  builder on the server: its text, times and clocks.
- A test that the client has no per-game code left: a made-up game (a view with a menu,
  a timer, a gate and a cue) shown end to end through a test app.

## Watch out for

- The server's clock is known only from other cars' states (backlog, "Net"): a player
  alone without traffic counts from when they saw the round start. Timers on
  `Clock::Server` inherit that; setting the clock from `Yours::time` would fix it.
- Watching another player (`watching.rs`): the watcher gets no view now (markers dark, no
  tree, backlog); sending the watched player's view to the watcher becomes easy and may
  come with step 5 or 6.
- A view sent whole on every change: a 16-car race's standing changes often (places);
  if it gets large, send the menu, HUD and objects as separate messages.
