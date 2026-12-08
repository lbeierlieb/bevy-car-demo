# Plan: a map of chosen chunks, and a tool to choose them

User's wish: grow the map over time where it's wanted (more Autobahn) without baking a
bigger rectangle. A tool shows the map as it is with the chunk grid on it; what isn't on
the map is greyed out; clicking a chunk, or dragging over a range, adds it (or takes it
away). Then import and bake.

## Today

- Gerach: 9600 × 8448 m, chunks of 48 cells of 2 m (96 m): 100 × 88, every one baked.
  `assets/gerach.terrain` 18.8 MB (~0.23 MB/km²); loaded ~190 MB (84.5 MB heights, kept
  per chunk on the map; 66 MB the road grid's entries).
- Positions are metres from the frame's centre (50.0118569, 10.8455963); the terrain
  file (v31) has the chunk grid's origin, the rectangle round the chunks and a bit per
  chunk (steps 1–2 done, see "The map's chunks in the terrain" and "The map's edge" in
  `src/editor/CLAUDE.md`).
- `bake import <lat> <lon> <size>` adds OSM for an area to `map/gerach.osm` (never
  touching what's there); the bake takes the same centre and size and writes its whole
  rectangle as on the map, the grid's origin at its −half size. Lidar: Bavaria (DGM1,
  fetched per 1 km tile) and Saxony.

## The chunk list

`map/gerach.chunks` (committed, text): the chunks on the map, as chunk indices on the
grid fixed by the frame's centre (chunk (0, 0) has its corner at the centre's −half
size today; the grid extends any way, negative indices too), one rectangle per line
(`x0 z0 x1 z1`, inclusive; the tool merges them). Today's map is one line. The
centre never moves, so every position (shops, events, races, spawns) stays valid.
Chunks must stay within `MOST_REACH` (16 km) of the centre: past that `f32` positions
get coarse for the physics at walking pace (2 mm steps), the tool doesn't offer them.

## Steps (each a commit or a few, in order; each leaves the game working)

1. **Terrain format: bounds and a mask.** Done (terrain v31, `PROTOCOL` 185):
   `Terrain::bounds`, `has`, `has_chunk`, `grid_origin`, `grid_chunks`; heights per
   chunk on the map (`Layout`, `Chunk`), the road grid in blocks per chunk; Gerach
   re-baked with every chunk in, its bytes of heights identical, the game the same.
   `Terrain::masked` makes maps with chunks taken away for tests.
2. **The edge follows the mask.** Done: `Terrain::edge_distance` (`terrain::grid::
   distance_out`, shared with the chunk view) drives the barricades, the rescue line,
   the set-down limit and traffic's clipping; the skirt runs along every outer chunk
   side, holes too; the map (M) leaves chunks out blank.
3. **Bake: only the chunks on the list.** Reads `map/<name>.chunks` (a map without
   one: the rectangle as now). Lidar tiles only for included chunks; heights, classes,
   roads, buildings, the country's generation (fields, houses, gardens) only in them;
   roads and fences clipped at the map's outline (today's `clip` clips to the rectangle,
   `EDGE_CLIP` in: it must clip to the chunks' outline), the open country's keep-out
   (`RIM` + 5 m) from the outline too. The command line keeps the centre; the size
   comes from the list (`bake <map.osm> <lat> <lon> <list>`; the editor's F5 the same,
   and `Terrain::bake_size`, which gives the rectangle's size today, must give way).
   What it must write (the reader is done): the grid's origin (chunk (0, 0)'s corner,
   cells from the centre: keep Gerach's (−2400, −2112) whatever the list holds, e.g. as
   a fixed line in the list file, since the list's indices are on that grid), the
   rectangle round the listed chunks (its first chunk on the grid and its size), the
   mask, and only the listed chunks' data (lake chunks by their index in the
   rectangle). Watch: the forest's trees and the crops' tufts hash their lattice from
   the rectangle's corner and width (`trees::positions`, `crops`): a smaller rectangle
   moves them (only looks; keep the lattice on the grid's origin if that matters). The
   chunk view takes the whole baked rectangle as baked (`Grid::baked_from`..`baked`):
   make it read `Terrain::has_chunk`, so chunks taken away show as not baked.
4. **Import for new chunks.** `bake import` with the chunk list: fetches OSM from
   Overpass for chunks on the list the map file doesn't cover yet (the list keeps which
   chunks were imported: a second section, or `map/gerach.imported`), per connected
   group by its bounding box, keeping what lies in those chunks (and ways crossing
   into them whole), added as today's import does. `bake retag` likewise.
5. **The tool: a "Chunks" view in the map editor** (`BIN=editor`, native only; a
   button and a key in its panel). **Built, with Save only** (see "Chunks" in
   `src/editor/CLAUDE.md`; code `src/editor/chunks/`, the list `map/gerach.chunks`).
   Left for the later steps to wire up:
   - "Import and bake" (disabled, "comes with the chunked bake"): step 4's import then
     the bake (as F5), with progress, after a save.
   - The 3D view's barricades for a selection not baked yet (only the lines on the
     map, M, are drawn now). The tool's edge distance is the game's function
     (`terrain::grid::distance_out`, tested equal on a masked map).
   - The grid comes from the terrain (`Grid::of`: `Terrain::grid_origin`), fixed at
     Gerach's (−4800, −4224); `MOST_REACH` is `terrain::grid`'s.
   - The lidar warning (chunks outside Bavaria/Saxony) isn't in; the bake will say.

   As planned:
   - A full-window map, pan (drag) and zoom (wheel), the baked map drawn as `map.rs`
     draws it (land colours, roads, houses) where chunks are in; elsewhere a greyed
     background of the real country: motorways, trunk and primary roads, rail, rivers
     and lakes, town names, from an Overpass overview of the area within 16 km (one
     query, cached in the bake's cache like `retag`; nothing drawn while it's coming,
     a note if it fails).
   - The chunk grid (lines from a zoom where they're at least ~6 px apart), the 16 km
     limit drawn as a line.
   - The edge as it will be, worked out from the selection as it stands (unsaved
     changes included, updated as chunks are clicked): the barricade line (100 m in)
     and the rescue line (20 m in) as lines, each barricade where a road crosses its
     line as a red mark, so a cut through a road or a too-narrow corridor shows at once.
   - In the editor's 3D view and its map (M) too: the barricades stand where they will
     (as in the game), and the two lines are drawn on the map.
   - Click a chunk: in or out. Drag: a rectangle of chunks added; right-drag: taken
     away. Ctrl+Z undoes. Chunks added but not baked yet shown in another colour, and
     chunks taken away but still baked in a third.
   - Taking away is as much the point as adding (user's wish: drop unused parts of
     today's map, e.g. forest in the north). A chunk that holds something placed can't
     be taken away, and says why when tried: a shop or its spot (`assets/shops.cfg`),
     an event's marker, grid or a race route's checkpoints (`assets/events.cfg`, the
     route's road between them too), the spawn point and the join spots around it.
     Taking away chunks inside the map (a hole) is allowed: the hole gets an edge like
     the outside (barricades, rescue line).
   - A status line: chunks in, km², new chunks, the estimated file size and memory
     (from Gerach's per-km² figures), warnings (a corridor under 3 chunks wide,
     an island not touching the rest, chunks outside Bavaria/Saxony's lidar if that's
     known cheaply; else the bake says so).
   - "Save" writes `map/gerach.chunks`; "Import and bake" runs step 4 then the bake (as
     F5), showing progress.
6. **Tests and notes**: the format's round trip with a mask, `has`, the edge distance
   on an L and a hole, the edge on a masked map (done: `terrain::mask_tests`, the tool's
   `the_tools_edge_is_the_games_on_a_masked_map`), the bake of a small L-shaped test
   map, the tool's list merging and undo (done). A shot of the tool.
   Notes in `src/editor/CLAUDE.md` (the chunk list, the tool, the import), the
   terrain's format in `tools/bake`, README's bake commands. Plan deleted.

## Assumptions

- The tool goes into the map editor (it has the map, egui and the bake), not a web
  page; the greyed outside comes from our own Overpass overview (drawn in the map's
  style), not OSM's tile servers.
- Chunks stay 96 m; the grid is fixed by today's centre, and the centre never moves.
- Within 16 km of the centre (a 32 km square to grow in). Going further needs the
  world's origin to move with the car: a project of its own.
- Taking chunks away is allowed, anywhere (their OSM data stays in the map file,
  unused; adding them back brings them back as they were). Memory falls with the area
  taken away (every chunk is held at full detail); the file falls less for woods and
  fields, which are already stored coarsely (a quarter of the resolution), than for
  villages.
- Lidar only where there is a source (Bavaria, Saxony); a chunk elsewhere fails the
  bake with a clear message naming it.
- The web's download grows with the included area (~0.23 MB/km² compressed, ~1 MB/km²
  in memory); nothing caps it but the tool's estimate.
- Order (user's wish: choose the chunks while the rest is built): right after the map
  edge, before the gear throttle and the correction smoke. The tool comes first: step 5
  with Save only (the selection in `map/gerach.chunks`, the edge lines worked out in the
  tool from the selection), "Import and bake" greyed out ("comes with the chunked
  bake") and the 3D view's barricades for selected-but-unbaked chunks left out until
  then. Then steps 1–2, then 3–4 and the button, by subagents one after another. (Step 5 with Save only is done.)
