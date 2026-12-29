# Visuals: Water and wading

Part of the `visuals` skill (`SKILL.md` there has what applies to all of it).

## Water (`src/water.rs`, `src/shaders/water.wesl`, `src/terrain/water.rs`)

The bed is carved into the ground by the bake and the surface drawn on top (user's
decision; not a post-processing effect). Shallow and drivable everywhere (user's
decision; see "Wading" in the physics notes).
- The surface is a mesh of its own per chunk (`Terrain::water_mesh`, built in
  `scenery::build_chunk`, placed at the chunk's middle; drawn before everything else
  blended, see "Blended things"), cut out where a road on the ground covers it (fords
  stay dry). Lakes: their cells and ring at the baked levels (`LakeChunk`). Near a
  waterway (its `reach` + `INTO_BANKS`: the wet band) finer cells (`FINE`), each vertex
  at the water there (`water_here`, the same as the physics' level) and coloured by the
  distance from the waterline of all the water around (`look`). So waterways join each
  other and run into lakes without seams, and no spot is drawn twice (alpha blending
  would darken it). Segments with both ends in a lake's cells don't count (the lake is
  the water there; physics too).
- The surface's triangles each lie within one of the ground's (the fine cells split
  along the same diagonal), so where it's draped over the land (`draped`, `DRAPE`,
  `DRAPE_TOP`, `STREAM_TOP`) it never dips under it, and a stream mapped through a hill
  stays under the hill. The waterline is the shader's `edge`, not where the ground meets
  the level, so a waterway's is smooth; the bake cuts the banks beyond the reach (and
  around lakes) rising at `BANK`, so the ground meets the level about there too.
  `RoadRibbons::mesh` skips waterways; the map (M) still draws water blue.
- Vertex colour: flow (rg, m/s; 0 on lakes, faster where it foams), `edge` (b, m from
  the waterline, negative on the bank), depth (a). First UV: the nearest waterway's
  `reach` and bed `depth` (0 on lakes); second: a lake's distance from its shore and how
  much it's a waterway (1) rather than a lake (0), which blends the shader's two looks.
  The bake makes a lake's bed from the distance to its mapped outline
  (`tools/bake/src/water.rs`), so the waterline follows the outline instead of stepping
  along the cells; the outline may lie beyond the lake's cells, so its ring has its
  level too.
- Foam (weirs): where the water's level falls steeply along a waterway (`FOAM_DROP`,
  `FOAM_SLOPE`, `FOAM_BELOW`, `FOAM_ABOVE`), encoded as faster flow, drawn white,
  rougher, in streaks along the flow. Gerach's are mostly where a ditch falls into a
  lower stream or lake ("Water" recipes).
- The ground under the water is mud (`Terrain::wet_ground`, per vertex, from `BED_FROM`
  under the level, fully at `BED_BELOW`: mud at a vertex just under the level would
  smear up the bank); above the waterline the land keeps its colour, a lake's cells too:
  grass right down to the water (user's decision). Banks stay grass however steep
  (`Terrain::bank_up`; `land_color` would give steep natural ground bare earth, which
  shows the ground's triangles beside streams).
- `WaterMaterial` = `ExtendedMaterial<StandardMaterial, WaterLook>` (lit, shadowed and
  fogged like the rest), `AlphaMode::Blend`, no prepass, no shadows: ripples from layers
  of value noise (moving with the flow, a slow breeze on lakes; fine layers fade with
  distance), the sky by Fresnel from `sky::ZENITH`/`HAZE` × the dome's tint for the time
  of day (so dark at night), the sun's glint, a bright line at the waterline and a wet
  band on the bank.
- The noise's coordinates (`water.wesl`): never a map point times something that changes
  from pixel to pixel (a frame turned to the flow, a scale from the reach, a drift from
  the speed × the time). The map's origin is thousands of metres away, so the least
  change winds the pattern up into hair-fine lines and grain. So a waterway's ripples
  are blended from fixed patterns (`DIRECTIONS`, `SIZES`), each streaming at `FLOW`
  whatever the pixel's speed; foam's streaks likewise (`FOAM_DRIFT`). And the point is
  the eye plus the way to the pixel from its place on screen and depth
  (`noise(base, offset)`), not the interpolated world position, which is only good to
  millimetres out there.
- Waterways are clear (user's decision): the bed seen through blue-green water, absorbed
  by the way through it, coloured by depth, not by the distance from the shore (user's
  decision). More sky than physics on them (user's decision): a higher Fresnel floor
  straight down than lakes have, so a narrow strip reads as water from above. Ripples by
  width (user's decision): finer on narrow waterways, drawn out along the flow.
- Lakes keep their tint by the distance from the shore: from the bed (shallow) to dark
  blue-green (deep, far from it), a lighter band at the shore.
- Uniforms (`water::Uniforms`) are `Vec4`s at binding 100 of group 3; it works under
  WebGL 2's limits (`WGPU_SETTINGS_PRIO=webgl2`). The ripples' time is the shader's
  `globals.time`; the sky's tint and the sun (changing a little with every step of
  the day) are written once they've moved a little (`water::STEP`) and at most every
  `wind::TOLD_EVERY`, at once on a change of setting (a
  material written makes bevy prepare every chunk's water again: see "Trees in the
  wind" in `SKILL.md`).
- `Graphics::water` (`water simple|detailed`): detailed has more ripple layers and the
  glint; the line and the wet band are on both.
- Shots: "Water" in the `screenshots` skill's `recipes.md`.

## Wading: wake, wet cars (`src/wading.rs`, `src/wake.rs`, `src/shaders/wet.wesl`)

Looks and sound only, no physics (the drag is "Wading" in the physics notes). Every car
drawn within `wading::RANGE` (ours, other players', AI; traffic never wades) gets a
`Wade` (`wading::track`, `PostUpdate` in the `Wading` set, before propagation) from its
`Looks`, `Motion`, drawn `Transform` and the terrain alone (its wheels' centres as
followed for the spray, `spray::Wheels`): each wheel's depth, the
speed, a splash when a wheel goes in (`splash`; once until it's out again, not when
placed), the wake's strength per wheel (`wake`), how wet the car is and up to where.
Read by the wake, the cars' materials and `audio::water`.
- Wake (`WakePlugin`): one blended unlit mesh rebuilt every frame (one draw), at the
  camera like the spray's: per leading wheel a ribbon (the V's arm), churn patches in
  the tracks, a ring thrown out by a splash, and per wading wheel a bow wave piled up
  against the tire's front. `Graphics::particles` sets the patches; water simple thins
  all of it.
- Wet cars: every car mesh's material is `visuals::CarMaterial` (`StandardMaterial`
  extended by `WetLook`: wetness and the line, at binding 100); `wet.wesl` darkens and
  smooths below the line in the mesh's own frame
  (`get_local_from_world(instance_index)`: the body's and under-body's are metres over
  the ground); the wheels and suspension (line `ALL_WET`) all over.
- Materials are shared sets per `visuals::Finish` (ghost, or wetness and the line in
  steps), made once when first needed; `refinish` swaps a car's children's handles only
  when its finish changes (a ghost is never wet), so no material per car per frame and
  cars still batch. In rain the cars are wet all over (`visuals::rained`: the rain shown,
  then the roads' wetness as they dry; every car alike, rigs too), in the same sets; one
  wetter from wading is so up to its line and as the rain makes it over it. The lamps are a child of the body with a material of their own (`night::LampMaterial`),
  untouched.
