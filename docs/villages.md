# Plan: livelier villages (paths, sidewalks, houses, gardens)

The user's wish: make Gerach more engaging. The streets must be right; the houses only
need to look varied and lived in. Realism from photos isn't needed.

**User's decisions:**
- **No pedestrians**, ever.
- **Generated garden fences and hedges are allowed**, solid like the map's fences. This
  changes the old rule "fences: only what's in the map".
- **Dresden** stays a test and gimmick: it only gets what comes for free (paths,
  pedestrian areas).

## What the data has (counted in `map/gerach.osm` and in OSM for its bounds)

- **Ways a car doesn't use are in our file but never baked:** 183 footways, 379 paths,
  14 cycleways and 52 steps. `road_style` (`tools/bake/src/main.rs`) returns `None` for
  them. Dresden's footways and pedestrian areas are missing the same way.
- **Sidewalks are tags on the roads** (`sidewalk=both|left|right|no`, on 1159 ways in
  OSM), not separate ways (8). Cycle lanes and tracks are tags too (`cycleway*`, on 415
  roads), and 132 ways have `bicycle=designated`. Our one-time import dropped all of
  these tags (`KEEP` in `src/osm.rs`).
- **Buildings:** 8597. Only 44 have `roof:shape` and 521 have `building:levels`, so the
  variety has to come from rules.
- **No property lines** (OSM has no parcels here), so there are no back gardens.

## Assumptions

### 1. Tags back from OSM

- **New keys in `KEEP`:** `sidewalk`, `sidewalk:left|right|both`, `sidewalk:width`,
  `cycleway`, `cycleway:left|right|both`, `footway`, `bicycle`, `foot`, `segregated`,
  `roof:shape`, `roof:colour`, `building:colour`, `roof:levels`.
- **A new `bake retag MAP` command:**
  - It reads a fresh extract of the map's bounds (Overpass, or a file given) and adds
    the new keys to the elements of `map/gerach.osm` by OSM id.
  - It only *adds* keys that are missing. It never changes a value that's there, never
    touches an element the user deleted, and never adds elements (that's `import`).
  - It prints how many tags it added per key.
  - The re-tagged map is committed like any map edit.

### 2. Paths

- **What's baked:**
  - footways, cycleways, paths, bridleways and pedestrian streets (and Dresden's
    `area:highway=pedestrian`) become roads of a new kind, **paths**;
  - steps aren't baked;
  - `access=no` or `motor_vehicle=no` don't matter, since paths aren't for traffic
    anyway.
- **Widths and surfaces:**
  - cycleway 2.5 m, footway 2.0 m, path 1.5 m, pedestrian street 6 m;
  - a `width` tag wins;
  - surface by tag; untagged, a cycleway or footway is asphalt, a path is dirt
    (forest trails).
- **Driving on them:** a car can, as on any road (they're real surfaces). But they
  aren't roads for anything that looks for a road:
  - not in traffic's network;
  - not where R puts a car (`Terrain::drive_spot_along` and friends);
  - not in AI racing lines;
  - not where shops' markers snap.
  - The map (M) draws them thin and light.
- **The rest of the bake:** paths are profiled, cut and cleared off buildings like roads
  (narrow, so few conflicts). Trees keep off them. Bake time is measured before and
  after (Gerach ~20 s now).

### 3. Sidewalks and kerbs

- **Where:** a road tagged `sidewalk=*` gets a sidewalk strip on that side, 1.5 m wide
  (`sidewalk:width` wins), paved (concrete slabs, `Surface` of its own or cobbles' grip).
  `cycleway=track` adds a 1.8 m red asphalt strip beside the sidewalk (or alone).
  `cycleway=lane` gets a painted line if the road has markings, else nothing (backlog).
- **Kerbs:** 10 cm high with a 3 cm bevel at the road's edge, real in the physics
  (`Terrain::ground` gives the sidewalk's height).
  - Mounting one at an angle is a felt bump, not a launch.
  - Driving along with two wheels up is fine.
  - Tests in `src/sim/` hold this (a slow climb, 30 km/h at 20°, no wheel stuck).
- **Lowered kerbs** where a driveway (`service=driveway`) or another road meets the
  sidewalk: a flush ramp 3 m wide. At junctions the sidewalk follows the curbed corner
  (`corners.rs`).
- **Too tight:** where a sidewalk would hit a building (`clearance.rs`), it narrows to
  0.8 m, then stops, and the conflicts file lists it. Roads aren't moved further for
  sidewalks.
- **In the bake:** sidewalks are part of the road's cross-section (`roads.rs`), cut and
  drawn with the road's ribbon (`src/terrain/cut.rs`, `RoadRibbons`).
  - The terrain file's format changes (version bump).
  - The editor shows sidewalks; the `sidewalk` tag is editable there like other road
    tags.

### 4. Houses with character (game side, `src/buildings.rs`)

- **Fixed per building:** every choice is hashed from the OSM id, so a house looks the
  same every time and on every machine. Collision stays the box per outline it is now.
- **Roofs:**
  - `roof:shape` where tagged;
  - else gable on most;
  - hip on square-ish footprints (about 25 %);
  - half-hip on some (about 15 %);
  - flat on small sheds and garages;
  - mansard on a few large old ones;
  - pitch 35–50°.
- **Roof colours:** clay reds, browns, anthracite and a few dark greens (`roof:colour`
  wins). Chimneys on most houses, and dormers on large roofs.
- **Walls:**
  - whites, creams, pastels (ochre, pale yellow, light green, salmon), sandstone and
    grey render (`building:colour` wins);
  - **half-timbering** on about 15 % of the houses in a village's old core (dark beams as
    a pattern over a light infill), the core being the buildings nearest the village's
    church or centre.
- **Windows and doors:** windows in rows per floor, a door on the side facing the
  nearest road, and window boxes and shutters on some.
- **Floors:** `building:levels` where tagged, else 1–2 by footprint area (3 in town
  blocks), plus attic windows on the gable.
- **Kinds by `building`:**
  - garage(s): low, flat roof, wide doors;
  - barn and farm auxiliary: tall, wooden boards, big doors, red or grey;
  - shed: small, wooden;
  - church: nave and tower with a spire or onion dome, the village's landmark;
  - school, commercial, industrial: plainer and bigger.
- **Two levels of detail:**
  - **Simple** has the outline, floors, roof shape and colours, wall colour, and the
    kinds' shapes (a church's tower, a barn's height): about 30–60 triangles a house,
    near today's.
  - **Detailed** adds windows, doors, shutters and window boxes, chimneys, dormers,
    half-timbering beams and gutters: about 400–800 triangles a house, all flat
    vertex-coloured pieces (no textures, as everything else).
  - A graphics setting, **"Buildings: Simple / Detailed"**: the web's default is
    Simple, native's Detailed.
  - On Detailed, a chunk's houses are detailed within about 150 m of the camera and
    simple beyond: two meshes per chunk, switched with Bevy's `VisibilityRange`
    (dithered crossfade, no popping).
  - On Simple, the detailed meshes are never built, so loading a chunk costs no more
    than now.
- **Cost:** meshes merged per chunk as now. Triangles are counted for both levels
  against today's, and the frame time on the web is checked in a village on Simple
  (it must stay smooth there, see the showroom bug).

### 5. Front gardens (bake, `tools/bake/src/fences.rs`)

- **The strip:** between a house's road-facing side and the road (or its sidewalk),
  when it is 1.5–15 m deep.
- **Its edge:** a low fence (wooden picket, metal, a low wall) or a hedge, along the
  sidewalk or road edge, 0.5 m off it like map fences.
  - Gaps at driveways and paths reaching the house, and a gate in front of the door.
  - Not where the map already has a `barrier`.
- **Inside:** lawn (a ground tint), a bush or two, sometimes a small tree.
- **Between neighbours:** a hedge or fence on the gap between two houses closer than
  8 m, from the front strip back to the houses' rear line.
- **Solid** like the map's fences (user's decision), in the same obstacle grid. They
  never block a road, a path or a driveway.
- **Stays in the bake** (deterministic, BTreeMaps), so the server and every game agree.
  A building tagged `garden=no` gets none (for spots that look wrong).
- **Farms** (barn or farm buildings on the plot) get a yard instead: gravel ground, no
  fence on the road side.

## Phases

1. **Tags:** `KEEP` and `bake retag`; Gerach re-tagged and committed (the added counts in
   the commit message).
2. **Paths** (Gerach and Dresden): baking, the exclusions (traffic, R, AI, markers), the
   map's drawing, bake time. Shots of a cycleway between villages and a forest path.
3. **Sidewalks and kerbs:** the cross-section, lowered kerbs, the physics tests, the
   editor. Shots of a village street.
4. **Houses:** roofs, walls, half-timbering, windows and doors, kinds, churches. Shots
   before and after of three villages, the web's frame time.
5. **Gardens:** front strips, hedges between neighbours, farmyards. Shots.
6. **Notes and backlog, plan deleted:**
   - "Map editing" for paths, sidewalks and gardens;
   - the fence rule changed to the user's new decision;
   - "No pedestrians, ever" (user's decision) where it belongs.

## Not in this plan (backlog)

- Cycle lanes painted on the road (if there are no road markings yet), back gardens,
  street furniture (lamp posts, benches, bins, post boxes), parked cars in villages.
- Steps as geometry.
