# Visuals: Crops

Part of the `visuals` skill (`SKILL.md` there has what applies to all of it).

## Crops (`src/crops.rs`, `src/shaders/crop.wesl`)

Only seen: cars drive through as over any field (`Surface::Field`), nothing is
flattened or sent. `CropsPlugin` is added by `SceneryPlugin` (the editors have it, at
the nicest).
- What grows: `crops::CROPS`, ripe grain on land class 2 (0.9 m, golden, a little lighter
  than its ground) and green crop on 5 (0.6 m); stubble (3), ploughed (4) and everything
  else none (see "Map editing"'s "Fields"). One kind per class; no seasons.
- The canopy (`crops::canopy`, per chunk in `scenery::build_chunk`, its own entity,
  `NotShadowCaster`, receives shadows): a surface at the crop's height over
  `Terrain::drawn_land` (the ground as the chunk's mesh draws it, coarse chunks too),
  sloping down at every edge (`edge`): from the canopy's edge out over `SLOPE` 0.45 m,
  one shoulder ring (`SHOULDER`: 0.3 of the way out at 0.85 of the height), to a foot
  `FOOT_BELOW` 0.1 m in the ground (no gap on slopes), each vertex pushed out along the
  way the crop ends there (`Samples::out`, central differences of the values, lerped
  from the inside corner out like the crossing, so neighbouring squares and chunks
  agree). Its colour goes from the crop's top to `Crop::stem` (dark soil and shade,
  `EDGE_SHADE`), its normals tip outward down the rings (`EDGE_TILT`), its bend share is
  1 at the top, the ring's height share on the shoulder and 0 at the foot. Along every
  stretch of edge a fringe of stems (`fringe`, in the canopy mesh, so at all distances
  and on the web's "Canopy"): one triangle every `FRINGE_SPACING` 0.3 m on average
  (count and places hashed from the stretch's ends), its point in the ground
  (`FRINGE_BELOW` 0.05 m) `FRINGE_ROOT` 0.7 of the way down the slope, widening to an
  ear up to `FRINGE_WIDTH` 7 cm wide at 0.85–1.3 of the crop's height, leaning out up to
  `FRINGE_LEAN` 0.3 m and along the edge up to half that; root `Crop::stem`, tip the ear's
  colour; bend 0 at the root. Pointed down and wide at the top, so the tips break the
  edge's silhouette (pointing up they were hairs on the slope). Marching squares over a
  grid at the 2 m cells' middles (`Samples`), the whole map on one grid so chunks join,
  each chunk the squares from its first middle to the next chunk's (`Outline`). A
  point's value: its crop smoothed 1-2-1 over its neighbours (in a coarse chunk, by the
  chunk the point is in, the share in a box `COARSE_SMOOTHING` 4 points round, so the
  8 m blocks' stairs come out as a line), scaled to about metres, less `INSET` 0.1 m (a
  ripe and a green field side by side keep their edges 0.2 m apart: no z-fighting), less
  `SLOPE` (the canopy's edge is that far in; the foot lands about where the crop ends).
  Near roads (tracks, paths, sidewalks, streams' beds; not bridges): a point within
  `BRIDGE` 5 m of an edge (`Terrain::road_edge`, which looks up to 6 m) without a crop
  takes the class `BRIDGE` out from it, and the value is at most the clearance less
  `VERGE` 1.5 m and `SLOPE` (all round in crop there: just that), so a field reaching
  within 5 m of a road ends along it, its foot `VERGE` out, wherever its cells end.
  `INSET + SLOPE` must not be a multiple of 0.25 m: the smoothed values are, and a
  point's value next to 0 gives sliver triangles (0.4 + 0.1 did). A crossing is always
  found from the inside corner out, so neighbouring squares get the same point to the
  bit (no cracks; the closed-edge test needs it). Then `Outline::straighten`: per crop
  the crossings are chained into edges through the chunk, cut at anchors (crossings on
  the chunk's border, so both chunks agree; those between two road-driven points, the
  verge being smooth already), each run simplified (Douglas–Peucker, `STRAIGHT` 1.5 m,
  3 m in coarse chunks; a loop inside the chunk anchored at its first point and the one
  farthest from it), and each crossing between two points kept slides along its square's
  side onto the line between them (clamped to 0.02–0.98 of the side and to where the
  canopy would come nearer a road than `KEEP_OFF` + `INSET` + `SLOPE`), the crop ending
  square to the line. So an edge is a run of straight lines, kinked a little at chunk
  borders, and a wobble wider than a cell's side stays. `CropMesh` keeps each
  triangle's `Part` (top, edge, fringe, tuft; not drawn) for tests and counts.
- The ground follows the crop, not the cells, wherever the canopy is drawn: the chunk's
  ground is built with classes 2 and 5 as grass (`land_color`'s `crops`; the map's
  `ground_color` keeps the fields' colours), then `crops::soil` cuts every ground
  triangle the crops' feet cross along them (where each triangle side from inside to
  outside leaves the last foot it crosses, so neighbours split at the same point) and
  colours what's inside a foot (the canopy and the band under its slope, `Foot`) the
  crop's `stem`, so the edge's foot runs into the soil and the verge is grass right up to
  it. The outlines are the canopy's own, kept in `Scenery`'s `crops::Outlines` for the
  chunks within the unload distance (a chunk's ground looks into its neighbours'; the
  canopy reuses them), cleared on a reload or a change of setting (which rebuilds
  every chunk, so "Off" shows the cells' colours again). Cost: ~0.7 ms a chunk with its
  outlines kept (~5 ms if all nine are made anew), up to ~620 ground triangles more.
- Cost: at most 7671 triangles a chunk (96 m chunks; 4790 top, 1156 edge, 1725 fringe;
  with the old vertical skirt 5400), 8.2 M in all over 2986 chunks with crops, ~0.7 ms
  a chunk (up to ~3.4 ms seen; `crop_costs`, ignored, prints the parts of the fullest).
  Two shoulder rings and a stem every 0.2 m (9240 at most) cost the canopy +12 % of a
  lavapipe frame instead of +8 %.
- Tufts (`crops::tufts`, `stream_tufts`, setting "Canopy and tufts"): tiles of `TILE`
  16 m within `TUFT_FADE` 40 m of the camera (dropped beyond 56 m), built nearest first
  within 2 ms a frame, each `TUFTS` 5 per m² on a jittered grid (hashed from the world
  grid: the same wherever built) where the straightened canopy covers the point and
  `TUFT_IN` 0.25 m round it (`Outline::inside`; the chunks' outlines kept in
  `crops::Outlines` while tiles near them are built):
  two crossed thin triangles (`BLADE_WIDTH` 9 cm) from `TUFT_FOOT` 0.12 m under the
  canopy's top to 0.1–0.26 m over it (grain; green 0.06–0.18), normals mostly up, culled
  neither side. The shader folds a tip down into the canopy from 28 m to 40 m (UV1.x:
  how far), so nothing pops. 2592 triangles a full tile, 1.1 ms with its chunk's
  outline built (later tiles of the chunk reuse it); ~30 tiles in all round a camera in
  the middle of a field. No shadows; rebuilt on `scenery::Reload`.
- `crops::CropMaterial` (`StandardMaterial` extended by `CropLook`, three `Vec4`s at
  binding 100, cull none; the same file for the prepass) moves vertices only: UV0 =
  (bend share, crop height): 0 at the edge's foot and a stem's root, 1 on the canopy,
  more up a tuft or a tall stem
  (squared in the shader). Two wave trains roll downwind (`WAVELENGTHS` 12 and 19 m, the
  second turned ~20°, the first's fronts wavering across the wind), at `SPEED` 3→5 m/s
  lull to gust; the phases are rolled on the CPU (`crops::Waves`, wrapped to 0..1), so
  the shader never sees a big time; the world position is fine to feed a 12 m wave.
  The top bends downwind by lean + depth × wave (`LEAN` 0.08→0.35, `DEPTH` 0.25→0.65 of
  `BEND` 0.25 m), dips 0.3 × that, the normal tips downwind, and the colour is shaded
  by the wave (`SHEEN` 0.25→0.5: ×0.85..1.2 in a lull, ×0.7..1.45 in a gust), which is
  what makes the waves show. The camera's place comes in the uniform (tufts' fold).
- Works under WebGL 2's limits (`WGPU_SETTINGS_PRIO=webgl2`). Frame cost on lavapipe
  (software, so every triangle counts; 6 m over a field of grain, one frame's average
  each, ±15 ms from run to run): off 313 ms, canopy 339 (+8 %), canopy and tufts 361
  (+15 %). Shots: "Crops" in the `screenshots` skill's `recipes.md`.
