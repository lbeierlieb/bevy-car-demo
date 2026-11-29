# Plan: AI drivers in race lobbies

Status: plan, nothing built yet (2026-11-29). Once built, what's worth knowing moves into
`src/events/CLAUDE.md` ("Races and time trials") and this file is deleted.

## Assumptions (to confirm with the user)

1. **Races only.** AI drivers fill a race lobby's grid (`Game::Race`). They don't join
   time trials, car hunts or heists. (A rival in a time trial could come later.)
2. **Same physics as players.** An AI car is a full `Car` stepped by the server like a
   player's `Shadow`, driven by `DriverInput`s that a controller works out every step.
   It is not the kinematic traffic model: it has to be fair, collide and slide like a
   player's car, and be judged at the gates the same way. This follows "Server
   authority": the server drives it, clients only see it as a remote car (dead reckoned,
   nothing predicted), and nothing new runs in the game apart from the lobby UI.
3. **The host adds them.** In the lobby the host sets how many AI drivers there are
   (0 by default) and how good they are. A race can then start with one human and at
   least one AI driver (today it needs 2+ humans). Humans plus AI never exceed the
   route's grid spots. Humans who join later take spots before AI drivers do: the AI
   count shrinks to fit.
4. **Factory cars.** Each AI driver drives a stock car from the built-in catalogue whose
   engine maps are baked (`BAKED`), so the server never has to bake maps for them. The
   default is a mix of the catalogue's factory cars. "Everyone the same car" is still
   not done for races; once it is, AI drivers get that car too.
5. **Made-up names** (CLAUDE.md rule), from a fixed list. They're marked as AI in the
   lobby, the standing and the results.
6. **One difficulty per lobby** (easy / medium / hard), with a little random spread
   between drivers. No rubber banding.
7. **They obey the race's settings.** If cars collide, they collide with AI too. If
   resets are on, a stuck AI driver uses R like a player (the rescue helicopter to the
   last gate). If resets are off, it backs out by itself. With traffic on, it slows for
   traffic and passes it.
8. **CPU is the limit.** A car costs ~178 µs per step here and 4–5× that on the VPS:
   about 10 % of a VPS core per car at 120 Hz. So: at most **7 AI drivers per race** and
   a server-wide limit (`--ai-cars`, default 8, 0 turns them off). Both need checking
   against the step logs once it works.
9. **Nothing is saved.** AI drivers have no account, money, garage or chat. They exist
   from the green light until the results, only in the round's realm. Races record no
   best times, so they can't affect any.
10. **A wire change.** `race::Settings` gains fields and `Racer` gains an AI flag, so
    `PROTOCOL` is bumped, with client and server updated together.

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
Bots go to `CarNumbers` and `PlayerId`s the same way peers do.

### The controller (`src/events/ai.rs`, server only, pure functions + tests)

- **Path:** the route's `line` and `widths` (a loop wraps around). The first version
  drives a smoothed centre line. A racing line (cutting corners within the width) comes
  in a later milestone.
- **Speed profile:** precomputed per route and car. For each point, from the curvature k,
  `v = sqrt(a_lat / k)` capped by the top speed. A backward pass applies braking
  (`a_brake`) and a forward pass applies acceleration. `a_lat` and `a_brake` come from
  the tyres' grip × g × skill. If the estimate is too rough, measure each catalogue car
  once in a test (skidpad and stop) and keep it as a table.
- **Steering:** pure pursuit at a look-ahead of `0.5 s × v + 6 m`, plus yaw-rate
  damping, converted to the `steer` axis by the car's lock.
- **Pedals:** a PI loop on the target speed, split into throttle and brake. The aids are
  on (ABS, traction control) and so is the automatic gearbox (`drivetrain.automatic`).
  Easy drivers also get the stability aids, if any.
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

### Round and lobby

- `race::Settings` gains `ai: u8` (0–7) and `ai_skill: u8` (0–2). Clamp `ai` to the
  grid spots minus the humans, and to what the server allows.
- Starting (`rounds.rs`): with `humans + ai ≥ 2`, spawn the bots in the round's realm.
  They take the grid slots after the humans, are put on their spots by `start_spot`, and
  are held for the countdown like everyone else. Once the round is over, despawn them.
- `Racer::ai: bool`. The client's bar, standing and results mark them.
- Lobby window (`racing.rs`): "AI drivers [−] n [+]" and the difficulty, host only.
  Everyone sees the numbers.

## Milestones (each its own commits, clippy and tests passing)

1. **Controller in isolation.** `ai.rs` with the path, speed profile, steering and
   pedals, tested without the network: a Vireo on the `RING` test route laps at a sane
   pace with no resets and stays within the width (`an_ai_driver_laps_the_ring`). Tune
   it here.
2. **Bots on the server.** `Peer::bot`, `link::Nowhere`, `Shadow::drive_now`, spawning
   and despawning with the round, the settings and the protocol bump, the lobby UI, AI
   marks in the results. Test: one human + two bots run from the grid to the results
   (extend `a_race_runs_from_the_grid_to_the_results`). Screenshot of the grid with
   bots.
3. **Recovery and difficulty.** Stuck detection, resets, the skill levels. Test: a bot
   put off the road gets back into the race.
4. **Racecraft.** Following, passing, traffic. Test: a fast bot behind a slow bot passes
   it without contact on a straight.
5. **Load.** `step_cost` with 7 bots, check the server logs, and set the limits. Racing
   line, if the centre line looks too slow by then.

## Open questions

- Which cars: a mix of factory cars (assumed), the host's car for everyone, or set per
  bot?
- Is 7 per race / 8 per server acceptable for the VPS?
- Should the AI be offered in time trials as a rival later?
