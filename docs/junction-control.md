# Plan: traffic at roundabouts and traffic lights

User's wish: the bigger Gerach has roundabouts and traffic lights; traffic should behave
reasonably there ("figure out a reasonable way").

## What's known

- Right of way is worked out per junction from the map (`traffic/junctions.rs`:
  `Rule` Priority / GiveWay / Stop / RightBeforeLeft per leg, `Conflict`s between ways
  through; giving way in `yielding`, `give_way`, `may_go`). The notes say "no give-way
  at roundabout entries (user's decision; Gerach has no roundabout on the map)": that
  decision was for a map without roundabouts; the user now asks for reasonable
  behaviour there, which replaces it (say so in the notes).
- `junction=roundabout` isn't in `map/gerach.osm` (the survey finds no such way): the
  tag is stripped (`osm::KEEP`), so the bake doesn't know a ring is one: not one-way
  (OSM implies `oneway=yes` on roundabouts), nobody gives way entering it.
- 35 `highway=traffic_signals` nodes, 15 crossings tagged `crossing=traffic_signals`.
  Nothing uses them.

## Steps

1. **Roundabouts in the map**: `junction` (values `roundabout`, `circular`) into
   `osm::KEEP` and `RETAG`; `bake retag` fetches it for the ways that lack it. The bake:
   a roundabout way is one-way along its drawing unless tagged otherwise; its class
   stays. Baked into `Road` (a flag), the terrain version bumped, re-baked.
2. **Traffic at roundabouts** (German rules): entering gives way to traffic on the
   ring (every leg into a roundabout's nodes is `GiveWay`, the ring's legs `Priority`,
   whatever the classes); on the ring no indicator going in, right indicator before the
   exit taken (`signal`); speed on the ring by its curvature as on any bend (check the
   ring's radius gives a sane speed, ~25–35 km/h). Drivers pick exits like any turn.
   Multi-lane rings: everyone keeps to the outer lane (simple, no lane changes on the
   ring). Check the junction clustering (`CLUSTER` 12 m) doesn't merge a small ring into
   one junction where nobody waits; a ring's nodes are junctions of their own.
3. **Traffic lights**: a junction with `highway=traffic_signals` nodes on its legs
   (within ~30 m of it, on a leg in) or at its centre is signalled. Its legs in are
   grouped into phases: opposite legs (by direction, within ~35°) together, the rest
   one each, taking turns: green 20 s for a main road's phase, 15 s for a side road's
   (by class), amber 3 s, all red 2 s. The cycle's time comes from the server's
   clock and the junction (a hash for its offset), so every game and the server agree
   without sending anything (the game knows the server's time: `Connection::server_time`;
   the server its own). Drivers stop at the line on red, and on amber if they can stop
   comfortably (the decel `give_way` uses); on green the junction's conflict rules still
   apply among the legs of one phase (turning left gives way to oncoming). A signalled
   junction's legs otherwise have no rule of their own while the lights work (always,
   for now). Players' cars aren't forced: traffic still never counts on a player
   stopping (as now: traffic gives way to players' cars whatever the rules).
   Signalled pedestrian crossings (`crossing=traffic_signals` alone, not at a junction):
   no pedestrians ever (user's decision), so they stay green for cars and are drawn
   showing green.
4. **Drawing the lights**: a pole with a three-lamp head at each signalled leg's line
   (right side of the road, at the stop line or the node), the lamps lit by the phase
   (red, red+amber for 1 s before green, green, amber), emissive like the cars' lamps,
   readable by day and night (`night.rs`'s rules for lamps). Seen by everyone, worked
   out from the server's time. Not on the map (M).
5. **Tests**: on Gerach's roundabouts, a driver entering waits for one on the ring
   and none waits on the ring; drivers go round to their exit with the right indicator;
   at a signalled junction nobody crosses the line on red, the phases take turns,
   traffic flows (no gridlock over a few minutes of the busiest one); the server's and a
   game's lights agree; the existing junction and gridlock tests pass. Screenshots: a
   roundabout with traffic, a signalled junction with the lights (red and green).
6. **Notes** (`src/traffic/CLAUDE.md`: the roundabout rule replacing the old decision,
   the lights' rules and numbers; `src/editor/CLAUDE.md` for the tag and the bake),
   backlog for what's left, plan deleted. Protocol bump if anything sent changes.

## Assumptions

- German rules: give way entering a roundabout; lights with amber and red+amber.
- Fixed cycles (no sensors, no green waves); all junctions' lights always working.
- Pedestrian lights stay green (no pedestrians); no lights for cyclists.
- Players see the lights and can run them; no penalty.
- Roundabouts of one lane driven on the outer lane only.
