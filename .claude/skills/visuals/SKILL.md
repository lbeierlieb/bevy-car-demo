---
name: visuals
description: Graphics settings and render resolution (src/graphics.rs, src/backdrop.rs), post-processing and the colour grade (src/grade.rs, src/shaders/grade.wesl), contact shading (src/contact.rs, src/shaders/contact.wesl), day/night, lamps and night lights (src/night.rs), the sun and the moon (src/sun.rs), the sky dome and its clouds (src/sky.rs, src/shaders/sky.wesl), what the weather looks like (src/weather/look.rs; rain, wet roads, windscreen drops: src/weather/rain.rs, wet.rs, screen.rs, src/shaders/rain.wesl, wet_road.wesl, drops.wesl), tire smoke and dirt (src/spray.rs, src/shaders/puffs.wesl), tire marks (src/tire_marks.rs), the water's surface (src/water.rs, src/shaders/water.wesl), the trees (src/trees.rs, src/trees/, src/shaders/placed_trees.wesl) and the wind in them (src/wind.rs, src/shaders/sway.wesl), what the cars' paint and glass mirror (src/visuals.rs, src/shaders/wet.wesl), wading cars' wake and wet look (src/wading.rs, src/wake.rs, src/shaders/wet.wesl), crops (src/crops.rs, src/shaders/crop.wesl), delineator posts along the roads (src/delineators.rs), blended things (src/blended.rs), the low plants round the eye (src/scenery/foliage.rs, src/terrain/growth.rs, src/shaders/foliage.wesl), the villages' ground near the eye (src/scenery/ground.rs, src/shaders/ground.wesl) and the land's detail by its use (src/terrain/detail.rs, src/terrain/ways.rs), the houses' walls and roofs (src/buildings/surface.rs, src/shaders/house.wesl), the cars' mirrors (src/mirrors.rs). Use when touching any of them.
---

# Visuals

All of this is local and cosmetic: nothing is sent to the server. Only the time of day
(and with it where the sun stands) comes from it ("Server time", below), and the weather ("Weather's look").

The look (user's decisions): flat colours and calculated patterns, no photo textures. What was
added to it (trees, ground, foliage, contact shading, the cars' reflections) is an option each
that costs nothing off; Lowest and Low look as without them, only High has the foliage. The CPU
is the limit, the graphics card has room. The user decides on a look by pictures of the same
places before and after.

In files of their own beside this one, read the one a task needs:

- `night.md`: "Lamps and night lights" (`src/night.rs`): every car's lamps (head, tail, brake, reverse, indicators), head lights, traffic lights; and "Houses" (`src/buildings.rs`: their looks, levels of detail, lit windows).
- `crops.md`: "Crops" (`src/crops.rs`, `src/shaders/crop.wesl`).
- `water.md`: "Water" (`src/water.rs`, `src/shaders/water.wesl`, `src/terrain/water.rs`) and "Wading: wake, wet cars" (`src/wading.rs`, `src/wake.rs`, `src/shaders/wet.wesl`).

## The map's chunks (`src/scenery.rs`)

How the chunks stream and who builds them is in the headers of `src/scenery.rs` and
`src/scenery/worker.rs`. What to keep to:
- One builder, the same code and messages on every platform (user's decision): a thread
  natively, a Web Worker of the same wasm module on the web (`web/index.html`,
  `web/worker.js`, `worker::web::connect`; without one the web builds in the frame). It
  also makes the groups' collision boxes near the car (`ToWorker::Boxes`, "The fetcher" in
  `src/net/CLAUDE.md`) and the crops' tufts (`crops.md`); the fetching stays on the main
  thread.
- A build reads only `Parts` (the map's clone without obstacles, the things by chunk):
  something new drawn per chunk goes into `Parts` and `build_chunk`, never reads a resource
  or the world, and must be `Send + Sync`. What else the builder must know goes into its
  messages; never let a build depend on what only the main thread has (it keeps no
  `Parts`). A graphics change or a map switch drops what was asked (`ToWorker::Clear`).
- The map's clone is cheap because everything in the terrain is shared by clones (`Arc`s,
  `terrain::Shared` for its lists, the obstacles' too): keep any new big terrain data so.
- No frame ever waits for the builder (user's decision: a chunk not drawn for a few frames
  rather than a long frame; the car holds until its ground is `settled` all the same), and
  no frame takes in more than its share of new meshes: a finished chunk's become assets
  over some frames, `scenery::UPLOAD` bytes a frame (a single mesh larger than that alone;
  `FILL_UPLOAD`, about a chunk, while the view fills after a far move), then the chunk is
  spawned whole, one a frame at most. What the upload costs goes by the bytes, on the
  render thread (on the web the same thread). Bevy's `RenderAssetBytesPerFrame` is no help:
  the meshes' upload (`allocate_and_free_meshes`) doesn't heed it, and a mesh changed while
  it's used would vanish until its turn.
- The tests run a `worker::Builder` on the main thread (`InPlace`:
  `a_streamed_maps_chunks_from_the_worker_are_the_whole_maps`) and the thread itself
  (`a_streamed_maps_chunks_from_the_builders_thread_are_the_whole_maps`). A chunk's parts are
  measured by the ignored `chunk_build_costs`, its triangles and
  bytes by layer by `chunk_triangles`.
- `build_chunk` packs every chunk mesh but the water's (`arrays::pack`): normals a
  signed byte per axis, colours a byte per channel, under bevy's own attributes' ids
  (the shaders read them as floats where they always did, WebGL 2 too). So a chunk
  mesh's colours must be colours (0 to 1, linear) and its normals unit or none
  (`chunks_colours_and_normals_pack_into_bytes`); a layer whose colours carry other
  numbers (as the water's: flow, edge, depth) is left out of `pack`. Code reading a
  built chunk's normals or colours finds `Snorm8x4` and `Unorm8x4`, not floats. The
  houses' UVs are packed too (night.md, "Houses").

- A chunk's meshes are one per layer (`scenery::Layer`: what it is, whether it casts
  shadows, how far it's drawn). What's a few centimetres thin or small (rails and metal
  fences, the small things in the gardens, lantern poles) is the `Fine` layer, drawn
  only within `FINE_RANGE`: in a village it was a third of a chunk's triangles.
  Something new and that thin goes there; what's seen from afar as a line (guard rails,
  the track, low hedges and walls) goes in `Small`, as do the cemeteries' graves
  (thousands, low: no shadows). Pitches' lines are in the chunk's paint mesh, laid on the
  ground's triangles (`Terrain::drape`).
- **Solar panels** are the `Panels` layer, a material of their own (glossy, a sheen of
  the sky): the solar parks' tables' slabs (`src/things/solar.rs`; their posts and the
  modules' frames in `Fine`) and the panels on roofs (`House::solar`; their frames with
  the detailed houses). It casts shadows (the tables' show). `things_cost` (ignored)
  prints the chunk with the most panels.
- **Place-name signs' letters** are the `Letters` layer (`src/things/letters.rs` draws
  each letter as strokes, `src/shaders/letters.wesl`): the vertex shader fades a letter
  into the board's yellow as its strokes get thinner than a pixel (the width is in the
  vertex colour's alpha), so far writing neither flickers nor needs MSAA. Drawn within
  `signs::LETTERS_RANGE`: a draw call only near an entrance. Boards, poles, the road signs
  and their letters are in `Fine`.
- **Drain covers and gullies** (`src/markings/drains.rs`): flat paint in the chunk's paint
  mesh, by rule from the roads when the scenery is built (no bump, nothing in the map file).
- **Tall things** (`src/things/tall.rs`, `TallPlugin` in `SceneryPlugin`): masts,
  towers and turbines from `FAR` up are drawn in their chunk's objects as every thing,
  and also as a far copy (their simple mesh, an entity each) from the fog's end on, so
  they don't vanish where their chunk is unloaded. Beyond the fog's end everything is
  the fog's colour; the copies fade out (a material each, blended) towards `FADE_END`,
  inside the sky dome, which hides what's beyond it (and the camera's far plane): no
  pop. Turbines' rotors are entities of their own (turning, opaque near, fading far).
  On Gerach a handful, a few thousand triangles (`CAR_SIM_NO_FAR` leaves them out, for comparing
  frame times).
  A power line's support beyond the map's chunks (`Terrain::power`, not a thing) is a
  far copy seen near too (`FarCopy::near`: opaque within the fog, fading beyond). The
  copies, rotors and lights are made from `tall::list` (every tall thing with its place
  in the map's things and its ground): a streamed map's layer carries it, so they're
  all there whatever chunks are.
- **Power lines' wires** (`src/things/wires.rs`, `WiresPlugin` in `SceneryPlugin`): not
  per chunk but the map's spans in tiles (`TILE`), a mesh each, always drawn (beyond
  the fog's end they are its colour). Each wire is a ribbon along its centre line that
  `shaders/wire.wesl` turns to the eye and widens to `MIN_PIXELS`, its alpha the real
  width's share (vertex colour's alpha): far wires fade instead of flickering between
  pixels. Blended (no depth, no prepass), lit, fogged, no shadows, no lights at night.
  Every support keeps its ground (`power::ground`: the map's heights where it's on the
  map, found when the map is read; a streamed map's from its layer).
  The vertex normal carries the wire's direction, the first UV the side and radius.

## The ground's colours and tint (`src/terrain/mesh.rs`)

The ground is flat-shaded, vertex-coloured triangles (`FlatMesh`), each coloured by its
cell's land use class (`ground_color`: a colour per class, a small grey jitter per cell,
steep natural slopes bare earth), as `Chunk::cell_color` gives it (the cut chunks' too).
- The hard ground is mid-dark, about as real asphalt and gravel are (the day's sun is
  strong: from some 0.35 up it's nearly white): the roads darkest (`RoadKind::color`, so the
  markings stand out), then the villages' asphalt, pavers and gravel (`palette` in
  `ground.wesl`, `YARD` and `PAVED` in `ground_color`: keep them alike), sidewalks and
  drives a little lighter. The map (M) draws the roads in the same colours.
- **The tint** (user's decision: facts and a subtle tint, no photo textures): each cell
  drawn as its own class is tinted by the aerial photo (`mesh::tinted`): brighter or
  darker by a share of the photo's difference from its class's mean (`TINT_LIGHT`, at
  most `MOST_LIGHT` stops), and shifted between red and green only (`TINT_GREEN`, at most
  `MOST_GREEN`), so no stray hues and the classes keep their colours. Not where a crop's
  field is drawn as grass, nor the map (M). The bake writes it (see "Fields" in
  `src/editor/CLAUDE.md`). Tuned by shots at noon and dusk (recipes: "Ground from the
  photo" in the `screenshots` skill's `recipes.md`): stronger looked like a photo's grain
  on the stubble.
- `CAR_SIM_TINT=off` draws the ground without it (natively; read once), to compare.

### The ground's detail (`src/terrain/detail.rs`, `src/terrain/ways.rs`, `src/shaders/ground.wesl`)

The setting "Ground detail" (`Graphics::ground`): the land drawn by its use: furrows and rows,
wild and mown grass, a wood's litter, worn verges, bare slopes. The strong look is the user's
decision; don't tone it down.
- **Off is the plain ground, at its cost**: the same meshes (no UV), and everything in the shader
  is under `@if(VERTEX_UVS_A)`, which bevy sets only for a mesh with UVs
  (`without_the_grounds_detail_the_ground_is_as_ever`). Keep new code of it there. The
  setting makes all chunks again, as the trees' does.
- On, a vertex has four bytes more (`detail.rs`'s header says what's in the UV, the colour
  and the normal); nothing is done a frame. What isn't land (drives, soil under the crops, the
  map's edge) has `detail::PLAIN` and is drawn as ever. The editors draw it, the browser has the
  setting too (off by default, as its preset is Low).
- The shader's numbers and colours are copies of the code's
  (`the_shaders_numbers_are_the_codes`): change both.
- **Noise**: four lookups shared by all uses, one more for each look mixed at a pixel (at most
  four more), each skipped once a pixel is too large for it (`turned`, `fine`). A new pattern
  fades by `fine`, lines by the pixel's size across them (`foot_across`), and takes from
  the shared noises before it looks up its own.
- A corner is the same from every chunk round it, a coarser neighbour's side runs as its
  triangles do (`a_corner_is_the_same_from_every_chunk_round_it`); paved cells have paved
  corners only, so crooked borders never put grass on asphalt.
- The relief only turns the normal, and by less the lower the sun stands (`lit`): a slope past
  the sun's own would be black, and the noise in it blotches.
- Near the eye the villages' layer decides how much relief shows (`relief_of`), farther the
  2 m cell's class: a lawn drawn over wild grass isn't as rough as it.
- What it costs a chunk's build: the ignored `ground_detail_costs`. What's asked of roads and
  water is asked once a vertex, from lists made for the chunk (`Terrain::verges`,
  `Terrain::wet_box`); asking the road grid for every triangle costs several times as much.
- Ways (which way a field is ploughed, a lawn mown): see "Streaming" in `src/editor/CLAUDE.md`.

### The villages' ground (`src/scenery/ground.rs`, `src/shaders/ground.wesl`)

Every chunk's ground shares one material (`ground::GroundMaterial`, the standard material
extended), so the chunks still batch. Near the eye it draws the villages' ground at half
a metre (`format::village`, see "Fields" in `src/editor/CLAUDE.md`) from a
`texture_2d_array` of `R32Uint` (`ground::SLOTS` layers, a cell a texel,
`Terrain::village_texels`), a chunk's slot and index in its ground mesh's
`MeshTag` (the car lamps' way, `night.md`).
- Slots (`ground::assign`): a chunk with a layer takes one once its nearest point is
  within the detail's fade end (`KEEP`), gives it back beyond `RELEASE`; `SLOTS` covers
  every chunk that near (`the_slots_cover_every_chunk_near_the_eye`). Taking or leaving
  one changes that mesh's tag alone: never the material (a material written makes bevy
  prepare every chunk's ground again); the material and array are made again only for a
  map with another grid.
- A slot's texture is written once, when it's given, by the render world straight into
  the image's texture (`RenderQueue::write_texture` from the `Terrain` clone the chunk was
  built from); the `Image` asset is never written (that uploads the whole array again).
  The lists keep their room: nothing allocated a frame. An array of 32 slots of Gerach's
  96 m chunks is 4.5 MiB.
- The look (user's decision: flat colours, a subtle pattern, no photo textures): each
  class a colour (`palette`) with a pattern in world space, seamless across chunks
  (pavers: 20 × 10 cm stones in a running bond with dark joints; gravel grainy; lawn and
  soil mottled; asphalt a fine grain), each pattern fading as a pixel covers more ground
  than its grain (`fine`); the borders soft between the four nearest cells (`SOFT`,
  softer far off). The layer's `NONE` is the vertex colour (the cell's land use, tinted).
  Where the parcel map is traced (`Terrain::has_village_borders`: the tag's top bit) a
  border runs along the line the map has for each cell it crosses (`on_rim`: one texel
  read, two classes), sharp to `EDGE`; a cell with no line but another class beside it
  (its own flag in the texel) and pixels wider than `LINES` take the four cells' way.
- Edgings (`src/terrain/edging.rs`: setts along the carriageway, a kerb on property lines
  between paving and green) are paint in the road markings' mesh, laid on the ground's triangles as
  drawn: beside a road those aren't the grid's, `Terrain::drape` would hide half of them.
- The detail fades out with the distance (`FADE`) and as a pixel covers more than a cell
  (`FOOT_FULL` to `FOOT_GONE`: at driving height some 40 m ahead), into the 2 m cells'
  colours: the vertex colour's alpha carries a cell's most common class where that's
  paved, gravel or soil (`mesh::village_alpha`), drawn in the same palette (lawn and none
  keep the land use's colour). Coarse chunks have no layer. The ground's alpha must stay
  that code (`wet_ground` sets it to 1 where it colours the bed).
- WebGL 2: integer textures and texture arrays are fine (wgpu sets an integer texture's
  filtering to nearest itself); checked with the shots' `WEBGL=1`. Before and after
  shots: "Villages' ground" in the `screenshots` skill's `recipes.md`.

## Graphics settings (`src/graphics.rs`, `src/pacing.rs`)

`GraphicsPlugin` is in `CorePlugin`; the editors don't have it and draw at the nicest
(`Graphics::NICEST`). `Graphics` (`graphics.cfg`) holds the settings, all applied live:
shadows, antialiasing, view distance (the fog; `scenery` streams chunks by it, see
`scenery.rs`'s header), render resolution (a percentage, or by the display:
`graphics::by_display`), post-processing, contact shading (`contact`), the cars' reflections
(`car_reflections`), the ground's detail (`ground`: "The ground's detail"), the low plants (`foliage`: "Foliage"), tire smoke, dirt, spray, the rain's drops and
tire marks (`particles`), buildings, water, the trees (`trees`: "Trees") and their swaying (`trees_sway`), crops, the
mirrors, their resolution and their limit (`mirrors`, `mirror_resolution`,
`mirror_limit`: "Mirrors"), motion blur,
natively vsync and a frame rate limit, and "Show frame rate" (`fps`).

- Vsync, the limit and "Show frame rate" are on the central menu's Display screen but
  kept in `Graphics` (user's decision).
- The limit (`limit_frame_rate`) waits at the start of a frame, in `First` before the
  time is read: so the input polled, the steps and what's drawn are as of after the
  wait (at the end, the frame finished was shown the wait's length later).
- **Pacing** (`src/pacing.rs`): with the limit, a finished frame is held back on the render
  thread until it's as long after its start as nearly all frames need (some tenths of a
  millisecond, about one at most), so that frames reach the screen evenly although their
  work varies; the module's header says how. The wait is before the commands are submitted,
  not between that and the present: the GPU's work follows the submission, so waiting after
  it would even out only the calls, not the pictures. Nothing waits without the limit or
  when the game can't keep it. In a trace: the span "frame held back", and the intervals of
  the presents (bevy's span "present_frames").
- **Not in focus** the game runs at about 60 fps whatever the settings: bevy's default
  `WinitSettings::game()` (we set none), whose mode out of focus waits a sixtieth between
  updates (an event wakes it sooner). In a trace: a stretch of some 16 ms frames with
  nothing long in them.
- "Show frame rate" (`frame_rate`) shows the average over `FPS_INTERVAL`, the 1 % low
  (the slowest 1 % of the frames of the last `LOW_WINDOW`) and the interval's longest
  frame, red when over twice the average: the average alone hides single long frames
  (stutters). All from real time (`Time<Real>`).
- A rendering error quits the game, but first forgets the saved settings
  (`forget_on_render_error`, not on a lost device), so a setting this GPU can't draw
  can't make every start crash.
- **Presets** (user's decision: Lowest, Low, Medium, High; Lowest everything off at
  50 %; native defaults to High, the web to Low): `graphics::Preset`, what each sets is
  `Preset::applied`. A preset sets everything that costs frames, none of the taste
  (vsync, the frame cap, showing it, motion blur): a
  new setting belongs to one or the other. Nothing about the preset is saved: a file
  reads back as whatever preset it matches (`Preset::of`), else "Custom".
- Comparing settings: `PRESET=… FRAMETIMES=60` in shots. On lavapipe MSAA is most of
  High's cost and shadows cost little; on a real GPU the ratios differ.
- **Motion blur** (`motion_blur off|low|high`, `graphics::Blur`; off by default, user's
  decision; taste, so no preset sets it, user's decision): bevy's `MotionBlur` on the `ChaseCamera`, which
  brings the motion vector prepass (off: both removed, the image as without it). It
  runs before bloom, so before tonemapping and the grade. A frame the camera jumps
  (view switched, look back, rescue, shop) isn't blurred (`skip_cuts`). Blended things
  write no motion vectors and take the blur of what's behind them (a car's shadow on
  the road smears a little too). In the browser only without MSAA (WebGL 2 can't read a
  multisampled depth texture: `Blur::drawn`, the menu hides it then; it ran under
  `WGPU_SETTINGS_PRIO=webgl2`). Its cost is the prepass (every opaque mesh drawn
  twice): on lavapipe a lot with FXAA, lost in the noise beside MSAA.
- Custom vertex shaders (`sway.wesl`, `crop.wesl`, `placed_trees.wesl`) serve the prepass too and set
  `previous_world_position` to this frame's place: their meshes don't move, so the
  camera's motion is blurred right and their sway isn't blurred. A new material that
  moves vertices must do the same (or move them by last frame's too).
- Render resolution (user's decision: one setting, the same name and presets
  everywhere, done the cheapest way on each platform; the platform split is all in
  `graphics.rs`, `cfg(target_arch = "wasm32")`):
  - Natively only the 3D view is drawn smaller: the 3D camera (`ChaseCamera`) draws at
    the window's size × the resolution: its target is an image of that size (`View`;
    its `ImageRenderTarget::scale_factor` is the window's × the resolution, so
    `world_to_viewport` still gives window points), never written. egui sits on a
    `Camera2d` of its own at the window's size, drawing over transparent. One pass
    writes the window (`src/backdrop.rs`, `shaders/backdrop.wesl`): the 3D camera's
    picture scaled up bilinearly, egui's over it. Bevy's upscaling copies of both
    pictures don't run (`backdrop::no_copies`): at 4K they were most of what the game
    spent outside the 3D view. Keep it one pass over the window's pixels; anything more
    drawn over the whole window goes in it or egui.
  - On the web the whole canvas gets fewer pixels and the browser scales it up (the
    browser's own per-pixel work, composing the page, shrinks too: in Firefox on an
    integrated GPU that ran much smoother). `graphics::size_canvas` sets the canvas's
    inline size to the percentage of the page's with a CSS `transform: scale(…)` back up
    to it (winit sizes the window from the canvas's untransformed box), and overrides the
    window's scale factor with its pixels over the canvas's shown width, so bevy's and
    egui's logical sizes stay the page's (no override at the display's own). Pointer
    positions come from the events' offsets, in the canvas's untransformed box, so they land
    right. The menus are softer below 100 % (accepted, user's decision), the same size:
    egui's zoom comes from `graphics::display_pixels` and the base scale factor. The 3D
    camera draws straight into the canvas with egui on it (`PrimaryEguiContext` on the
    `ChaseCamera`, its pass after post-processing): no image, no `backdrop` (the module
    isn't built for the web).
  - "By the display" goes by the display's own scale factor (`base_scale_factor`, never
    the override).
  - Every post-processing pass runs at the render resolution.

## Bevy patched (`vendor/bevy_pbr`)

bevy_pbr is ours with one change (`[patch.crates-io]` in `Cargo.toml`; every change in
it marked "car-sim's patch", in `src/render/mesh.rs`): `prepare_mesh_bind_groups`
keeps each mesh slab's bind groups (`model_only`, the `skinned` pair) from frame to
frame and makes one again only when a buffer it binds was replaced (the mesh uniform
buffer grows, a slab's metadata buffer, the skin buffers, which swap every frame: the
pair for the other way round is kept too). Upstream makes them all again every frame.
The `skinned` pairs are made only while there are skinned meshes (we have none), so a
new slab costs one bind group, not three.

No further patches of bevy or wgpu (user's decision): not for their allocations a frame
either (wgpu-hal's zeroed staging copy per `write_buffer` on WebGL, bevy_render's
visible-entity lists rebuilt each frame, bevy_pbr's light code, the draw bins per mesh).
This one stays.

- Why: without storage buffers (WebGL 2) every mesh with metadata has a metadata slab
  of its own (`MeshAllocator::metadata_slabs`, a uniform buffer each), and every mesh
  made with `RenderAssetUsages::RENDER_WORLD` has metadata (bevy keeps its bounds when
  it drops the main world's copy): all of the chunks' meshes. In a town thousands of
  bind groups were made and dropped every frame on the browser's one thread
  (`prepare_mesh_bind_groups` and the drops when the frame's commands are submitted
  were a large share of its frame).
- The lightmaps' and the morph targets' bind groups are still made every frame (we
  have neither).
- On upgrading bevy: see whether upstream still makes them all every frame
  (`MeshPhaseBindGroups::reset`); if so, take the new bevy_pbr's source (its crate from
  the store's `cargo-src-bevy_pbr-<version>` tarball) and apply the patch again (the
  `wgpu` dependency in its `Cargo.toml` too, the same version as bevy's); if not, drop
  the vendored copy and the `[patch]`.
- `bevy::pbr::remake_mesh_bind_groups_every_frame` switches back to upstream's way
  (for checking the kept ones), `bevy::pbr::mesh_bind_groups_made` counts what's made.
  Made again: all of them when the mesh uniform buffer grows (a few times while the
  first chunks come), one for each new slab; none in most frames. Measure and check
  on the browser's path with shots' `WEBGL=1` and `MESHBG` (the `screenshots` skill):
  within one shot with time held still, frames drawn with kept groups (made while the
  chunks streamed in and the buffers grew) and with groups made anew are the same to
  the pixel. Compare within one shot (across two, the HUD's coolant gauge follows the
  server's real time).

## Shadows

The sun is the only light that casts (`spawn_sun`; lanterns', lamps' and shops' lights
never do). Bevy's shadow pass (per_view_shadow_pass) shows twice a frame in a trace:
its early and late halves (occlusion culling), the late one empty.

- The 3D camera carries `ShadowLodOrigin`: natively it draws into an image, and bevy
  would otherwise judge a caster's `VisibilityRange` in the sun's cascades (on the GPU)
  from the camera on the window (egui's), so ranged casters (houses' stand-ins, cars)
  lost their shadows. Keep it on any new 3D camera that draws the world.

- Each cascade draws every caster whose box it touches, and a chunk's casters are one
  mesh per layer (`scenery::Layer`), so a cascade draws whole chunks: the shadow pass
  costs about the casters' triangles near the camera times the cascades.
- What casts: houses, trees, cars (not a rim inside a tire: the tire's
  shadow covers theirs), bridges and piers, closed fences, walls and hedges from
  `fences::CASTS` up (`FenceKind::casts`), closed farmyards' walls and gates (part of the
  houses' meshes, `src/buildings/yard.rs`), the bulky things in the gardens
  and the objects and tall things (`things::casts`, power lines' supports too; a
  turbine's rotor too, not the far copies nor the wires), solar panels (the `Panels`
  layer). Nothing else: ground, roads, markings, kerbs, glass, open and low
  fences (rails, metal, guard rails), small garden things, lantern poles, the track,
  delineator posts, crops, water, tire marks (`NotShadowCaster`, or the chunk's `Small`
  and `Fine` layers). Something new drawn per chunk goes into `Objects` only if its
  shadow shows from the chase camera.
- Detailed houses cast no shadows themselves: a stand-in does, their shell with the
  chimney and dormers (`HouseCasters`, `House::roof_details`), drawn only into the shadow
  map: on `scenery::SHADOW_LAYER`, a render layer the sun has and no camera. The frames,
  sills, beams and gutters' shadows are lost; they were most of a village's casters.
  The stand-ins cast at any distance, for the simple houses beyond too: with the objects'
  material they go into those draws, and a crossfading range would give the shadow pass
  a dithering variant that discards.
- Cascades (`graphics::cascades`, the map's size `shadow_map_size`): one on Low, more
  on Medium and High, the first small. The first holds the car and the street round it
  at about a centimetre a texel; more cascades bought no
  sharper shadows, only another pass over the casters. WebGL 2 has one cascade, to the
  whole distance.

## Post-processing and time of day (`src/grade.rs`)

`GradePlugin` (added by `GraphicsPlugin`): a colour grade, in one full-screen pass with
the tonemapping (`grade::graded`, `src/shaders/grade.wesl`). The day is
graded like a modern Bond film (user's decision). Uniform fields are `Vec4`s (WebGL 2
padding).

Setting: `post on|off`. The time of day works with post-processing off too (user's
decision): `Look::ungraded`.

- **Server time** (user's decision: the game always follows the server's day and night,
  no setting for it): the cycle's looks at the server's game clock
  (`Connection::daytime`, see "The game clock" in `src/net/CLAUDE.md`), the same for
  everyone there; `grade::Clock` is set from it each frame. Before a server has told it
  (the start menu) the cycle runs on its own (`LOCAL_DAY`). The editors have no
  `GradePlugin` (their own fixed light). An old `graphics.cfg`'s lines for the time of
  day are ignored (`an_old_files_time_of_day_is_ignored`).
- Shots alone hold a time of day (`grade::Fixed`, set by `TIME` in `shot.rs`) and a
  weather (`SKY`, see "Weather's look"; both in the `screenshots` skill).

- A `grade::Look` per time of day is the grade plus the sun's and the ambient light's
  colour and strength; the cycle (`grade::Clock`) blends them. A look also tints the sky
  dome (`sky::SkyMaterial`), the fog and the clear colour (`Look::sky`).
- Night is made by the light (a weak sun, dim blue ambient, dark sky and fog); its grade
  only cools it, so lamps keep their colour.
- With post-processing the camera is HDR with `Bloom`, and `graded` tonemaps and grades
  in one pass, before FXAA: the camera's `Tonemapping` is `None` and its `DebandDither`
  off then, so bevy's tonemapping pass doesn't run, and the shader does what it did
  (TonyMcMapface's table, the dither) on each of the fringes' three samples. Keep one
  pass: a pass over the picture costs about as much as the grade itself. Without
  post-processing: LDR, no bloom, bevy's tonemapping in the main pass (`TonyMcMapface`,
  dithered, put back by `grade::apply`), and the time of day only in the lights, the sky
  and the lamps (`Look::ungraded`: the look's against the day's, times the grade's tint,
  so the day's lights are the plain ones).
- Turning it off takes `Grade` off the camera, and so off the render world's view, but
  not what the render world put there itself (`GradePipelineId`, the uniform's index):
  a render pass must ask for the camera's component (`graded`'s `With<Grade>`), or it
  runs on with a pipeline for the HDR picture that is gone, which wgpu refuses (a
  rendering error: the game quits). Any new pass on the view does the same.
- Our passes keep their bind groups (`grade::KeptBindGroups`, also the backdrop's
  `compose`): one is made only when something it binds is new (by the ids of the
  pictures, buffers and samplers it binds, the view's two pictures in turn), not every
  frame. A new pass binding something that changes puts its id into the key.
- The bloom's finest level is about a quarter of the 3D view's height (`bloom_mip`), not
  bevy's fixed 512: at 4K's half resolution a quarter of the pixels to write for a glow
  barely softer. Much below a quarter its first pass skips texels and small lights
  flicker.
- The ambient light alone lights the shade (`grade::AMBIENT` times the look's share):
  strong enough by day that shaded walls keep their colours (user's decision), without
  touching the grade. Under a high sun the walls facing away get light thrown back by the
  ground too (`Look::bounced`, `sun::Daylight::bounce`: warm, as much again as the sky's; the
  sky's alone went grey-green under the day's contrast, and at noon half of every village is in
  shade). A change to it means looking at overcast and rain too
  (`look::weathered` adds to it there) and at the car's cabin.
- In a shop's scene (`car::Away`) it's always day, with less ambient light (`Look::ROOM`), the
  sun at its fixed place (`Daylight::fixed`).

## Contact shading (`src/contact.rs`, `src/shaders/contact.wesl`)

Ambient occlusion: a soft darkening where things meet (under cars, at walls' feet, in corners,
under eaves). Setting `contact on|off`; presets: off on Lowest and Low, on from Medium on.
- **No prepass**: two full-screen passes of ours between bevy's opaque and transparent passes,
  from the depth the main pass wrote; the normals come from the depth's slope. Bevy's own
  (`ScreenSpaceAmbientOcclusion`) needs a prepass of depth and normals (every mesh drawn twice:
  CPU) and doesn't go with MSAA. What costs is the GPU, by the render resolution's pixels.
- Drawn before everything blended, so water, rain, smoke, glows, tags and ghosts stay clean;
  something new that must stay clean is blended, or writes no depth.
- It darkens all the light on a surface, the sun's too (the picture doesn't say which is which),
  so it's kept gentle. It's gone with the fog and beyond `FAR`, and nearer than `NEAR`: the cabin
  has none.
- No noise may be left to swim: the taps' turns repeat every 4 x 4 pixels and the second pass
  takes the mean of exactly 4 x 4. Change one only with the other. With MSAA a pixel on an edge
  takes each sample's own surface's shade, so no halos.
- Off, `ContactShading` is off the camera, its depth isn't readable, the picture between and the
  bind groups are dropped (`contact::prepare`). Never on the mirrors' cameras, nor in the editors
  and the viewer. Native only (WebGL 2 can't read a
  multisampled depth; without MSAA it wasn't tried); the web's menu hides it.

## The sun and the moon (`src/sun.rs`)

- **One source** of where the sun stands (`sun::Daylight::at`, from `grade::Clock` and the map's
  `sun::Compass`; the module's header has the rules). `grade::apply` puts it on the light (its
  transform and strength), the dome (`SkyUniforms::lit`) and the fog; the water takes the dome's
  and the light's, everything lit takes the light. A shader wanting the sun's direction gets it
  from bevy's directional light or the dome's uniforms, never from a constant.
- The path is a late spring day's at the map's latitude, all year (user's decision: no seasons),
  by true north, not the map's grid. Without a time of day (the editors, the catalogue viewer,
  shops' scenes) the light stands at `sun::FIXED`. The start menu's sky runs on `LOCAL_DAY`, the
  sun with it.
- **Everything goes by steps of the day** (`sun::STEPS`, the look too): between two nothing is
  written (`between_two_steps_of_the_day_nothing_is_written`). A shadow map turned at all lays its
  texels anew over the world (bevy snaps them only against the camera's moves), so shadows' edges
  may move by up to a texel a step: keep steps rare, never turn the light every frame.
- The light comes from no lower than `LOWEST` and fades out before the sun is down; the moon's
  fades in after, from high up, so night's ground stays as light as it was made to be. Lower than
  that, shadows on slopes break up into the far cascade's texels and casters come from far off.
- Under a low sun flat ground gets little of the light: `Daylight::gain` and `sky_gain` make up
  for some of it. A change to them means looking at a village street in the shade before sunset.
- **Low sun's casters** (`src/sun/casters.rs`): a cascade's box takes in all that stands under it
  towards the sun, in a town every parked car for hundreds of metres; its lower side is moved up
  to the lowest ground in the picture (the land looked up at the same few points every frame),
  on bevy's `CascadesFrusta` before the casters are looked for. The picture must be the same
  to the pixel with and without it. Counted by the shots' `MESHES` ("CASTERS").
- Towards a low sun the fog takes the sky's glow (bevy's `DistanceFog::directional_light_color`,
  the dome's formula, `sky::GLOW_POWER`), so far land still melts into the sky. It's off (no cost)
  with the sun high and at night.
- The glare is mild (user's decision): a disc brighter than white only with post-processing, so
  the bloom spreads it, and a halo; cloud, rain and fog cover them in the dome's shader.
- Things lit by normals of their own that don't follow the ground (tufts, posts) stand out against
  it under a low sun: give them the ground's slope (`crops::tufts`).

## Sky (`src/sky.rs`, `src/shaders/sky.wesl`)

A dome inside the far plane, following the camera, unlit and unfogged. Its texture,
made at startup, holds the clear sky's colour (rgb, without the sun) and the clouds' noise
(a); the dome's material (`sky::DomeMaterial`, the standard one with `sky.wesl` as its
fragment shader) draws the sun and the moon with their glow and shades the clouds from that
noise with the weather (`sky::SkyUniforms`: where the sun and the moon stand, the time of
day's tint, the weather's haze and how grey the sky has gone, where the clouds start,
how dark they are, the fog), so neither needs a new texture. `grade::apply`
writes the uniforms when they change (one mesh). `HAZE` is the clear weather's haze and
fog colour (so the land fades into the horizon). In the chase view, which looks a little
down, the low sun stands at the picture's upper edge; the driver's view has it in full.
Knobs at the top of the file; the clouds' and the discs' colours are the shader's. The editors' dome keeps the default
(`SkyUniforms::default`, fair weather).

## Weather's look (`src/weather/look.rs`)

What the server's weather (see "Weather" in `src/weather/CLAUDE.md`) looks like; local
and cosmetic. `look::Shown` follows `Connection::weather`'s `here` (the weather of the
world the camera's car is in: an event's round's own, the watched player's; fair weather
before a server tells it and in a shop's scene), eased over a second or two so a jump
(into or out of a round, a shop) doesn't flash,
and taken up only once it has drifted a step (`look::STEP`), so the sky's and the
water's materials aren't written every frame for it;
shots hold a state with `SKY` (`look::Held`). It goes over the time of day's
`grade::Look` (`look::weathered`): cloud, rain and fog weaken the sun and grey its
colour (its shadows fade against the sky light), grey the
ambient light, darken the sky, and flatten and desaturate the grade. The lamps'
`Darkness` comes from the time of day's own sun (an overcast noon doesn't light every
window), raised a little by rain and fog (`look::darkness`). The haze, the fog's colour
and the clear colour go grey (`look::haze`). The fog (`look::fog`, written only when it
changes) ends at the view distance's end or the weather's visibility, whichever is
nearer, and rain brings its start in; `graphics::apply` leaves the fog's distances to it.
The water reflects the dome's sky (tint, haze and grey from its uniforms).
- Under cloud and in fog the low sun's colours go (`weathered`: the light, the dome's
  tint, the grade's tint and highlights towards grey), or dusk turned fog and overcast
  brown and pink.
- The cars' head and tail lamps are on in rain and fog by day too, dimmer
  (`look::lamps_on`, `night.md`).

### Rain and wet surfaces (`src/weather/rain.rs`, `wet.rs`, `screen.rs`)

All follow the shown weather (`look::Shown`: the camera's realm's as told, so a watched
car's too) and the roads' wetness as shown (`look::Wet`: the physics' own closed form,
`Timeline::wetness`, at the told game time, in steps). None of it writes anything a
frame; each material is told only when what it shows has moved a step, eased in the
shader from what it showed (`wind::Eased`). An ease's times are bevy's wrapped ones:
whoever tells one tells it again when the time has wrapped (`Eased::after_wrap`, or `due`
where it's told all the time), or the shader shows what it eased from.
Dry, in a shop's scene (`car::Away`) and
before a server has told its weather, there's none of it.
- **The rain** (`rain::RainPlugin`, `shaders/rain.wesl`): one mesh of quads, a drop
  each, its home in a box round the eye in the vertices; the vertex shader moves every
  drop (falling and drifting with `wind::FROM` by `globals.time`, wrapped into the box,
  so the rain stays put in the world as the eye moves), turns it to face the eye, keeps
  it a pixel or so wide (fainter, as the wires) and folds away those over the rain's
  amount (`rain::amount`). `Graphics::particles` sets how many there are (none with them
  off, so Lowest has no rain). From the driver's seat a clear room round the eye keeps
  drops out of the cabin. Blended, unlit, fogged; no prepass, no shadows. Within WebGL
  2's limits (a vertex shader reading the view and `globals`, as the wires' and the
  trees').
- **Wet roads** (`wet::Told`, `shaders/wet_road.wesl`, `scenery::RoadMaterial`: the
  roads' and the markings' material, the standard one extended): darker, glossier,
  puddles where a slow noise of the place is high (only on a soaked road; a noise, not
  the ground's low spots) and the dome's haze by Fresnel in their sheen. The ground
  (`ground.wesl`, `GroundGrid::wet`) darkens a little everywhere, paved 2 m cells more,
  with the sheen (the land in detail by its use, with some sheen). `scenery`'s `wet` writes the materials (the houses' too) when `Told` changes: the
  wetness a step, or while wet the haze now and then (`HAZE_EVERY`); every chunk's
  ground and roads are prepared again then (as the trees for the wind, rarely).
- **Wet houses** (`surface::HouseLook`, `shaders/house.wesl`): told as the roads are; roofs, and
  whatever of the details lies open to the sky, darker and glossier with the haze in their sheen,
  walls only a little darker and dry just under the eaves; meant to be subtle. What isn't a house's
  mesh (panes, fences, the things in the gardens) has no wet look.
- **Spray**: on a wet road the treads throw off water's puffs and drops (`spray`'s
  `wet_spray`, by speed and wetness), every car the spray takes, traffic too.
- **Wet cars**: in rain every car, lorry and tractor is wet all over
  (`visuals::rained`, the finish's line
  `RAINED`), a little while the roads dry; the wading finishes' sets, so no new
  material a car.
- **Drops on the windscreen** (`screen::ScreenPlugin`, `shaders/drops.wesl`): our car's
  only, a strip just inside the glass along the cabin's outline from the windscreen's
  foot to the roof (`screen::strip`), drawn only from the driver's view while it rains;
  the dash, the pillars and the lining are nearer and hide it off the glass. No wipers
  over them (the models' are part of the shell and stand still: the backlog).
- Shots: "Weather" in the `screenshots` skill's `recipes.md`.

## Cars' meshes (`src/visuals.rs`)

- `add_car_meshes` gives at most `CARS_A_FRAME` cars their meshes a frame, the nearest
  the camera first (our own car always); the others wait (`Undrawn`) and keep what
  they had. A batch of cars coming at once (parked cars as their ground lands, traffic)
  made and uploaded all their meshes in one frame.
- A car's body and what's under it (`mechanicals`) are one mesh (`Shared::shells`, the
  same material and place), cached by `Dress::key` and `mechanicals::key`, so each new
  paint of a model is a new mesh (the undersides are kept on the CPU, as their
  triangles' lists, to go with them). `Body::shell` builds it straight into one set of
  lists, each made once at its size, body then underside, moved into the mesh as they
  are; no merging of meshes (`a_shell_is_its_body_then_its_underside`). `Model::mesh`
  (`Model::fill`) makes its tones' colours linear once per piece
  (`a_models_mesh_is_its_triangles_one_by_one` holds it to the bit). `body::Builder`'s
  meshes have no index list (every vertex its triangle's own). What a shell and an
  underside cost: the ignored `car_shell_costs`. Spans: "car meshes: …".
- **Glass** (every model's `Glass` tone): the body is one mesh with one material, so
  the glass is marked by its vertex colour's alpha (`body::model`'s `GLASS_ALPHA`; the
  paint's 1, all else `body::MATT_ALPHA`; opaque materials ignore it) and `shaders/wet.wesl` draws those
  faces as glass: much smoother than the paint (a small, sharp highlight of the sun and
  the lamps, where the paint's is broad and soft) and mirroring the sky by Fresnel
  (faint face on, strong at a grazing angle, capped short of white), the sky being the
  fog's colour (the haze at the horizon, so it follows the time of day and the weather
  with no material written; darker below the horizon). The shader puts the material's
  own alpha back, so a ghost's glass is as see-through as the rest. That one sky colour is
  what it mirrors with "Car reflections" off (and a ghost's always). From the cabin the glass is culled (single-sided), so
  the driver's view is clear and shows no reflection. Shots: "Car glass" in the
  `screenshots` skill's `recipes.md`.
- **Car reflections** (`Graphics::car_reflections`; presets: off on Lowest and Low, on from
  Medium on; the web can switch it on): paint and glass mirror a calculated surroundings
  (`surroundings` in `wet.wesl`): the dome's gradient with the light's glow, the horizon, a soft
  jagged line of trees whose heights are places on the map (so it goes past as the car
  drives), the land in the light the land has, the road right below. No environment map (there
  is none in the game), no pass, no texture; the cost is the car's own pixels.
  - All that goes with the time of day is read from the view (the fog's colour and glow,
    the lights): nothing is told for it. Only how grey the sky has gone isn't there: it's
    in the body's shared material in `GREY_STEPS` steps (`visuals::Around` in the `Finish`), so a
    change of weather swaps every body's handle a few times, as the rain does; the
    wheels' and other parts' materials stay.
  - Off, the body's material has another key (`WetLook::mirrors`) and its shader no
    `CAR_REFLECTIONS`: none of it is compiled in.
  - What's paint is told by the alpha alone, set when the mesh is made (`mesh_color`,
    `Builder::matt` for addons and what's under the car): a new tone, or anything else drawn
    into a body's mesh, is matt unless its alpha is 1. Rims and lamps mirror nothing.
  - The coat is mixed over the lit paint (`coated`): on dark paint the bright sky shows, on light
    paint the dark trees and land. It's meant to be plain at a glance in the chase view (user's
    decision), but no mirror finish: a car's colour stays, so most of the mirrored hue is left
    out. What reads as gloss is the edge: the sky is brightest right over the trees' tops and
    dark upwards (`BAND`), brighter than the dome is there. An even sky, however strong, only
    makes a black car grey all over; under a grey sky the band is weak (`BAND_GREY`), and only
    a share of a low sun's glow is in the paint (`PAINT_GLOW`).
  - The trees' tops (`TREES_UP`) decide where the line runs: higher ones bring it onto bonnet and
    roof in the chase view and up the doors. No edge is sharper than a pixel's change of the
    mirrored ray (`blur`), so it doesn't flicker on small or strongly curved parts.
  - Wet, it mirrors a little more; in a room much less (`PAINT_ROOM`). It fades out with the
    distance (`PAINT_FAR`). The glass mirrors more face on than without the setting
    (`GLASS_FACING`).
  - In shops' scenes (`InScene`) it's a plain lit room; the gas station's, in the open, and
    the catalogue viewer (no fog, no settings) take the sky.
- A car's parts are posed only when its `Motion` changed (`pose_parts`): a still car
  writes nothing a frame.
- Every mesh of a car (a rig's too) and of the traffic lights is drawn only to a little
  past the fog's end (`graphics::EndsInFog`, an abrupt range following the view
  distance): beyond, each of its pixels would be the fog's colour, so it's the same
  picture, and such a car isn't posed, drawn or in the shadows (bevy judges a range
  from the camera for the sun's cascades too, which end well short of the fog). The
  server sends cars much further out. Something new drawn per car takes it too.
- Another car's small parts (arms, uprights, springs, dampers: `PartKind::small`; a
  rig's spokes) are drawn only within `PARTS_RANGE` of the camera (an abrupt
  `VisibilityRange`; popping is fine, user's decision); our own car's always. Every
  close view (chase, driver's seat, shops' scenes, watching) is well within: keep it so
  for a new one. A part of another car (or rig) that no view saw last frame isn't posed
  (`stale`) until one does, showing its old pose for that one frame.
- A car's small parts exist only near (`near_parts`, from what `SmallParts` keeps of
  its corners): spawned within `PARTS_RANGE` and `PARTS_AHEAD`, despawned beyond it and
  `PARTS_GONE` (so a car at the edge isn't spawned anew every frame); our own car's
  always. Bevy propagates a hidden entity's transform all the same, so far cars' parts
  cost every frame while they existed. A rig's spokes are always there (few rigs).
- A car's wheel is two meshes of its real size (`src/rims.rs`): the rim of its design
  (`RimLook` in the rim's file: spokes, pairs or a pressed disc, from the hub's face to its lip,
  so width and offset show) and the tire, one for each design and size, shared by all cars on
  them; some 200 triangles each at any distance, no spokes of their own. A rig's are still the
  shared cylinder with two bars.
- A popped tire is the tire's own entity with the flat mesh (`Part::tire`, swapped by
  `pose_parts`), unspun.
- What a moving car still costs every frame: its other meshes (body, lamps, tires,
  rims) moved, so extracted and prepared again, and near, its small parts. Count them
  with the shots' `MESHES`.

## Mirrors (`src/mirrors.rs`)

Our car's door mirrors and interior mirror show the world in the driver's view; the
module's header says how (a camera at the eye reflected in each glass, an off-axis
`MirrorProjection`, its picture on the glass) and what it costs. A model marks its
glass with the `Mirror` tone (see "Mirrors" in `tools/models/CLAUDE.md`); a model
without any has no mirror camera.

- **Eyes elsewhere** (`Glass::aimed`): the model aims each glass for `CarSetup::eye`, the car's own seat.
  With another seat, or the seat moved (`CarSetup::eyes_moved`), the camera takes the glass turned until it
  shows the new eyes the same view, then tilted as the player set it (`adjust::mirror_tilt`). The mesh and
  its picture stay: only the camera is aimed otherwise, nothing written while nothing changes.
- Settings: "Mirrors" (`graphics::Mirrors`: off, the rear-view mirror only, all) and
  "Mirror resolution" (`MirrorResolution`: the picture's pixels along the glass's
  longer side). Presets (user's decision): Lowest and Low off (so the web's default
  is off; it can be switched on there), Medium all at low resolution, High all at
  medium.
- **"Limit mirrors to 30 fps"** (`Graphics::mirror_limit`; user's decision: an option, on by
  default and in every preset, a settings file without its line reads as on): the mirrors
  shown take turns, as many drawn a frame as give each 30 pictures a second
  (`mirrors::a_frame`), the same number every frame. It goes by the rate the settings aim
  at (`graphics::aimed_rate`: the frame limit and, with vsync, the display's refresh rate),
  never by measured frame times: a slow moment must not make more work. Where neither is
  known (the web) it takes 60. Off, every mirror shown is drawn every frame.
- **Never switch a camera on and off in turn**: one frame with `is_active` false and bevy
  drops all it retains of the view (its bins, every mesh's pipeline, its view key) and
  makes it again on the next: more than the frame off saves. So the mirrors share
  cameras that stay active, each moved from mirror to mirror (target, transform,
  projection), where only the meshes coming into view and leaving it cost
  (`take_turns`; the module's header). While they take turns their pictures all have one
  size, or bevy's `TextureCache` would drop and make the cameras' textures again.
- A mirror's image is shown only while it was drawn since the mirror came into view
  (`Turn::has_picture`): a new one is first in turn, never an old picture.
- **Every other 3D camera query leaves the mirrors out**: a system that looks for "the"
  `Camera3d` (sky dome, scenery streaming, sounds, crops, name tags, …) filters by
  `mirrors::MainView` (a `Camera3d` without `MirrorCamera`), or it finds several
  cameras (or follows a mirror's). A new one must too. The fog is the one thing a
  mirror camera takes from the weather (`weather/look.rs` writes both: `mirrors::Fogged`).
- **What mirrors leave out**: `mirrors::MAIN_ONLY` is a render layer only the main 3D
  camera (and the editors' `FlyCamera`) has besides layer 0; the chunks' `Fine` layer
  and the crops' canopy and tufts are on it alone, and the nearer levels of the ready-made
  trees (a mirror shows their far form). Small things a mirror wouldn't show
  go there; a new main 3D camera needs both layers.
- **No shadows in mirrors** (Claude's choice: no way to keep a camera out of the sun's
  cascades without patching bevy): the projection's cascade corners are a box far up,
  so its shadow passes draw nothing and everything in a mirror is lit. Under a low sun
  the reflection is a little brighter than the view out of the window. Each mirror
  still costs one pass of the casters' culling a frame for its empty cascades.
- The cameras, images and pictures are made by `fit` only when the car, its looks, the
  settings or the models change; `aim` writes a camera's target, transform and projection
  only when they changed (before `CameraUpdateSystems`, or the projection drawn with is
  last frame's: another mirror's), the picture's visibility with `set_if_neq`, and no
  material while driving.
- A mirror's image is the camera's own `Rgba16Float` target, its glass an unlit
  material (`REFLECTANCE`): no exposure scaling, so it matches the view only while the
  main camera's exposure is bevy's default.

## Blended things (`src/blended.rs`, `water::DRAWN_FIRST`)

Blended (half transparent) meshes are drawn in the order of their middles (the mesh's
bounding box's, in the world), farthest first, and write no depth.
- Bevy 0.20 keeps a blended mesh's place in that order from when it was last queued
  (when it came into view, or its mesh or material changed), not from where it is now.
  `blended::BlendedPlugin` (in `CorePlugin`) marks the material handle of every blended
  mesh that moved as changed (`StandardMaterial`, `CarMaterial`), so it's queued again
  where it is (name tags, ghost cars, the helicopters' and markers' blended parts). A new
  material type with blended meshes that move needs a line there.
- The water is drawn before everything else blended (`water::DRAWN_FIRST`: its
  material's `depth_bias` counts in the order only; `WaterLook::specialize` takes it out
  of the pipeline's depth bias again), as a chunk's water is sorted by the chunk's
  middle. So nothing blended is ever seen through the water: a ghost car's wheels under
  the surface show as if there were none.
- Tire marks are drawn right after the water (`tire_marks::DRAWN`, half of
  `DRAWN_FIRST`, likewise only the order).
- The spray's and the wake's meshes are rebuilt every frame, so they're queued anew each
  time, by the middle of their quads (their entities sit at the camera, which doesn't
  count).
- `depth_bias` on a `StandardMaterial` is both the order and the pipeline's depth bias:
  for the order alone, zero it in the extension's `specialize`.

## Tire smoke and dirt (`src/spray.rs`)

`SprayPlugin` in `CorePlugin`: every car drawn within `RANGE` of the camera (ours, other
players', traffic), from its `Looks`, `Motion`, `Moving` and drawn `Transform` alone.
- Each car's wheels are followed once a frame for the smoke, the tire marks and wading
  (`spray::follow_wheels` into `spray::Wheels`, before them all: the centres always, the
  treads and their slip while the particles are on); the smoke keeps only what each
  wheel owes in particles. A new reader of the wheels reads `Wheels`.
- A wheel's slide comes from how the car really moves (`looks::Moving`, `spray::tread`),
  never from how the drawn car moves: what's drawn glides after a correction or a hiccup
  in the link (`car::Correction`, remote cars' `Drawn`), which would read as a slide. A
  car without `Moving` (shop scenes) goes by its drawn speed and spin change; a wheel
  drawn moving over `JUMP` between frames was put somewhere. Tests measure with
  `spray::SlipMeter`.
- Asphalt and cobbles smoke from sliding only; off the road rolling and sliding throw up
  puffs and chunks per surface (`rates`, `particle`). A wheel standing in water
  (`Terrain::wading` over `WET`) throws up water whatever the ground; going in, a burst.
- One blended unlit mesh of camera-facing octagons (the texture's circle: a quad's
  corners are clear) rebuilt back to front every frame into the same buffers
  (`PostUpdate` in `PlaceTags`), dimmed by `grade::Darkness`; its entity sits at the
  camera (vertices relative to it). `Graphics::particles` sets how many (`MOST`) and how
  much they may cover (`COVERAGE`).
- Heavy smoke's cost is the GPU's blending (big soft puffs, many layers deep where the
  camera looks through the cloud; the CPU's part, the spray's systems, is a small
  fraction of a millisecond). It's bounded: the puffs cover at most `COVERAGE` screens a
  frame (each's area on the screen, clipped to it). Past it those largest on the screen
  are thinned (`thinned_share`; by each puff's fixed `rank`, fading over `THIN_BAND`, so
  none pops), and each kept stands for as many layers of itself as went (the second
  UV's x; `shaders/puffs.wesl` makes its opacity `1 - (1 - a)^n` texel by texel): the
  cloud as dense on average, a little coarser. That compensation must stay in the
  shader: raising the vertex colour's alpha instead saturates at the puffs' soft edges
  and the cloud looks thinner. Chunks are never thinned.
- The smoke needn't look exactly the same after a change, only roughly authentic (user's
  decision): a change to it is judged by eye on shots, not by comparing pixels.
- Shots: a burnout, in the `screenshots` skill's `recipes.md`; the smoke's cost by
  `SMOKE` ("Measuring tire smoke" there).

## Tire marks (`src/tire_marks.rs`)

`TireMarksPlugin` in `CorePlugin`: dark streaks where a wheel slides or spins on
asphalt (cobbles fainter, nothing elsewhere), for every car the spray takes, from the
same slip (`spray::Wheels`, so remote cars and traffic by their `Moving`). The module's
header has the rules.
- A ring of meshes of `BLOCK` segments each; the newest segment overwrites the oldest.
  Only the block written to is uploaded again: the fade is the shader's
  (`shaders/tire_marks.wesl`, from each end's time laid in the first UV and bevy's
  `globals.time`), so a mark's look never needs the mesh changed, nor the material
  (written once: the time's wrap period and `FADE`). Times laid are bevy's wrapped
  (`Time::elapsed_secs_wrapped`); an age below zero is a wrap (`tire_marks::age`,
  the shader likewise), so a block whose marks have all faded is cleared (`Block::left`),
  or they'd come back a wrap later.
- `Graphics::particles` sets how many blocks (off: none, all marks gone); changing it
  clears them (`Marks::resize`).
- Lie `LIFT` over the physics' ground (over the asphalt's ribbon and its paint) with a
  pipeline depth bias of their own (`BIAS`, set in `specialize`); the material's
  `depth_bias` is only the order (`DRAWN`: after the water, before everything else
  blended), so the smoke is always drawn over them.
- Unlit near-black: blended, they darken whatever is under them, day or night.
- Tests lay marks with `Marks::lay` from a `Contact` alone.

## Delineator posts (`src/delineators.rs`)

White posts with a black band and reflectors ("Leitpfosten") on both sides of the main
roads outside villages, `delineators::SPACING` apart, for the sense of speed. The
module's header has the rules (which roads, where not, which reflector faces whom).
- Scenery only (user's decision: no collision): found from the map's roads in the game
  when the scenery is built (`Delineators::new`, with the other scenery, again on
  `scenery::Reload`), never baked and not on the server. Deterministic.
- Each chunk's posts and reflectors are two meshes of their own at the chunk's middle,
  drawn within `delineators::RANGE` (an abrupt `VisibilityRange`: fine on the web).
- Their sides' normals lean up (`lean`), so a post in its own shade still reads white
  under the high sun.
- At night the reflectors glow (`scenery::ReflectorGlow`, set by `night` with the
  windows), everywhere alike: no light of ours reaches them but the head lamps, so the
  glow stands in for being caught by them.
- Shots: "Delineator posts" in the `screenshots` skill's `recipes.md`.

## Trees (`src/trees.rs`, `src/trees/`, `src/shaders/placed_trees.wesl`)

Where trees stand, their kind, size and crown are `trees::Forest`'s, whatever they look like
(the obstacles use the same). How they're drawn is the setting "Trees" (`graphics::Trees`,
user's decision):
- **Simple** (Lowest, Low, the web): a mesh a chunk (`Forest::mesh`, `Layer::Trees`), a few
  flat faces a tree. `the_simple_trees_are_as_ever` holds them to the bit.
- **Detailed** (Medium): clumpy crowns in flat faces near, the simple forms far off.
- **Leafy** (High, the editors): branches and cut out leaves near (firs: soft tiers with
  ragged tips), soft clumps with large leaves in the middle, the simple forms far off.

The last two are ready-made trees placed by the GPU:
- `made.rs` draws some variants of every `Shape` at every `Level`, all levels from one `Plan`
  (so they agree in height, width and mass), once in a game, on the chunks' builder's thread.
  Tests hold the levels' agreement, the triangles' budgets (`Level::budget`), the normals and
  that nothing floats loose.
- `placed.rs`: a chunk hands over a few words a tree (`Placed`: place, turn, height, width,
  colour, lean, sway) and lists of which tree has which run of ready-made faces. The vertex
  shader looks all of it up in two storage buffers; the meshes are only indices, shared by all
  chunks, so everything batches. The module's header has the rest.
- **Nothing per tree on the CPU after a chunk's build, no entity a tree** (user's decision: the
  CPU is the limit). A chunk has one entity a level (more only past `MOST_FACES`).
- Levels cross over by the tree's own distance in the shader, dithered, the pixels of one the
  gaps of the other: a new level must keep that sum (`share`), and an entity's
  `VisibilityRange` must reach past the last tree it may draw (`AROUND`).
- Shadows: `Level::Caster` stands in near the eye, the far form casts beyond (`CASTS`, past
  where shadows are drawn). In a mirror only the far form is drawn, near trees too: the shader
  knows a mirror by its lopsided projection, so the main view's must stay symmetric.
- The shader's prepass is the shadow map (an orthographic view) and, with motion blur, the main
  view's: there it leaves out what the main pass covers only in part (or the leaves' smoothed
  edges would show the sky).
- Leaves' edges are smoothed by MSAA (`AlphaMode::AlphaToCoverage`), cut without it; no blending.
- The wind is in the buffer's first words, told on the wind's beat without writing the material,
  so nothing is prepared again for it.
- Hedges: their bodies are the fences' (`fences::hedge`); the ready-made trees add leaves round
  them (`Shape::Hedge`, `Shape::TallHedge`), near and in the middle.
- The gardens' bushes among the things (`thing::BUSH`) are drawn as trees' bushes too
  (`Things::bushes`); with the simple trees as the few faces they always were.
- WebGL 2 has no storage buffers: without them (`placed::drawable`) the simple trees are drawn
  whatever the setting, and the web's menu has no row for it. A second way to place them there
  isn't wanted.
- Costs: the ignored `tree_build_costs` (a chunk's build and upload by setting). Shots: "Trees"
  in the `screenshots` skill's `recipes.md`.

## Foliage (`src/scenery/foliage.rs`, `src/terrain/growth.rs`, `src/shaders/foliage.wesl`)

The setting "Foliage" (`Graphics::foliage`, High only; not on the web nor in the editors): grass,
flowers, weeds, a wood's ferns and brush, reeds, on the ground round the eye.
- **The GPU places every plant** (user's decision: the CPU is the limit, nothing per tuft on it).
  One entity, one draw, one mesh of nothing but indices, the same number of leaves always. A
  level (`LEVELS`) is a square of cells round the eye; a cell's tuft has its place, kind and size
  from the cell's place on the map, so it stays put as the eye moves, and it shrinks away before
  its level's end. A frame's CPU work is one small write (our car's box), whatever grows.
- What the shader knows of the ground is a word every half metre (`Terrain::growth`), made with
  the chunk by the builder from its ground, water and roads as drawn, written once into the
  chunk's block of one buffer. `blocks` covers every chunk that may be loaded.
- **Where things grow is decided there alone**: a plant needs all four points round it open.
  Something new on the ground that nothing should grow through closes its points in `growth`
  (roads and junctions, the villages' paving, `PLAIN` ground, houses, `Things::floors`).
  `plants_stand_only_where_things_grow` holds it to the physics' ground over all of Gerach.
- The colour is the ground's at that spot: the shader has copies of `ground.wesl`'s noises and
  colours (`the_shader_reads_what_is_written` compares some, not `grass`'s mixing: change both).
  Whether the ground is drawn in detail or plain, the plants follow (`Look::more`).
- Along the roads the grass is as short as the ground there is drawn mown; none on the worn edge.
- Only the main view draws it (`mirrors::MAIN_ONLY`), it casts no shadows and isn't in a prepass
  (contact shading takes the main pass's depth and does darken it).
- Off, the entity, the mesh, the material and the buffer are gone and its systems don't run
  (`turned_off_nothing_is_left`); switching makes the chunks again, as the ground's detail does.
- Costs: the ignored `foliage_build_costs`; shots: "Foliage" in the `screenshots` skill's
  `recipes.md`.

## Trees in the wind (`src/wind.rs`, `src/shaders/sway.wesl`)

- One `wind::Wind` per game (`WindPlugin`, added by `SceneryPlugin`, so the editors have
  it): from `FROM` everywhere, always; the gust is a random walk (`GUSTS`) from a fixed
  seed, so shots with `STEP` are repeatable. Nothing goes to the server; the ambience's
  wind and rustle take the same gust (see "Ambience").
- (The simple trees'; the ready-made ones' shader has a copy of the bend, which must stay the
  same.) Each chunk's trees and bushes (`trees::Forest`) are a mesh of their own
  (`trees::TreeMesh`), not in the objects mesh; hedges, houses and fences stay still.
  Per vertex: UV0 = height on its tree (0 at the trunk's foot, 1 at the top) and the
  tree's phase; UV1 = how far its top sways in a full gust (`Kind::sway`) and how
  quickly.
- A placed plant (`Terrain::plants`) is drawn as tall as its size and, where the bake
  gives its crown's radius (`Plant::crown`: the survey's trees), its crown that wide
  (`Tree::wide`, within `WIDE` of its kind's); a `Conifer` is drawn as the forest's
  spruce. A hedge of the survey's is as thick as its `Fence::width` (drawn and solid).
- `wind::SwayMaterial` (`StandardMaterial` extended by `Sway`, uniforms at binding 100)
  has a vertex shader only, the same file for the main pass and the prepass (shadows;
  `@if(PREPASS_PIPELINE)` picks the imports). The offset is horizontal and grows with
  the height squared, so trunk feet never move.
- Only per-tree values and the height move a vertex, so a tree's triangles (each with
  its own vertices) stay joined; never feed the shader the vertex's world position
  (precision, as the water's noise).
- The time is bevy's `globals.time` (`Time::elapsed_secs_wrapped`, wrapping every hour:
  then the trees jump once). The main pass imports it from bevy's view bindings; the
  prepass's view layout (the shadows' too) has it at binding 1, which no bevy shader
  module declares, so `sway.wesl` declares it there itself under
  `@if(PREPASS_PIPELINE)` (`crop.wesl` too).
- **Never write the material every frame** (a material asset changed makes bevy prepare
  every mesh using it again: some hundreds of chunks' trees, see "Cross-cutting rules"
  in the root note). What changes is the gust, told every `wind::TOLD_EVERY`
  (`wind::Told`, `wind::Eased`: the shader eases from what it showed to the gust then,
  so the trees show the wind's gust that late, in straight lines between); the lean,
  swing and shake in a lull and a full gust are constants in the uniform, mixed by the
  shader. Count meshes prepared again with the shots' `MESHES`.
  The crops' material is told on the same beat (`crops.md`); the water's at most as
  often (`water.md`).
- `trees_sway off` zeroes the motion (the same mesh and shader). Within WebGL 2's
  limits (`WGPU_SETTINGS_PRIO=webgl2`), but the prepass's own `globals` was never tried
  under WebGL 2 (the backlog).
- Shots: "Trees in the wind" in the `screenshots` skill's `recipes.md`.
