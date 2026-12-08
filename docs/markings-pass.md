# Road markings: the next pass

Four small gaps from the backlog's road-marking and village items, all paint, all on
Gerach. Rules: the header of `src/markings.rs` and "Road markings" in
`src/editor/CLAUDE.md`.

## Assumptions (not the user's; German practice where it matters)

- **Dashes run on across ways.** Today dashes start afresh on each OSM way. Where a
  road runs on into the next way (`runs_into`, a node joint going straight on), the
  next way's dashes continue the phase, so no short dash or long gap appears at the
  joint. Junctions still start afresh.
- **Zebra crossings** (`crossing=zebra`, or `crossing=uncontrolled` with
  `crossing_ref=zebra`, on a node of a road for cars):
  - White bars along the road: 0.5 m wide, 0.5 m apart, across the whole road. The
    crossing is 4 m long in the road's direction (3 m on residential streets).
  - No stop line (German zebras have none).
  - The tag isn't kept today: it goes into `osm::KEEP`, then a `bake retag` with a
    fresh Overpass extract (it only adds tags) and a re-bake.
  - `crossing=traffic_signals` and unmarked crossings: none drawn (no traffic lights
    on the map).
- **Cycle lanes** (`cycleway=lane`, `cycleway:left|right|both=lane`):
  - A "Schutzstreifen": a narrow dashed line (0.12 m, 1 m dash, 1 m gap) 1.5 m inside
    the road's edge on that side.
  - `cycleway:*:lane=exclusive` ("Radfahrstreifen"): a broad solid line (0.25 m).
  - No bicycle symbols (no symbols or text anywhere yet).
  - Traffic ignores it: no cyclists, lanes unchanged.
- **Solid centre lines where you can't see to overtake** (the backlog's "solid centre
  lines on crests, curves and before stop lines"):
  - On two-way roads with a dashed centre line, the line becomes solid where the
    sight distance along the road is under about 250 m on roads with a 100 km/h limit,
    or proportionally less by the road's limit. Sight is measured over the road's own
    heights and bends (an eye 1 m up, a target 1 m up), both ways.
  - The line also becomes solid over the last 30 m before a stop or give-way line.
  - Short dashed gaps under 100 m between solid stretches become solid too (no
    flicker of solid and dashed).
  - Lines the map tags (`change:lanes`) are respected as now; this only adds solid
    stretches.
  - **Paint only:** traffic keeps its own sight check for overtaking and doesn't
    read the paint. Making calm drivers respect solid lines would be its own decision
    for the user; ask before doing it.
- **Out:** hatched islands, parking bays, retroreflection at night, text and symbols.

## Steps (a commit each, `bash tools/dev/check.sh` before each)

1. **Dash phase across joints**, with a test that dashes are continuous across a
   `runs_into` joint.
2. **Solid centre lines by sight distance and before stop lines**, with tests.
   - Unit tests: a crest and a bend come out solid, a straight flat road dashed.
   - A count on Gerach: the share of the centre line made solid, and where.
3. **Cycle lanes:** check first how many ways on Gerach carry the tags (Overpass, or
   the map file). If none, add the code with a unit test only and say so.
4. **Zebra crossings:** add the tag to `osm::KEEP`, `bake retag` with a fresh extract,
   re-bake, paint them, with a test.
5. **Screenshots** of each (`screenshots` skill; one shot at a time, in the
   scratchpad): a crest or bend with its solid line, a joint with running dashes, a
   zebra, a cycle lane if there is one.
6. **Notes:**
   - The rules and numbers in "Road markings" (`src/editor/CLAUDE.md`) and the
     `markings.rs` header.
   - Take the done parts out of the backlog items.
   - Delete this plan.
