# Notes: Map editing

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/editor/`; keep it up to date.
Reference in `src/editor/NOTES-reference.md`: how roads, curbed corners, the ground cut and ribbon clipping are built; read it before changing road geometry.

## Map editing

The map is ours (user's decision): `map/gerach.osm` (imported from OSM once, edited by
the user in JOSM and our editor, committed; `upload='never'`) is the only input of the
bake besides the lidar. `bake import` adds new areas without touching what's there
(deleted elements stay in the file as `action='delete'`); `bake retag` adds the keys in
`RETAG` (in `KEEP` since: sidewalks, cycle tracks, roofs) that an element lacks, from a
fresh Overpass extract of the map's bounds (cached as `retag_*` in the bake's cache; it
only adds, never changes a value or touches a deleted element). Tags we add go into the map
file and `KEEP` in `src/osm.rs` (shared with the bake, see "Map editor"). The bake is
deterministic (BTreeMaps where it iterates; the same map bakes to the same bytes). The
baked file is zlib-compressed, heights predicted from neighbours.

**Surfaces**: `physics/surface.rs`, grip share and rolling resistance factor per
`Surface`; road kinds from OSM `surface`, untagged tracks by `tracktype` (the user
checked: OSM's tags are right, keep the rules); sidewalks' slabs grip as cobbles, cycle
tracks as asphalt; else by land use. `Terrain::flat` is
paved, so driving tests that would leave a road use it (`flat_road` has one road).

**Road condition**: `relief.rs`, OSM `smoothness` to ISO 8608 roughness (waves
0.5–20 m), features from `traffic_calming=bump|hump|table` and `hazard=pothole` nodes.

**Roads off buildings**: bake `clearance.rs` moves roads sideways (≤ 2 m, tapered,
shared points pinned) and writes what's left to `map/<name>.conflicts.gpx`
(gitignored), for JOSM and the editor's conflict markers. Many remaining overlaps are
between houses narrower than the road (want a `width` tag).

**Fences**: `barrier` ways baked by `tools/bake/src/fences.rs` (gates cut as gaps,
barriers along roads pushed 0.5 m off the edge, those along bridges dropped, the rest on
roads listed in the conflicts file); the game's `src/fences.rs` draws six kinds in
pieces ≤ 2.5 m on `Terrain::sample` and puts a solid box per piece in the obstacle grid.
User's decisions: solid (not breakable), gates open, no trenches, no generated rails
along roads; **generated garden fences and hedges are allowed**, solid like the map's
(user's decision; it replaced "only what's in the map").

**Front gardens** (`tools/bake/src/gardens.rs`, after the mapped barriers are settled):
for a house (`houses::kind` 0, not a split piece, not tagged `garden=no`) whose side
facing its road (`houses::fronts`) is 1.5–15 m from a road or sidewalk: a lawn (land
class 11) with a bush or two and sometimes a small tree (`Terrain::plants`, drawn with
the forest; a tree's trunk is an obstacle), and along the road a hedge, rails, metal
fence or low wall whose side is 0.5 m off a sidewalk's edge or `OFF_ROAD` 1.8 m off a
road's (a verge: nearer, the AI drivers' lines, which keep 1.8 m off obstacles, lost
the room to pass on the RING), with a gate before the door and gaps 0.6 m round
driveways, paths and houses and 2.5 m round curbed corners; none within 3 m of a mapped
barrier. Neighbours under 8 m apart get a hedge or fence down the gap to the rear. A
farm building within 25 m makes a gravel yard (class 12) instead, no fence. All hashed
from the houses' ids (deterministic). The fences go into the map's fence list (terrain
file v22 adds the plants), so the game draws them and makes them solid as any.

### Roads

Roads are their own geometry. Bake: `roads.rs` (spline centrelines, crown, terrain cut
and filled) and `profile.rs` (network least squares). Game: `Terrain::ground(x, z, y)`
blends overlapping roads; `sample` is the level beneath any bridge, `land` the bare
terrain. Curbed corners (`tools/bake/src/corners.rs`) fill the inside of turns at
junctions; the game cuts the ground out under roads and corners (`src/terrain/cut.rs`,
a constrained Delaunay triangulation with `spade`) and draws only the best of
overlapping ribbons (`RoadRibbons::mesh`). How each is built, its rules and the tests
that hold them: `src/editor/NOTES-reference.md` (read it before changing any of them).
Gotchas to know anyway:
- **Paths** (footways, cycleways, paths, bridleways, pedestrian streets; `road_style` in
  the bake, `Road::path`) are roads in everything that builds the ground (profile, cut,
  ribbons, clearance, trees keep off), but `Road::for_cars` is false: anything that
  looks for a road for cars (traffic network, `drive_spot_along`, `road_from`,
  `road_spawns`, `paved_road_near`, race routes, shot spots) must filter with it. Where
  they overlap a road the road outranks them; no curbed corners, no tapers into roads.
  Their bridges and tunnels lie on the ground (≤ `PATH_BRIDGE`, longer left out).
- **Sidewalks and cycle tracks** (`tools/bake/src/sidewalks.rs`): from `sidewalk*` and
  `cycleway*=track` tags (`sidewalk:width`, else 1.5 m; a track 1.8 m beyond the
  sidewalk), laid after the profiles and corners as roads of their own (`Road::raised`,
  paths, kinds `Slabs`/`Track`; terrain file v20) on the road's edge + `KERB` (10 cm),
  always with the road on their left (`kerbed`: the left edge is the kerb). Cut where
  another road or a curbed corner crosses (lowered to 2 cm over the last 3 m + 1 m ramp:
  the lowered kerb), lowered 3 m where a path crosses, narrowed to 0.8 m then stopped
  0.3 m off a house (listed in the conflicts file); where both roads' sidewalks reach a
  corner's arc (`Corner::arc`) they go round it. Consecutive ways' strips join on the
  mitre. Game: a raised strip isn't blended with the roads in `ground_and_roads`; where
  it covers a point it's the ground (the highest one, if not below the roads), its kerb
  bevelled `KERB_BEVEL` (3 cm); `RoadRibbons::mesh` draws the kerb's face (`KERB_FACE`)
  down from its left edge and its ends. Not in `meets`, corners or the map. Tests:
  `sim::kerbs` (numbers in the reference), bake `sidewalks::tests`.
- `spade` asserts on degenerate input (an outline added twice once split): outlines are
  deduplicated; the web build aborts on a panic (natively a failed chunk stays uncut);
  `every_chunk_is_cut` cuts the whole map.
- The ribbon segment is shared code (`Strip`), so outline and ribbon agree exactly.
- Not cut: bridges, waterways. The physics' `land` is still the grid's triangles, so
  right beside a road the drawn ground differs from it by the edge's mismatch.
- Tried and dropped: ties at road tips in the profile (too stiff to fix a Y's edges), a
  2 m shoulder in `conform` (terrain rose under bridge ends).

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
- **Maps by name** (`MapFiles`): `editor [MAP]` and `races [MAP] [ROUTE]` open Gerach
  by default, else a name (e.g. `harbour`), `map/<name>.osm` or `assets/<name>.terrain`
  (paired by name; the conflicts file is `<map file>.conflicts.gpx` beside it, as the
  bake writes it). The app reads the baked map and inserts `Terrain`, `MapFiles` and
  `Spawn::for_map` before the plugins (`TerrainPlugin` only loads Gerach when no
  `Terrain` is there yet). The frame and the bake's arguments (centre, `bake_size`) come
  from the baked file, so a new map is baked by hand once (README); there are no
  per-map constants. Other maps live outside the repo (user's decision): only Gerach is
  checked, and the bake isn't guaranteed to keep baking them the same way. `shot.sh` passes `ARGS` to the app.
- **Re-bake on F5**: save, run the full bake (~25 s for Gerach, minutes for a map with thousands of paths,
  progress shown: the bar expects the map's last bake's time, kept in
  `~/.cache/car-sim/bake-times/<name>.seconds`, else a guess from its count of roads (not
  paths, so a first bake of a map with many paths runs past the bar),
  `bake::estimate`), reload the map in place. The driving apps load `assets/gerach.terrain` at startup natively (embedded
  copy as fallback; the web has none and gets the server's), so a bake shows up without
  recompiling.
- Inspector: what's under the cursor (way id, tags), and the bake's conflict markers in
  3D with next/previous.

Code (`src/editor/`, see its module docs and README "The map editor"): `doc.rs` (the `Osm` with node positions, ways per
node, `Change`-based undo via `Doc::edit`), `index.rs` (`Class` of a way by tags,
`PointKind`, 64 m grid rebuilt per revision), `overlay.rs` (gizmo lines draped 0.3 m
above `Terrain::sample`, cached per revision; hover picks the nearest node within
12 px × 1.3, else segment, in ground metres), `tools.rs` (`Tool`, `Command` shared by
keys and panel), `panel.rs` (an `egui::Area` top right: a `Window` kept its old size and
scrolled), `bake.rs`, `conflicts.rs`.
- `bake.rs` runs `sh -c`: `cargo build --release` in `tools/bake` without
  `CARGO_TARGET_DIR` (the dev shell's `cargo run` adds `--profile`), then the binary; on
  success `Terrain::parse` + `scenery::Reload` + `MapView::rebuild`.
- `BasePlugin` is what the map editor and the race editor share (map, egui, shield, fly
  camera, sun); `MapFiles::load_or_exit` is their apps' start.
- egui input is **not** absorbed in the editor (bevy_egui then resets the mouse buttons
  whenever egui is over the pointer, dropping drags): systems check `EguiWantsInput`
  themselves; only the keyboard is shielded.
- `src/osm.rs` is `#[path]`-included by `tools/bake` (std + quick-xml only).
