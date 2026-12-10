# Notes: Map editing

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/editor/`; keep it up to date.
Reference in `src/editor/NOTES-reference.md`: how roads, curbed corners, the ground cut and ribbon clipping are built (read it before changing road geometry), the road markings' and the open country's trees' costs, counts and tests; the land's measured creases and breakovers ("The land").

## Map editing

The map is ours (user's decision): `map/gerach.osm` (imported from OSM once, edited by
the user in JOSM and our editor, committed; `upload='never'`) is the only input of the
bake besides the lidar and the chunk list (`map/gerach.chunks`, see "Chunks"). `bake
import` adds new areas without touching what's there (deleted elements stay in the file
as `action='delete'`): with the chunk list, for the listed chunks the map file has no
data for yet (a chunk counts as imported when it lies wholly within one of the file's
`bounds` boxes, `imported`), fetched per connected group of them by its bounding box,
halved while under half of the box is wanted (`chunks::Chunks::boxes`), each box 50 m
wider all round and everything in it kept (ways crossing out whole), its box then in the
file's bounds; cached as `osm_<bbox>_<hash>.xml`. `bake retag` adds the keys in
`RETAG` (in `KEEP` since: sidewalks, cycle tracks and lanes, roofs, lanes per direction with their turns and changes, roundabouts' `junction`) that an element lacks, from a
fresh Overpass extract of the map's bounds, or with the chunk list of its chunks in the
same boxes (roads' and buildings' tags, crossing nodes
whole; cached as `retag_<query hash>_<bounds>` in the bake's cache; a server answering an
error page instead of data counts as busy; it only adds, never changes a value or touches
a deleted element). Tags we add go into the map
file and `KEEP` in `src/osm.rs` (shared with the bake, see "Map editor"). The bake is
deterministic (BTreeMaps where it iterates; the same map bakes to the same bytes). The
baked file is zlib-compressed, heights predicted from neighbours.

**Surfaces**: `physics/surface.rs`, grip share and rolling resistance factor per
`Surface`; road kinds from OSM `surface`, untagged tracks by `tracktype` (the user
checked: OSM's tags are right, keep the rules); sidewalks' slabs grip as cobbles, cycle
tracks as asphalt; else by land use. `Terrain::flat` is
paved, so driving tests that would leave a road use it (`flat_road` has one road).

**Fields**: the bake gives farmland polygons land classes 2–5 in turn (ripe grain,
stubble, ploughed, green crop: a patchwork; the outlines aren't shipped): in turn over the
land use areas of the map file's first import (those reaching into its first `bounds` box,
and members of multipolygons that do: `Area::first`), by a hash of the id for areas
imported later, so an import never recolours the fields already there. The game draws
a crop canopy over classes 2 and 5 (`crops.rs`; see "Crops" in the `visuals` skill),
edges from the cells, straightened, at a steady verge (`crops::VERGE`, 1.5 m) along
roads, tracks, paths and streams the field reaches within `crops::BRIDGE` of
(`Terrain::road_edge`), never nearer than `crops::KEEP_OFF`; with the canopy drawn
the ground of classes 2 and 5 is grass but for soil under the crop (`crops::soil`),
without it (and on the map, M) their cells' colours; stubble and ploughed fields are
ground colour only.
A change to the classes or the rasterising changes what grows where; only seen, the
fields drive as `Surface::Field` whatever stands on them.

**Road condition**: `relief.rs`, OSM `smoothness` to ISO 8608 roughness (waves
0.5–20 m), features from `traffic_calming=bump|hump|table` and `hazard=pothole` nodes.

**The motorway** (`tools/bake/src/motorway.rs`, after `roads::taper`): its carriageways
(`highway=motorway`, one way; not links) are wider and have a hard shoulder on the right
(user's decision): left edge strip 0.75 m, left lane 3.5 m, the others 3.75 m, shoulder
2.5 m (2 lanes: 10.5 m); where the rightmost of 3+ lanes is a merge or exit lane
(`turn:lanes` merge or right, `change:lanes` no or not_left) it takes the shoulder's place
(11.75 m; all of Gerach's 3-lane ways are such). `width` tags on them are ignored. Their
OSM lines lie on the line between the left two lanes (the carriageways' lines are only
9.7–11.9 m apart: centred they'd overlap), so each point moves right as driven by half
its width less 4.25 m (the left edge stays; medians 1.3 m and up); points shared with
ramps move too, the ramp following over 30 m. Carriageways widen into merge and exit
lanes over `SWAP` (30 m), also where one ends at a ramp's node and the next starts there
(`motorway::goes_on`, the game's `lanes::goes_on`). The terrain file's road flags: 16 (a
carriageway, `Road::shoulder`) and 32 (its rightmost lane in the shoulder's place,
`Road::in_shoulder`). The game's lane constants (`lanes::STRIP`, `FIRST_LANE`, `LANE`,
`SHOULDER`) are the bake's (`src/terrain/format.rs`; `the_carriageways_have_their_cross_section`). How
the shoulder turns into merge lanes: `src/lanes.rs`' header. The survey that decided
the offset: the ignored `lanes::survey::motorway_survey` (prints every carriageway).

**Roads off buildings**: bake `clearance.rs` moves roads sideways (≤ 2 m, tapered,
shared points pinned) and writes what's left to `map/<name>.conflicts.gpx`
(gitignored), for JOSM and the editor's conflict markers. Many remaining overlaps are
between houses narrower than the road (want a `width` tag).

**Fences**: `barrier` ways baked by `tools/bake/src/fences.rs` (gates cut as gaps,
barriers along roads pushed 0.5 m off the edge, the rest on roads listed in the conflicts
file); the game's `src/fences.rs` draws six kinds in
pieces ≤ 2.5 m on `Terrain::sample` and puts a solid box per piece in the obstacle grid.
**Bridges draw their own railings** (the parapets): mapped ones never stand on the
ground (`drop_on_bridges`, after the motorway is widened, so decks have their real
width): any barrier's stretch running along a bridge within `ON_BRIDGE` (3 m) of its
deck's edge, and stretches of barriers tagged off the ground level (`layer` ≠ 0 or
`bridge`, `fences::layered`) within `LAYERED_REACH` (10 m) of any way mapped as a bridge
or tunnel (paths' too, also those laid on the ground or left out: the rails of a road
over a path's underpass) are dropped. Layered barriers far from any stay: Gerach's two
are real (guard rail 1443977752 along a track beside the motorway at Bad Staffelstein,
wall 1451086291 along a track near the motorway at (3619, 3106)), plus the ends of four that run on
past a bridge. No hand deletions in the map file needed. Test:
`no_barrier_stands_under_a_bridge` (Gerach), bake
`barriers_of_bridges_and_underpasses_are_dropped`.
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
from the houses' ids (deterministic). The fences go into the map's fence list (the
plants into the terrain file's own list), so the game draws them and makes them solid as any.

**The open country** (`tools/bake/src/country.rs`, one function and constant block per
rule; after the chunks' detail is settled, as it reads land use as the game does:
a coarse chunk's class at each block's middle): trees and hedges hashed from OSM ids,
so a re-bake is stable; tuning is a re-bake. Plants carry a kind (`PlantKind`, in the terrain
file: bush, garden tree, broadleaf, fruit, bank), drawn by `trees::Forest`
(`trees::Kind::Fruit`, `Kind::Bank`: rounder two-ring crowns) into each chunk's trees
mesh (`trees::TreeMesh`, swaying in the wind: see "Trees in the wind" in the `visuals`
skill; hedges are fences and stay in the objects mesh, still); every tree's trunk is an
obstacle, bushes aren't. Rules, in order (each tree keeps `SPACING` 3 m from any plant
before it):
- **Tree rows** (`natural=tree_row`): a broadleaf every 10 m; may stand in villages.
- **Avenues**: 30 % of the ways (by hash) of secondary, tertiary and unclassified roads
  and asphalt tracks, outside villages: every 12–18 m (per way) ±1.5 m, `AVENUE_OFF`
  2.6–3.5 m beyond the edge, both sides on 70 %, else one; broadleaf 8–12 m on
  secondary/tertiary, fruit 4.5–6 m on unclassified and tracks (the Obstbaumallee).
  Solid, as any trunk (user's call if too harsh: the alternative was ≥ 4 m off).
- **Stream banks**: waterways outside villages and forest, runs of 50–200 m, 60 % of
  them planted, both banks every 8–14 m, 1.2–3 m beyond the water's edge, which is the
  bed's `water::reach` (a stream's 3.1 m from its middle, not half its width), a fifth
  bushes. Rivers mapped with a water area get none along it (the lake ring keeps out).
- **Orchards** (`landuse=orchard`, baked as meadow): fruit 4–5.5 m on an 8 m grid along
  the outline's longest edge, ≥ 3 m inside, 5 % missing; may stand in villages.
- **Field edges**: farmland and meadow outlines split into sides where they turn > 25°;
  a side ≥ 20 m with a field or a track beyond gets a hedge (20 %, 0.9–2 m high, 30–150
  m, points 2 m apart, none within 4 m of another field hedge, gaps where a track
  crosses) or a broadleaf 8–13 m about every 100 m (none within 50 m of another). Points
  near a road are pushed into the field (≤ 6 m) to 2.5 m off its edge. The hedges are
  ordinary map fences (`FenceKind::Hedge`), so solid like every hedge (open question in
  the backlog).
- **Field trees**: one candidate per 200 m square of the map, kept in a meadow 15 m
  inside its outline: broadleaf 12–15 m.
- **Keep-outs** (`Country::why_not`, all rules): the map's edge (`RIM` + 5 m); lakes and the cells by
  their ring, land class water, forest, scrub (the game's own trees grow there);
  outside-village rules also residential, paved, lawn, yard and built up (8 houses
  within 90 m, the traffic network's rule); roads for cars by edge + `ROAD_EDGE` 2.5 m,
  paths + 1 m, waterways' water + 1 m, bridges + 6 m and 15 m round their ends; houses
  3 m; fences 1.5 m; `JUNCTION` 30 m round every node of roads for cars with 3+ ways out
  (track mouths too); `RACE` 10 m round the grid spots, checkpoints and drag strip
  starts of `events.cfg` beside the output file (`race_points`). If AI or event tests
  fail over a tree, fix these, never the tests.
- **Conflicts file**: an avenue meant to have ≥ 8 trees in the open country that lost
  half or more to keep-outs is a marker ("avenue", counts per reason).
- Tests: bake `country::tests` (keep-outs, determinism, the orchard grid, sides); game
  `trees::tests::the_open_countrys_trees_keep_out_and_are_obstacles` (Gerach). Counts
  and costs: reference, "The open country".

### The terrain's code

`src/terrain.rs` has `Terrain`, its chunks and `Layout`, the heights and what the ground
is (`Terrain::ground`), the constants; the rest is in `src/terrain/`, by what it holds:
`file.rs` (reading the map file: `Terrain::load`, `Terrain::parse`, the limits on a
file, `fingerprint`), `fixtures.rs` (the made-up terrains: `Terrain::flat`,
`Terrain::empty`, the tests' grounds), `road.rs` (the road types: `Road`, `RoadKind`,
`Lanes`, …), `ribbons.rs` (`RoadGrid`, `RoadRibbons`, `Strip`, the clipping),
`bridges.rs` (decks, parapets, `Pier`), `corners.rs` (`Corner`,
`Terrain::settle_corners`), `mesh.rs` (`FlatMesh`, `Terrain::ground_mesh`, the land use
classes' colours), `spots.rs` (`Spawn` and where to put a car:
`Terrain::drive_spot_along`), `cut.rs`, `water.rs`, `edge.rs`, `grid.rs`, `format.rs`
(what the bake and the game must agree on, defined once: the land use classes' numbers,
the motorway's cross-section, the waterways' depths and bank, `LOOK`; the bake includes
the file by `#[path]`, so it uses nothing of the game or any crate, lengths are `f64` and
the game's constants those as `f32`; a new number both need goes there), and the tests
with what they test (`tests.rs` the ground's, `mask_tests.rs`). Everything the crate uses
is re-exported, so paths stay `terrain::X`. The files see `terrain.rs`'s private items
(`use super::*`); what `terrain.rs` or another file needs of theirs is `pub(super)` and
imported at `terrain.rs`'s head.

### The land

The physics drives on exactly the drawn grid triangles (2 m cells, 8 m in coarse chunks:
`STEP_EMPTY` in `tools/bake/src/main.rs`), so every triangle edge is a crease. Two rules
keep the land near roads drivable (verges, embankments, slopes beside them):
- **Diagonal per cell**: a full-detail cell is split along b–c instead of a–d when the
  Catmull-Rom middle of its 4 × 4 heights is nearer b–c's midpoint (`split_bc`), so
  ridges and valleys run along triangle edges. Decided once in `parse` from the decoded
  heights (`find_splits`, a bit per cell in its chunk, `Terrain::splits_bc`); no format change, the
  bake doesn't depend on it. Coarse chunks stay a–d (`on_coarse_grid` fills their
  full-detail heights on the coarse triangles). Everything that knows the split goes
  through `cell_triangles` / `on_cell_triangles`: `Terrain::triangle`, `drawn_land`,
  `ground_mesh`, `cut.rs`, `water.rs`. A new place that interpolates within a cell must
  use them, or physics and drawing disagree.
- **Softer lidar near roads** (bake `tools/bake/src/smooth.rs`): everywhere the lidar is
  box-filtered over 3 × 3 m; within `smooth::NEAR` (25 m) of a road for cars' edge it is
  a Gaussian of σ `smooth::SIGMA` (1.75 m, on the 1 m lattice, cut at 3σ) instead,
  fading back to the box over `smooth::FADE` (10 m). It runs before terrain areas and
  the road fitting (`roads::conform`), so the bake's cuts, fills and shoulders keep their
  shape; road profiles sample the raw lidar. Tuned by the measurement: σ 1.5 m halved the
  creases near roads, 2 m cut a little more but flattens small real ditches further (a
  2 m wide ditch keeps about 38 % of its depth at σ 2 m, 43 % at 1.75 m, 49 % at 1.5 m,
  two thirds with the box); the most changed land is the motorway's cutting edges
  (rounded by up to ~0.5 m). Costs a few seconds of the bake (~2 min for Gerach).
- The measurement is the ignored `terrain::tests::land_creases` (about 20 s, `--
  --ignored --nocapture`): creases per km² near roads / farther / coarse, and breakovers
  over a 2.5 m wheelbase near roads. Re-run it after changing either rule or the bake's
  heights; numbers in the reference.
- The bake's own grid sampling (`water::Grid::at`: lakes' levels, the land under
  streams) splits a–d always; it samples working grids, not the shipped surface.

### The map's chunks in the terrain

A baked map is the chunks on it, not a whole rectangle. The file has
the chunk grid's origin (chunk (0, 0)'s corner, cells from the frame's centre: Gerach
(−2400, −2112), so (−4800, −4224) m), the rectangle round the chunks (its first chunk on
the grid, chunks along x and z), a bit per chunk of it (on the map or not), then only
the chunks on it; a lake chunk's index is in the rectangle.
- **The bake** (`tools/bake/src/chunks.rs`) bakes exactly the chunks of the list it's
  given (`map/<name>.chunks`, its `origin` line the grid's: positions never move
  whatever the list holds), or a whole rectangle round the centre for a size (a map
  without a list; the grid's origin at its corner). It works on the dense rectangle round
  the chunks: lidar tiles only for the chunks on the map and the ring of chunks round
  them (the filters, shoulders and coarse vertices' averages read a little past the
  edge; a tile missing there fails the bake naming the chunk), the rest of the rectangle
  left at a level, never written. Land use only on the map's chunks (a lake crossing the
  edge levels on what's on the map); coarse vertices average only land on the map's
  chunks and seams only join two chunks on it (at the edge, one-sided, as at the old
  rectangle's); the softer lidar near roads reads the lidar as it is 3 m past the chunks
  (`Chunks::clamp_onto`, the old clamp to the rectangle); the base height is the lowest
  on the map's chunks. Buildings are on the map when wholly in its chunks. With
  Gerach's old rectangle as a list or as a size the bake writes the same bytes as before
  chunks (checked when it was built).
- The game hashes the forest's trees and the crops' tufts and canopy colours from the
  grid's origin (`trees::lattice_seed`, its `LATTICE_STRIDE` Gerach's old width;
  `crops`), so adding or taking chunks away moves none.
- `Terrain::bounds` (the rectangle, m), `has(x, z)` (in a chunk on the map),
  `has_chunk(index)`, `grid_origin`/`grid_chunks` (the grid stays where the centre
  fixes it, whatever the rectangle: the chunk view's `Grid::of` comes from them),
  `edge_distance` (below). Chunk indices (`chunk_count`, `chunk_at`, `chunk_bounds`,
  per-chunk vectors) run over the rectangle; anything that iterates them builds nothing
  for a chunk that's out (`ground_mesh`, the cut, trees, scenery's loading skip it).
- Memory follows the chunks on the map (`Layout` in `terrain.rs`): each chunk keeps its
  own (cells + 1)² heights and its splits (`Chunk`), found through `Layout::table`; a
  vertex two chunks share has one height in both (`share_edges`: the last chunk's,
  row-major, as when it was one grid), so a cell reads all four corners from its own
  chunk (`triangle`, `drawn_land`). Past the edge (outside the rectangle or in a chunk
  that's out) the ground is the nearest chunk's last triangles' planes (`locate`). The
  road grid keeps a block per chunk on the map (`RoadGrid::at`; none elsewhere), shared
  by a terrain's clones (an `Arc`: the tests clone Gerach a lot). Gerach (12,334 chunks):
  ~275 MB as loaded (118.5 heights, 100 road grid entries), read in ~2.3 s; the file 26.7 MB.
  The obstacle grid is sized by its boxes' extent (~5 MB).
- Tests on maps of any shape: `Terrain::masked` (a map with chunks taken away, in
  memory); `terrain::mask_tests` (a file of two groups of chunks, the L with a hole: `has`,
  the edge distance, barricades, skirt, traffic's end; the ignored `terrain_memory`
  prints memory and read time).

### The map's edge

No wall (user's decision): the world ends where the map does, at the outline of its
chunks (holes too). Code: `src/terrain/edge.rs`, `src/terrain/grid.rs` and `terrain.rs`'
constants (distances in from the edge). Every distance in from the edge is
`Terrain::edge_distance`: to the nearest chunk that's out (or past the rectangle), exact
(`grid::distance_out`, the nearest out chunk's square within `grid::LOOK` 2 chunks;
farther reads as 192 m, so margins stay under that; deep chunks answer at once,
`Layout::edge`); `within(p, margin)` is it over `margin`. The chunk view measures with
the same function (`the_tools_edge_is_the_games_on_a_masked_map`).
- **The bake** raises nothing at the edge; roads and mapped fences run to it, clipped
  `EDGE_CLIP` (4 m) inside the chunks' outline (`clip`, `Chunks::exit`: exact, the first
  point coming within 4 m of a chunk that's out, round inner corners as arcs; a clipped
  end is a node of its own, ids from `CLIPPED`). The open country keeps `RIM` + 5 m off the
  outline (`Chunks::inside`; the old rim's, so the generated places don't move).
  Buildings crossing the edge are left out, as ever.
- **Drawn**: the ground ends in a face of earth along every chunk side with a chunk out
  beyond (`Terrain::edge_skirt`, into the chunk's ground mesh: a topsoil band, subsoil
  down to `SKIRT_BELOW` 20 m under the outline's lowest ground); water, crops and trees
  stop at the chunks on the map by themselves. Past them the ground is the nearest
  chunk's edge triangles' planes (`Terrain::locate` clamps). The map (M) leaves chunks
  that are out blank.
- **Barricades** (`EDGE_BARRICADES`, 100 m): `Terrain::edge_barricades` puts the race's
  `Barrier` (its look, 1 m wider than the road) across every road for cars but tracks
  where it crosses that line (found by halving), facing out (Gerach: 103, 7 of them on motorway roads; the carriageways at the corridor's end among
  them). Found from the map alone (server and game alike, nothing sent); solid for every
  car as part of the map's obstacles (`obstacles::build`), drawn by
  `terrain::edge::EdgePlugin` (the driving apps and both editors).
- **Traffic**'s network ends `network::EDGE_IN` (20 m) inside the barricades (lines
  clipped, `clip_inside`): dead ends there, one-way roads' routes end (the car is taken
  off) short of them.
- **The rescue line** (`EDGE_RESCUE`, 20 m; `Terrain::inside`): the server rescues a car
  whose middle is past it as if R were pressed (`Shadow::step`): the round's rule, else
  (`Never`, also the hunted) to the road. Not on a map without roads (nowhere to take it: `Terrain::empty`, the web's
  placeholder, and `Terrain::flat`, on which tests put cars at Gerach's spawn).
  Cars are set down on the road (R, spawns, shops' kerb spots, `drive_spot_along`,
  `road_spawns`, `paved_road_near`) only `SET_DOWN_IN` (10 m) inside the barricades
  (`Terrain::set_down_inside`), never on the stubs beyond. Past the barricades the game
  hints "The map ends ahead" (`help.rs`).
- Shops and events' places must be inside the barricades (`every_shop_is_by_a_road`).
- Tests: `the_roads_out_of_gerach_are_barricaded`, `a_car_past_the_rescue_line_is_rescued`,
  `the_network_ends_short_of_the_edge_barricades`, bake `ways_are_clipped_at_the_edge`, `ways_are_clipped_at_an_ls_outline`, `chunks::tests`,
  `a_masked_maps_edge_has_barricades_a_skirt_and_traffics_end`.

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
  Their bridges over a road for cars on the ground (not a track: `crosses`) are **foot
  bridges**: real bridges (`Road::bridge` and `path`), decks at least
  `FOOT_BRIDGE_WIDTH` (2.5 m) wide with parapets like any bridge's, and piers where a
  span would be longer than `PIER_SPAN` (25 m; `Terrain::piers`, game-side: evenly
  spaced, moved along by up to a third of a span to keep `PIER_CLEAR` 1 m off roads,
  paths and water below, else left out; drawn with the bridges' structure, solid in
  `obstacles::build`). Road bridges have no piers. Gerach's three: over the motorway
  at (8524, −5458) (way 182491038, beside a secondary road's bridge) and (2399, 4289)
  (442122005), and over a secondary road south of Bad Staffelstein at (10736, −11286)
  (41420305, beside a road's bridge). Their other bridges
  and tunnels lie on the ground (≤ `PATH_BRIDGE`, longer left out: over rivers, with
  tracks on the banks under their ends that a deck couldn't clear, and a boardwalk at
  ground level). Test: `foot_bridges_span_the_motorway`.
- **Sidewalks and cycle tracks** (`tools/bake/src/sidewalks.rs`): from `sidewalk*` and
  `cycleway*=track` tags (`sidewalk:width`, else 1.5 m; a track 1.8 m beyond the
  sidewalk), laid after the profiles and corners as roads of their own (`Road::raised`,
  paths, kinds `Slabs`/`Track`) on the road's edge + `KERB` (10 cm),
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

### Road markings

`src/markings.rs` (`Markings`, built with `RoadRibbons` in `scenery`, rebuilt on
`scenery::Reload`); only for looks: paint changes no grip, AI line or traffic.
- **Facts in the map, looks in the game**: the bake stores per road its class
  (`RoadClass`, from `highway`, links as their road's; bake `roads::Facts`), `lanes`
  (0 untagged) and `oneway` (motorways and their links one way unless `oneway=no`; some
  links are tagged two-way), its lanes each way (`Road::forward`/`backward`, `Lanes`:
  count, 0 untagged, at most 8; per lane from left to right as driven its `turn` bits,
  slight/sharp folded into left/right, and its `LaneChange`; from `lanes:forward|backward`,
  `turn:lanes*`, `change:lanes*`: a one-way road's plain lists are its own way's, a
  two-way road's plain `change:lanes` lists the lanes against its points first, as seen
  along them; `merge_to_left|right` and `none` have bits too; the `lanes=2` roads
  tagged `change:lanes=no|no` read as one lane each way that may not cross; its cycle lanes per side
  (`Road::cycle`, `CycleLane`: from `cycleway`, `cycleway:both|left|right` = `lane`, a plain
  one on both sides, a one-way road's on its right; exclusive by `cycleway[:side]:lane`); how Gerach's pockets lie: `src/lanes.rs`' header), the road each end runs on into (see "Width changes" in
  the reference), and `Terrain::junction_lines` from the `highway=stop|give_way` nodes on
  a road's way, and `Terrain::zebras` from zebra nodes (`roads::zebra`:
  `crossing=zebra`, `crossing_ref=zebra`, `crossing:markings=zebra`, or
  `crossing=uncontrolled|marked` with `crossing:markings=yes`: in Germany a marked crossing
  without lights is a zebra; traffic ignores them). How it's painted is decided in the game, so the rules
  are tuned without a re-bake.
- **Which roads**: lines along only on asphalt roads for cars (not paths, sidewalks)
  of class motorway to unclassified (`lined`); residential, living streets, service,
  tracks bare. Stop and give-way lines on any asphalt road for cars (most of Gerach's
  give-way nodes are on residential streets). Traffic signals (`highway=traffic_signals`,
  `crossing=traffic_signals`) are baked as junction lines of a third kind
  (`roads::SIGNALS`; the game reads them into `Terrain::signals`, not
  `junction_lines`): traffic's lights ("Traffic lights" in `src/traffic/CLAUDE.md`), no
  paint. Roundabouts (`junction=roundabout` or `circular`, `Facts::roundabout`) are a
  road flag (`Road::roundabout`), one way along the drawing unless tagged otherwise.
- **Lanes**: where the lines lie comes from the lane layout (`src/lanes.rs`, its header
  has the rules: untagged roads as before, turn lanes opening over the taper or inside
  the pocket, lines solid by `change:lanes`); paint scales the layout's offsets so its
  edges are the edge lines' middles.
- **Rules** (German RMS, roughly; numbers are constants to tune by eye): lines between
  lanes on two-way roads with two lanes or more (not single-lane: `lanes=1` or narrower
  than traffic's `lane_offset`), dashed 6/12 m outside villages, 3/6 m inside, solid
  where the lanes' `change:lanes` forbids crossing (the tagged `lanes=2` `no|no` roads and
  pockets have solid centre lines); a Leitlinie (3/3 m, 1.5/1.5 m in the last 20 m)
  beside turn-only lanes; unclassified roads only outside villages.
- **Zebras** (`zebra_bars`, on any paintable road): bars along the road `ZEBRA_BAR`
  0.5 m wide, 0.5 m apart, across the whole road but `ZEBRA_EDGE` 0.25 m at each edge,
  centred, 4 m long (`ZEBRA_SHORT` 3 m on residential streets and smaller); all other
  paint on that road keeps `ZEBRA_CLEAR` 1 m off; no stop line. Gerach has one tagged
  node, where an asphalt path crosses three tracks: baked on all three, painted on the
  asphalt one (2 bars, at (−1536, 3869)); the other 18 `crossing=uncontrolled` nodes
  have islands or `crossing:markings=no`, not zebras.
- **Cycle lanes** (`cycle_lanes`, on any paintable road, lined or not): a line with its
  middle `CYCLE_LANE` 1.5 m inside the edge, a Schutzstreifen's dashed 1 m / 1 m (`LINE`
  wide, in the road's `Phase`), a Radfahrstreifen's solid `CYCLE_BROAD` 0.25 m; cut at the
  mouths of side roads on its side and before a junction the road ends at. Only where they
  leave the cars `CORE` 4.5 m between them (one way `CORE_ONE_WAY` 3 m; `cycled`): Gerach's
  three tagged ways are 3.5 m service roads, so none is painted. No symbols; traffic
  ignores them.
- **No overtaking** (`blind`; paint only: traffic keeps its own sight check and doesn't
  read the paint, making it respect solid lines is the user's call): a two-way road's
  dashed centre line is solid where one can't see `SIGHT` (250 m) ahead or back with a
  100 km/h limit, proportionally less by traffic's limit (`network::limit`: width,
  village), over the road's own heights (eye and oncoming car `EYE` 1 m up) and past its
  bends as far as `Beside` lets one see: from the centreline to forest or scrub or land
  rising above the eye, up to `SIGHT_CLEAR` 40 m; over the last `YIELD_SOLID` 30 m
  before a stop or give-way line; dashed gaps under `SOLID_FILL` 100 m between solid
  stretches solid too. The line of sight runs on into the roads beyond (`runs_into`,
  `goes_on`, `lanes::straight_on` across a node). Solid where either way is blind (no
  one-sided lines). Tagged lines (`change:lanes`) as before. On Gerach about half of the
  centre line that was dashed is solid (numbers in the reference). Turn arrows (5 m,
  `arrow`) on lanes with `turn:lanes`, 12 m and 37 m before the junction ahead (through
  the roads running on). Edge lines (solid, `LINE` 0.12 m, `EDGE_GAP` 0.2 m inside the
  edge) on those roads outside villages and on motorways (`MOTORWAY_EDGE` 0.25 m, lane
  lines `MOTORWAY_LANE` 0.15 m), dashed 3/3 m across a side road's mouth (its half width
  over the sine of the angle + `MOUTH_CORNER` 4 m); one way: edges both sides. Each
  side's edge line is the layout's outermost edge line: on the motorway the right one is
  beside the hard shoulder (none beyond it) and swings out to the road's edge where a
  merge or exit lane takes the shoulder's place, but where that happens at a ramp's end
  (`RAMP_REACH`) it stays at the road's edge instead, cut where the ramp's ribbon covers
  it (`under_ramps`, no mouth dashes, stubs under `RAMP_STUB` dropped), so the ramp's
  own edge lines meet it and nothing crosses the mouth; lines beside such a lane are broad
  (`BROAD` 0.3 m, "Breitstrich"), dashed 6/6 m from the road's start, never solid
  (user's decision: Gerach's entries tag the merge lane's first stretch
  `change:lanes` no-change, which painted it solid), no Leitlinie. Stop line
  0.5 m solid, give-way 0.5 × 0.5 m blocks 0.25 m apart, across the half driving towards
  the junction from the layout's centre line (one way: all of it, none if one way away
  from it).
- **Village** = the traffic network's built-up rule (`Houses::built_up`), judged per
  `BLOCK` (18 m) along the road; dash patterns repeat every block, so they line up where
  a village starts. Dashes and blocks count along a chain of roads running on into each
  other (`runs_into`, a carriageway past a ramp's node: `goes_on`; `Phase`), from its
  first end (a junction or a dead end), so they run on across joints without a short dash
  or a long gap; a Leitlinie's count from the junction ahead, mouth dashes from the road's
  first point.
- **Junctions** (`meeting`): where another road for cars shares a point and there are 3+
  ways out (two: a way running on into the next, no junction). On two-way roads the lines
  between lanes stop
  the crossing road's half width (over the sine) + `JUNCTION_GAP` (3 m) before the
  point where the crossing road is as important or more (by class), where the road
  ends there (no road continuing it within 45°), where turn lanes end, or where it has a
  stop or give-way line (then also 3 m before that line): main roads' centre lines run on past side
  roads, tracks and driveways (decided: a gap at every field track looked wrong). A
  junction line belongs to the nearest meeting within 30 m; tagged on the junction's own
  point it's moved back off the crossing road, unless the road passes through there
  (which half is unknown: none).
- **Drawing**: each line's vertices are interpolated on the ribbon's own rows (passed
  in from `RoadRibbons::mesh_painted`, no extra ground lookups), `LIFT` (4 mm) above,
  material `depth_bias` 4 (the road's is 1); no paint where a better road covers the
  ribbon (`Strip::covered`, `uncovered`). Its own material (white, rough; colour
  `PAINT`), so night or wet looks can change it alone. Costs and tests: reference,
  "Road markings".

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
  `Terrain` is there yet). The frame and the bake's arguments come from the baked file
  (the centre) and the chunk list beside the map file (`map/<name>.chunks`; without one
  the baked rectangle's size, `bake_size`), so a new map is baked by hand once (README); there are no
  per-map constants. Other maps live outside the repo (user's decision): only Gerach is
  checked, and the bake isn't guaranteed to keep baking them the same way. `shot.sh` passes `ARGS` to the app.
- **Re-bake on F5**: save, run the full bake (~2 min for Gerach: 6.4 GB at most, its dense rectangle 195 × 176 chunks; minutes for a map with thousands of paths,
  progress shown: the bar expects the map's last bake's time, kept in
  `~/.cache/car-sim/bake-times/<name>.seconds`, else a guess from its count of roads and its rectangle (roads not
  paths, so a first bake of a map with many paths runs past the bar),
  `bake::estimate`), reload the map in place. The driving apps load `assets/gerach.terrain` at startup natively (embedded
  copy as fallback; the web has none and gets the server's), so a bake shows up without
  recompiling.
- Inspector: what's under the cursor (way id, tags), and the bake's conflict markers in
  3D with next/previous.

Code (`src/editor/`, see its module docs; keys in the reference): `doc.rs` (the `Osm` with node positions, ways per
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
  camera, sun, the map's edge barricades: `terrain::edge::EdgePlugin`); `MapFiles::load_or_exit` is their apps' start.
- egui input is **not** absorbed in the editor (bevy_egui then resets the mouse buttons
  whenever egui is over the pointer, dropping drags): systems check `EguiWantsInput`
  themselves; only the keyboard is shielded.
- `src/osm.rs` is `#[path]`-included by `tools/bake` (std + quick-xml only), as is
  `src/terrain/format.rs` (std only).

### Chunks

Which chunks are on the map: the list `map/gerach.chunks` (`map/<name>.chunks` beside
the map file; committed; the bake bakes exactly these, "The map's chunks in the
terrain"): an `origin x z` line (chunk (0, 0)'s corner, metres from the frame's centre:
Gerach (−4800, −4224); never changed, so positions stay put), then rectangles of chunk
indices `x0 z0 x1 z1` a line, inclusive, merged by `Chunks::rects` (runs per row joined
down); `#` comments. The view's grid is the list's origin (else the baked map's,
`Terrain::grid_origin`; `Grid::new`, `Grid::of`), 96 m chunks, running on any way,
negative indices too, as far as `MOST_REACH` (`terrain::grid`; 16 km along x and z, a
chunk wholly within). Without a list the selection is the baked map's chunks. Which
chunks are baked is the terrain's mask (`Terrain::has_chunk`, `Chunks::mark_baked`,
again after every bake): chunks taken away show as not baked.

**The chunk view** (`src/editor/chunks/`; C or the panel's "Chunks"; C or Esc closes):
a full-window map, mouse first. Click a chunk: in or out; drag: add a rectangle;
right-drag (or right-click): take away; middle-drag, Shift+drag or the arrows move;
the wheel zooms; Ctrl+Z / Ctrl+Y undo / redo (`Chunks`' own steps, not the map file's);
Ctrl+S or "Save" writes the list. "Import and bake" saves the list, runs `bake import`
with it (OSM for the chunks the map file has nothing for yet), then the bake as F5, with
the progress bar (the import's boxes, then the bake's time; `bake::phase_of`), and
reloads the map. While it's open the editor gets no keys (`shield`
resets `ButtonInput<KeyCode>`; the view reads egui's keys) and the pointer is the
view's (it covers the window).
- **Drawn**: the baked map as the map (M) draws it (`MapView::paint_land`); under and
  round it, greyed, the real country within 16 km (`overview`: motorways, trunk and
  primary roads, rail, rivers, canals, lakes, town and village names; one Overpass query
  on a thread, cached as `overview_<query hash>_<bounds>.xml` in `tools/bake/cache`,
  each server tried once, an error page counting as busy; a note while loading or when
  it failed, with "Try again"); chunks added but not baked green, baked but taken away
  dark red; the selection's outline; the grid (from 6 points a chunk); the reach line.
- **The edge as it will be** (`edge`, worked out whenever the selection changes, from
  `Chunks::distance_out`, the distance to the nearest chunk out, looking 2 chunks
  round: the game's `grid::distance_out`): the barricades' line (`EDGE_BARRICADES`) and the rescue line (`EDGE_RESCUE`)
  traced on a 4 m field in the chunks along the edge, and a red mark where a road for
  cars but tracks crosses the barricades' line (the baked roads; the overview's main
  roads off the baked chunks). On the baked chunks the marks are the game's
  `edge_barricades` exactly (`gerachs_chunks_have_the_games_barricades`). The lines
  and marks are on the editor's map (M) too (`MapLines`/`MapMarks` key "chunk edge"); the
  3D view shows the baked map's barricades (`EdgePlugin`, as the game), none for a
  selection not baked yet.
- **Held chunks** (`protect`, worked out on first opening, Gerach only: other maps'
  lists aren't in the repo, only their spawn): every chunk within `KEEP_IN`
  (barricades + `SET_DOWN_IN`, 110 m) of a shop or its kerb spot (`assets/shops.cfg`),
  an event's marker, a race's grid spots and checkpoints, its route along the roads
  (`resolve_route`; a route that doesn't resolve keeps its points), a drag strip
  (`assets/events.cfg`), the spawn point, and within `SPOT_RANGE` + `KEEP_IN` of the
  road by the spawn (the join spots). Taking one away is refused saying what holds it;
  "Held chunks" shows them, hovering names it.
- **Status**: chunks in, km², added and taken away, the file (~0.23 MB/km²) and memory
  (~2.4 MB/km²) estimates, warnings: chunks in parts under 3 chunks wide (`Chunks::narrow`,
  yellow: the barricades from both sides meet, none inside), islands not touching the
  largest part (`Chunks::islands`, sides only, magenta).
- Tests: `selection::tests` (the grid, the file's round trip and merging, undo, the
  edge distance on an L), `edge::tests`, `placed_things_hold_their_chunks`.
