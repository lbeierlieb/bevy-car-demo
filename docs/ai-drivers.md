# Plan: AI drivers in race lobbies

Status: milestones 1, 2 and 3 built (2026-11-29), the rest is plan. Once built, what's
worth knowing moves into `src/events/CLAUDE.md` ("Races and time trials") and this file
is deleted.

**As built (milestone 3), for milestones 4–5:** `race::Settings::cars: race::Cars`
(`Own`, the default, | `Trim(u16)`, the trim's place in the catalogue; `Copy`; on the
wire after `resets`, protocol 89). `clamp_ai` also puts a players' trim the catalogue
hasn't got on `ai::start_trim`; a time trial is always `Own` (the server sets it).
`Settings::new_ai_trim(start)`: the trim "Add AI driver" gives (the players' if set).
Server (`rounds.rs`): the lobby's `preparing` counts the players' trim with the AI
drivers' (`Rounds::trims`/`ready`, `BakedMaps::ready`), and `Action::Start` waits on
`preparing` whether there are AI drivers or not. At the start, where a racer's car is
put on its grid spot, a race on a trim lends it to every player but the AI drivers
(`Live::bots`) with `Shadow::lend(spec, &baked, …)` (`lend` takes `BakedMaps` now, for a
trim whose engine isn't stock; the hunt's factory cars go through the same code, its
`Round::lent_chassis`), told as `YourCar`. Given back exactly as the hunt does, by the
same code: the round over or the player out of it (`Action::Leave` mid-race) drops them
from `Rounds::started`, and `give_back` puts their own car (as it was when lent) by the
marker, told as `YourCar`; a player gone from the server is saved from
`Shadow::kept()`, which is the own car while a lent one is driven. Lobby (`racing.rs`):
a "Cars" section before "AI drivers" with one `kit::pick` row, "Players drive": "Their
own cars" or any trim by name (left/right pick, the host's; greyed for the others), and
a note when a trim is set; "Preparing the cars…" while baking. Test:
`a_race_on_a_set_trim_lends_it_and_gives_the_own_cars_back` (the square with a third
spot: Anna and Ben lent a Merrow, full, on the server too, the AI driver in its Vireo;
Ben leaves mid-race and has his own back with his fuel, here and on the server; Anna
finishes, and once the race is over has hers back), `race::tests::ai_drivers_and_players_get_known_trims`,
`rounds_come_through` (with `cars`). No screenshot. Open for milestones 4+: nothing
new; the lent car keeps only the own car's aids (`Car::keep_settings`), as a hunt's.

**As built (milestone 2), for milestones 3–5:** an AI driver is a `Peer` made by
`Peer::bot` (`link::Nowhere`, `heard` infinite so never frozen or dropped, `tell` sends
nothing, `bot: Some(ai::Bot)`), left out of the server-full count, the taken names, the
players list (`Joined`) and `Rounds::busy`; no account, so nothing is saved. Its car is
`Shadow::direct()` (offset 0, started as soon as it's built and placed, no `Yours`);
`server::think` (`FixedUpdate`, chained before `step_shadows`) calls `Bot::drive(car)`
(the `Brain` made for the car the first time, `Brain::prepare` then) and
`Shadow::drive_now(tick + 1, input)`. Ids: `Server::next_player` (`next_id` is atomic now,
so `run_rounds` keeps `Res<Server>`); car numbers from `CarNumbers`. `race::Settings`
(no longer `Copy`, nor `Game`) has `ai: Vec<AiDriver { trim }>` (the trim's place in the
catalogue; a bad one becomes `ai::start_trim`) and `ai_skill` (index into
`race::DIFFICULTIES`); `// (The players' cars … milestone 3)` marks where `cars` goes.
`Round` gained `ai_room` (how many more the server takes for that lobby) and `preparing`.
`Racer::ai`, `Entry::ai`; protocol 88. Server side (`rounds.rs`): `Action::Game` clamps
`ai` to the route's spots less the players and to `--ai-cars` (`Server::with_ai_cars`,
default `server::AI_CARS` 24, the NixOS module's `aiCars`) less `ai_in_use` (bots racing
plus AI set in other lobbies: a lobby reserves its AI drivers); every frame each lobby's
`ai` is cut to the spots the players leave (so a player joining a full lobby simply joins,
and the last AI driver goes), and its `preparing`/`ai_room` worked out
(`BakedMaps::ready` bakes a non-stock engine on a thread as soon as it's in a lobby;
`Rounds::trims` caches each trim's `CarSpec`, hardware and fingerprint, `Rounds::ready`
the fingerprints known ready). `Action::Start` for a race wants players + AI ≥ 2, ≤ the
spots, not `preparing`, within the limit; it builds the `Path` once, spawns the bots
(`ai::skill(level, hash of start time and event, slot)`: skill 0.78/0.88/0.96 ± 3 %,
reaction 0.5/0.38/0.27 s less up to 0.12 s; names `ai::name(slot)`, a fixed made-up
list) and appends them to `Round::players` (`Live::bots` remembers them), so slots, the
grid, gates, standing and results work as for players. A bot's car is placed a frame or
two after the start, so a car's hold is now `hold − (now − start)`. Once the round isn't
running the bots are taken out of its players and despawned. `leave`: a race with only AI
drivers left ends; the host passes to a player, never an AI driver. Client: the lobby
window's "AI drivers" section (host's to change: "Add AI driver" first, greyed with the
reason (grid full / the server takes no more), so it keeps the focus as rows come;
"Difficulty"; per driver a trim chooser row and a "Remove" row); "(AI)"
(`racing::marked`) after their names in the results, the bar's "… ahead" and their name
tags (the server's); on the map their names come from the standing
(`online::ai_driver`). Shot (`assets/events.cfg` with the RING race added for it, not
committed): `PLACE_EXACT=1 PLACE="-62,2280,150" CARCAM="-7,4,6,-8"
TAPS="ArrowDown@200;Enter@204;ArrowDown@220;Enter@224;Enter@228;ArrowDown@232;ArrowDown@234;ArrowRight@236;ArrowDown@240;ArrowRight@242;ArrowRight@244;ArrowRight@246;ArrowUp@250;ArrowUp@252;ArrowUp@254;Enter@258"`,
266 frames: two AI drivers at hard, a Merrow and a Vireo, on the grid behind the player
in the countdown (the server runs on real time while a shot renders slowly: 180 frames
were 46 s, so shoot a few frames after the start). Tests:
`ai_drivers_race_from_the_grid_to_the_results` (RING, which has three grid spots on the
road now: Anna on pole stays put, a Merrow and a Vireo at hard lap from behind her in
127.7 s and 150.1 s, then the results), `ai_drivers_are_limited_by_the_grid_and_the_server`.
Deviations: removing is a row of its own under each driver's chooser (a button beside
the chooser couldn't be reached with the arrows: left/right change the trim); names
follow the slot, so removing one renames those after it. Open for milestones 3+: the
`Cars` setting and lending (`Shadow::lend` already keeps the own car); a bot's car built
of a non-stock engine waits on `Shadow::set_spec`'s bake (the lobby's `preparing` should
make that never happen); no recovery yet (a bot off the road or stuck stays there until
the race closes); the bots' cars are logged every 10 s like players' (`step_cost`-like
numbers for milestone 5); the server's limit counts lobbies' AI drivers before the start,
which a lobby nobody starts keeps reserved.

**As built (milestone 1), for milestone 2:** `src/events/ai.rs`: `Path::new(&Course)`
once per round (shared as `Arc<Path>`: the line resampled every 2 m, smoothed within
the road less 1.1 m, curvature; a sprint gets a 120 m run-out where the car stops),
`Brain::new(path, &setup, skill, reaction)` once per bot (its `Profile` from
`Grip::of(setup)` × skill), `Brain::prepare(&mut car)` once on the bot's car (sets
`drivetrain.automatic`, which is in the snapshot), then `brain.think(&car) ->
DriverInput` every step before the car's step (~0.4 µs a step; the aids come in the input).
It needs nothing but the car: the start reads `Car::hold` (in gear with 2 s of the hold
left, off `reaction` after it ends), so the server's `Spot` (neutral, parking brake off,
held for the countdown) works as for players. `think` starts the engine if it stalled
and puts the car back in gear if it's in neutral (after a reset too). Found while
tuning: pure pursuit circles round a point inside the car's turning circle, so the
look-ahead grows until the arc is one the lock can turn, and the target speed is capped
by that arc (`sqrt(a_lat / k)`); a cross-track term (Stanley's) keeps it from cutting
the village's sharp junction corners. The `RING` test route's grid spot stood 10 m off
the road facing 90° away from it; it's on the road now (`232.4 2560.2 106`): a bot put
off the road facing elsewhere still needs milestone 4's recovery. Tests:
`an_ai_driver_laps_the_ring` (Vireo B16), `…_in_the_roadster` (Merrow R80),
`every_car_laps_the_ring` (ignored: every factory car at skills 0.78, 0.88, 1). Flying
laps of the 2.38 km ring at skill 1: Vireo B16 143 s (60 km/h), Merrow 123 s (70 km/h),
the rest 137–144 s; the cars' middles stay 0.19–0.30 m inside the road's edge. Not done:
a racing line (the profile counts on 78 % of the tires' peak friction sideways, 70 %
braking), the path for a car beside the line on a wider grid (the cross-track term
brings it over), anything about other cars.

## Assumptions

1. **Races only.** AI drivers fill a race lobby's grid (`Game::Race`). They don't join
   time trials, car hunts or heists.
2. **Same physics as players.** An AI car is a full `Car` stepped by the server like a
   player's `Shadow`, driven by `DriverInput`s that a controller works out every step.
   It is not the kinematic traffic model: it has to be fair, collide and slide like a
   player's car, and be judged at the gates the same way. This follows "Server
   authority": the server drives it, clients only see it as a remote car (dead reckoned,
   nothing predicted), and nothing new runs in the game apart from the lobby UI.
3. **The lobby owner decides everything.** The host adds and removes AI drivers, picks
   each one's car and sets the difficulty. A race can start with one human and at least
   one AI driver (today it needs 2+ humans). Humans plus AI never exceed the route's
   grid spots. A human joining a full lobby takes the last AI driver's spot (that AI
   driver is removed).
4. **Cars (agreed with the user, 2026-11-29):**
   - **AI drivers:** each one's car is chosen per driver: any trim of the server's
     catalogue, built stock, full and on fresh tires. A new AI driver starts with the
     trim the players are set to, or else the catalogue's start car.
   - **Players:** a new race setting, "Cars", chosen by the host: "Own cars" (default,
     as now) or one trim from the catalogue that everyone is lent. A lent car is built
     stock, full and on fresh tires, the way a hunt's "factory cars" are
     (`Shadow::lend`, `give_back`): it leaves no trace, and players get their own car
     back afterwards as it was.
   - Engines whose maps aren't baked are baked on the server's thread as soon as the
     trim is picked in the lobby. The start waits until every car is built (the lobby
     shows "preparing cars").
5. **Made-up names** (CLAUDE.md rule), from a fixed list. They're marked as AI in the
   lobby, the standing and the results.
6. **One difficulty per lobby** (easy / medium / hard), with a little random spread
   between drivers. No rubber banding.
7. **They obey the race's settings.** If cars collide, they collide with AI too. If
   resets are on, a stuck AI driver uses R like a player (the rescue helicopter to the
   last gate). If resets are off, it backs out by itself. With traffic on, it slows for
   traffic and passes it.
8. **CPU limits.** A car step costs ~178 µs on the sandbox's cores, and a little less on
   the VPS (its cores are slightly faster; the old 4–5× slower VPS is gone). The server
   runs every schedule on one thread at 120 steps/s, so each car costs ~2 % of a core,
   and a full 16-car grid ~34 %. Defaults:
   - **per race:** no limit beyond the grid (up to 15 AI drivers with one human);
   - **server-wide:** `--ai-cars` (default 24, ~50 % of the thread, leaving room for
     players and traffic; 0 turns AI drivers off). If adding an AI driver would go over
     the server-wide limit, the lobby refuses it and says so.
   Both are checked against the step logs once it works (milestone 5).
9. **Nothing is saved.** AI drivers have no account, money, garage or chat. They exist
   from the green light until the results, only in the round's realm. Races record no
   best times, so they can't affect any.
10. **A wire change.** `race::Settings` gains the players' cars, the AI drivers and the
    difficulty. `Racer` gains an AI flag. So `PROTOCOL` is bumped, with client and
    server updated together.

## Design

### Where an AI driver lives on the server

Recommended: **an AI driver is a `Peer` with no link** (`link::Nowhere`, which sends
nothing and receives nothing) **plus a `Brain`**: `Peer::bot: Option<Brain>`. That way it
gets, without new code paths, everything a racer needs:
a `PlayerId` (so `Round::players`, slots, `Racer`, `Standing`, `Results` all work as they
are), a `CarId`, `Shadow` stepping, collisions and `Contacts`, ghosts, the rescue, the
realm, the send loop (others see it like any car), the map and the players list.

A few places need a guard where `bot` is set: no timeout from `heard`; no saving, accounts,
money or `owned`; no `Pace`/`Yours`/messages queued; chat ignores it; it can't be the
host. Grep for every `Peer` field use when doing this. The other option, a separate `Bot`
entity, would duplicate the stepping, collision, sending and race judging over two
kinds of entity, which is more code to keep in step.

Inputs: `Shadow::drive_now(input)` feeds a bot's car its next step's input directly. A
bot has no network delay, so it skips the offset, margin and guess machinery.
`ai::think` runs in `FixedUpdate` before `step_shadows`, reading the car's latest state.
Bots go to `CarNumbers` and `PlayerId`s the same way peers do. A bot's car is built from
its trim's stock `CarSpec` with `Shadow::set_spec` (maps from `BakedMaps`, else baked).

### The controller (`src/events/ai.rs`, server only, pure functions + tests)

- **Path:** the route's `line` and `widths` (a loop wraps around). The first version
  drives a smoothed centre line. A racing line (cutting corners within the width) comes
  in a later milestone.
- **Speed profile:** precomputed per route and car. For each point, from the curvature k,
  `v = sqrt(a_lat / k)` capped by the top speed. A backward pass applies braking
  (`a_brake`) and a forward pass applies acceleration. `a_lat` and `a_brake` come from
  the car's tyres' grip × g × skill. Since cars differ per driver, the estimate comes
  from the `CarSpec`. If that's too rough, a quick measurement (skidpad and stop, a few
  simulated seconds) runs when the car is built, on the baking thread.
- **Steering:** pure pursuit at a look-ahead of `0.5 s × v + 6 m`, plus yaw-rate
  damping, converted to the `steer` axis by the car's lock.
- **Pedals:** a PI loop on the target speed, split into throttle and brake. The aids are
  on (ABS, traction control) and so is the automatic gearbox (`drivetrain.automatic`).
- **Start:** in neutral with the parking brake on, like players. During the countdown it
  releases the brake and puts the car in gear (the automatic takes it from there), plus
  a random reaction time at the green light (0.15–0.5 s by difficulty).
- **Racecraft (later milestone):** other cars ahead within 40 m in the path → follow
  (intelligent driver model, as traffic does) and pick the side with room as a lateral
  offset in the width. Cars alongside push the offset away. Traffic is handled the same
  way.
- **Recovery:** count the car as stuck when it's slower than 1 m/s for 3 s with throttle
  on, more than width + 6 m off the line for 5 s, or going the wrong way for 3 s. Then
  press R if resets are allowed. Otherwise reverse with opposite lock for 2 s and carry
  on.
- **Difficulty:** skill scales `a_lat` and `a_brake` (easy 0.78, medium 0.88, hard 0.96
  of the estimate) and the reaction time, ±3 % per driver from a hash of the round and
  slot.
- **Cost:** the controller is cheap next to the car's step (a few µs). The path and
  profile are worked out once per round and car, not every step.

### Round and lobby

- `race::Settings` gains `cars: Cars` (`Own` | `Trim(trim index)`), `ai: Vec<AiDriver>`
  (each with its trim; name and spread come from its slot) and `ai_skill: u8` (0–2).
  `Settings` stops being `Copy`. Clamp to the grid spots minus the humans, and to the
  server's limit.
- The race's `Cars` could later replace the hunt's `hunt::Cars` (own / start car), but
  that isn't part of this.
- Starting (`rounds.rs`): with `humans + ai ≥ 2`, lend players the trim if one is set,
  and spawn the bots in the round's realm. They take the grid slots after the humans,
  are put on their spots by `start_spot`, and are held for the countdown like everyone
  else. Once the round is over, despawn the bots and give the players their cars back.
- `Racer::ai: bool`. The client's bar, standing and results mark them.
- Lobby window (`racing.rs`), the host's controls (everyone else sees them read-only):
  - "Cars": own cars, or a trim chooser (the catalogue's trims by make and model);
  - "AI drivers": a list, each row with its name, a trim chooser and a remove button,
    then "Add AI driver" (greyed out when the grid or the server is full) and the
    difficulty.

## Milestones (each its own commits, clippy and tests passing)

1. **Controller in isolation.** `ai.rs` with the path, speed profile, steering and
   pedals, tested without the network: a Vireo on the `RING` test route laps at a sane
   pace with no resets and stays within the width (`an_ai_driver_laps_the_ring`), plus
   a car of another trim. Tune it here.
2. **Bots on the server.** `Peer::bot`, `link::Nowhere`, `Shadow::drive_now`, spawning
   and despawning with the round, a trim per bot, the settings and the protocol bump,
   the lobby UI, AI marks in the results. Test: one human + two bots in different trims
   run from the grid to the results (extend `a_race_runs_from_the_grid_to_the_results`).
   Screenshot of the grid with bots.
3. **Players' cars.** The "Cars" setting: lending the trim at the start and giving the
   cars back afterwards. Test: a race on a set trim lends it and gives the own car back
   as it was.
4. **Recovery, difficulty, racecraft.** Stuck detection, resets, the skill levels,
   following and passing, traffic. Tests: a bot put off the road gets back into the
   race; a fast bot behind a slow one passes it without contact on a straight.
5. **Load.** `step_cost` with a full grid of 15 bots, check the server's step logs, and
   confirm or change the default limit (24). Racing line, if the centre line looks too
   slow by then.
