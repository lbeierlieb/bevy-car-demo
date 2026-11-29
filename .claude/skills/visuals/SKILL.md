---
name: visuals
description: Graphics settings and render resolution (src/graphics.rs), post-processing and the colour grade (src/grade.rs, src/shaders/grade.wesl), day/night and night lights (src/night.rs), the sky dome (src/sky.rs), tire smoke and dirt (src/spray.rs). Use when touching any of them.
---

# Visuals

All of this is local and cosmetic: nothing is sent to the server, the clock isn't
shared online.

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
- natively: vsync and a frame rate limit (a sleep in `Last`)
- "Show frame rate" (`fps on|off`, off by default): fps and ms averaged over half a
  second top right, orange under 50, red under 30; the gizmos' position goes under it.

Vsync, the limit and "Show frame rate" are on the central menu's Display screen but kept
in `Graphics` (user's decision).

Defaults: web low/FXAA/near/75 % on a display with scale factor ≥ 1.5 (else 100;
settled once the window is known), post off, particles low; native high/MSAA/far/100 %,
post on, particles high.

Render resolution: the 3D camera (`ChaseCamera`) always draws into an image (`View`,
window size × resolution; `ImageRenderTarget::scale_factor` = window scale × resolution,
so `world_to_viewport` still gives window points). egui sits on a `Camera2d` of its own
(order 1; `EguiGlobalSettings::auto_create_primary_context` off) that paints the image
over the window at the start of every egui pass (`Backdrop`, an `egui::Plugin`):
bevy_egui runs the pass in `PostUpdate`, so painting from `Update` would be lost, and
background-layer shapes draw in the order added. At 100 % the shot is pixel for pixel the
same as rendering to the window. Not tried in a browser yet.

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

## Night lights (`src/night.rs`)

Every car's lamps are on at night. `grade::Darkness` (0 day … 1 night, from the sun's
share) scales the emissive of `night::Glow` (head and tail lens materials, shared) and
`scenery::WindowGlow`.
- `Body::lamps` makes per-chassis lens meshes a little proud of the body's lamps (head
  lamps: `Tone::Lamp` in the front half; the tail's `Lamp` is the number plate), drawn
  as children of each car's body (not on ghosts).
- Houses (`buildings.rs`): windows 1 × 1.2 m every 3.2 m per storey, 3 cm off the wall;
  unlit ones dark glass in the objects mesh, 40 % (by hash) in a chunk mesh of their own
  with the glowing material.
- Our car (`car::Car`) has two `SpotLight`s at its head lamps (no shadows), hidden by
  day.

## Sky (`src/sky.rs`)

A dome (900 m, inside the 1000 m far plane, following the camera), unlit and unfogged,
with a texture made at startup (2048×512, lat-long of the upper half): gradient from
`ZENITH` to `HAZE` (also the fog's colour, so the land fades into the horizon), the
sun's glow and disc towards `SUN` (also where the directional light sits), and a flat
value-noise fbm cloud layer seen in perspective (octaves finer than a texel dropped).
Knobs at the top of the file. The sun is 59° up, so it's never in the chase view.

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
- Shots: a burnout is the Merrow with traction control off in the shot's config
  (`settings/aids.cfg`: `traction_control false`), `TRIM=1,0 STEP=0.02 OFFLINE=1
  TAPS="KeyE@20"`, keys `w`, 120 frames (`CARCAM="-7,1.8,3"` from the side); the Vireo
  floored from the spawn without `STEP` runs onto a meadow by frame 150.
- Not done: tuning by playing, soft particles (puffs cut hard into the ground), dirt
  left on the cars, tire marks.
