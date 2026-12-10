# Reference: map editing

Reference for the notes in `src/editor/CLAUDE.md`: how the roads, curbed corners, the
ground cut under the roads and the ribbon clipping are built, with every rule and the
tests that hold them, the kerb tests' numbers, and the land's measured creases ("The
land": read it before tuning the diagonal rule or the bake's filter). Read it before changing road geometry in the bake
(`tools/bake/src/roads.rs`, `profile.rs`, `corners.rs`) or the game (`src/terrain/`).
Also the mapping guide (which OSM tags the bake reads and what each does, for editing
`map/gerach.osm` in JOSM or the editor) and the map editor's keys: read them when
the user asks how to map something or which key does what.

## The land

`terrain::tests::land_creases` (ignored). Creases per km² (the angle between the normals
of two triangles sharing an edge; cells within 1.5 m of any road's edge left out; "near"
= full-detail cells whose middle is within 20 m of a road for cars' edge). Breakovers:
the change in slope between consecutive 1.25 m halves of a 2.5 m wheelbase on `land`,
along 0°, 45° (along a–d), 90° and 135° to the grid near roads; the max is always ~90°
(walls, cut edges), read p99.9 / p99.99.

| creases per km² | km² | >5° | >10° | >15° | >20° |
|---|---|---|---|---|---|
| near roads, fixed a–d diagonal | 18.5 | 78578 | 27766 | 11150 | 4616 |
| near roads, diagonal per cell | 18.5 | 56910 | 17145 | 6045 | 2259 |
| near roads, + filter σ 1.5 m | 18.5 | 34726 | 8594 | 2896 | 1141 |
| near roads, + filter σ 1.75 m (shipped) | 18.5 | 28915 | 7017 | 2474 | 993 |
| near roads, + filter σ 2 m | 18.5 | 24616 | 6081 | 2206 | 901 |
| farther, fixed a–d | 41.7 | 35046 | 11316 | 4512 | 1922 |
| farther, diagonal per cell | 41.7 | 24430 | 6679 | 2353 | 943 |
| farther, + filter σ 1.75 m (fade zone only) | 41.7 | 21249 | 5603 | 1990 | 818 |
| coarse (8 m), any | 16.8 | ~8290 | ~3017 | ~1603 | ~755 |

| breakover (share > 5° / > 10°, p99.99) | 0° | 45° | 90° | 135° |
|---|---|---|---|---|
| fixed a–d | 5.61 / 1.50 %, 36.4° | 4.85 / 1.21 %, 33.0° | 5.61 / 1.45 %, 35.4° | 7.14 / 1.81 %, 43.8° |
| diagonal per cell | 5.49 / 1.39 %, 35.2° | 5.58 / 1.38 %, 34.8° | 5.48 / 1.34 %, 33.9° | 5.31 / 1.26 %, 32.6° |
| + filter σ 1.5 m | 3.23 / 0.67 %, 32.1° | 3.28 / 0.66 %, 32.0° | 3.15 / 0.65 %, 30.5° | 3.09 / 0.57 %, 30.4° |
| + filter σ 1.75 m | 2.63 / 0.54 %, 31.3° | 2.67 / 0.53 %, 31.4° | 2.56 / 0.53 %, 29.8° | 2.50 / 0.45 %, 29.9° |
| + filter σ 2 m | 2.20 / 0.46 %, 30.5° | 2.23 / 0.45 %, 30.9° | 2.14 / 0.45 %, 29.4° | 2.06 / 0.39 %, 29.3° |

- The simpler diagonal rule "b–c when |b − c| < |a − d|" (along the contour) is worse:
  near roads 65120 / 20482 / 7557 / 2960 creases, breakovers 5.5–5.7 % over 5°.
- The filter's change to the land where it's fully on (6.7 M vertices), σ 1.75 m:
  median 1.3 cm, p90 8 cm, p99 21 cm, p99.99 0.7 m, max 2.0 m (σ 1.5 m: p99 16 cm,
  max 1.6 m; σ 2 m: p99 27 cm, max 2.4 m). The most changed blocks are the
  motorway's cutting and embankment edges (around 3800..4400, 2200..2950).

## Roads

Roads are their own geometry. Bake: `roads.rs` (spline centrelines 1 m apart, crown,
terrain cut and filled, carved under bridge decks) and `profile.rs` (network least
squares, block SOR over chains of roads running on into each other).

- Game: `Terrain::ground(x, z, y)` blends overlapping roads (weights fade at road ends;
  roads sharing a point, `Road::meets`, also out to `JOIN_REACH` (2 m) past their
  edges, each weighted by its margin + 2 m times how near both edges are: otherwise at a
  Y the edges part up to 35 cm in height; the bake's profile is too stiff for ties at
  the tips to fix that, tried). Levels: a deck carries what's within a metre below its
  surface; `sample` is the level beneath any bridge, `land` the bare terrain. Bridges
  are drawn as slab and parapets; parapets are obstacles.
- Width changes: where exactly two roads on the ground meet end to end (no road passing
  through the node) and differ by ≥ 0.25 m, the narrower widens to the wider over 8 m
  per metre of difference (6–30 m, at most half the road) with a smoothstep
  (`roads::taper`, `Road::ends`, the game's `Road::width_at`). Wherever exactly two
  road ends meet so (bridges and equal widths too; both paths or neither), each end
  knows the other (`Road::runs_into`: road, its end), so lines can carry across the
  joint; a third end at the node (a side road, a path's end) means none and no taper.
- Where road ends meet at an angle, both ribbons end on the mitre (`join_ends`), so no
  wedge opens on the outside of the bend. With more than two ends it mitres the
  straightest pair of equal width (unequal widths on a mitre leave the cut open edges),
  so a road split at a side road's node has no wedge.
- Overlapping roads are one surface in the profile solve (`tie_overlaps`): at five
  places across each road point lying ≥ 0.25 m inside another road on the ground,
  connected or not, a tie (`Problem::ties`) pulls the two surfaces (crowns included)
  together.
- The bake's `conform` (`Near`): under a road up to `SINK` below the lowest road over it,
  within the 1 m shoulder level with the edge, blended between several roads by inverse
  distance⁴ (so an island between roads at different heights slopes), beyond that
  `EMBANKMENT` from the nearest. A 2 m shoulder was tried and dropped (terrain rose
  under bridge ends).

**Curbed corners** (`tools/bake/src/corners.rs`): at nodes where 3+ roads on the ground
leave (none with a bridge), between each two neighbouring ones 25–160° apart, the inside
of the turn is filled to an arc of radius by the narrower road (2.5 m under 3.5 m wide,
5 m under 6 m, else 8 m; ×0.6, ×0.35 if it doesn't fit in 0.8 of the arms or its arc
reaches into a house).
- Built on the roads' edges as drawn (`Arm::stations`, across as the game's
  `Strip::side`): the arc's centre is where both edges moved out by the radius first
  cross, its ends where it touches them; the outline runs from the node out along one
  centreline, across to the arc, round it and back along the other, so all but the
  visible part is under the roads (the cut adds no outline segment lying under a road,
  `Terrain::under_road`: corners either side of a road would overlap along its
  centreline, which spade asserts on).
- The game's `Corner`s are in the road grid (entries past the roads), count as ground
  where no road covers, and are part of the ground mesh. Surfaces follow the ribbons:
  `Terrain::settle_corners` divides each spoke ~1.5 m apart at load; heights on a road =
  the roads' blend (`ground_and_roads`), off the roads every near road's drawn surface
  just inside its nearest edge, weighted 1/(distance + 0.05)² (no baked heights: those
  leaned towards the terrain); threaded natively; physics uses the same `Corner::at`.

**The ground is cut out under the roads** (`src/terrain/cut.rs`,
`RoadRibbons::ground_mesh`; no seeing under a road's edge, no terrain through it): per
chunk, the grid cells a ribbon's or corner's outline crosses go into a constrained
Delaunay triangulation (crate `spade`) with their corners, sides and diagonals (the rest
stays the grid's triangles) and the outlines (`add_constraint_and_split`). Pieces whose
centroid is inside a ribbon segment are dropped, those inside a corner fan are the
corner (road colour); a point on a ribbon outline gets the drawn ribbon's height, else
on a corner outline the corner's, else inside a corner its surface, else the grid's.
- The ribbon segment is shared code (`Strip`), so outline and ribbon agree exactly; its
  last row is exactly the next segment's first. ~0.8 ms a chunk.
- Spade asserts on degenerate input (an outline added twice once split): outlines are
  deduplicated, and a road's end row isn't one where it runs on into another road's end.
  `every_chunk_is_cut` cuts the whole map (the web build aborts on a panic; natively a
  failed chunk stays uncut).
- Tests: the ground is closed up to the outlines, nothing uncovered from above (sample
  points within ~1 mm: the mesh is f32, a quarter millimetre apart at x 3000);
  `rays_never_pass_under_the_roads` casts low rays over junction blocks
  (`rays_at_many_junctions`, ignored, every hundredth junction); slits under 1 cm don't
  count (where two overlapping roads' edges cross a few mm apart in height, the ground
  can meet only one).
- Not cut: bridges, waterways. The physics' `land` is still the grid's triangles, so
  right beside a road the drawn ground differs from it by the edge's mismatch.

**No two ribbons on top of each other**: `RoadRibbons::mesh` clips each ribbon triangle
against the better roads' ribbons over it (`Strip::covered`, `outranks`: kind as
`RoadKind::ALL`, then width, then index; bridges and waterways neither), leaving
`SEAM_OVERLAP` (3 cm) under their edge against slits. The cut needs no change (the
ribbons' union is the same); the physics' surface is the best covering road's.
`where_roads_overlap_only_the_best_is_drawn` checks three chunks by colour.

## Road markings

Measured on Gerach (`markings::tests::the_whole_map_is_painted_on_the_ribbons`, prints
them): 349 k paint triangles (297 k before the solid centre lines) over the map's 12.5 M ribbon triangles (~2 %); the chunk
with the most paint (1.9 k triangles, a B 279 junction with pockets and arrows) builds its
ribbons in 11.3 ms, 11.8 ms with the paint (`BUILD_BUDGET` is 4 ms a frame, at least one
chunk); `Markings::new` (with the lane layout) ~38 ms at load, ~130 ms with the sight
distances (`blind`: ~90 ms).
No overtaking on Gerach (`gerachs_centre_lines_are_solid_where_blind` prints it and the
roads with the most): of 53.8 km of centre line that would be dashed, 27.4 km (51 %) is
solid. By cause, each alone: the heights (crests) 24 %, the bends with what's beside
43 % (bends alone with nothing beside blocking, 40 m clear: 9 %; forest and scrub are
most of the rest), stop and give-way lines 0.6 %; filling the gaps adds ~5 points. The
most: winding roads through forest and over the hills (e.g. the tertiary at (1993, 183),
1015 m all solid; a 240 m straight between two sharp bends at (2240, −465) is solid too:
250 m of sight can't be had on it).
Vertices lie 1–10 mm over `Terrain::ground` + the asphalt's lift but for ~0.2 % (the
ribbon itself lies off `ground` by a few mm, at junctions up to −3/+7 cm).
Tests (`markings.rs`): dashes 6 m ± 2 % and gaps 12 m along a 150 m radius curve, edge
lines unbroken (`dashes_keep_their_length_along_a_curve`); the dashes run on across a
`runs_into` joint, also where the second way's points run back (`dashes_run_on_across_a_joint`); a T junction: the minor road's
centre line stops short, the main road's runs through, its edge dashed across the
mouth on that side only, the give-way blocks across the half driving in
(`the_minor_roads_centre_line_stops_short_of_the_junction`); which roads are lined
(`only_asphalt_main_roads_are_lined`); the B 279's pockets: a solid centre line, the
Leitlinie's dashes, arrows on both lanes (`pockets_are_painted_from_their_lanes`); the
centre line solid round a 150 m bend and over a crest, dashed on a flat straight and a
1500 m curve (`the_centre_line_is_solid_where_one_cant_see_to_overtake`), over 30 m before
a give-way line (`the_centre_line_is_solid_before_a_give_way_line`); cycle lanes 1.5 m
inside the edges, dashed or broad, none on a road too narrow
(`cycle_lanes_are_painted_inside_the_edges`), Gerach's three tagged ways baked but too
narrow (`gerachs_cycle_lanes_are_painted_where_there_is_room`; bake
`roads::tests::a_roads_cycle_lanes_come_from_its_tags`); zebras' bars centred across the
road, their length by class, other lines kept off (`zebras_are_bars_across_the_road`),
Gerach's on asphalt only (`gerachs_zebras_are_painted_on_asphalt`; bake
`roads::tests::zebras_are_known_by_their_tags`); the
lane layout's own tests in `lanes.rs` (lines continuous along every road and across
every joint, tagged lanes as tagged, a taper opening the turn lane); every painted segment of Gerach builds, inside
its road. A damaged server map never panics the planning (`a_damaged_map_file_is_an_error`).
Bake: `roads::tests::a_roads_facts_come_from_its_tags`,
`junction_lines_lie_where_their_nodes_are` (the line's `along` is its node's point, so
it lies on the road exactly); Gerach: 212 junction lines from 281 tagged nodes (others
on paths, deleted ways or off the map), `the_baked_map_knows_its_roads_classes_and_junction_lines`.

## The open country

Gerach's bake (it prints a line per rule; `country.rs`): tree rows 28 trees (6 ways),
avenues 1764, stream banks 2009 trees and 525 bushes, orchards 730 (19 orchards),
field edges 3123 trees and 1702 hedges (76 km), field trees 88 (meadows are rare);
places dropped by keep-out: water 4120, forest 2435, edge 2299, junction 1368, village
1319, road 884, bridge 81, crowded 59, fence 23, race 14, house 6. 12 avenues in the
conflicts file (mostly junctions, and cycleways beside the road). Plants in the map
14194 (5151 before: gardens'); fences 10386 (8674).
Costs (`scenery::tests::open_country_costs`, ignored, prints them; the trees now in a
mesh of their own, counted with the objects): objects mesh of the
densest chunk 12526 triangles (12496 before), of the densest village chunk 7406
(7396), of the average open-country chunk (no houses, 7797 of them) 1111 (1043: +7 %,
the plan's budget was +50 %); slowest chunk's objects 1.6 ms (`BUILD_BUDGET` 4 ms);
obstacle grid 783 k boxes in 0.43 s at startup (737 k in 0.39 s before). A fruit or
bank tree is 26 triangles (trunk 6, crown 20), a broadleaf 16.

## Kerbs

`sim::kerbs` on `Terrain::flat_road_with_sidewalk` (a 3 m sidewalk 10 cm over a 6 m
road's edge, kerb bevelled 3 cm), the default car, measured:

- Walking pace (1.5 m/s in first, at 30°): all four wheels up, never under 1.47 m/s,
  body up at most 0.31 m/s, a wheel off the ground at most 33 ms.
- 30 km/h at 20° (third): all four up, body up 0.22 m/s and down 0.31 m/s at most,
  peak vertical acceleration 4.3 m/s², roll under 2.1°, a wheel off the ground at most
  42 ms: a bump, not a launch.
- Two wheels up along the kerb at 30 km/h for 5 s: rolls 0.43°, drifts 0.16 m sideways
  over 50 m.

## Mapping guide: the tags the bake reads

`bake import` keeps only the tags in `KEEP` (`src/osm.rs`); our own (`ele`,
`carsim:*`, `garden=no`) are added by hand. What the bake does with them is in
`road_style` and `land_class` (`tools/bake/src/main.rs`) and the modules named here.

- **Roads**: `highway`, `width` (else guessed by kind), `surface`, `tracktype`, `lanes`,
  `oneway`, `bridge`, `tunnel`. Lanes each way and what they're for:
  `lanes:forward|backward`, `turn:lanes` and `change:lanes` (each also `:forward`,
  `:backward`; they place the lane lines, turn arrows and the motorway's merge and exit
  lanes); `junction=roundabout|circular` makes a road a roundabout (one way). `smoothness` sets the bumps (`src/relief.rs`, ISO 8608):
  `excellent`, `good` (A), `intermediate` (B), `bad` (C), `very_bad` (D), `horrible`
  (E); untagged asphalt is `good`, stones `intermediate`, gravel between `intermediate`
  and `bad`, dirt between `bad` and `very_bad`. To make a stretch rougher, split the way
  and tag that part.
- **Road features** (nodes on or beside a road): `traffic_calming=bump` (0.6 m long,
  8 cm high), `hump` (3.7 m, 7 cm), `table` (8 m with 1 m ramps, 7 cm),
  `hazard=pothole` (0.8 m across, 6 cm deep); `height`, `diameter`, `depth` (m)
  override. `highway=stop|give_way` paint junction lines; `highway=traffic_signals`
  and `crossing=traffic_signals` nodes are traffic's lights; a zebra is a node with
  `crossing=zebra`, `crossing_ref=zebra`, `crossing:markings=zebra`, or
  `crossing=uncontrolled|marked` with `crossing:markings=yes`.
- **Paths**: footway 2 m, cycleway 2.5 m, path and bridleway 1.5 m, pedestrian street
  6 m (`width` wins); untagged paths and bridleways are earth. Steps aren't baked.
- **Sidewalks**: `sidewalk=both|left|right` (or `sidewalk:left` …), 1.5 m
  (`sidewalk:width`); `cycleway=track` (or `cycleway:left|right|both`) adds a 1.8 m
  cycle track beyond it. `cycleway=lane` (or `cycleway:both|left|right`; exclusive by
  `cycleway[:side]:lane=exclusive`) is a cycle lane's line, painted where the road is wide
  enough (`markings.rs`, `cycle_lanes`).
- **Water**: `waterway=river` 6 m, `stream` and `canal` 1.5 m, `drain` and `ditch`
  0.8 m (culverts left out), drawn downstream; `natural=water`,
  `landuse=basin|reservoir` for lakes. All at most 0.5 m deep with gentle banks, so a
  car always gets out. A road crossing a stream without a bridge is a ford.
- **Buildings**: `building` (kind: garages, barns, sheds, churches, schools …),
  `building:levels`, `roof:shape`, `roof:colour`, `building:colour`; untagged looks are
  hashed from the id. Outlines that fill their rectangle poorly are split into
  flat-roofed pieces (`tools/bake/src/split.rs`). `garden=no` stops a front garden.
- **Barriers**: `barrier=fence` (`fence_type=chain_link|metal|railing|wire` thin metal,
  `panel|concrete|palisade` boards, else wooden rails), `wall`, `hedge`,
  `guard_rail`, `railing`, `jersey_barrier`; `height` (m). A `barrier=gate` (or
  `lift_gate`, `swing_gate`, `entrance`, `cattle_grid` …) node opens a 3.5 m gap
  (`width`). All solid, gates always open.
- **Trees**: `natural=tree_row`, `landuse=orchard` (see "The open country" in the
  notes).
- **Ours**: `ele` on a node (m above sea level) pins the road's height there.
  A closed way with `carsim:terrain=flatten` (to `carsim:height`), `raise` (by
  `carsim:offset`, negative lowers), `smooth` (over `carsim:radius`, default 6 m) or
  `slope` (a plane through its corners' `ele`), faded over `carsim:fade` (default
  5 m) inside the outline.
- What's left after the bake moves roads off houses (and barriers on roads, sidewalks
  cut short by a house, thin avenues) is in `map/gerach.conflicts.gpx`, deepest first:
  open it in JOSM as a layer beside the map, or step through it in the editor.

## Map editor keys

- Fly: right mouse button held to look, WASD, Q/E down and up, Shift faster, the wheel
  sets the speed; M the map, a click there flies to that spot.
- Tool 1, select: click a way or node (tags in the panel, `…` offers values); drag a
  node to move it, Ctrl+click on a way adds a node, Delete removes the node (or way), X
  splits the way at the selected node.
- Tools 2–6 draw a road, fence, building, land-use area or terrain area: click to add
  points (on a node joins it, on a way adds a shared node), Enter or a click on the last
  point finishes, a click on the first closes an area, Backspace takes a point back,
  Esc cancels.
- Tool 7 places bumps, humps, tables, potholes, gates and height pins; Page Up/Down
  move the selected node's pin 10 cm (Shift: 1 m).
- Conflicts: Previous/Next fly to the bake's markers. Ctrl+Z / Ctrl+Y undo and redo,
  Ctrl+S saves, F5 saves and bakes.
