# Reference: map editing

Reference for the notes in `src/editor/CLAUDE.md`: how the roads, curbed corners, the
ground cut under the roads and the ribbon clipping are built, with every rule and the
tests that hold them, and the kerb tests' numbers. Read it before changing road geometry in the bake
(`tools/bake/src/roads.rs`, `profile.rs`, `corners.rs`) or the game (`src/terrain/`).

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
  (`roads::taper`, `Road::ends`, the game's `Road::width_at`).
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
them): 287 k paint triangles over the map's 12.5 M ribbon triangles (~2 %); the chunk
with the most paint (1.7 k triangles) builds its ribbons in 4.3 ms, 4.6 ms with the paint
(`BUILD_BUDGET` is 4 ms a frame, at least one chunk); `Markings::new` ~30 ms at load.
Vertices lie 1–10 mm over `Terrain::ground` + the asphalt's lift but for ~0.2 % (the
ribbon itself lies off `ground` by a few mm, at junctions up to −3/+7 cm).
Tests (`markings.rs`): dashes 6 m ± 2 % and gaps 12 m along a 150 m radius curve, edge
lines unbroken (`dashes_keep_their_length_along_a_curve`); a T junction: the minor road's
centre line stops short, the main road's runs through, its edge dashed across the
mouth on that side only, the give-way blocks across the half driving in
(`the_minor_roads_centre_line_stops_short_of_the_junction`); which roads are lined
(`only_asphalt_main_roads_are_lined`); every painted segment of Gerach builds, inside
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
