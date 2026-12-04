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

Done: found by the server, drawn, solid, the AI lap tests among them, `barrier` and
`open` lines in the events file (`Route::placed`, `Route::open`).

5. Race editor tools: place a barrier by hand, take away a found one (an `open` point),
   remove either again; shown in the editor, kept through Open and Export.
6. Notes ("Race editor"), this plan deleted.
