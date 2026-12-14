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
9. **Map data streaming on the web** (the user's request; measured in "Phase 9:
   measurements and proposal"). Before it, the web game downloaded the whole terrain
   file from the server over the game connection in pieces, cached it and parsed it
   whole into RAM; only the meshes streamed per chunk (`src/scenery.rs`). Now every
   game streams the map's layer and groups over HTTP (9.2). The 306 MB "general mesh
   slab" in the `visuals` skill's night.md is a sandbox artefact (Vulkan with WebGL 2's
   limits), not a sign the map must stream. In three steps (user's decision):
   1. **The memory diet** (done): the road grid as runs, heights as the file's
      centimetres at each chunk's own step, lakes' shore distances as bytes, the
      terrain's lists shared by clones (`terrain::Shared`), the scenery's per-chunk
      indexes smaller, the file inflated as it's read, the map image at 10 m; every
      answer the same (proved on Gerach); server and native gain too. The map's data in
      the running game about 820 → 380 MiB, the parse's peak 835 → 317 MiB; figures in
      "The map in memory" (`src/editor/NOTES-reference.md`, `map_memory`). **For 9.2**:
      a chunk's heights, classes and tint are already as the file has them per chunk
      (`Heights::Packed`), the road grid is per chunk (block) already.
   2. **Streaming the raw map data on the web** in groups of 4 × 4 chunks, served by
      nginx as static files under the map's fingerprint; each group carries the margin
      of what reaches in from its neighbours (roads, shapes, fences), so meshes have no
      seams and collisions match the server's; a small whole-map layer beside them. In
      three steps:
      - **9.2a, the data side** (done): `Terrain::split` (the server's `split DIR`), a
        streamed `Terrain` (`from_layer`, `add_groups`, `evict_group`) answering on the
        chunks here as the whole map, to the bit; see "Streaming the map" in
        `src/editor/CLAUDE.md`, sizes and memory in the reference's "The map in memory".
      - **9.2b, the whole-map consumers** (done): the layer's overview (map image and
        houses, tall things, churches, traffic lights, parking spots; supports' ground),
        everything made of the chunks here following `Terrain::revision`, made only with
        all it needs here (watched); parked cars in a grid of their own; see "Streaming
        the map" in `src/editor/CLAUDE.md`, costs in the reference's "The map in memory".
      - **9.2c-1, streaming end to end** (done): `MapIs` carries the server's
        `--map-url`; "Join server" and the web's "Join" say hello on no map and stream
        from it (`net::map_stream`: HTTP natively, `fetch` on the web, rings round the
        focus, batches on a thread natively, retries); the car placed and held only
        where the map round it is `settled`; the module splits the map at build time
        and nginx serves it under `/map/`; see "The server's map" and "The fetcher" in
        `src/net/CLAUDE.md`, deployment in its reference, costs in the editor
        reference's "The map in memory".
      - **9.2c-2, the game a pure client** (done): no `solo`, no `net::local`, no map
        built into any app but the tests (`Terrain::baked`; the server and editors read
        `assets/gerach.terrain`, `Terrain::load`), no map pieces over the game
        connection nor map cache; the game starts on `Terrain::empty` and a server
        without `--map-url` refuses it (`NO_MAP_URL`; `PROTOCOL` 218). Screenshots, the
        fake wheel and local play (`tools/dev/run-local.sh`) run a server of their own
        with a file server over its split map (`tools/dev/local-server.sh`, `--alone`);
        the shots stream round their places and cameras too (`map_stream::Lookouts`).
        See "Multiplayer" and "The server's map" in `src/net/CLAUDE.md`.

      **For 9.3** (what 9.2 leaves ready): one way onto the map in every build, through
      `net::map_stream` (a `Source` per file, natively `ureq` on a thread, on the web
      `fetch`; the batches go into a clone of the map with `Terrain::change_groups`,
      natively on a thread, on the web in the frame: the hitch the Worker takes away),
      then `stream::put_changed` on the main thread, the scenery following
      `Terrain::revision` and building chunk meshes per chunk on the main thread
      (`scenery.rs`). The Worker would take `Source::get` and the batch (fetch, read,
      `change_groups`) and the chunk meshes' arrays; the main thread keeps
      `put_changed` and wrapping the arrays as meshes. Nothing else in the game reads
      a whole map any more; native and web share the code, so the native tests
      (`net/tests/streaming.rs`) and the shots cover the logic.

      **For 9.2b / 9.2c** (what 9.2a leaves):
      - Ready: the files and their reading (never a panic), the streamed `Terrain` with
        its road grid and obstacles per group, `Terrain::settled` (where a car steps as
        the server's), `resident`, `chunk_resident`, `watch_missing`, `groups_near`,
        `group_chunks`, `groups_here`, `Terrain::id`. Native and server unchanged
        (obstacles and `ground_cost`'s sum the same as before, `chunk_build_costs` 8.1 ms).
      - **For 9.2c** (what 9.2b leaves): the game is a pure client now (see the
        decisions below), so 9.2c also removes `solo`, `net::local` and `BAKED` from the
        game and the start menu's "Play alone", writes the fetcher, makes `shot.sh` and
        the fake-wheel tool start a local server and a static file server before the
        game, and adds a dev run script. What to call, in order:
        - **Join**: on `MapIs`, fetch `folder(fingerprint)/LAYER`, then
          `map_file::Loaded::streamed(layer)` and `switch` to it (no road network; the
          scenery, map view, lights, tall things, wires, churches and parking spots come
          from the layer at once). Then fetch the groups round the spawn
          (`groups_near(spawn, ring)`, nearest first) and hand them over with
          `terrain::stream::change_groups(world, &files, &evict)` (several at once is
          one rebuild; it puts the parked cars back itself). Say hello again (or let
          the car be placed) only once `terrain.settled(spawn, radius)`.
        - **Driving**: each time the car (or camera) has moved on, `groups_near` round
          it with a margin: fetch the missing, then one `change_groups` with what came
          and what's beyond the eviction ring. Nothing else needs calling: the scenery,
          barricades, markers, event objects, tufts and parked cars follow
          `Terrain::revision`, chunks waiting for their neighbours build when those come.
        - **The car holds** (the prediction steps it not, the server's state taken as it
          comes) while `!settled(car, radius)`; never steps on `MISSING` ground.
        - **Rescue, watching another player, an event's start**: the server says where
          first; prefetch the groups round the target with `change_groups` before the
          camera moves, the car holding until `settled` there.
        - Costs per group: `change_groups` 40 ms natively, the scenery's parts 30 ms
          (on the frame after: `scenery::reload`), the rest a few ms: batch the groups.
        - Not done: the obstacles' grid still stretches between far groups (a prefetch
          far off); `from_layer`'s 146 MiB peak.
      - 9.2c (done in 9.2c-1): serve `DIR/<fingerprint>/` (`stream::folder`, `LAYER`, `group_file`) from
        the server's map (`server [--map file] split DIR` at deploy); the game reads
        `MapIs`'s fingerprint, fetches the layer, then groups by distance (`groups_near`)
        with `add_groups` (several at once is one rebuild); a car steps only where
        `settled(p, radius)` (else the prediction holds). Costs natively: `from_layer`
        0.6 s with a 146 MiB peak (`find_meetings`/`join_ends` over every road point: the
        layer could carry `meets` and `joins` instead), `add_group` 40 ms (wasm about
        twice: a frame's hitch; the obstacles' and road grid's rebuild is over every group
        here), so batch them and evict beyond the ring. The obstacles' grid is uniform
        over the boxes' extent: groups far apart (a prefetch at a far rescue) stretch it
        (10 MiB for one far group); a sparse grid would fix that if it matters.
   3. **A Web Worker** (the same wasm file, a second entry point, the compiled module
      passed to it) fetches the groups and builds the chunk meshes, handing them to the
      main thread as transferable buffers; the main thread only reads physics data near
      the car, wraps the arrays as Bevy meshes and uploads them.

   User's decisions: no persistent mesh cache; no cache code for the raw groups either
   (always fetched; plain HTTP cache headers from nginx are fine); the server keeps the
   whole map and stays authoritative. The game becomes a pure client in every build, the
   dev shell's included: no in-process server (playing alone, the `solo` feature,
   `net::local` go from the game) and no built-in map (`BAKED` compiled into no game
   build); every game loads the world one way, the layer and groups fetched over HTTP
   (nginx in production). Local play later comes from bundles shipping the server, a
   small web server and a launcher script starting both and the game pointed at
   localhost (the backlog). The tests keep their in-process server and players over the
   loopback link (test-only); the server and the editors keep the whole map; all else in
   the native game stays native (threads, the stock engine maps, storage). So the
   streamed paths are chosen by whether the map is streamed (`Terrain::is_streamed`,
   `Terrain::overview`), never by `target_arch = "wasm32"`.

## Phase 9: measurements and proposal

Measured natively (release-dev, ignored tests with a counting allocator; now kept as
`map_memory`, its latest figures in "The map in memory" in
`src/editor/NOTES-reference.md`) on the file of version 46. The browser couldn't be run here: wasm figures are
estimates from these.

**The file** (45.5 MiB compressed, 148 MiB inflated). By section, inflated → compressed
alone (zlib 8, as the bake):

| Section | Inflated | Compressed |
|---|---|---|
| Chunks (heights, classes; 12 334 of 48 × 48 cells of 2 m, 2 410 coarse) | 68.4 MiB | 17.6 MiB |
| Tint | 44.3 MiB | 13.4 MiB |
| Lakes | 9.7 MiB | 0.7 MiB |
| Roads (8 250) | 7.4 MiB | 3.5 MiB |
| Building shapes (7 557) | 7.8 MiB | 2.1 MiB |
| Fences (30 678) | 6.3 MiB | 5.2 MiB |
| Corners | 1.3 MiB | 1.1 MiB |
| Buildings, plants, things, drives, rails, widths, the rest | 2.9 MiB | 1.7 MiB |

Every chunk compressed alone (heights, classes, tint): 31.6 MiB together (1.7 % more than
as sections), median 2.9 KB a chunk, the largest 5.7 KB.

**Memory after the parse** (native heap; on wasm32 within a few % of it, as nearly all
of it is flat arrays of `f32`/`u32`/`u8`):

| What | Heap | After 9.1 |
|---|---|---|
| Chunks: heights at full detail as `f32` for every chunk (coarse ones too) | 113 MiB | 50 MiB |
| Chunks: classes 22, tint 44, splits 3 | 69 MiB | 69 MiB |
| Lakes | 26 MiB | 16 MiB |
| The road grid (`RoadGrid`, 25 M entries) | 192 MiB | 28 MiB |
| Roads 32, shapes 18, fences 10, corners 7, the rest 6 | 72 MiB | 73 MiB |
| **`Terrain` as parsed** | **475 MiB** (peak during the parse 835 MiB) | **238 MiB** (peak 317) |
| Obstacles (`obstacles::build`, 1.77 M boxes) | 94 MiB | 94 MiB (peak 124) |
| Road network (`Network::new`) | 11 MiB | 11 MiB |
| Scenery's `Parts::new` (a clone of the lists, per-chunk indexes) | 192 MiB (peak +347 MiB) | 25 MiB (peak +65) |
| Map view (M) image, 3744 × 3379 RGBA (`GroundImage`) | 48 MiB | 12 MiB (1872 × 1689) |
| **The map's data in the running game** | **about 820 MiB** | **about 380 MiB** |

On the web the wasm heap never shrinks, so its peak counts: the download (45.5 MiB, kept
until read) plus the parse's peak, or the map plus scenery's peak, about 0.9–1 GiB for
the map before Bevy, meshes and the allocator's slack: a tab of roughly 1.3–1.6 GiB
(estimate). wasm32 caps the heap at 4 GiB (desktop Chrome and Firefox allow that);
mobile browsers kill tabs far earlier (iOS Safari around 1–1.5 GB, Android Chrome
1–2 GB, by device), so the web game is fine on desktops and at risk on phones.

**Startup** (native, one thread): parse 2.55 s (inflating 0.38 s of it), obstacles 1.47 s,
network 0.26 s (`map_file`'s `load`: 4.3 s), scenery's `Parts::new` 2.0 s, the map image
0.49 s (over frames). Natively `load` runs on a thread. On the web there are no threads:
`load` holds the page up, and wasm is about 1.5–2.5× slower (the repo's rule of thumb,
`src/audio/NOTES-reference.md`; no wasm runtime in the dev shell to measure), so about
6–11 s frozen, plus 3–5 s for `Parts::new`. After 9.1: parse 1.54 s, obstacles 1.46 s,
network 0.28 s, `Parts::new` 0.56 s, the map image 0.2 s; a chunk's build 2–3 % slower
(`chunk_build_costs` 7.9 → 8.1 ms mean).

**First join's download** (47.7 MB): pieces of 256 KiB, a window of 4–16 asked
(`WINDOW`, `MOST_WINDOW`: up to 4 MiB in flight, enough at any usual round trip), the
server sending at most `RATE` (4 MiB/s) for all downloads together. So 11.4 s at best,
twice that with two players joining at once; at 25 Mbit/s 15 s, 10 Mbit/s 38 s, 5 Mbit/s
76 s, or the server's upload if that is less. Then it's cached in IndexedDB (the last
`KEPT`). The game took at most 64 MiB (`MOST_SIZE` in `map_file.rs`), the file at 71 % of
that; 192 MiB since 9.1.

**What needs the whole map on the client** (the server keeps the whole map in any
design):
- Whole: the road grid, obstacles (with the edge barricades and the parked cars,
  `traffic::parked`, which must agree with the server's), the road network (only for
  drawing traffic lights), every traffic light's head, the edge barricades' drawing,
  tall things and their far copies, power wires, the railway's timetables, scenery's
  `Parts::new` indexes, the map view (every pixel and road), the audio's places (churches,
  busy roads), the lantern list (searched whole each frame).
- Points anywhere: the shops' and events' markers, a running round's gates and lines,
  remote cars' ground (within `net::NEAR` of the car, or of a watched player), trains,
  the idle camera at the spawn.
- Near only: physics and the prediction's replay of our car, chunk meshes (to the view
  distance's reach, 400–660 m; `NEAR_RING` at once), crops' tufts, spray, wading, tire
  marks, ambience sampling, the shop we're at. Traffic isn't simulated on the client.
- (Playing alone ran the server in the game; it's gone: every game streams, 9.2c-2.)

### The first sketch of streaming

The user chose streaming (steps 9.2 and 9.3 above, whose decisions overrule this
sketch: no browser cache code, a Web Worker builds the meshes).

- **Layout** (file version 47): the bake writes, besides the one file (native, server),
  per-chunk records: heights, classes, tint, its lake, and the area things whose anchor
  is in it (buildings with shapes, fences cut at chunk sides, plants, things, drives,
  lanterns). Either a file per chunk group (e.g. 4 × 4 chunks, ~60 KB, 770 files) or one
  file with an index for HTTP range requests; groups of files are simpler to cache and
  serve (no range handling in the Cache API).
- **Whole-map layer**: header, layout, roads, corners, junction lines, rails, power,
  patches, churches and busy roads for the audio, a small map image (the land colours at
  10 m as PNG): about 5–7 MiB compressed.
- **Serving**: nginx static under a folder named by the map's fingerprint (immutable,
  `Cache-Control` a year), made by the deploy from the server's map (`nix/module.nix`'s
  `map`, else the package's Gerach); the server's `MapIs` already says which.
- **In memory**: groups within the view's reach plus a margin (about 800 m: ~220 chunks,
  ~15 MiB with their indexes instead of ~800), evicted beyond 1 km; obstacles and the
  road grid built per group as it comes.
- **Faster than chunks come**: a join waits for the ring around the spawn (~0.8 MB);
  rescue, watching, an event's start prefetch around the target before the camera moves
  (the server says where first); the ring's margin covers 70 m/s for several seconds. A
  chunk still missing under our car: the prediction holds (the server's state is taken
  as it comes), never a fall through the ground.
- **Native**: unchanged (every group resident from the built-in file).
- **Steps** (agent hours): bake's layout and per-group records 5; `Terrain` with
  resident groups (every query, `share_edges`, `find_splits`, the road grid and
  obstacles per group, parked cars) 10–14; the whole-map consumers above moved to the
  layer or per group (map view, barricades, lights, tall things, wires, railway, audio,
  lanterns, scenery's indexes) 10–14; the fetcher (HTTP, cache, priority by distance,
  prefetch, join waits) 6; nginx and the module 2; tests (streamed equals whole for
  physics and obstacles, damaged records) 5. About **40–45 h**.
- **Risks**: physics or obstacles differing at a group's edge from the server's (the
  prediction snaps); every `Terrain` user assuming all of it; parked cars' agreement;
  many seams to test; on the web a group's build still costs frame time.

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
