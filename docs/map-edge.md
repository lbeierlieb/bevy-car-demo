# Plan: the map's edge without a wall

User's wish: no wall at the map's edge. The world ends where it ends; some way in from
the edge the race barricades close every road leading out; a player may still drive
round them across country, and past a second line the car is rescued as if R had been
pressed.

## Today

- The bake raises the outer `RIM` (30 m, `tools/bake/src/main.rs`) by 0.05·d²: 45 m
  high at the edge. Roads stop where it starts (`inside` in the bake);
  `Terrain::inside` (`src/terrain.rs`, its own `RIM`) keeps trees, rescue spots and
  shots off it; the country's keep-out is `half - RIM - 5`.
- Past the grid the ground is the edge triangle's plane (`Terrain::triangle` clamps), so
  a car past the edge drives on nothing visible.
- Race barriers: `events::race::Barrier`, built and drawn by `events/barriers.rs`
  (`spawn_barrier`), solid through `race::barrier_obstacles` in `sim::step_car_among`,
  racers only.

## Lines (distances in from the map's edge)

- `EDGE_BARRICADES` 100 m: a barricade across every road for cars where it crosses
  this line.
- `EDGE_RESCUE` 20 m: a car whose middle passes this line is rescued.
- Between them is open country (fields, woods, houses as they are), roads running on
  past the barricades to the edge.

## Steps

1. **Bake: no rim, roads to the edge.** Drop the rim's height and the roads' cut at
   it; roads run to the map's edge (clipped there). Keep the country generation's
   keep-out as it is (`half - RIM - 5`), so Gerach's generated houses, fences and
   gardens don't move. Re-bake `assets/gerach.terrain` (terrain version bump if the
   file's contents change in kind; heights alone don't need one). `Terrain::inside`
   becomes "inside the rescue line" (`EDGE_RESCUE`) for its users: check trees
   (`trees.rs`), `closest_on_road`/`drive_spot_along`, `shot.rs`.
2. **The edge as seen**: the terrain mesh ends in a skirt, a vertical face of earth
   from the edge's heights down to well below the lowest ground (20 m), so it reads as
   a cut-off piece of land, not a paper sheet. Water, crops, trees and buildings stop at
   the edge too (clip anything crossing it). The fog hides it from more than
   320/480 m.
3. **Edge barricades**: found at load from the terrain's roads (server and game alike,
   nothing sent, no editing): each road for cars (not paths and tracks) crossing the
   `EDGE_BARRICADES` line gets a barricade across it there, the race barrier's look and
   width rule (1 m wider than the road), facing outwards; motorway carriageways and
   slip roads each get one. Solid for every car, always (not just racers), as part of
   the static obstacles (`Terrain::obstacles` or beside it), so prediction and replays
   agree; drawn with `barriers::spawn_barrier`'s mesh. A protocol bump because the
   physics changes (client and server together).
4. **Traffic**: the network ends at the barricades (edges clipped at the line), so no
   traffic car reaches or crosses them; where a road ends there, the existing dead-end
   handling applies (one-way carriageways: the route ends and the car is removed short
   of the barricade, as `TrafficCar::gone` does at the map's edge today). No spawns or
   join spots past the line.
5. **The rescue line**: on the server, in the step after the collisions (where R is
   taken, `net::shadow` / `Rescue::press`), a car past `EDGE_RESCUE` with no rescue
   under way gets one as if R were pressed: the round's rule if it has one (`Spot`
   goes back to its spot); with `Never` (or outside events) `ResetRule::Road`. The
   road it's set down on must be inside the barricades (`drive_spot_along` limited to
   inside `EDGE_BARRICADES`, or it'd set the car down on the stub outside). Also covers
   a car that gets past the edge some other way (a crash, a far jump).
6. **A hint**: past the barricades, a hint over the road, "The map ends ahead: you'll
   be taken back to the road", like the other hints (`help.rs`).
7. **Notes and tests**: rescue past the line (server test, as the rescue tests do),
   the barricades on Gerach (count, every road crossing the line closed, none inside
   the barricades' line), traffic never past it, a shot of the edge from a car and of
   a barricaded road. Notes into the topics' `CLAUDE.md`; this plan deleted.

## Assumptions

- Distances 100 m / 20 m: barricades far enough in that the edge isn't seen from them
  with near view (fog to 320 m: it is seen with far view at 480 m, now and then; fine).
- The rescue line triggers whatever the car is doing, also in a race (the round's
  rule); no countdown or warning before it, only the hint.
- Edge barricades are solid for everyone, also outside events; traffic never meets
  them (its network ends before).
- Paths and tracks get no barricade (no traffic, players can drive on them anyway as
  across country).
- The map editor shows nothing new; editor and race editor keep working on the whole
  map.
- Other maps (Dresden) get the same once re-baked; not checked here.
