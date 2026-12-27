# Notes: Helicopters

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when working in `src/heli/`; keep it up to date.
Screenshot recipes (the rescue among them): the `screenshots` skill's `recipes.md`.

## Helicopters

`src/heli/`: `mod.rs` (`HeliPlugin` in `CorePlugin`) draws them, `rescue.rs` is the
rescue's flight. A `Heli` with a `Transform` is one on screen. `Flown` ones (another player's
rescue, the hunt's) are dead reckoned from their latest `HeliPose`, but for one
carrying a scripted car, drawn between its poses (see "Scripted cars" below). They're
never fogged, and a far one is drawn nearer and shrunk to look as big
(`keep_in_view`), so the hunt's is seen from anywhere. Their sound is `audio/heli.rs`.

- **The rescue** is called by R under `ResetRule::Road` (a hunter's in a hunt too) and
  for a car past the rescue line near the map's edge (see "The map's edge" in
  `src/editor/CLAUDE.md`). It hooks the car, carries it over land, trees and houses and
  sets it down at the drive spot (see "Server authority"), where `Car::place` unhooks it.
- The car is in neutral with the parking brake on from the call and once set down. The
  engine is left as it was: running, stalled, switched off (by a crash too) or blown (user's decision).
  So it is by the special rescue and the put-back after the simulation blew up
  (`Shadow::recover`), all through `Car::place`. The special rescue (`ToServer::Rescue`)
  takes no car out of a round, whoever's it is: there only the round's rules rescue.
- It lets go if the driver's away or the car is moved by something else: by more than
  `LET_GO` plus what the car's speed takes it in a step (a fixed distance drops cars
  carried fast).
- **The rescue is the server's alone** (user's decision: a lean client; a later
  transport or reset to the garage needs no client change). R is only `Button::Reset`'s
  press counter in the input (`car::Counters`), read by the shadow with `Car::pressed`
  before it drives the car.
- `Shadow` holds the `Rescue` and calls it by its `ResetRule` (`Round::reset_rule`,
  `Shadow::rule`, `Rescue::press`). While it has the car it drives it as if nobody's at
  the wheel, runs `rescue::fly` after the collisions (`Shadow::finish_step`) and ignores
  even a dev `Put`.
- While the server has the car (`Shadow::taken`), `Yours::notice` carries the text for
  the player, and the server sends the player their own car like anyone's (`Cars`; our
  number is `Welcome::car`). The client (`car::Spectating` holds the notice) puts
  `car::ServerDriven` on the active car: not driven, simulated, predicted, checked or
  force-fed, hidden, the engine hushed, its body and `Transform` following the remote
  car of our number (`client::spectate`), which is drawn and heard like any other.
  Its gauges, HUD and cluster alike, are the server's car's (user's decision):
  `predict::reconcile` loads the state each `Yours` brings, all but the body
  (`Car::load_inside`; a state of another car changes nothing), and `spectate` sets the
  revs and the wheels' speed every frame from the remote car. Watching another player
  (`Taken::Held`) loads nothing. The remote car has no interior: from the driver's seat
  ours is shown in it (`Interior` in `cockpit.rs`), though our car is hidden.
- **`spectate` runs in `car::Placed`, and the camera after it.** With the camera before
  it, the carried car is seen in two places a frame's travel apart.
- Set down, the server gives the car back as a move (`Yours::moved`, no notice) and the
  client predicts again.
- **Scripted cars**: while the server has a car its states carry `CarState::scripted`,
  and every game shows it `SCRIPTED_DELAY` behind, interpolated between the states
  around that time (`client::interpolate`, the last `KEPT` states, at most
  `SCRIPTED_AHEAD` past the latest). Dead reckoning overshoots as the helicopter speeds
  up and sets down. Its helicopter is drawn at the same time between its poses
  (`RemoteCar::heli_at`, `fly_flown`), so the cable stays on the roof. This is generic,
  for later transports; the hunt's helicopter (not a car) is still dead reckoned.
- The HUD notice (`hud::server_notice`): only the border's colour pulses, not its width
  (that resizes the frame and wraps the text); lines never wrap.
- The menu's reset row is enabled whenever we're driving: whether R does anything is the
  server's call.
- **The hunt's helicopter**: the server flies a `Chase` per running round in
  `run_rounds` over the hunted (limited acceleration and no top speed, so it lags and
  overshoots) and sends `ToClient::Heli` to everyone in the round wherever they are
  (`Connection::hunt_heli`). It's drawn only in a running round (`follow_the_hunt`,
  `Overhead`).

### Quick travel

Flown by rocket, not by helicopter (user's decision): see "Quick travel" in
`src/travel/CLAUDE.md`. The rescue's carry has nothing of it.
