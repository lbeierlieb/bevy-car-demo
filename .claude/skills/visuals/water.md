# Visuals: Water and wading

Part of the `visuals` skill (`SKILL.md` there has what applies to all of it).

## Water (`src/water.rs`, `src/shaders/water.wesl`, `src/terrain/water.rs`)

The bed is carved into the ground by the bake and the surface drawn on top (user's
decision; not a post-processing effect). Shallow and drivable everywhere (user's
decision; see "Wading" in the physics notes).
- The surface is a mesh of its own per chunk (`Terrain::water_mesh`, built in
  `scenery::build_chunk`, placed at the chunk's middle; drawn before everything else
  blended, see "Blended things"), indexed,
  cut out where a road on the ground covers it (fords stay dry). Per ground cell: a
  lake's cell, or one of its ring (the two vertices around it) away from waterways, as
  two triangles at its baked levels (per vertex, `LakeChunk`), where wet or nearly;
  near a waterway (within `reach` + `INTO_BANKS`, 0.4 m: the wet band) `FINE` × `FINE`
  cells (1 m), each vertex at the water there (`water_here`, the same as the physics'
  level: a lake's in its cells, else the lowest waterway reaching there, or the lake's
  ring if higher), coloured by the distance from the waterline of all the water around
  (`look`: the farthest any waterway's reach goes past it, or a lake's depth / `BANK`).
  So waterways join each other and run into lakes without seams, and no spot is drawn
  twice (alpha blending would darken it). Segments with both ends in a lake's cells
  don't count (the lake is the water there; physics too).
- The surface's triangles each lie within one of the ground's (the fine cells split
  along the same diagonal), so where it's draped over the land it never dips under it:
  over the water `draped` (`DRAPE` 0.06 m over land near or over the level, at most
  `DRAPE_TOP` 0.12 m over the level, inside a waterway's reach `STREAM_TOP` 0.35 m, so a
  stream mapped through a hill stays under it); on the bank (the wet band) `DRAPE` over
  the land. The waterline is the shader's `edge`, not where the ground meets the level,
  so a waterway's is smooth; the bake cuts the banks beyond the reach (and around lakes)
  rising at `BANK`, so the ground meets the level about there too. The old ribbon colour
  is gone (`RoadRibbons::mesh` skips waterways); the map (M) still draws water blue.
- Vertex colour: flow (rg, m/s; `FLOW` 0.35 along the nearest waterway, up to
  `FOAM_SPEED` faster where it foams, 0 on lakes), `edge` (b, m from the waterline,
  negative on the bank), depth (a, m: level − land). First UV: the nearest waterway's
  `reach` and bed `depth` (0 on lakes); second: a lake's distance from its shore (m) and
  how much it's a waterway (1) rather than a lake (0; fading out over the first 0.2 m of
  a lake's depth), which blends the shader's two looks. The bake makes a lake's bed from
  the distance to its mapped outline (`tools/bake/src/water.rs`), so the waterline and
  the bank's foot follow the outline across the 2 m cells instead of stepping along
  them; the outline may lie beyond the lake's cells, so its ring has its level too.
- Foam (weirs): where the water's level falls more than `FOAM_DROP` (0.3–0.7 m) from
  `FOAM_SLOPE` (0.7 m) upstream to `FOAM_BELOW` (0.5 m) downstream along any waterway
  there, and half as much from `FOAM_ABOVE` (2.5 m) upstream (the foot, also in the river
  a ditch falls into): encoded as faster flow, drawn white, rougher, in streaks along
  the flow. Gerach's are mostly where a ditch falls into a lower stream or lake
  ("Water" recipes). About 1.7 ms per chunk with water (1.3 ms with the old ribbons).
- The ground under the water is mud (`Terrain::wet_ground`, per vertex, after the chunk's
  ground is built: from `BED_FROM` 0.05 m under the level, fully at `BED_BELOW` 0.15 m);
  above the waterline the land keeps its colour, a lake's cells too (`land_color` draws
  them as grass): grass right down to the water (user's decision). Mud at a vertex just
  under the level would smear 2 m up the bank. About 0.3–0.5 ms per chunk. Banks stay
  grass however steep (`Terrain::bank_up`: a lake's cells and ring, and `BANKS` 2.5 m
  beyond a waterway's reach; `land_color` would give steep natural ground bare earth,
  which showed the ground's 2 m triangles beside streams); wet near the water by the
  surface's wet band.
- `WaterMaterial` = `ExtendedMaterial<StandardMaterial, WaterLook>` (lit, shadowed and
  fogged like the rest), `AlphaMode::Blend`, no prepass, no shadows: ripples from up to
  four layers of value noise with analytic gradients (moving with the flow, a slow
  breeze on lakes; fine layers fade with distance), the sky by Schlick's Fresnel from
  `sky::ZENITH`/`HAZE` × the dome's tint for the time of day (so dark at night), the sun's
  glint (sparkling: a fine noise scales it), a bright line at the waterline (0.12 m, wider
  far off so it stays a few pixels) and a wet band on the bank (`edge` −0.35…0 m: the
  ground darkened, alpha 0.35).
- The noise's coordinates (`water.wesl`): never a map point times something that changes
  from pixel to pixel (a frame turned to the flow, a scale from the reach, a drift from
  the speed × the time). The map's origin is thousands of metres away, so the least
  change winds the pattern up into hair-fine lines and grain, patch by patch of the
  mesh, seen close up. So a waterway's ripples are blended from fixed patterns: the two
  of `DIRECTIONS` (16) the flow is between, at the two of the sizes (`SIZES` apart: 1,
  √3, 3) its fineness is between, still water's where it stops flowing, each streaming
  at `FLOW` whatever the pixel's speed (patterns counting for nothing are skipped: a
  lake works out one, a straight waterway mostly two); foam's streaks likewise
  (`FOAM_DRIFT`). And the point is the eye plus the way to the pixel from its place on
  screen and depth (`noise(base, offset)`), not the interpolated world position, which
  is only good to millimetres out there.
- Waterways are clear (user's decision): the bed (sandy brown) seen through blue-green
  water, absorbed by the way through it (down and back up), by the bed's shape from the
  UV (`min(depth, edge × BANK)`, smoother than the ground's triangles), coloured by depth,
  not by the distance from the shore (user's decision); brown only in the last few
  centimetres at the edge; alpha 0.92 plus Fresnel, fading over the edge's first
  centimetres. More sky than physics on them (user's decision): Fresnel at least 0.2
  straight down (lakes 0.06), so a narrow strip reads as water from above. Ripples by
  width (user's decision): `7 / reach` times finer (1–3), drawn out along the flow (0.45
  along, 1.4 across) and turning little from layer to layer, so they stream with it.
- Lakes keep their tint by the distance from the shore: from the bed (shallow, near the
  shore) to dark blue-green (deep, far from it), a lighter band at the shore, alpha
  fading out over the last 0.08 m of depth.
- Uniforms (`water::Uniforms`) are `Vec4`s at binding 100 of group 3; it works under WebGL
  2's limits (`WGPU_SETTINGS_PRIO=webgl2`).
- `Graphics::water` (`water simple|detailed`; menu "Water"): detailed 4 ripple layers and
  the glint, simple (the web's default) 2 layers, no glint; the line and the wet band
  on both.
- Shots: "Water" in the `screenshots` skill's `recipes.md`.

## Wading: wake, wet cars (`src/wading.rs`, `src/wake.rs`, `src/shaders/wet.wesl`)

Looks and sound only, no physics (the drag is "Wading" in the physics notes). Every car
drawn within `wading::RANGE` (ours, other players', AI; traffic never wades) gets a
`Wade` (`wading::track`, `PostUpdate` in the `Wading` set, before propagation) from its
`Looks`, `Motion`, drawn `Transform` and the terrain alone: each wheel's depth (the
tire's bottom under `Terrain::water`'s level), the speed (smoothed over 0.1 s), a splash
when a wheel goes in (`splash(speed, depth)`, as deep as it is 0.15 s ahead; once until
it's out again, not within 0.4 s, not when placed), the wake's strength per wheel
(`wake`: 0.3–9 m/s × depth / 0.3 m, up to 1.5), how wet the car is and up to where (the
depth plus up to 0.12 m at speed; soaked within 0.4 s, dry in 60 s standing, 40 at
36 km/h, 30 at 72). Read by the wake, the cars' materials and `audio::water`.
- Wake (`WakePlugin`): one blended unlit mesh rebuilt every frame (one draw), at the
  camera like the spray's, generated lace
  texture (sampler repeats along v): per leading wheel a ribbon (the V's arm: a point
  every `POINT_EVERY` 0.5 m moving out at 0.35 × speed, at most 4 m/s, slowing; widening
  to 2.4 m × strength, fading over 4 s), churn patches in the tracks (`PER_METRE`, the
  wheels behind `TROUGH` of it) and a ring thrown out by a splash (particles), and per
  wading wheel the bow wave: an arched strip of three rows piled up against the tire's
  front (`BOW_HEIGHT` 0.3, `BOW_REACH` 0.8 m at a full wake; half behind).
  `Graphics::particles` sets the patches (off none, low 250 at half the rate, high 700);
  water simple: ribbon points twice as far apart, half the patches, shorter-lived, a
  4-segment bow wave (8 detailed). A splash, its spray and a wake at 45 km/h: about 400
  quads.
- Wet cars: every car mesh's material is `visuals::CarMaterial` (`StandardMaterial`
  extended by `WetLook`: wetness and the line, at binding 100); `wet.wesl` darkens (×0.7)
  and smooths (roughness towards 0.2) below the line in the mesh's own frame
  (`get_local_from_world(instance_index)`: the body's and under-body's are metres over
  the ground), wavering, with drops just above; the wheels and suspension (line
  `ALL_WET`) all over. Shared sets per `visuals::Finish` (ghost, or wetness in 8 steps and
  the line in 0.1 m steps up to 1 m), made once when first needed; `refinish` swaps a
  car's children's handles only when its finish changes (a ghost is never wet, and new
  meshes get theirs the same way), so no material per car per frame and cars still
  batch. The lamps are the body's children with their own
  materials, untouched.
