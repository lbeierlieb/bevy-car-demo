# Plan: a more detailed world

Make the map more immersive with what's really there: small and tall objects, power
lines, pitches and cemeteries, solar parks from OpenStreetMap; real trees, hedges,
buildings and ground from the Bavarian survey data. Phases run one after another, each
by an agent of its own; a phase done moves what's worth knowing into the topic notes
and is marked done here. The plan is deleted when all are done (open ends to the
backlog).

## Decisions for every phase

- Everything comes from the map and is baked into the terrain file (user's decision):
  server and game agree; solid things go into `obstacles::build`.
- Solid (user's decision): pylons, transformer stations, turbine and mast bases,
  crosses, shrines, bus shelters and sign poles, goals, gravestones, hunting stands. Not
  solid: wires, pitch lines, solar panels' tops (their posts are solid).
- The keep-outs apply (roads, drives, races' grids and checkpoints); a mapped object on a
  road moves to the verge. If an AI or event test fails over a new object, fix the
  keep-outs, never the test (user's decision).
- Objects are drawn in code as `src/things.rs` does, on both building detail levels
  (user's decision).
- Survey data (Bayerische Vermessungsverwaltung, CC BY 4.0) only ever feeds the bake,
  boiled down once per tile into small cached products so the bake stays within its
  memory; the game never downloads it (user's decision).
- No limit on the terrain file's or the web download's size (user's decision).
- The phases go in the order listed (user's decision).

## Read first (every phase)

- "Map editing" in `src/editor/CLAUDE.md` and its mapping guide in
  `src/editor/NOTES-reference.md` (which tags the bake reads, `bake detail`, the survey
  tiles), `src/osm.rs` (`KEEP`), `src/terrain/format.rs` (what the bake and the game
  share).
- The garden things as the model for objects: `tools/bake/src/things.rs` and
  `src/things.rs` (format, keep-outs, drawing, solid boxes), street lanterns
  (`tools/bake/src/lanterns.rs`, `src/lanterns.rs`).
- Re-bake Gerach after a bake change and commit `assets/gerach.terrain`; compare a
  refactor's output with a bake of the code before it, not with the asset.

## Phases

0. **Plumbing** (done). OSM's objects of the new kinds in `map/gerach.osm` (`bake
   detail`; the keys in `KEEP`, each in the mapping guide), the survey tile fetcher
   (`bake tiles`, `bake fetch`), the attribution in the README.
1. **Small objects from OSM** (done): wayside crosses, shrines, memorials, bus stops,
   hunting stands; see "Objects by the way" in `src/editor/CLAUDE.md` and the mapping
   guide. **What later phases reuse**: the one things list in the terrain file (kind,
   variant, x, z, angle, height per thing; `format::thing`). A new kind is a number at
   the end of `format::thing` with its line in `BOX`, `REACH` and `VARIANTS` (the
   height is per thing, up to `TALLEST`), placed in the bake with `wayside::Placer`
   (`place` takes the object's pieces: keep-outs, the move to a verge, the conflicts),
   drawn in `src/things/` (a module per phase beside `wayside.rs`, dispatched in
   `things::draw`, its shadow in `things::casts`); solid by its `BOX` with no more
   code. The file's layout doesn't change, so a new kind needs no version bump.
2. **Tall things** (done): masts, towers, flagpoles, transformer stations (kiosks, old
   towers, a substation's fenced yard), the power's mapped buildings drawn as theirs,
   the wind turbine kind (none placed: the only one is north of the chunks); see "Tall
   things" in `src/editor/CLAUDE.md`, the mapping guide, and the `visuals` skill (far
   copies, aviation lights). **What later phases reuse**: `src/things/tall.rs`' far
   copies (anything from `FAR` tall is seen past its chunk; phase 3's lattice towers
   are) and its one aviation lights mesh; a yard's fence is a fence the bake makes
   (`tall::Tall::fences`, into the generated fences before the gaps are cut).
3. **Power lines** (done): lattice towers, poles and A-frames turned across their line,
   insulators, sagging wires, a corridor through the woods; lines run on past the map's
   edge (supports beyond the chunks drawn, not solid); see "Power lines" in
   `src/editor/CLAUDE.md`, the mapping guide and the `visuals` skill (the wires).
   **What later phases reuse**: `Facing::Fixed` (an object turned its own way by a
   road too), `Placer::search` (how far an object moves in the open), a far copy seen
   near too (`FarCopy::near`, for what stands off the map), a list of its own in the
   terrain file beside the things (`Terrain::power`, file version 41; the game still
   reads 40).
4. **Sport pitches and cemeteries** (done): pitches' ground, lines, goals, nets, hoops
   and floodlight masts, running tracks' lanes; cemeteries as a land use class, gravel
   paths, graves in hashed rows, thuja columns and old trees; see "Sport pitches" and
   "Cemeteries" in `src/editor/CLAUDE.md` and the mapping guide. **What later phases
   reuse**: patches of ground of their own (`Terrain::patches`, file version 42: cut
   into the terrain like parking lots, a surface each, `format::pitch`), paint on the
   ground's triangles (`Terrain::drape`), `Placer::why_not_among` and `Placer::reserve`
   (objects in rows, room kept for trees), a things kind drawn into the `Small` layer
   (`Things::mesh`'s `low`).
5. **Solar parks** (done): tables in rows facing true south (mapped panel rows as
   mapped), the parks' meadow, mesh fences and kiosks; rooftop panels where mapped (5 on
   Gerach: its panels are mapped as rows in parks, not on roofs); see "Solar parks" in
   `src/editor/CLAUDE.md`, the mapping guide and the `visuals` skill. **What later
   phases reuse**: a thing's length by its variant (`format::thing::half`), long things
   measured from their box (`Placer::why_not_among`), true south (`solar::south`), the
   terrain file's roof list (`Building::solar`, file version 43). **For phase 7**: the
   rooftop panels are laid on the roof `House::roof` builds (`House::sun_face`,
   `House::solar`, beside it in `src/buildings.rs`): an LoD2 roof must give them its
   faces.
6. **Real trees and hedges** (done): every tree, bush and hedge outside forest and
   scrub from the surface model over the ground (DOM20 − DGM1), boiled down once per
   tile into a cached product (`canopy.rs`), placed with the keep-outs (`country.rs`);
   the generated rows, avenues, banks, orchards, field hedges and garden trees are gone;
   see "The open country" in `src/editor/CLAUDE.md`. **What later phases reuse**: a
   plant's crown radius and a fence's thickness in the terrain file (file version 44,
   `Plant::crown`, `Fence::width`), the boil-down's per-tile cache keyed by its version
   and the houses on the tile (`canopy::key`), a GeoTIFF's floats (`canopy::floats`).
   **For phase 7**: the boil-down masks the map's houses only; LoD2's footprints would
   also mask the sheds and halls the map lacks (now left out as planes when smooth
   enough). **For phase 8**: the photo's colour can tell conifers from broadleaves
   better than the top's shape (`country::CONIFER_DROP`) and mark dead or bare trees.
7. **LoD2 buildings** (done): the survey's shapes matched to OSM outlines by overlap,
   real walls and roof faces, the details on any wall's polygon, collision as boxes
   covering the footprint; unmatched houses keep the fitted box; see "Buildings' real
   shapes" in `src/editor/CLAUDE.md`, the reference's "The survey's buildings" and the
   `visuals` skill's night.md ("Houses"). **What later phases reuse**: a 2 km tile's
   boil-down (`lod2.rs`, CityGML with `quick-xml`), a footprint covered by boxes
   (`buildings::cover`), the survey's footprints in the canopy's mask. **For phase 8**:
   every survey footprint (matched or not) is in the bake (`shapes::shapes`' second
   value and the shapes' parts): the photo's roofs can be masked with them, and a roof's
   colour could come from the photo (OSM's `roof:colour` stays in charge).
8. **Ground from aerial photos** (done): the DOP40 boiled down per tile (`photo.rs`),
   farmland polygons split into the photo's strips, each its field class from its
   colour (`strips.rs`), a subtle per-cell tint of the class colour (`ground.rs`, file
   version 46, `mesh::tinted`; `CAR_SIM_TINT=off` to compare); tracks across fields left
   to the tint, meadows that look ploughed marked in the conflicts file; see "Fields" in
   `src/editor/CLAUDE.md`, the reference's "The aerial photo" and the `visuals` skill
   ("The ground's colours and tint"). **For phase 9**: the tint is two bytes per cell of
   every chunk (`Chunk::tint`), per chunk like the classes.
9. **Map data streaming on the web** (queued last, the user's request). Today the web
   game has no map built in: it downloads the whole terrain file from the server over
   the game connection in pieces (`ToServer::MapPiece`, `src/net/map_file.rs`), caches
   it and parses it whole into RAM; only the meshes stream per chunk
   (`src/scenery.rs`). After phase 8 the file is 45.5 MiB compressed (148 MiB
   inflated; 32.1 MiB before phase 8, the tint 44 MiB raw of it). First measure (the
   wasm heap after the parse, the first join's download time); then, if worth
   it, serve the map per chunk over HTTP (e.g. the server's nginx), cache it in the
   browser's persistent storage, keep only chunks near the player in memory, with a
   small whole-map layer for what needs all of it (the map (M), rescue, the edges). The
   306 MB "general mesh slab" in the `visuals` skill's night.md is a sandbox artefact
   (Vulkan with WebGL 2's limits), not a sign the map must stream.

## What's in the data

In `map/gerach.osm` after phase 0 (within the import boxes, roughly the map; lines and
their towers run on past it): 7 high-voltage lines (6 leave the map) with about 70 towers
on the map, 35 minor lines (11 leave it) with about 280 poles, 50 substations (most of
them small transformer stations), 9 plants, about 380 generators (solar panel rows
mapped one by one in parks, only 5 on roofs); 103 wayside crosses, 29 shrines and 4 tree
shrines, 49 memorials; 113 bus stop nodes, only 5 of them on a road (the rest stand
beside it, most also tagged as platforms); 29 shelters; 118 hunting stands; 5 masts, 9
towers; 65 pitches and 8 tracks with `sport`; 20 cemeteries.
- The only wind turbine near (`generator:source=wind`, a 5.5 MW Enercon of 2025, OSM
  node 12660891537 at 50.1051, 10.8351) stands about 1.5 km north of the map's chunks,
  so it is not in the map file; three older ones nearby are disused. Phase 2 placed
  none (the backlog); `height:hub` is kept since, for when its chunks are added.

Survey tiles (named by their south-west corner in UTM kilometres, zone 32): DGM1,
DOP40 (about 17 MB a tile) and DOM20 (about 43 MB) 1 km; LoD2 CityGML 2 km at even
kilometres (about 7.5 MB). The map needs 171 tiles of 1 km. `bake fetch` takes them
into `tools/bake/cache`.
