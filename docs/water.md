# Plan: nicer water

The user's wish: nicer water on the existing maps. Decisions taken with the user:
- the bed is carved into the ground and a separate water surface drawn on top (not a
  post-processing effect);
- **shallow and drivable** (user's decision): a car slows hard and throws spray but always
  gets through; nobody gets stuck;
- built in one go from this plan, commits on main, the user looks in the morning.

## Today

- Waterways (`RoadKind::Water`, baked from `waterway=*` with a width per kind,
  `tools/bake/src/main.rs` `road_kind`) are ribbons drawn `WATER_LIFT` (5 cm) over the
  land (`terrain.rs`, `Strip`), flat colour `RoadKind::color`. Cars drive on the land
  under them, `Surface::Water` (grip 0.3, rolling ×15), spray in `spray.rs`.
- Lakes, ponds, basins, reservoirs are land cells of `class::WATER` (9): only a ground
  colour, the land's own (not flat) height, `Surface::Water`.

## Plan

1. **Bake: beds and levels** (terrain file v23).
   - A waterway's surface is where the land is today along its centre line (smoothed so
     it never runs uphill along the way); its bed is carved below that: depth from its
     width, 0.25 m for a ditch up to `MAX_DEPTH` 0.5 m for a river, sloping to 0 at the
     banks over the outer quarter of each side so cars drive in and out.
   - A lake (a connected area of water cells) gets one flat level: the lowest of its
     shore's land heights; the land inside is lowered to the bed, from 0 at the shore down
     to 0.5 m about 4 m in. Very large or steep ones (DEM noise) may need their shore
     land pulled down to the level; the agent decides and states it.
   - The bed never goes under a road, bridge pier or building: roads crossing a stream
     without a bridge stay fords at the road's height (roads outrank water as now).
   - What a game needs to draw the surface goes into the file: waterway surface heights
     (per point) and lake outlines with their level, plus a per-vertex "how far from the
     shore" (or depth for looks) so the shader can tint the middle darker than 0.5 m
     alone would.
   - Gerach and Dresden both re-baked; bake time kept in check (state the numbers).
2. **Physics: wading.** The ground in water is the bed (cars sink in up to 0.5 m). A
   drag on the body from how deep each wheel stands in water and the speed (quadratic,
   plus some on the wheels' rolling), tuned so at 0.5 m a car slows from 50 km/h to a
   crawl within a couple of car lengths but always pulls through in first; shallow
   ditches only a little. No new state (worked out from position and terrain), so no
   `snapshot!` entry; if any is needed it goes in the list. Engine never drowns, no
   stalls. The AI and traffic lines don't cross water today; keep it that way (check).
   Spray from a wading car thicker with depth (`spray.rs`).
3. **The water surface and its shader.**
   - Its own meshes per chunk, as the roads' are: waterways as ribbons at their surface
     heights (reaching a little into the banks, so no gaps at the edge), lakes as their
     outlines' polygons at their level. The old ribbon colour goes; the map (M) keeps
     drawing water blue as now.
   - A custom material (works on WebGL2: no depth prepass, no SSR needed): moving ripples
     from a few layers of procedural normals (flowing along a river's direction, still on
     lakes, a breeze), the sky reflected by Fresnel (much more at low angles, from the sky
     dome's colours and the time of day, `sky.rs`/`grade.rs`), the sun's glint, colour
     from shallow (the bed showing through, greenish-brown) to deep (dark blue-green) by
     the baked depth/shore distance, a soft lighter band at the shore. Dark at night like
     the rest (`grade::Darkness`), no lamp reflections needed.
   - Graphics settings (see the `visuals` skill): Detailed has every layer and the glint;
     Simple (the web's default) fewer ripple layers, no glint, still the Fresnel and the
     depth tint. Bloom and the grade as they are.
4. **Shots and notes.** A "Water" recipe in the screenshots skill: a Gerach stream through
   a village, a pond, the largest lake, the Elbe in Dresden; day, low sun, night; Simple and
   Detailed; a car wading. Before/after shots. Notes into the terrain/visuals notes, open
   items into the backlog, this plan deleted.

## Assumptions

- Max depth 0.5 m everywhere a car can reach; "deep" only in looks (tint by distance from
  the shore).
- No waves moving geometry, no boats, no splashes rings, no reflections of cars or trees
  (only the sky).
- Waterfalls and weirs: a waterway's surface steps down where its smoothed height must;
  no special drawing.
- Waterway tunnels (culverts) stay left out, as now.
- Terrain file version bump; `PROTOCOL` only if a message changes (the ground under a car
  changes for server and game alike, so both update together anyway).
