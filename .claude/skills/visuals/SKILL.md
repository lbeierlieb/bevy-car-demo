---
name: visuals
description: Graphics settings and render resolution (src/graphics.rs), post-processing and the colour grade (src/grade.rs, src/shaders/grade.wesl), day/night, lamps and night lights (src/night.rs), the sky dome (src/sky.rs), tire smoke and dirt (src/spray.rs), the water's surface (src/water.rs, src/shaders/water.wesl), trees in the wind (src/wind.rs, src/shaders/sway.wesl), wading cars' wake and wet look (src/wading.rs, src/wake.rs, src/shaders/wet.wesl). Use when touching any of them.
---

# Visuals

All of this is local and cosmetic: nothing is sent to the server (but for "other cars'
motion" asking it for more, below), the clock isn't shared online.

## Graphics settings (`src/graphics.rs`)

`GraphicsPlugin` is in `CorePlugin`; the editors don't have it and draw at the nicest.
`Graphics` (`graphics.cfg`), all applied live, no presets (user's decision):

- shadows: off; low (1 cascade, 1024², 60 m); high (4 cascades (WebGL 2 has only the
  first), 2048², 120 m)
- antialiasing: off, FXAA, MSAA 4×
- view distance: near (fog 120–320 m), far (180–480 m); `scenery` loads chunks to the
  fog's end + 80 m and drops them past + 180 m
- render resolution: 50/75/100 %
- post-processing and the time of day (see below)
- tire smoke and dirt (`particles off|low|high`)
- buildings (`buildings simple|detailed`, see "Lamps and night lights" for the houses)
- water (`water simple|detailed`, see "Water")
- trees in the wind (`trees_sway on|off`, menu "Trees in the wind", on by default
  natively and on the web; see "Trees in the wind")
- crops (`crops off|canopy|tufts`, `graphics::Crops`, menu "Crops": "Off", "Canopy",
  "Canopy and tufts"; natively canopy and tufts, the web the canopy; see "Crops")
- other cars' motion (`other_cars reckoned|simulated`, `OtherCars`; menu "Other cars'
  motion": "Carried on" / "Simulated (the nearest)"; default carried on everywhere):
  simulated, the game drives the nearest 6 named cars (players', AI drivers') on itself
  between the server's states instead of dead reckoning them, 2–3.5 % of a core each.
  The one setting here that talks to the server (it asks for those cars' whole states);
  still only a view. `graphics::drive_others` sets `net::remote::DrivenHere`; see "Other
  cars driven on here" in `src/net/CLAUDE.md`.
- natively: vsync and a frame rate limit (a sleep in `Last`)
- "Show frame rate" (`fps on|off`, off by default): fps and ms averaged over half a
  second top right, orange under 50, red under 30; the gizmos' position goes under it.

A rendering error quits the game (as bevy's default does), but first forgets the saved
settings (`forget_on_render_error`, not on a lost device), so a setting this GPU can't
draw can't make every start crash: the next start is on the defaults.

Vsync, the limit and "Show frame rate" are on the central menu's Display screen but kept
in `Graphics` (user's decision).

Defaults: web low/FXAA/near/75 % on a display with scale factor ≥ 1.5 (else 100;
settled once the window is known), post off, particles low; native high/MSAA/far/100 %,
post on, particles high; buildings and water simple on the web, detailed natively.

Render resolution: the 3D camera (`ChaseCamera`) always draws into an image (`View`,
window size × resolution; `ImageRenderTarget::scale_factor` = window scale × resolution,
so `world_to_viewport` still gives window points). egui sits on a `Camera2d` of its own
(order 1; `EguiGlobalSettings::auto_create_primary_context` off) that paints the image
over the window at the start of every egui pass (`Backdrop`, an `egui::Plugin`):
bevy_egui runs the pass in `PostUpdate`, so painting from `Update` would be lost, and
background-layer shapes draw in the order added. At 100 % the shot is pixel for pixel the
same as rendering to the window.

## Post-processing and time of day (`src/grade.rs`)

`GradePlugin` (added by `GraphicsPlugin`): a colour grade as bevy's
`FullscreenMaterial`, one full-screen pass in `src/shaders/grade.wesl` (embedded as
`embedded://car_sim/shaders/grade.wesl`): exposure/tint, sky (bright pixels high on
screen) held down, saturation, black crush, S-curve, split toning (teal shadows, warm
highlights), shadow lift, vignette, grain, colour fringes at the corners. The day is
graded like a modern Bond film (user's decision). Uniform fields are `Vec4`s (WebGL 2
padding).

Settings: `post on|off`, `time day|dusk|night|cycle` (`TimeOfDay`, default cycle),
`day_length` (minutes, `DAY_LENGTHS`, default 24), `day_night on|off` (off: always day,
still graded).

- A `grade::Look` per time of day (DAWN, DAY, DUSK, NIGHT) is the grade plus the sun's
  colour/strength and the ambient light's (shares of `grade::SUN`, `AMBIENT`). The cycle
  (`grade::Clock`: 0 sunrise, 0.25 noon, 0.5 sunset, 0.75 midnight, starts at 0.12)
  blends them; a look also tints the sky dome (`sky::SkyMaterial`), the fog and the
  clear colour (`Look::sky`).
- Night is made by the light (sun 7 %, dim blue ambient, dark blue sky and fog); its
  grade only cools it, so lamps keep their colour.
- With post-processing the camera is HDR with `Bloom` (0.04 by day + 0.2 × darkness) and
  the grade runs after tonemapping, before FXAA (`schedule_configs`). Without it: the
  plain day's lights, LDR, no bloom.
- In a shop's scene (`car::Away`) it's always day. The sun's direction doesn't move.

## Lamps and night lights (`src/night.rs`)

Every car's lamps are on at night. `grade::Darkness` (0 day … 1 night, from the sun's
share) scales the emissive of `night::Glow` (head and tail lens materials, shared) and
`scenery::WindowGlow`.
- `Body::lamps` (`body::model::Lamps`) makes per-chassis lens meshes a little proud of
  the model's lamps (head lamps: lamp-tone faces in the front half, behind them the
  number plate's; tail lamps the `TailLamp` tone), drawn as children of each car's body
  with a `night::HeadLamp` or `RearLamp`. A ghost has them too, hidden
  (`night::lamp_shown`; solid lenses on a see-through car): cars are only drawn when
  their `Looks` change (`visuals::add_car_meshes`), and one bought or changed in a shop
  is a ghost then and solid later without being drawn again, so its lenses are made
  anyway and hidden (test `a_car_drawn_as_a_ghost_has_its_lamps_once_solid`). None
  until the car's model has come (`visuals` and `night::lights` draw again then).
- Brake and reverse lamps on every car, day or night (user's decision): the models have
  no reverse lamp, so `split_tail` cuts each side's tail lamp across the car where the
  inner part is `REVERSE_SHARE` (a third) of the lamp as seen from behind
  (`tail_cuts`; by width, the Tessel's wrap-round lamps left a sliver), triangles over
  the cut cut in two; the inner part is the reverse lamp (user's decision). That part and the middle one (between it and the indicator, below) carry a
  `night::RearLamp` and take one of the shared `Glow` materials per frame
  (`light_rear_lamps`: reverse white on the inner part in reverse, else brake red
  braking, else the tail's night glow), so many traffic cars still batch; a ghost's are
  hidden. The brake and reverse glow blend from a day value (bright enough in the sun,
  with bloom where post-processing is on) to a night one (`BRAKE_GLOW`,
  `REVERSE_GLOW`); the brake's at night is ~4× the tail's.
- Indicators (no amber lenses or side repeaters on the models): the outer third of each
  head lamp (seen from the front) and tail lamp (seen from behind) is cut off the same
  way (`INDICATOR_SHARE`, `split_heads`, `split_tail`, all cuts by `cuts`), a lens per
  corner (`body::model::Lamps::indicators`, front left, front right, rear left, rear
  right; the Skerry has no head lamps, so its front ones are empty) with a
  `night::Indicator`. `light_indicators` gives it the shared amber `Glow::indicator`
  while its side's indicator is on and lit in the blink, else the material of the lamp
  it's part of (head glow; behind, as the tail's middle part: brake or tail), swapping
  handles only on change. The blink is each game's own (`blink_lit`: `BLINK_ON` 0.4 s,
  `BLINK_OFF` 0.3 s, ~1.4 Hz; a phase per car from its entity, so a queue doesn't blink
  in step); only on/off comes with `Motion`. Amber glow `INDICATOR_GLOW` (3.5, 1.1, 0
  by day, 4, 1.25, 0 at night): brighter or with more green it washed out towards
  white-yellow under the grade, and next to a lit brake lamp (salmon by day) it's told
  apart by its hue. A third, not a quarter: a quarter of the tall narrow tail lamps
  (Vireo, vans) was a sliver from behind. Shots: "Lamps" in the `screenshots` skill's
  `recipes.md`.
- What's lit comes from each car's `Motion::lamps` (`looks::Lamps`): our car and the
  server's (players', AI racers') from `Lamps::of` (the pedal past `BRAKE_LAMP_PEDAL`,
  not the handbrake; `Drivetrain::reversing`: gear −1 or the lever in R), traffic from
  its driver (`Shifter::brakes`: slowing harder than `ENGINE_BRAKING`, or standing and
  not pulling away), sent in `Motion` as a byte (bits: braking, reversing, left and
  right indicator; both indicators are the hazard lights). Players' indicators are
  never on (no keys yet). Shop scenes' parked cars use `Motion::parked` (none lit).
- Houses (`buildings.rs`): walls on each outline's fitted rectangle (`Footprint`), the
  kind by the `building` tag (`BuildingKind`: house, garage, barn, shed, church, plain),
  a tagged `roof:shape` or one by rule (`Shell::of`: flat on split pieces, garages and
  small sheds; hipped on ~65 % of square-ish houses, half-hipped ~15 %, mansard on a few
  large ones, else gabled; pitch 35–50°), tagged colours or palettes (`RENDER`, `TILES`,
  `BOARDS`, `PLAIN`), half-timbering on 15 % of houses in an old core (the bake's
  `Building::core`: within 150 m of a church), a church's tower with a spire or (30 %) an
  onion dome. Every choice is hashed from the OSM id (`roll`). Windows 1 × 1.2 m every
  3.2 m per storey, 3 cm off the wall, the door's place left free on the side facing
  the road (`Building::front`); unlit glass in the objects mesh, 40 % (by hash) in a
  chunk mesh of their own with the glowing material, the same on both levels.
  - Levels (`Graphics::buildings`): simple (`House::shell`: walls, roof, gables, the
    tower; ~57 triangles a house over Gerach, as before ~55) and detailed (adds
    `House::details`: frames, sills, shutters, window boxes, doors, chimneys, dormers,
    beams, gutters, a barn's battens; ~606). On detailed, each chunk has both meshes,
    placed at the chunk's middle with a `VisibilityRange` each (`DETAILED_RANGE`,
    140–170 m, crossfading): the range is measured to the entity's origin, so a
    mesh at the world's origin was never drawn. Where the device has fewer than 6
    storage buffers (WebGL 2) the ranges are abrupt instead, switching at 155 m
    (`scenery::crossfades`, `house_ranges`): bevy 0.20.1 draws a crossfade there from a
    1024-byte uniform array that its view layout declares as at least 16 bytes (group 0
    binding 14), so the first crossfading mesh fails pipeline validation and the game
    quits; abrupt ranges don't read that buffer. Only use abrupt `VisibilityRange`s on
    the web. Natively `WGPU_SETTINGS_PRIO=webgl2` gives WebGL 2's limits (reproduces it;
    keep the view near there, as Vulkan packs vertices into one slab that outgrows
    WebGL 2's 256 MB buffer limit at far, which WebGL 2 itself doesn't do). On simple the detailed ones are never
    built. Changing the setting rebuilds every chunk (`scenery`). Densest chunk: simple
    2246 triangles in 0.21 ms, both levels 0.82 ms (`densest_chunk`, ignored).
- Our car (`car::Car`) has two `SpotLight`s at its head lamps (no shadows), hidden by
  day, and two weak, wide ones at its reverse lamps aimed back and down
  (`REVERSE_LIGHT`), shown at night in reverse; none until its model has come. Other
  cars get no real lights.

## Sky (`src/sky.rs`)

A dome (900 m, inside the 1000 m far plane, following the camera), unlit and unfogged,
with a texture made at startup (2048×512, lat-long of the upper half): gradient from
`ZENITH` to `HAZE` (also the fog's colour, so the land fades into the horizon), the
sun's glow and disc towards `SUN` (also where the directional light sits), and a flat
value-noise fbm cloud layer seen in perspective (octaves finer than a texel dropped).
Knobs at the top of the file. The sun is 59° up, so it's never in the chase view.

## Blended things (`src/blended.rs`, `water::DRAWN_FIRST`)

Blended (half transparent) meshes are drawn in the order of their middles (the mesh's
bounding box's, in the world), farthest first, and write no depth; what's solid hides
them by the depth test as anything else.
- Bevy 0.20 keeps a blended mesh's place in that order from when it was last queued
  (when it came into view, or its mesh or material, handle or asset, changed), not from
  where it is now. `blended::BlendedPlugin` (in `CorePlugin`) marks the material handle
  of every blended mesh that moved as changed (`StandardMaterial`, `CarMaterial`), so
  it's queued again where it is: name tags, ghost cars, the helicopters' and markers'
  blended parts. A new material type with blended meshes that move needs a line there.
  Without it a tag was sorted as where it was spawned and a ghost car as where it became
  one, and whatever blended lay between (the water) was drawn over them.
- The water is drawn before everything else blended (`water::DRAWN_FIRST`: its material's
  `depth_bias` of −4096 m, more than the far plane, counts in the order only;
  `WaterLook::specialize` takes it out of the pipeline's depth bias again): a chunk's
  water is sorted by the chunk's middle, which is often nearer than a car standing in or
  beside its far part. So nothing blended is ever seen through the water either: a
  ghost car's wheels under the surface show as if there were none.
- The spray's and the wake's meshes are rebuilt every frame, so they're queued anew each
  time, by the middle of their quads (their entities sit at the camera, which doesn't
  count): after the water always, among each other and other blended things by those
  middles.
- `depth_bias` on a `StandardMaterial` is both the order and the pipeline's depth bias
  (as whole units): for the order alone, zero it in the extension's `specialize`.

## Tire smoke and dirt (`src/spray.rs`)

`SprayPlugin` in `CorePlugin`. Every car drawn within `RANGE` (150 m) of the camera
(ours, other players', traffic) from its `Looks`, `Motion` and drawn `Transform` alone.
- A wheel touching the ground (`Terrain::ground` within `TOUCH`) slides at its
  frame-to-frame speed there less what it rolls (spin change × radius), smoothed over
  `SLIP_LAG` (remote cars' drawn places jitter); jumps over `JUMP` m/s count as placed.
- Asphalt and cobbles smoke from sliding only (`SMOKE_SLIDE` 3–12 m/s); off the road
  rolling (`ROLL_SPEED`) and sliding (`DIRT_SLIDE`) throw up puffs (dust, mist) and
  chunks (mud, turf, stones, drops) per surface (`rates`, `particle`).
- One blended unlit mesh of camera-facing quads rebuilt back to front every frame
  (`PostUpdate` in `PlaceTags`), a generated texture (soft puff, round blob), dimmed by
  `grade::Darkness`.
- `Graphics::particles`: web low (600 at 0.4 the rate), native high (2000).
- Shots: a burnout, in the `screenshots` skill's `recipes.md`.
- A wheel standing in water (`Terrain::wading` over `WET`, 3 cm) throws up water from the
  surface whatever the ground, `WADE_SPRAY` (8) times more per metre of depth; going in
  (`Wade`'s splash) a burst (`SPLASH_BURST`).
- The mesh's entity sits at the camera (vertices relative to it); it's drawn over the
  water as everything blended is (see "Blended things").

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

## Trees in the wind (`src/wind.rs`, `src/shaders/sway.wesl`)

- One `wind::Wind` per game (`WindPlugin`, added by `SceneryPlugin`, so the editors have
  it): from `FROM` 247.5° (west-south-west) everywhere, always; the gust (0 lull … 1 full)
  is an Ornstein-Uhlenbeck walk around 0.5 (`GUSTS`: 6 s, deviation 0.25) smoothed over
  0.4 s, from a fixed seed (shots with `STEP` are repeatable). Nothing goes to the
  server; the ambience's wind and rustle take the same gust (see "Ambience").
- Each chunk's trees and bushes (`trees::Forest`: the forest's and the bake's plants)
  are a mesh of their own (`trees::TreeMesh`), not in the objects mesh; hedges (fences),
  houses and fences stay still. Per vertex: UV0 = height on its tree (0 at the trunk's
  foot and below, 1 at the top: `Kind::top` × size) and the tree's phase; UV1 = how far
  its top sways in a full gust (`Kind::sway`, m at size 1: broadleaf 0.2, bank 0.22,
  spruce 0.15, fruit 0.11, bush 0.05) and how quickly (Hz: 0.3, 0.35, 0.4, 0.45, 0.8,
  ±15 % per tree).
- `wind::SwayMaterial` (`StandardMaterial` extended by `Sway`, uniforms two `Vec4`s at
  binding 100) has a vertex shader only, the same file for the main pass and the
  prepass (shadows; `@if(PREPASS_PIPELINE)` picks the imports): the offset is
  horizontal, (downwind lean + swing + shake, a little across) × reach × height², so
  trunk feet never move. Shares of the reach (`LEAN` 0.15→0.75, `SWING` 0.08→0.3 lull to
  gust, `SHAKE` 0.05 in a full gust): at most 1.1 of it, ~0.25–0.3 m on a big broadleaf.
  Only per-tree values and the height move a vertex, so a tree's triangles (each with
  its own vertices) stay joined; never feed it the vertex's world position (precision,
  as the water's noise). Normals unchanged. It doesn't use `globals` (the prepass's view
  layout has it at another binding): the time comes in the uniform.
- `trees_sway off` zeroes lean, swing and shake (the shader still runs; the same mesh,
  still). Works under WebGL 2's limits (`WGPU_SETTINGS_PRIO=webgl2`). Frame cost: no
  difference measurable on lavapipe (a few `sin`s per tree vertex); nothing on the CPU
  but one uniform a frame.
- Shots: "Trees in the wind" in the `screenshots` skill's `recipes.md`.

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
