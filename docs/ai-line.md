# Plan: AI drivers or traffic, and a racing line for the AI

Status: milestones 1–3 built (2026-11-29; notes in `src/events/CLAUDE.md`, "AI
drivers": "AI drivers or traffic", "The racing line", "Racecraft" and "The user's
routes"), milestone 4 to do. Once built, what's worth knowing moves into
`src/events/CLAUDE.md` ("AI drivers" under "Races and time trials") and this file is
deleted.

For milestone 4: passing is conservative now (milestone 3, the user's choice): the room
across the road comes from the road's real edges and the houses, trees and fences
(`Path::edges`, `Path::clear`), shuts towards the line through bends within 30 m
(`BEND_SHUTS` 1/50–1/17 m, in proportion to speed up to 10 m/s) and counts the edges
0.8 s ahead; where that leaves no room beside the car ahead, the bot follows; beside a
car with no room left the one behind drops back (`DROP_BACK`). So on the user's narrow
routes the Merrow mostly stays behind the Vireo (the two-bot tests; on the
Grubenholz-Schleife it gets by in the second lap), and
`a_fast_bot_passes_a_slow_one_without_touching_it` still passes alongside on the RING
straight from the grid. Check the recovery test again with that (it passes), and that a
bot gets round a car standing on pole: at the Hillclimb's grid (the player on pole, in
neutral) the bots pushed and backed off for over 10 s with cars colliding (the shot was
taken with "Cars collide" off). Use `drive_route` (`ai.rs` tests: prints laps, the edge,
steps off the road's surface, touches, stuck/rescues, contacts) for new field tests.

## Why

The racing line was tried in the AI drivers' milestone 5 and dropped: alone it was 2–3 %
quicker on every factory car, but it broke `ai_drivers_race_through_traffic`. Turning
across a junction, a bot met traffic pulling out (it only judges cars along its own
path), the crashed traffic blocked the 5 m road, and R put the bot back behind the same
block. With AI drivers and traffic never in the same race, that problem is gone, and the
line can be built for an empty road.

## Assumptions

1. **Races only.** In a race lobby, traffic and AI drivers are either-or. Time trials,
   car hunts and heists keep their traffic setting as it is. Races with humans only can
   still have traffic.
2. **The lobby shows it with the controls it has.** While the lobby has AI drivers, the
   "Traffic" toggle is greyed out and says "Not with AI drivers". While traffic is on,
   "Add AI driver" is greyed out and says "Not with traffic" (next to its grid and
   server reasons). No new combined control is added, so keyboard navigation stays as it
   is.
3. **The server enforces it.** `race::Settings` is clamped like the other limits: if
   both arrive, traffic is turned off and the AI drivers stay. The host's game can't send
   both, so only a stale or hostile message reaches that.
4. **No protocol bump.** The settings' fields and encoding don't change, only which
   values the server accepts. Client and server should still ship together, because an
   old game would show a toggle that the server ignores.
5. **The AI's traffic-only code goes.** The brain is no longer told about traffic cars
   (`server::think` stops gathering them), and the traffic test is replaced. Generic
   behaviour stays, because human racers can also stand in the way or crash: following,
   passing, backing off from a standing car, the 20 s no-progress rule, and recovery.
6. **The racing line uses the whole road.** Race roads are closed to traffic now, so the
   line may use both lanes and cut corners from edge to edge. It keeps the car's
   half-width plus a margin from the road's edge, and stays clear of houses, trees and
   fences as the path does now.
7. **One line per route, worked out once.** It's built when the server loads the routes
   (with the widest catalogue car's half-width), not when a race starts. That avoids the
   ~13 ms stall measured in milestone 5. The speed profile stays per car.
8. **Success is measured on lap times and on your routes.** The goal is clearly quicker
   laps with no loss of robustness: every factory car at every difficulty still gets
   round `RING`, never touches a house, tree or fence, and finishes your three routes
   ("Wasserhäusle Hillclimb", "Grubenholz-Schleife", "Geracher Dorfrunde"). The bots
   have never driven those yet.

## Design

### Exclusive settings

- `race::Settings::clamp_ai` (called by the server in `rounds.rs`): `if !ai.is_empty() { traffic = false }`.
- `racing.rs`: the two greyed-out states with their reasons, as above. When a human
  joins and the AI list is cut to fit the grid, the traffic toggle frees up once the
  last AI driver is gone.
- `rounds.rs`: with no traffic, a race's realm has no traffic, as it already works.
- Tests: the server turns traffic off when both arrive; a lobby with AI drivers starts
  without traffic; removing the last AI driver lets traffic be turned on.
- Drop `ai_drivers_race_through_traffic` and the traffic list in `server::think` and in
  the brain's input. `server::Load`'s line keeps traffic (hunts and heists have it).

### The racing line (`ai::Path`)

The pipeline today: resample the course's line every 2 m → `smooth` (each point within
half the road width less 1.1 m) → `clear` (houses, trees, fences) → `curvatures`. New:

1. **Bounds.** For each point, how far it may move sideways from the road's centre,
   either way: the width's half less the half-width of the widest car and a margin
   (0.5 m to start, tune to 0.3–0.8). At narrow spots the bound shrinks to 0.
2. **Minimum curvature.** Each point keeps a sideways offset `d` on the normal of the
   centre line. Minimise the sum of the squared curvature (second differences of the
   points) with `|d| ≤ bound`, solved iteratively: Gauss–Seidel sweeps, clamping each
   offset after its update, a few hundred sweeps, wrapping for loops. Sprints keep their
   ends fixed. This is the standard approximation of the minimum-time line, cheap and
   stable. Milestone 5 tried this successfully, with a 0.8 m margin and only on half the
   road.
3. **Houses, trees and fences.** `clear` runs after the line as now, and clamps the
   points it moves into the bounds.
4. **Speed profile** as now, from the line's curvature. With the line, the grip shares
   (0.78 sideways, 0.70 braking) may be raised a little. Tune them on `RING` and your
   routes, where every car at every skill must still get round.
5. **Racecraft relative to the line.** The nine positions across the road are already
   absolute; the "off the line" cost is measured from the racing line instead of the
   centre. Passing then moves off the line where there's room, and the bot comes back
   onto it after.
6. **Recovery and rescue** find the place on the path as now. After a rescue onto the
   right half of the road, the bot comes back onto the line over its look-ahead.

## Milestones (each its own commits, clippy and tests passing)

1. **Exclusive settings.** The clamp, the lobby's greyed-out states, the tests, and
   dropping the traffic input and test from the AI. Notes updated.
2. **The racing line.** Bounds, minimum curvature, the line built per route at load,
   racecraft relative to the line. Tests: the existing lap tests (`RING`, two cars) and
   the ignored test of every factory car at every skill, all still passing with no
   contact with houses, trees or fences, and lap times compared to the centre line
   (milestone 5's numbers: Vireo B16 flying 157.7 / 152.4 / 146.0 s at skill 0.78 / 0.88
   / 1, Merrow R80 134.1 / 129.1 / 125.5 s).
3. **Your routes.** A test per route in `assets/events.cfg` (the embedded copy): two
   bots from the grid to the finish (a sprint) or two laps (a loop), with lap times and
   the closest approach to the road's edge. Fix what they show (the Hillclimb's steep
   ground especially), retune the grip shares, and take a screenshot of bots on one of
   them.
4. **The pass and recovery tests again**, with the line: a fast bot still passes a slow
   one without contact, and bots still recover from off the road, facing the wrong way
   and from a wall. Notes moved into `src/events/CLAUDE.md`, and this plan deleted.
