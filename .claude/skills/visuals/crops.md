# Visuals: Crops

Part of the `visuals` skill (`SKILL.md` there has what applies to all of it).

## Crops (`src/crops.rs`, `src/shaders/crop.wesl`)

Only seen: cars drive through as over any field (`Surface::Field`), nothing is
flattened or sent. `CropsPlugin` is added by `SceneryPlugin` (the editors have it, at
the nicest). Setting: `Graphics::crops` (`graphics::Crops`: off, the canopy, canopy and
tufts).

- What grows: `crops::CROPS`, one kind per land class (ripe grain, green crop; see "Map
  editing"'s "Fields"). No seasons.
- The canopy (`crops::canopy`, per chunk in `scenery::build_chunk`, its own entity,
  `NotShadowCaster`, receives shadows): a surface at the crop's height over
  `Terrain::drawn_land` (the ground as the chunk's mesh draws it, coarse chunks too),
  sloping down at every edge (`edge`) over a shoulder ring to a foot a little in the
  ground (no gap on slopes), with a fringe of stems along every edge (`fringe`, in the
  canopy mesh, so at all distances and on the web's canopy). The fringe's triangles
  point down and are wide at the top, so the tips break the edge's silhouette (pointing
  up they're hairs on the slope).
- The outline: marching squares over a grid at the ground cells' middles (`Samples`),
  the whole map on one grid so chunks join (`Outline`). A point's value is its crop
  smoothed over its neighbours, less `INSET` and `SLOPE`; in coarse chunks smoothed
  wider (`COARSE_SMOOTHING`) so the blocks' stairs come out as a line. Then
  `Outline::straighten` chains the crossings into edges, cut at anchors (crossings on
  the chunk's border, so both chunks agree), and simplifies each run (`STRAIGHT`), so an
  edge is a run of straight lines.
- Near roads (tracks, paths, sidewalks, streams' beds; not bridges) a field reaching
  within `BRIDGE` of an edge (`Terrain::road_edge`) ends along it, its foot `VERGE` out,
  wherever its cells end; straightening never brings the canopy nearer than `KEEP_OFF`.
- Invariants of the outline:
  - `INSET + SLOPE` must not be a multiple of 0.25 m: the smoothed values are, and a
    point's value next to 0 gives sliver triangles.
  - A crossing is always found from the inside corner out (the edge's push `Samples::out`
    likewise), so neighbouring squares and chunks get the same point to the bit (no
    cracks; the closed-edge test needs it).
  - `INSET` keeps a ripe and a green field side by side apart (no z-fighting).
- `CropMesh` keeps each triangle's `Part` (top, edge, fringe, tuft; not drawn) for tests
  and counts.
- The ground follows the crop, not the cells, wherever the canopy is drawn: the chunk's
  ground is built with the crop classes as grass (`land_color`'s `crops`; the map's
  `ground_color` keeps the fields' colours), then `crops::soil` cuts every ground
  triangle the crops' feet cross along them (neighbours split at the same point) and
  colours what's inside a foot (`Foot`) the crop's `stem`. The outlines are the canopy's
  own, kept in `Scenery`'s `crops::Outlines` for the chunks within the unload distance (a
  chunk's ground looks into its neighbours'), cleared on a reload or a change of setting
  (which rebuilds every chunk, so "Off" shows the cells' colours again).
- Tufts (`crops::tufts`, `stream_tufts`): tiles of `TILE` near the camera on a jittered
  grid hashed from the world grid (the same wherever built), only where the straightened
  canopy covers the point (`Outline::inside`). The shader folds a tip down into the
  canopy towards the ring's end, so nothing pops. No shadows; rebuilt on
  `scenery::Reload`.
  - The ring follows the camera's speed (`TuftRing`, smoothed over `SPEED_SETTLES`, a
    move over `JUMP` in a frame a cut, not speed): all of `TUFT_FADE` up to the first of
    `TUFT_SPEEDS`, none from the second (user's decision: at speed nobody looks at the
    tufts), the shader's fold shrinking with it (`TuftRing::fade`); never the same two
    values (the shader's `smoothstep`). The shader's share is told with the gust and
    eased as it is (`Rolling::share`, `TuftRing::shown`, a little behind), so tiles are
    kept out to the larger of the two (`TuftRing::reach`): none is dropped while still
    shown. Tiles beyond the ring's end and a tile go.
  - Made by the chunks' builder (`TuftBuilder` in `scenery::worker`'s `Builder`, the
    same messages natively and on the web): the main thread only asks
    (`ToWorker::Tufts`, the tiles wanted nearest first, the list replacing the one
    before, sent only when the wanted set changed) and spawns what comes back
    (`TuftMade`, a tile's mesh through `arrays`, to the bit) within `TUFT_BUDGET`. It
    never waits (user's decision: a tile missing is fine). The builder keeps the tiles
    in a queue of their own, a piece (an outline a tile looks into, or the tile) at a time
    only when nothing else is asked, so tufts never delay chunks or collision boxes;
    it keeps its own outlines for them (only those made with every chunk round them
    here, `Outlines::keep_whole`), within `OUTLINES_KEPT` of the camera. A reply is
    taken only for the main thread's map at the same revision and generation (a reload
    or the setting turned off starts another); else the tile is asked again. Without a
    builder (the web without a Worker) there are no tufts.
  - On a streamed map a tile whose ground was missing waits for a group to come within
    `waits_for`, and a tile built is dropped when one goes there:
    `tufts_follow_the_groups_as_built_all_at_once` (also: the builder's tiles are those
    `tufts` makes on the map read whole, to the bit), `the_tufts_ring_is_empty_at_speed`.
- `crops::CropMaterial` (`StandardMaterial` extended by `CropLook`, `Vec4`s at binding
  100, cull none; the same file for the prepass) moves vertices only. UV0 = (bend share,
  crop height): 0 at the edge's foot and a stem's root, 1 on the canopy, more up a tuft.
  Two wave trains roll downwind (`WAVELENGTHS`). Never written every frame (see "Trees
  in the wind" in `SKILL.md`): the gust is told every `wind::TOLD_EVERY` with the trees'
  (`wind::Told`), and with it the phases where it starts (`crops::Rolling`, wrapped to
  0..1); the shader rolls them on by bevy's `globals.time` at the speed of the gust as
  it eases (an integral, `Rolling::rolled` its twin on the CPU), so it never sees a big
  phase; the world position is fine to feed a wave that long. The colour is shaded by
  the wave (`SHEEN`), which is what makes the waves show. The camera's place (the
  tufts' fold) is the view's (`view.world_position`; crops cast no shadows, so every
  view drawing them is the camera's).
- Within WebGL 2's limits (`WGPU_SETTINGS_PRIO=webgl2`; the prepass's own `globals` never tried
  under WebGL 2, the backlog). Costs: `crop_costs`
  (ignored) prints the triangles and build times of the fullest chunk; on lavapipe every
  triangle counts, so more shoulder rings or denser stems show in the frame time.
- Shots: "Crops" in the `screenshots` skill's `recipes.md`.
