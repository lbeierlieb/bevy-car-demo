# Notes: Map editing

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/editor/`; keep it up to date.

## Map editing

The map is ours (user's decision): `map/gerach.osm` (imported from OSM once, edited by
the user in JOSM and our editor, committed; `upload='never'`) is the only input of the
bake besides the lidar. `bake import` adds new areas without touching what's there
(deleted elements stay in the file as `action='delete'`). Tags we add go into the map
file and `KEEP` in `src/osm.rs` (shared with the bake, see "Map editor"). The bake is
deterministic (BTreeMaps where it iterates; the same map bakes to the same bytes). The
baked file is zlib-compressed, heights predicted from neighbours.

**Surfaces**: `physics/surface.rs`, grip share and rolling resistance factor per
`Surface`; road kinds from OSM `surface`, untagged tracks by `tracktype` (the user
checked: OSM's tags are right, keep the rules); else by land use. `Terrain::flat` is
paved, so driving tests that would leave a road use it (`flat_road` has one road).

**Road condition**: `relief.rs`, OSM `smoothness` to ISO 8608 roughness (waves
0.5–20 m), features from `traffic_calming=bump|hump|table` and `hazard=pothole` nodes.

**Roads off buildings**: bake `clearance.rs` moves roads sideways (≤ 2 m, tapered,
shared points pinned) and writes what's left to `map/gerach.conflicts.gpx`
(gitignored), for JOSM and the editor's conflict markers. Many remaining overlaps are
between houses narrower than the road (want a `width` tag).

**Fences**: `barrier` ways baked by `tools/bake/src/fences.rs` (gates cut as gaps,
barriers along roads pushed 0.5 m off the edge, those along bridges dropped, the rest on
roads listed in the conflicts file); the game's `src/fences.rs` draws six kinds in
pieces ≤ 2.5 m on `Terrain::sample` and puts a solid box per piece in the obstacle grid.
User's decisions: solid (not breakable), gates open, only what's in the map (no
generated rails), no trenches.

### Roads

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

Not done: junction middles as one mesh (faint shading seams between overlapping
ribbons' facets), tunnels, piers.

### Map editor

`src/bin/editor.rs` (`cargo run --bin editor`), native only, no `CorePlugin` and **no
cars** (no simulation, traffic, HUD, sound). User's decisions:

- **Edits go straight into `map/gerach.osm`**: the editor reads and writes it itself
  (the shared `src/osm.rs` model and JOSM-style writer), with its own undo/redo and
  Save. No JOSM connection. Written the way JOSM writes: new elements get negative ids
  and no `version` (JOSM rejects one on new elements), changed ones `action='modify'`,
  deleted ones stay as `action='delete'`, so JOSM can still open the file and `bake
  import` still merges.
- **Camera**: fly. Hold RMB to look, WASD to move, Q/E down/up, Shift faster, mouse
  wheel sets the speed. Left click selects and edits. Teleport via the 2D map (M, click).
- **Edits**: tags on ways (roads: smoothness, width, surface, highway, bridge…; fences:
  barrier, fence_type, height; buildings: levels; areas: kind), point features (bumps,
  humps, tables, potholes, gates: place, move, delete), geometry (move, add, delete
  nodes; draw new roads, fences, buildings, areas; split and delete ways), road heights
  (`ele` on a node pins the road's height: a hard constraint in the profile solve;
  raised and lowered in 3D), land-use areas.
- **Terrain areas** (closed ways with our own tags, applied by the bake to the lidar
  before roads are fitted): flatten to a height, raise/lower by an amount (faded at the
  edge), smooth, slope (a plane through heights set at its corners). Tags
  `carsim:terrain` (flatten|raise|smooth|slope), `carsim:height` (m above sea level),
  `carsim:offset`, `carsim:radius`, `carsim:fade` (default 5 m, inside the outline);
  slope corners and pins are `ele` (above sea level; the baked file stores
  `Terrain::base`, the lowest point's height, to convert).
- **Re-bake on F5**: save, run the full bake (~20 s, progress shown), reload the map in
  place. The driving apps load `assets/gerach.terrain` at startup natively (embedded
  copy as fallback and for the web), so a bake shows up without recompiling.
- Inspector: what's under the cursor (way id, tags), and the bake's conflict markers in
  3D with next/previous.

Code (`src/editor/`, see its module docs and README "The map editor"; only tried
headless, never with a real mouse): `doc.rs` (the `Osm` with node positions, ways per
node, `Change`-based undo via `Doc::edit`), `index.rs` (`Class` of a way by tags,
`PointKind`, 64 m grid rebuilt per revision), `overlay.rs` (gizmo lines draped 0.3 m
above `Terrain::sample`, cached per revision; hover picks the nearest node within
12 px × 1.3, else segment, in ground metres), `tools.rs` (`Tool`, `Command` shared by
keys and panel), `panel.rs` (an `egui::Area` top right: a `Window` kept its old size and
scrolled), `bake.rs`, `conflicts.rs`.
- `bake.rs` runs `sh -c`: `cargo build --release` in `tools/bake` without
  `CARGO_TARGET_DIR` (the dev shell's `cargo run` adds `--profile`), then the binary; on
  success `Terrain::parse` + `scenery::Reload` + `MapView::rebuild`.
- egui input is **not** absorbed in the editor (bevy_egui then resets the mouse buttons
  whenever egui is over the pointer, dropping drags): systems check `EguiWantsInput`
  themselves; only the keyboard is shielded.
- `src/osm.rs` is `#[path]`-included by `tools/bake` (std + quick-xml only).
