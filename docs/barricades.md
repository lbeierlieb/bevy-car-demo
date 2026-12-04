# Plan: barricades on race routes

Goal: players see at a glance which way a race goes. At every junction the route passes,
each road it doesn't take gets a barricade a few metres in.

## Decided

- Placed by the server, automatically, when it resolves a route (`events::resolve_route`,
  `routes::Roads`): the user's routes need no editing. Grids and gates stay by hand.
- Races and time trials only (not hunts, not the drag strip).
- Only in the round's realm, like the gates; gone when the round is over.
- Solid (user's decision): racers' cars hit them like a fence. They don't move or break
  (a knocked-over barrier would be state the server has to keep in step).
- Traffic drives through them (user's decision): only racers' cars collide.
- The look: red and white striped road-works barriers on feet across the side road's
  full width, built in code (no Blender model), one mesh drawn many times.
- Built now in today's race code (before `docs/server-events.md`), then moved into its
  world objects (step 6 there) as one more kind.

## Steps

1. Find them (server): for each junction on the route's line, each stretch there the
   route never uses (over the whole route and the way from the grid to the first
   checkpoint, so a loop crossing itself or a side-road grid isn't blocked) gets a
   barrier where it's clear of the route's road, across the stretch, as wide as it. Sent
   with the route (`race::Route::barriers`), `PROTOCOL` bumped. Tests on the user's
   routes and `RING`.
2. Draw them (client): in our round's realm, like the gates; the race editor shows them
   live. Map marks. Screenshot recipe.
3. Solid: `Car::barriers` (not state, not in the snapshot: set every step from the car's
   realm, on the server and for our predicted car) checked in `step_car` beside
   `Terrain::obstacles`. Tests: a car into a barrier stops; one without them passes.
4. AI drivers: the barriers among what they keep clear of when backing out and passing.
5. Race editor: barriers by hand for shortcuts, and switching off one the server placed.
6. Notes ("Races and time trials", "Race editor"), backlog, this plan deleted.
