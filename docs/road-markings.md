# Plan: road markings

White paint on the roads for cars: centre lines, edge lines, motorway lane lines, and
stop/give-way lines at junctions. Visual only.

## Assumptions

- **Only for looks.** Paint doesn't change grip, the AI's lines or traffic. Wet paint
  being slippery waits for weather, which doesn't exist yet.
- **German style (RMS), roughly.** White. Centre line dashed 6 m line / 12 m gap outside
  villages, 3 m / 6 m inside, 0.12 m wide. Edge lines solid 0.12 m on rural roads
  (0.25 m on motorways). Motorway lane lines dashed 6/12, 0.15 m. Stop line 0.5 m solid,
  give-way line 0.5 × 0.5 m blocks. Exact standards aren't the goal; the numbers are
  constants to tune by eye.
- **Which roads.** Only asphalt (`RoadKind::Asphalt`) roads for cars, never paths,
  sidewalks, tracks, cobbles, gravel or dirt.
  - Centre line: roads with a lane each way (`traffic::network::lane_offset` is `Some`)
    that are `primary`, `secondary`, `tertiary` or `unclassified` (the last only outside
    villages).
  - Edge lines: those roads outside villages, and motorways.
  - Nothing on `residential`, `living_street` or `service`. Most German village streets
    have no paint.
- **Facts in the map file, looks in the game.** The bake stores what OSM says about each
  road: its highway class, `lanes` and `oneway` (all three tags are in `osm::KEEP` and
  in `map/gerach.osm`: 732 ways with `lanes`, 99 with `oneway`), plus the stop and
  give-way nodes on it (`highway=give_way` 267, `stop` 14). The game decides how a road
  is painted, so the rules can be tuned without a re-bake.
  - "In a village" uses the traffic network's built-up rule (`BUILT_RADIUS`,
    `BUILT_HOUSES` in `traffic/network.rs`), so paint and speed limits agree. That rule
    moves to a shared function, not a copy.
- **Out of scope for now:** zebra crossings, which need the `crossing` tag (`osm::KEEP`
  strips it; it would take a `bake retag` with a fresh extract), arrows, text, hatched
  areas, solid centre lines on blind crests and curves, and painted parking bays.
  Markings don't glow at night beyond what the lights show (no retroreflection).

## Steps (one commit each)

1. **Bake: road facts into the file.** Add a class byte per road (motorway, trunk,
   primary, secondary, tertiary, unclassified, residential, living street, service,
   track, other), `lanes` (0 = untagged) and `oneway`. Also add a list of junction lines:
   the road, how far along, and give-way or stop, taken from the tagged nodes on that
   road's way. Terrain file v24 → v25, read in `Terrain::parse` (fields on `Road`, a new
   `Terrain::junction_lines`).
   - Re-bake `assets/gerach.terrain` and commit it.
   - Bump `PROTOCOL`: the map sent to games changes format.
   - Update `Terrain::tiny_file` and the test maps (`flat_road` …) to the new version.
2. **Game: a markings mesh per chunk** (`src/markings.rs`, built in `scenery::stream`
   alongside the road ribbons). `Strip`, `Road::meets` and `Road::along` are private to
   `terrain.rs` today, so they become `pub(crate)` (or the mesher lives beside
   `RoadRibbons`).
   - Each line is a strip at a fixed offset across the road. Its vertices are
     interpolated along the ribbon's own rows (`Strip::row`), so it lies exactly on the
     drawn ribbon, plus a lift above `RoadKind::Asphalt.lift()` (a few mm; check for
     z-fighting at 300 m, and use a depth bias on the material if needed).
   - Dashes are counted by distance along the road (`Road::along`), so they run on from
     one segment to the next.
   - Where a better road covers the ribbon (`Strip::covered`, `uncovered`), there's no
     paint.
   - The centre line stops `half width of the crossing road + 3 m` before any point where
     another road for cars meets this one (`Road::meets`). Edge lines turn into wide
     dashes (3 m / 3 m) across a side road's mouth.
   - Its own `StandardMaterial` (white, rough), so night or wet looks can change it later
     without touching the roads.
3. **Motorways and oneways.** On a oneway, `lanes − 1` dashed lane lines and solid edges
   both sides. Two-way roads tagged `lanes ≥ 3` get the extra lane lines.
4. **Stop and give-way lines** across the incoming half of the minor road at each
   junction line (the half that drives towards the junction, from `oneway` and the node's
   position relative to the meeting point).
5. **Notes:** a "Road markings" section in `src/editor/CLAUDE.md` ("Roads"), with the
   rules and constants. Delete the backlog item's "no road markings yet", and
   `cycleway=lane` becomes doable (a follow-up item, not this plan).

## Tests

- Bake: the class, lanes and oneway of a few known Gerach ways. Every give-way node ends
  up on a road within 0.5 m.
- Game:
  - Every marking vertex lies inside its road's edges and between 1 and 10 mm above
    `Terrain::ground` there.
  - No paint on paths, unpaved roads or residential streets.
  - Dash lengths and gaps come out within 2 % along a long curve.
  - No centre line within the gap of a junction's meeting point.
- `every_chunk_is_cut`-style coverage: all of Gerach's chunks build their markings
  without a panic. Report the triangle count added and the build time of the densest
  chunk (both in `NOTES-reference.md`). The build budget is `scenery::BUILD_BUDGET`
  (4 ms per frame).
- Screenshots (`shot.sh`): a country road, a village junction, the motorway, from the
  chase and the driver's view, day and night. The user judges the looks.

## Risks

- Z-fighting with the ribbon at distance (mitigation: lift plus depth bias, or draw the
  markings in the road mesh as extra vertices).
- Ways whose class doesn't match how they look (a wide `unclassified` in a village). The
  OSM fix is in the map editor; `lanes=1` turns the centre line off.
- Roads that are one way's two carriageways mapped as one line won't be painted as a
  dual carriageway.
