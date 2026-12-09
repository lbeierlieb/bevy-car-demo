# Plan: no bridge railings on the ground; foot bridges drawn

User's report (on the bigger Gerach's Autobahn corridor): on many bridges the mapped
railings of the bridge are baked onto the ground underneath it, right on the Autobahn;
near Bad Staffelstein there's railing on the motorway with no bridge above at all, where
foot bridges cross it. The user's wish: the railings go (bridges draw their own), and
the foot bridges are drawn.

## What's known (survey of `map/gerach.osm`, local metres)

- 103 barrier ways carry `layer` ≠ 0 or `bridge=yes` (84 guard rails, 10 fences, 6
  walls, 3 handrails); 63 lie along motorway bridges, the rest along primary,
  secondary, minor roads', tracks' and paths' bridges. The bake drops barriers "along
  bridges" (`tools/bake/src/fences.rs`), but evidently misses these (motorway bridges
  are wide: a rail at the carriageway's outer edge is far from the way's centre line).
  Earlier, two were deleted from the map by hand (way 330696534).
- 7 layered barriers have no highway bridge within 15 m, e.g. guard rail 1443977752 at
  (11411, −9977) beside the motorway: likely a foot bridge's railing whose foot way
  isn't in our map file (or is mapped differently: `man_made=bridge` areas, a footway
  without `bridge=yes`, …). 43 foot/path/cycleway bridges are in the file (e.g. paths at
  (8524, −5458), (10942, −9452)); whether the bake builds decks for them at all is to
  be found out.
- The import (`fetch_osm_box`) fetches every `highway` way; `man_made` isn't among the
  keys it fetches.

## Steps

1. **Railings of bridges never on the ground (bake)**: a barrier is the bridge's when
   it has `layer` > 0 or `bridge=yes`, or (untagged) runs along a bridge within the
   bridge's half width + 3 m and roughly parallel (the existing rule, widened to the
   bridge's real width, the motorway's carriageway width included). Such barriers are
   dropped: the bridge draws its own railings. Report how many are dropped on Gerach and
   check the 7 without a highway bridge one by one (screenshots or the map) — none may
   be a real railing on the ground (e.g. a wall on an embankment tagged `layer=1`);
   those that are stay (by an exception list in the map file: delete the layer tag
   there, or a rule).
   This is a bake rule, so later imports are covered too; no hand deletions needed.
2. **Foot bridges**: find the foot bridges over the motorway near Bad Staffelstein in
   OSM (Overpass around the 7 lone railings: `highway=footway|path|cycleway` with
   `bridge`, `man_made=bridge`), and why they're missing (not fetched, clipped, not
   drawn). Fetch what's missing (the import's keys, `man_made=bridge` if needed), add it
   to the map file as the import does.
   Draw foot bridges where a footway, path or cycleway is a bridge: a deck at the
   bridge's height (the way's ends meet the ground or ramps either side, as the bake
   does for road bridges), narrow (the way's width, default 2.5–3 m), railings both
   sides, piers where it spans more than ~25 m (centred under it, kept off the roads
   below), solid for cars (a car can't reach it, but it mustn't be driven through if
   one gets up there). Use the road bridges' code where it fits (decks, railings,
   supports): look at how road bridges are built and drawn first.
   No pedestrians on them (user's decision: none, ever).
3. Re-bake Gerach, commit the terrain.
4. **Tests**: no baked barrier lies under a bridge (along its span, within its width);
   the foot bridges near Bad Staffelstein are in the terrain with decks over the
   motorway. Screenshots: a motorway under a road bridge (no rail on the road), a foot
   bridge over the motorway, from the road.
5. Notes (`src/editor/CLAUDE.md`, fences and bridges), backlog for what's left, plan
   deleted.

## Assumptions

- A bridge's own railings are enough everywhere; mapped barriers of bridges never need
  drawing.
- Foot bridges are drawn like road bridges, only narrow, with railings; no stairs or
  lifts (ramps or ends at the ground as mapped).
- Paths and footways on the ground aren't changed.
