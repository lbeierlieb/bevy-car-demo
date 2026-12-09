# Visuals: Lamps and night lights

Part of the `visuals` skill (`SKILL.md` there has what applies to all of it).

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
  right indicator; both indicators are the hazard lights). Players' indicators come
  from `Controls::indicators` (`car::Indicators::lamps`: the hazards both, else the side
  on; keys in "Wheel support"); AI racers and the drag strip's bots never indicate. Our
  car's relay ticks with the blink from the driver's seat (see "Audio"). Shop scenes' parked cars use `Motion::parked` (none lit).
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
- Traffic lights (`traffic::lights::LightsPlugin`, drawn in the sandbox; what they show
  is "Traffic lights" in `src/traffic/CLAUDE.md`): a grey pole and a black head per
  light (`lights::heads`), three round lamps facing the drivers, red over amber over
  green; a lit lamp takes one of three shared lit materials whose emissive blends from a
  day to a night value by `Darkness` (`LAMP_GLOW`, as the brake lamps'), a dark one a
  darkened lens of its colour; materials swapped only when a head's light changes. All
  heads are spawned at once (Gerach 78), again when the `Network` changes (the server's
  map).
- Our car (`car::Car`) has two `SpotLight`s at its head lamps (no shadows), hidden by
  day, and two weak, wide ones at its reverse lamps aimed back and down
  (`REVERSE_LIGHT`), shown at night in reverse; none until its model has come. Other
  cars get no real lights.
