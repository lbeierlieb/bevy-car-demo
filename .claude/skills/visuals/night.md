# Visuals: Lamps and night lights

Part of the `visuals` skill (`SKILL.md` there has what applies to all of it).

## Lamps and night lights (`src/night.rs`)

Every car's lamps are on at night, and its head and tail lamps in rain and fog by day too
(`weather::look::lamps_on`, at `IN_WEATHER` of their night glow). `grade::Darkness` (0 day … 1 night, from the sun's
share) scales the glows of `night::Glow::lamps` (the lenses' one material, shared) and
the emissive of `scenery::WindowGlow`.
- `Body::lamps` (`body::model::Lamps`) makes per-chassis lens meshes a little proud of
  the model's lamps, each a `body::model::Lens`; `night::lenses_mesh` makes them one
  mesh, each lens told by its vertices' colour's red (the `Lens`'s code), drawn as a
  child of each car's body with `night::Lenses`. None until the car's model has come
  (`visuals` and `night::lights` draw again then).
- Which lens is which: a model marking each lamp's job (the lamp tones, "Lamps" in
  `tools/models/CLAUDE.md`; the Corwin, the Vireo, the Aldine, the Shrike, the Tessel, the Harlow and the Pipit so far) has a lens on each such face
  (`Model::marked_lamps`); an older one has its `Lamp` and `TailLamp` faces cut
  (`Model::cut_lamps`, below), pinned to the bit by
  `old_models_lamps_are_cut_as_they_always_were` until every model is remade.
- One material for all of them (`night::LampMaterial`, `shaders/lamps.wesl`): the
  shader picks each lens's look (base colour and glow from `LampLooks`) by the lens and
  the mesh's `MeshTag`, which says what the car's lamps show (`lamp_tag`: parked,
  braking, reversing, each indicator lit in its blink; written by `light_lamps` only
  when it changes; each side's indicator both on and lit in its blink, so a red
  tail-and-turn lamp shows the tail's glow between blinks even braking). Lighting a lamp
  changes no mesh or material: a car's lamps are one draw item, and cars batch. A marked
  lens off shows its look's colour without the glow (an amber indicator stays amber).
  A new lens or look goes into the shader, `Look` and `Lens` together.
- Fog lamps (`FOG_GLOW`; the rear ones at the brake lamps' night glow) light in fog only,
  day or night (`weather::look::fog_lamps_on`).
- A ghost has its lenses too, hidden (`night::lamp_shown`): cars are only drawn when
  their `Looks` change (`visuals::add_car_meshes`), and one bought or changed in a shop
  is a ghost then and solid later without being drawn again.
- Brake and reverse lamps on every car, day or night (user's decision). The older
  models have no reverse lamp, so `split_tail` cuts each side's tail lamp across the
  car; the inner part (`REVERSE_SHARE` of the lamp as seen from behind, by width) is the
  reverse lamp (user's decision). The rear parts look reverse white, else brake red, else the
  tail's night glow (`rear` in the shader). The brake and reverse glow
  blend from a day value (bright enough in the sun) to a night one (`BRAKE_GLOW`,
  `REVERSE_GLOW`).
- Indicators on the older models (no amber lenses or side repeaters of their own): the
  outer part of each head lamp and tail lamp is cut off the same way (`INDICATOR_SHARE`, `split_heads`,
  `split_tail`, all cuts by `cuts`), a lens per corner (`Lamps::indicators`; the Skerry
  has no head lamps, so its front ones are empty). Each is amber while lit in the
  blink, else looks as the lamp it's part of. The blink
  is each game's own (`blink_lit`, a phase per car from its entity, so a queue doesn't
  blink in step); only on/off comes with `Motion`.
- Gotchas of the cuts and the amber: `INDICATOR_GLOW` brighter or with more green washes
  out towards white-yellow under the grade (next to a lit brake lamp it's told apart by
  its hue); a smaller share than a third is a sliver on tall narrow tail lamps (Vireo,
  vans). Shots: "Lamps" in the `screenshots` skill's `recipes.md`.
- What's lit comes from each car's `Motion::lamps` (`looks::Lamps`, sent in `Motion` as
  a byte; both indicators are the hazard lights): our car and the server's (players', AI
  racers') from `Lamps::of` (the pedal past `BRAKE_LAMP_PEDAL`, not the handbrake;
  `Drivetrain::reversing`), traffic from its driver (`Shifter::brakes`; its hazards
  braking hard at the tail of a motorway slowdown, a wreck's always: "Overtaking,
  indicators, honking" in `src/traffic/CLAUDE.md`). Players'
  indicators come from `Controls::indicators` (`car::Indicators::lamps`; keys in
  `Profile::keyboard`, `src/input/mod.rs`); AI racers and the drag strip's bots never
  indicate. Our car's relay ticks with the blink (see "Audio"). Shop scenes' parked cars
  use `Motion::parked` (none lit).
- Our car (`car::Car`) has two `SpotLight`s at its head lamps (no shadows; each side's
  head lamps' centre), hidden by day, and two weak, wide ones at its reverse lamps
  (`REVERSE_LIGHT`; each side's reverse lamps' centre), shown at night in reverse; none
  until its model has come. Other cars get no real lights.
- Traffic lights (`traffic::lights::LightsPlugin`, drawn in the game; what they show is
  "Traffic lights" in `src/traffic/CLAUDE.md`): a pole and a head per light
  (`lights::heads`); a lit lamp takes one of three shared lit materials whose emissive
  blends from day to night by `Darkness` (`LAMP_GLOW`), swapped only when a head's light
  changes. All heads are spawned at once, again when the `Network` changes (the server's
  map).

## Street lanterns (`lanterns.rs`)

Placed by the bake along village roads (see "Plots" in `src/editor/CLAUDE.md`), on a
pole or a bracket on a house's wall (`Lantern::wall`), drawn into each chunk's objects
mesh, the lamp's glass into the glowing windows' mesh (so it
glows by `Darkness` as windows do). Real light only from a pool of `POOL` shadowless
`SpotLight`s pointing down (`LanternLightsPlugin`, the game only), moved each frame to
the lanterns nearest the camera (`lanterns::nearest`), those behind it counting farther
(`BEHIND`), each fading with its distance towards the first lantern not lit (`FADE`): a
light moving over is dark when it moves, so nothing pops. A smaller pool, or one
counting lanterns behind as near, lights only some 50 m ahead in a village: driving
through, the lights are seen to come on ahead. Hidden by day, and any faded out or whose
reach (`RANGE` and `VIEW_MARGIN`, the frustum being last frame's) is out of view: a light
at no intensity is still clustered. With our car's four
that's `POOL` + 4 spot lights at most. Bright
and wide enough for a clear pool on road and sidewalk, not so bright that the grade
washes out close by (`LIGHT`, `RANGE`, `BEAM`: check a night street with a lantern near
the camera when changing them).
- `CAR_SIM_NO_STREET_LIGHTS` (env) spawns no pool: for comparing frame times.
- Cost in a shot (lavapipe, a night street, 50 frames): about 2 % with the pool against
  without. `WGPU_SETTINGS_PRIO=webgl2` quits in shots here on a 306 MB "general mesh
  slab" also without lanterns or garden things (the backlog).

## Aviation lights (`things/tall.rs`)

Red lights on turbines' nacelles (and their towers some way down, a tall one's) and on
masts and towers from `LIT` up: one mesh for the whole map (`AviationLights`), its
material not fogged (seen as far as the sky dome), hidden by day and blinking in step
at night (all turbines alike, as Germany's "BNK" synchronises them: `BLINK`, from the
game's clock, so `STEP` shots catch either phase). Their housings are in the chunks'
objects. Shots: "Tall things" in the `screenshots` skill's `recipes.md`.

## Houses (`buildings.rs`)

- Most houses have the survey's real shape (`Terrain::shapes`, LoD2; drawn by
  `src/buildings/shaped.rs`): its wall and roof faces as baked (triangulated by the
  bake), set on the game's ground (heights over the mean ground at the footprint's first
  ring; walls' feet lowered below the lowest ground under the footprint). The rest
  (OSM buildings the survey lacks) stand on each outline's fitted rectangle
  (`Footprint`), with the survey's roof where it tells one (`Building::survey`,
  `Shell::told`: the box turned so its ridge runs as told, maybe along its short side; each
  end hipped or gabled, `Shell::knees`; walls up to the told eaves, over the mean ground as
  the shapes stand, with as many storeys as fit), else one by rule (homes' forms in the
  shares the survey has at their age). Either way the bake says what it is
  (`BuildingKind`, a shape's part by part: `ShapePart::kind`) and its roof's tone
  (`RoofTone`, measured in the aerial photo; `src/editor/CLAUDE.md`, "Roofs' tones"), and
  `Look` makes of them walls, gates and roof (`Look::cover`: tiles, sheet metal or flat by
  tone, slope and kind). Colours tagged in the map win. Every choice is
  hashed from the OSM id (`roll`). A shape is drawn by its own building
  (`Shape::building`); the others it stands for draw nothing.
- **A home's look goes by its age** (`Building::age`, the bake's `ages.rs`: old,
  half-timbered, post-war, the 80s and 90s, recent, flats; `Age::of` guesses for a map
  without): `src/buildings/style.rs` alone says what each looks like (`Style`: windows,
  door, surrounds, shutters, balcony, dormers, how far the roof hangs over, one palette).
  Few features an age, chosen to be told from a driving car; more variety looked random.
- **What's on the walls** is `src/buildings/facade.rs`'s (`Facades`), the same code for
  shapes and boxes: storeys in rows, windows over each other, nothing within `MARGIN` of
  the wall polygon's edges, over another opening, in the ground or against a neighbour;
  balconies on the free wall towards the sun and off the road; timbers that follow the
  storeys, the windows and the gable (`Facades::framing`, clipped to the wall). What tells
  an age from afar (balconies, a door bay's accent, dormers, the framing's main lines) is
  in `Facades::shell`, so in the simple level too; far framed walls are as dark as the
  timbers they don't draw (`Facades::infill`). Flat things are single quads one over the
  other (`lift`), no boxes: keep it so, a window is drawn thousands of times.
- Only homes get doors, flower boxes, shutters and chimneys. Barns: a gate where the bake
  found a wall for it (`ShapePart::way`), small windows or none; halls: roller doors;
  garages: doors; carports: posts and a roof, open, solid as those too
  (`shaped::solids`). Gates' leaves are in the simple level, their lines in the detailed.
- Walls and roofs have a surface, drawn by `house.wesl` (`surface::HouseMaterial`, both
  levels, every preset and the web): no picture, all worked out from the vertices. The
  colour's alpha is what it's made of (`surface::Skin`; `Look` and `Look::cover`
  choose; 1, as a detail has: plain), the two UVs where on it the point is (`place_wall`:
  over the floor, the ground and under the roof's edges; a roof's along, up and below its
  top), as `Snorm16x2` shares of `REACH`. Add walls and roofs with `HouseMesh::surface`;
  whatever else goes through the `FlatMesh` it derefs to.
- What a pattern draws keeps its mean (`lines`, each line by its share of the pixel) or
  fades out before it's finer than a pixel (`shown`): nothing flickers, and the simple
  houses far off are the same colour. Keep it so with a new pattern, and `fwidth` out of
  the branches.
- Roofs hang over (`surface::Eaves`): a face's free edges (no roof beyond them about as
  high, `Neighbours::height`: one well below or above doesn't count) moved out in its own plane, in both levels and the shadows'
  stand-ins, so without more triangles; the boards and soffits under them only in the
  detailed one (from below the simple one's overhang isn't there: back faces). What hangs
  on an eave (gutters) starts from `Eaves::eaves`, not the wall's top.
- On a shape: gutters along the sloped faces' eaves, a chimney on the biggest face,
  dormers only where the survey's roof is a plain one without solar panels (else it has
  its own); no church towers.
- Solar panels on the roofs the map file lists (`Building::solar`): `House::lay_panels`
  lays a block of modules on the face `sun_face` picks (a box house: a long side facing
  true south best, a skillion's slope, a mansard's upper roof; a shape: its sloped face
  facing south best, the stretch it holds from eave to ridge), a little over it; tilted
  rows on a flat roof (a shape: its biggest flat face's rectangle). Both levels (the
  `Panels` layer).
- Windows: the door's place is left free on the side facing the road
  (`Building::front`); unlit glass is in the objects mesh, the share that glows at night
  in a chunk mesh of its own with the glowing material, the same on both levels.
- Levels (`Graphics::buildings`): simple (`House::shell`, `Shaped::shell`) and detailed
  (adds `House::details`, `Shaped::details`). On detailed each chunk has both meshes, placed at the chunk's
  middle with a `VisibilityRange` each (`DETAILED_RANGE`, crossfading): the range is
  measured to the entity's origin, so a mesh at the world's origin is never drawn. On
  simple the detailed ones are never built. Changing the setting rebuilds every chunk.
- Only use abrupt `VisibilityRange`s on the web (`scenery::crossfades`, `house_ranges`:
  abrupt where the device has fewer than 6 storage buffers, WebGL 2): bevy 0.20.1's
  crossfade fails pipeline validation there and the game quits.
- Natively `WGPU_SETTINGS_PRIO=webgl2` gives WebGL 2's limits (reproduces it); keep the
  view near there, as Vulkan packs vertices into one slab that outgrows WebGL 2's buffer
  limit at far, which WebGL 2 itself doesn't do. Costs: `densest_chunk` (ignored)
  prints them (the densest chunk and the one with the most survey faces).
