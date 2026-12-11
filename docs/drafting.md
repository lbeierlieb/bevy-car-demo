# Plan: drafting (slipstream and dirty air)

Plan while it's built; once built, the rules go into "Handling" (`src/sim/CLAUDE.md`)
and "Server authority" (`src/net/CLAUDE.md`), what's left into the backlog, and this file
is deleted. Wanted for races on the motorway.

## The model

A car leaves a wake behind it. A car in that wake meets slower air: less drag, less
downforce, less air through its radiator and onto its brakes. The car in front gains a
little from a car close behind (its base pressure recovers). All of it comes from where
the cars are and how fast they go: no state of its own (like wading).

- **`Air`** (`sim/slipstream.rs`, new; `src/wake.rs` is the water's): factors for a step,
  `drag`, `downforce: [front, rear]`, `cooling`; `Air::CLEAR` is all 1, so a car alone
  steps bit-identically to today.
- **Who leaves a wake**: any other car past `WAKE_FROM` (about 5 m/s), fading in fully by
  about 15 m/s. The wake's axis is against the leader's velocity (a sliding car's wake
  goes where it goes).
- **Size**: from the leader's box (`Obb::half`): length `L`, width `W`, frontal area
  `A ≈ 0.85·W·H`. Both sides know every car's box; the client has no remote car's Cd, so
  the box alone. A bigger, blunter car (a van, lorries later) leaves a bigger wake.
- **Along the wake**: bumper-to-bumper `gap`; the drag saved
  `R = R_MOST · size · exp(−gap / (2·L))`, `R_MOST` 0.40, `size` = `A_lead / A_own`
  clamped 0.6..1.5, the total capped at 0.6. A 4.5 m car behind its twin: about 25 % at
  one length, 14 % at 10 m, 2 % at 30 m, none past 5·(2L). A lorry ahead: 40–60 % close
  behind.
- **Across**: lateral offset `y` from the axis gives `exp(−(y/w)²)`, `w = W/2 + 0.1·gap`.
  At 10 m behind: half overlapped about 40 % of the effect, one lane over about 3 %. A
  car alongside gets none.
- **Direction**: scaled by `cos θ` between the follower's velocity and the wake's axis,
  from 0.7 to 1; an oncoming car gives nothing.
- **Several cars ahead**: `1 − Π(1 − Rᵢ)`, capped: a train of cars tows better.
- **Speed**: shares independent of speed; the forces go with v², so the tow matters at
  motorway speeds and is nothing in town.
- **Downforce per axle**: front `1 − 1.25·R`, rear `1 − 0.6·R` (≥ 0), on
  `CarSetup::downforce`. A winged car (the Skerry) loses front grip close behind and
  understeers; road cars hardly notice.
- **Cooling**: airflow times `sqrt(1 − min(1.5·R, 0.8))` (about 21 % less at one length):
  the radiator and oil (`Engine::airspeed`), the brakes (the speed given to
  `BrakeState::step`). The intercooler has no airflow input (`Intercooler::cooled`), so
  not it; the tires' cooling stays on the car's own speed.
- **The leader's gain**: drag only, `R_LEAD = 0.10 · exp(−gap / (0.5·L_follower)) ·
  lateral`: about 8 % with a car 1 m behind, about 1 % at one length.
- **Which cars**: every non-ghost car in the same realm: players, AI racers' shadows,
  traffic (lorries later). Ghosts neither leave nor feel a wake. Traffic leaves a wake
  but doesn't feel one (its `powertrain.rs` has no real physics).

## Where it's computed: both sides, one pure function

`slipstream::air(own, others) -> Air`; `sim::step_car_in(car, terrain, barriers, air, dt)`
applies it (drag area, downforce per axle, engine airspeed and brake speed in
`apply_controls`); `step_car_among` is `step_car_in(.., Air::CLEAR, ..)`.

- **Server** (`server::step_shadows`): before the shadows' loop, the bodies and boxes of
  every non-ghost car (players, traffic) with their realm, as of the step's start;
  `Shadow::step` takes them (without its own) and passes the air on. Cut off at 60 m.
  Cars in a shop's scene or on the dyno get `Air::CLEAR`.
- **Game**: a resource `sim::Wakes` (like `Barriers`), filled in `FixedUpdate` after
  `drive` and before `simulate` from the solid remote cars at the step's start
  (`RemoteCar::body_at(step − 1)`; check `last_step` there); empty while our car is a
  ghost. `reconcile` does the same for each step it drives again (`others_at`).
- **Why**: the prediction already knows the remote cars' places each step (collisions).
  A factor sent by the server would lag a round trip, so pulling out of the tow to pass
  would be felt late and then corrected. Computed on both sides, the error is only the
  car ahead's dead reckoning, tiny on a straight, and the wake changes smoothly.
- No state (no `snapshot!` field), no message change; `PROTOCOL` bumped anyway (physics
  changes, game and server together). Drafting adds small corrections (`corrected`
  rises; `farthest` should stay under about 1 cm).

## What shows

- Telemetry (key 2): "air: drag −23 %, downforce −30/−14 %, cooling −21 %".
- HUD: nothing new (the coolant gauge rises on a long tow).
- Sound (user's decision): a wind rush growing with speed, quieter by the drag saved in
  a tow (the own car's `Air`, kept by `simulate`).

## AI racers

They feel the air like any car (their shadows step through the same code). Seeking the
tow is later. `ai::Grip::of` never counts downforce and `Profile` has no drag, so their
reckoning doesn't go wrong.

## Optional dirty-air effects (not planned)

- Side-draft: half overlapped, a sideways pull and yaw towards the other car.
- Buffeting: small changing forces in the wake (deterministic noise from step and ids).
- The intercooler losing effect with less airflow (an airflow input to `Intercooler`).
- Traffic feeling the tow.

## Tests

- `slipstream.rs`: 10 m behind its twin at 150 km/h saves 10–18 % drag; one lane over
  under 3 %; 60 m back none; a slow leader or an oncoming car none; the leader with a car
  1 m behind 5–10 %, at 10 m under 0.5 %; a lorry's box tows more than a car's; front
  downforce loss above the rear's.
- `Air::CLEAR` steps bit-identically to `step_car_among`.
- Physics: coasting from 150 km/h 10 m behind a moving body loses less speed than alone;
  the Skerry holds less in a fast bend close behind; coolant runs hotter after a minute
  at full load behind a car.
- Net: two players at 150 km/h, A 10 m behind B: the server's A is in the tow, A's game
  predicts it (corrections under 1 cm, speeds agree); a traffic car ahead tows; a ghost
  or another realm doesn't.

## Steps (a commit each)

1. ~~`sim/slipstream.rs`: `Air`, the geometry, unit tests.~~ Done. Deviations: the
   offset off the axis is split into sideways and up/down, the up/down part counting only
   past what a taller leader covers (else a lorry's higher centre cut its own wake); by
   the formula a car half overlapped at 10 m gets about 80 % of the tow, not 40 % (kept
   the formula).
2. ~~`step_car_in` applying it; the physics tests.~~ Done (tests in `slipstream.rs`'s
   `driving` and `aero.rs`; the coolant test floors the W20 a minute 3 m behind a body
   kept at that gap: the thermostat holds the coolant, so it's only about 0.7 K hotter,
   the oil 2.4 K).
3. ~~Server and game together: `step_shadows`, `sim::Wakes`, `reconcile`; the net test;
   `PROTOCOL` bump.~~ Done. As built:
   - `client::find_wakes` (after `drive`, before `simulate`): `last_step` there is
     already the step being simulated (`record_input` runs before `drive`), so the wakes
     are the remote cars as of `last_step − 1` (`client::wakes_at`, `reconcile` the same
     per step). Measured: with `last_step` itself the farthest correction was 5.7 mm, with
     `− 1` 1.9 mm.
   - The server leaves out the wakes of other players' cars where they don't collide
     (`Rounds::players_collide`), matching the game, whose `GhostPlayers` makes them
     `Ghost`s; players count as in the collisions (`Peer::state` some, not a ghost,
     `Shadow::car`). A car meets clear air when its step's input is away (a shop's scene,
     held, carried) or it's a ghost, on both sides.
   - `Shadow::step` takes the others as an iterator of bodies and boxes.
   - The `PROTOCOL` bump made `messages_are_encoded_as_recorded` fail (the recorded file
     carries the version), so the wire bytes were re-recorded: only that line changed.
   - The net tests (`net/tests/authority.rs`, `draft`): Anna 10 m behind Ben at 150 km/h
     over a 100 ms link, and Ben in another realm. Not covered: traffic towing, a ghost.
   - Traffic's boxes reach down to the ground, so a traffic car's wake is a little bigger
     than a player's car of the same body.
4. ~~The telemetry line.~~ Done (`sim::AirMet`, kept by `simulate`; the telemetry's
   downforce and drag line counts the air met too).
5. ~~The wind rush and its drop in a tow.~~ Done (`audio/rush.rs`; heard at the speed
   times the drag's factor, not its root, so 15 % saved is −3.8 dB).
6. Notes ("Slipstream" in `src/sim/CLAUDE.md`, the prediction in `src/net/CLAUDE.md`);
   the backlog item replaced by what's left; this file deleted.

## Assumptions

- The numbers are Claude's, from published road-car and platoon figures; to be tuned by
  driving.
- The wake's size from the box (frontal area), not each car's Cd.
- Ghosts and other realms don't count; traffic tows but isn't towed.
- Still air otherwise (no wind model).
- A small steady rate of prediction corrections while drafting is acceptable.

## The user's answers

- Strength as planned; tuned later by driving.
- Dirty air costs a winged car front downforce (as planned).
- No optional extras for now (they go into the backlog).
- The tow is heard: a speed-driven wind rush (new; none exists) that drops in a tow,
  plus the telemetry line. A step of its own after the telemetry (`src/audio/CLAUDE.md`).
