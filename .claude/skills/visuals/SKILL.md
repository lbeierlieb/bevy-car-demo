---
name: visuals
description: Graphics settings and render resolution (src/graphics.rs), post-processing and the colour grade (src/grade.rs, src/shaders/grade.wesl), day/night, lamps and night lights (src/night.rs), the sky dome (src/sky.rs), tire smoke and dirt (src/spray.rs), the water's surface (src/water.rs, src/shaders/water.wesl), trees in the wind (src/wind.rs, src/shaders/sway.wesl), wading cars' wake and wet look (src/wading.rs, src/wake.rs, src/shaders/wet.wesl), crops (src/crops.rs, src/shaders/crop.wesl), blended things (src/blended.rs). Use when touching any of them.
---

# Visuals

All of this is local and cosmetic: nothing is sent to the server, the clock isn't shared
online.

In files of their own beside this one, read the one a task needs:

- `night.md`: "Lamps and night lights" (`src/night.rs`): every car's lamps (head, tail, brake, reverse, indicators), head lights, lit house windows at night.
- `crops.md`: "Crops" (`src/crops.rs`, `src/shaders/crop.wesl`).
- `water.md`: "Water" (`src/water.rs`, `src/shaders/water.wesl`, `src/terrain/water.rs`) and "Wading: wake, wet cars" (`src/wading.rs`, `src/wake.rs`, `src/shaders/wet.wesl`).

## Graphics settings (`src/graphics.rs`)

`GraphicsPlugin` is in `CorePlugin`; the editors don't have it and draw at the nicest.
`Graphics` (`graphics.cfg`), all applied live:

- shadows: off; low (1 cascade, 1024², 60 m); high (4 cascades (WebGL 2 has only the
  first), 2048², 120 m)
- antialiasing: off, FXAA, MSAA 4×
- view distance: near (fog 120–320 m), far (180–480 m); `scenery` loads chunks to the
  fog's end + 80 m and drops them past + 180 m (streaming: see `scenery.rs`'s header)
- render resolution: by the display (`resolution display`, `graphics::by_display`: 75 %
  at a scale factor of 1.5 or more, else 100 %), 50/75/100 %
- post-processing and the time of day (see below)
- tire smoke and dirt (`particles off|low|high`)
- buildings (`buildings simple|detailed`, see "Lamps and night lights" for the houses)
- water (`water simple|detailed`, see "Water")
- trees in the wind (`trees_sway on|off`, menu "Trees in the wind", on by default
  natively and on the web; see "Trees in the wind")
- crops (`crops off|canopy|tufts`, `graphics::Crops`, menu "Crops": "Off", "Canopy",
  "Canopy and tufts"; natively canopy and tufts, the web the canopy; see "Crops")
- natively: vsync and a frame rate limit (a sleep in `Last`)
- "Show frame rate" (`fps on|off`, off by default): fps and ms averaged over half a
  second top right, orange under 50, red under 30; the gizmos' position goes under it.

A rendering error quits the game (as bevy's default does), but first forgets the saved
settings (`forget_on_render_error`, not on a lost device), so a setting this GPU can't
draw can't make every start crash: the next start is on the defaults.

Vsync, the limit and "Show frame rate" are on the central menu's Display screen but kept
in `Graphics` (user's decision).

**Presets** (user's decision: Lowest, Low, Medium, High; Lowest everything off at 50 %;
native defaults to High): `graphics::Preset`, the "Preset" row at the top of the
Graphics screen, "Custom" added (and shown) while the settings are at none
(`Preset::of`). A preset sets everything that costs frames (shadows, antialiasing, view,
resolution, post, particles, buildings, water, crops, trees in the wind), none of the
taste (vsync, the frame cap, showing it, day and night, the time of day, a day's length).
Nothing about the preset is saved: a file reads back as whatever preset it matches.

| | shadows | AA | view | resolution | post | particles | buildings | water | crops | sway |
|---|---|---|---|---|---|---|---|---|---|---|
| Lowest | off | off | near | 50 % | off | off | simple | simple | off | off |
| Low | low | FXAA | near | by the display | off | low | simple | simple | canopy | on |
| Medium | high | FXAA | far | 100 % | on | low | detailed | simple | canopy | on |
| High (`Graphics::NICEST`) | high | MSAA | far | 100 % | on | high | detailed | detailed | tufts | on |

Measured at the village spawn (`PARKED=1`, 20 traffic, 1280×720, lavapipe on 16 cores,
`PRESET=… FRAMETIMES=60` in shots, 140 frames): Lowest 54 ms, Low 83, Medium 159, High
456. MSAA is most of High's cost there (High with FXAA 154 ms; with low shadows 437):
on lavapipe the shadows cost little, on a real GPU the ratios differ.

Defaults: native High; the web Low (so 75 % on a high-density display, else 100 %).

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
(ours, other players', traffic) from its `Looks`, `Motion`, `Moving` and drawn
`Transform` alone.
- A wheel touching the ground (`Terrain::ground` within `TOUCH`) slides at its speed
  there less what it rolls, both from how the car really moves (`looks::Moving`: the
  velocity plus the turn about the centre of mass, each wheel's spin rate × radius;
  `spray::tread`), never from how the drawn car moves: what's drawn glides after a
  correction or a hiccup in the link (`car::Correction`, remote cars' `Drawn`), which
  read as slides of 24–64 m/s (`a_gap_in_the_link_makes_no_tire_smoke`; a handbrake
  turn still slides at ~12, `a_handbrake_turn_smokes`). A car without `Moving` (shop
  scenes) goes by its frame-to-frame drawn speed and spin change. Smoothed over
  `SLIP_LAG`; a wheel drawn moving over `JUMP` m/s between frames was put somewhere.
  Tests measure it with `spray::SlipMeter`.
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
