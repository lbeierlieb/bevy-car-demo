# Notes: Car models (Blender)

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when
working in `tools/models/`; keep it up to date. How to go about a car (references, stages,
reviews, what to look for, bringing it into the game) is the `car-modelling` skill; here are
the technical rules. Open items: `docs/backlog.md`.

## What they are

Every chassis' body is a model made in Blender: low-poly, flat shaded (or smooth, see
"Smooth shading" below), vertex colours by tone, no textures, in the game's own text
format. `Body::model` is the model's
fingerprint (`model::fingerprint`); `src/body/model.rs` reads it, draws it with the
`Dress` (`Model::mesh`) and finds its lamps (`Model::lamps`). The chassis' outlines
(`src/body.rs`) stay for everything that isn't drawing (collision box, engine room,
mechanicals, cockpit, eyes); the model follows them. Every built-in chassis has one.

- **The server has the models, the game none** (user's decision, as for the whole
  catalogue): `catalogue/models.rs` holds the built-in ones (not compiled for wasm). The
  client asks for each it hasn't got (`ToServer::Model`), checks the fingerprint of the
  answer and keeps it (`Model::keep`). The server answers from `models::packed`: the
  fingerprints worked out and the texts packed once (`pack_ahead`, on a thread as the
  server starts), never per ask on its thread (milliseconds each). Never build a model
  into the game. Tests take the
  built-in models directly (`Model::cached` under `cfg(test)`).
- **Until its model has come the body isn't drawn** (no stand-in, user's decision): the
  wheels and mechanicals are drawn meanwhile, the lamps and head lights come with the
  model, and `visuals` then draws every car again (`redraw_when_models_come`).
- **Scripts only** (user's decision: the user doesn't open Blender, they review
  renders). `tools/models/<car>.py` builds the model in Python (`bpy`) and is its only
  source; `car.py` holds what all share. Move anything a second car needs into `car.py`
  rather than copying, and rebuild the others: their `.model` must stay byte for byte
  the same (`git diff` empty).
- **Shapes** (user's decision): like a real car of its kind (the Vireo an EG hatch, the
  Tessel an EP hatch, the Merrow a Viper RT/10, the Aldine the seventh-generation Accord
  saloon, the Bothy an Element, the Harlow the sixth-generation pony car, the Corwin the
  first-generation pony car's 1965–66 fastback, the Linnet the first-generation small
  Japanese roadster, the Pipit the three-door supermini of the twenty-twenties built
  for rallying, the Shrike the rear-engined 2+2 sports coupé of 2020), from public dimensions and photos (which stay out of the repo),
  with a nose, tail, lamps, grille and details of its own and a made-up name. Never
  trace or shrinkwrap a downloaded model (their modellers own them).
  - The remade cars (so far the Vireo, the European 1992–95 car, the Corwin, the 1965 fastback, the Aldine, the Shrike, the Tessel, the Harlow, the 2015–17 car, the Pipit, the 2020–23 one, the Skerry, a junior-series car of the mid nineties, the Merrow, the 1992–95 car, the Linnet, the 1989–97 one, and the Bothy, the 2003–06 one: all twelve) resemble their real models
    closely, nose, tail and lamps included; still a made-up name, no badges, no lettering, no
    copied wheels.
- **Sized to the chassis**: the model is built on the chassis' wheelbase, track and
  wheel sizes (the physics stays as it is). Where its proportions need other outlines
  (a higher bonnet), the chassis' outlines change in the same commit, with the tests
  that pin them.
- **Building**: `tools/models/build.sh <car> [--render DIR [--add-ons] [--smooth] [--views a,b]]`
  runs Blender headless (from nixpkgs; the first run fetches it) and writes
  `src/catalogue/models/<car>.model`, committed with the script. The build is
  deterministic. A new model needs a line in `catalogue/models.rs`'s `MODELS` and
  the chassis' file naming it (`model: "<car>"`). A rebuilt model has a new fingerprint, so players fetch it
  again by themselves. **A chassis' rebuilt body needs measuring again**: `nix develop -c
  python3 -I tools/models/space.py <car>`, or the server refuses the catalogue ("Geometry and
  fit", `src/geometry/CLAUDE.md`). For that the wells are `Dark` boxes, the firewall a flat
  wall across the shell.
- **Looking at a model** (`tools/models/look.sh`; `look.py`, `measure.py`; the skill says
  when to use what): quick sheets, stripes, overlays, photographs beside the same view,
  comparisons and measurements from the built `.model`, for every catalogue car whose script
  has its plain numbers (LENGTH, WHEELBASE...) at the top; not the rigs, the train and the
  rocket. Its rasteriser shades as the game does (`look.shade`, a copy of `model::shade`:
  change both together, with `car.shade_smooth`); `measure.py` repeats what the tests in
  `src/body.rs` check and reads its limits and the outlines from the source, so a change
  there may need one here.
- **Renders** (`build.sh --render`, `car.render`): Cycles on the CPU only (Workbench and
  EEVEE need OpenGL, which the sandbox hasn't got); orthographic views, more in
  `car.EXTRA_VIEWS`. Back faces render transparent, as the game culls them. Flat shaded as
  the game draws them; `--smooth` (`car.shade_smooth`) shades smooth with sharp edges where
  faces meet at more than `car.SMOOTH_ANGLE` or two tones meet (a model made for it keeps
  crisp edges over that angle, soft ones well under). It works on copies of the meshes
  after `export`, so the file stays the same. The rigs' way to be seen; for cars
  `look.sh sheet --fine` is the better picture.
- **Smooth shading** (user's decision): a model made for it (every car:
  its script's `SMOOTH`) is drawn smooth in the game too. The script passes its angle
  to `car.export` (`smooth`), which writes the line "smooth <degrees>" after the header
  (still "carmodel 1"; without the line the file is byte for byte as before and the
  model flat). The game works the normals out as it reads the model
  (`model::shade`, once per model): what `car.shade_smooth` does, per piece (as
  Blender per object), corners merged at the file's millimetres, an edge sharp over the
  angle, between two tones, where it isn't two triangles wound alike; each corner the
  angle-weighted normal of its fan. The game and the smooth renders must agree: change
  both together. A flat model is the same code at angle 0
  (`flat_models_are_drawn_as_they_always_were`). Decals are their own faces lifted off
  the body, so they shade smooth among themselves, sharp at their edges (as in the
  renders). The lamps' lenses (`Model::lamps`) stay flat. To turn it on for a car: give
  its script a `SMOOTH`, pass it to `export` and `render` as `vireo.py` does, make its
  crisp edges meet at more than the angle, and check the renders and the game. An old
  game can't read the line: a smooth model's first build goes with a `PROTOCOL` bump.
- **Rigs** (traffic that isn't a catalogue car: the lorry, `lorry.py`; the tractor,
  `tractor.py`, and with its cultivator, `tractor_cultivator.py`): a model of the
  `Shell` alone, drawn whole in the rig's paint, listed in `catalogue/models.rs`'
  `RIGS` (not `MODELS`, so the chassis' model tests leave it out;
  `the_rigs_models_read_and_fit_their_boxes` checks each against `traffic::rigs`). Its
  origin is where its traffic file puts it (`traffic/lorry.rs`, `traffic/tractor.rs`),
  its axles are that file's: change both together. Parts are convex hulls of their
  corners (`car.Hulls`), not lofts; `car.rig_wheels` puts wheels in the renders only.
  The game draws its wheels. The `ToClient.Rig` wire sample carries the lorry's
  fingerprint: re-record the wire bytes after a rebuild of it.
- **The train** (`train.py`, see "Railway" in `src/rail/CLAUDE.md`): a rig-like model of
  the `Shell` alone in the paint the server gives, its bogies and wheels part of it
  (nothing turns), listed in `catalogue/models.rs`' `TRAINS`; its origin on the rails at
  its middle, its size `rail::LENGTH`, `WIDTH`, `HEIGHT` (`the_trains_model_reads_and_fits_its_box`).
- **The quick travel rocket** (`rocket.py`, see "Quick travel" in `src/travel/CLAUDE.md`):
  pieces of its own (`rocket.PIECES`, passed to `car.export`'s `pieces`; the game's
  `body::model::ROCKET_PIECES`), drawn one by one in the white paint the game gives, red
  in `TailLamp`. Built round the reference box of `travel::shell` (the same numbers in
  the script: change both together), listed in `catalogue/models.rs`' `ROCKETS`.
- **In the game**: the `screenshots` skill and its `recipes.md` (the cars' `CAR`,
  `TRIM` and `CARCAM` values). Shoot with a fresh `XDG_CACHE_HOME`, so the model
  comes from the shot's server.

## How a model is built

Each script says how its car is made; read the one nearest the new car (`vireo.py` a
hatch, `corwin.py` a fastback, `aldine.py` a saloon and `shrike.py` a rear-engined coupé of one smooth sheet ("A body
of one sheet" below: the blueprint for new models), `bothy.py` a tall box with unpainted cladding ("Cladding on a sheet" below), `harlow.py` a
fastback, `merrow.py` an open car with a hoop of one sheet, `linnet.py` an open car without one, `skerry.py` a formula car on
regular grids). What they don't say, or what is easy to get wrong:

- **One loft**: rings of the right half's cross-section at stations from nose to tail,
  heights from side-view profiles (`car.Curve`, which never overshoots; a kink is two
  close points). Pieces are cut along bands and stations (`classify`), so put a station
  on every cut line.
- **A body of one sheet** (`surface.py`, its header first; the Vireo, its shape in
  `vireo_form.py`, the Aldine in `aldine_form.py`; the Shrike's is typed row by row, `ROWS`, its ripples taken out by `surface.fair`; the Tessel's both, its rows laid onto `tessel_form.py`; the rows of the Harlow, the Pipit, the Merrow, the Linnet
  and the Bothy are worked out from their `_form.py`): the car's whole skin is one B-spline sheet (`Sheet`) laid onto a shape said
  by formulas (`form`: an upright section carried along the car's plan, a top, a cabin, joined
  with rounded corners; `curves.py` has the curves they are made of). Glass, shut lines,
  arches and lamps are 2D outlines in a view, traced onto it (`Sheet.trace`) and cut into the
  mesh as its edges (`Skin.cut`), so they needn't follow the net; regions are pressed in or out
  (`Skin.press`). `carving.py` has what the cars share of it: the `Skin`, lines crossing lines
  (`crossed`, `followed`), solids across the car (`across_car`). It goes through `weld` and
  `check_skin` as a loft does.
  - The mesh spends its triangles where the sheet bends (`GRID`; `build.sh <car> --grid 0.35`
    builds a fine one, to judge the sheet's shape apart from the mesh). Large plain sides show
    every uneven triangle, so corners lie in regular rows where nothing is cut: along the sides
    (`FLANK`), round the bumpers' corners, across a bend (`BENDS`), beside a fold (`FOLDS`).
  - `Skin.fit` finishes it by the game's shading rule and moves corners a little along the
    normal; slivers along a line are what usually spoils the highlights. `Skin.polish` is for a
    sheet without folds (it averages normals over them, which the game doesn't).
  - Drawn edges (the Harlow's crease, its bonnet's ridges) are folds laid on after the net
    (`Form.folded`, functions of the distance from a line), with lines of the mesh at a few distances from
    each (`Body.level`): sharp whatever the net does. A shut line crossing one needs a corner exactly on
    it (`folded_line`, `followed`), or its strip sinks into the paint.
  - The Pipit's shape is its outline seen from above at a dozen heights (`LEVELS` in `pipit_form.py`), read
    straight off a drawing's grid, instead of sections along the car: shorter to type where nose and tail
    draw in differently at every height. `ease` in `pipit.py` evens the net out a few turns only, and not
    across an edge (`FANS`); `Skin.relax` spreads the corners between the lines before `Skin.fit`: no list
    of places to type, and fewer blotches for the same triangles.
  - Where a line crosses rows of the net that lie unevenly (the bonnet's rear corner), type its
    points close together: between two of them it runs straight on the net, not in the view.
    Where two outlines of different views meet round a curve (the A pillar), check the distance
    between them on the sheet (`look.sh measure` does).
  - Near-upright faces mirror the horizon, and every unevenness shows as a ragged edge between
    light and dark: let the panel lean, evenly (a door in under its crease). An edge that turns
    by about the smooth angle comes out sharp here and soft there: two lines close beside it (a
    bevel), or a steeper fold.
  - What nobody sees from inside (the floors of lamps and grilles, the glass's black edges) has
    no inside faces, which pays for the lamps.
  - **Cladding on a sheet** (`bothy.py`, its shape in `bothy_form.py`): panels that stand out of
    the paint are steps of the sheet (`form.proud`, a function of the distance from their edge), and
    every such edge is two lines of the mesh, `form.RISER` apart, the strip between them a region in
    the `Dark` tone. Lines are traced and triangles told apart on the sheet without the steps
    (`sheet.plain`): a ray goes astray on a steep one. Both lines take the same corners (`drawn` picks
    them, from one of the two), or teeth show where one chord cuts the other. What stands out over a
    wheel's arch is moved straight sideways, or the opening isn't round and the floor's outline
    crosses itself (`surface.underneath` then fails).
  - An open car with a fixed hoop (the Merrow): the sheet runs over the hoop too, in rows that are rays from
    a line inside it (`RAYS`). The way through under it is two regions tagged `HOLE`, not drawn, their
    edges joined by `through`, so the skin stays closed; `underneath` gets their triangles all the same.
    The boot needs a front wall of its own under the hoop (`walls`), or one looks through the sheet's back
    into the cockpit with the lid off. A trace beside the side vent's steep fold goes astray: `plain` traces
    without the folds. A shut line that ends on a fold is drawn from just over it (`door_rear_seam`), or its    strip sinks into the paint.
  - An open car without a hoop (the Linnet): the sheet runs flat over the cockpit, which is cut out of it, and
    the windscreen's frame stands on it as a ring of its own (`frame_rings`), thin towards the driver
    (his pillar is the nearest thing in the picture); the folded top is a part laid over the edge behind the seats.
  - `surface.underneath` closes it below: the wells (`Dark` boxes for `space.py`), the flat floor
    the game hangs pipes and engines by (`pan`, the chassis' `floor`), and the front fenders' own
    lips (`lips`), without which the bare shell reaches as far out as the wing. Always pass `keep`: the
    floor between the wheels stays the shell's, not the front bumper's.
  - `carving.inner_skin` lays a painted panel's inside with a coarse mesh of its own, off the skin, in
    place of the outside's turned copy: a third of the triangles, and nobody sees it but with panels off.
    `carving.lay_skin` lays a whole skin so, by a car's `INNER` (piece and inside tone: how far off the skin).
    Not everywhere: look from the seat before and after, in all four views. Where the skin bends hard near a window (the
    Corwin's doors and cabin, the Harlow's and the Pipit's cabin) the paint's back comes through the coarse lining as a
    thin line, whatever the distance; the Vireo's rear bumper stood through its boot floor at 5 cm.
  - `underneath`'s `liner` makes the wells narrower than the arches' openings (a ring in `Trim` between them: the
    Bothy's openings are larger than what its tires need), `lined=False` leaves the rear wells' lining out.
- **Strips bent across the whole car** (a splitter, a deck blade) go through
  `carving.across_car`, not `car.solid`: that one tells which way the faces point from one end
  and the whole part's middle, and turns a bent strip inside out. The quick sheet hardly shows it
  (the part looks dark), `--fine` does (black).
- **Insides**: `Mesh.object` triangulates, then adds each inside as its own turned
  triangle a little way in. Triangulate first: a bent quad and its turned copy split
  along different diagonals and cross. Never share a face's vertices with its turned
  copy (bmesh drops the duplicate). Without a welded skin each inside moves along its
  own face's normal, so a bent quad's two insides part along their diagonal and the
  sky shows through from the cabin as thin lines (the older models still do).
- **A welded skin** (every car's but the Skerry's, part of the blueprint; a sheet's is
  "A body of one sheet", a loft's `car.loft`'s `weld`, no car's any more): the loft's faces of every piece and tone are one closed skin, welded at the
  file's millimetres, with welded insides; "Welded skins" in `car.py` says how `weld`
  does it (T-junctions mended, flat patches merged and their straight edges' corners
  dropped on both sides at once, its own triangulation, each corner's inside along its
  own normal). `export` checks it (`check_skin`) and stops the build with the flaws'
  places (Blender's frame, mm): open edges, T-junctions, edges in more than two
  triangles, triangles of three corners in a line, insides apart. What the eye takes for
  the body's surface (pillars, window frames) is a band of the loft, not a decal over
  it: ring points on a frame's inner edge, on the glass's edge where there's no frame
  (the band's faces are then left out), and stations at its ends (`pipit.py`'s
  `frames`). A decal over glass is culled from the cabin with the glass,
  so the driver sees through it. Decals stay for details lifted off the skin.
- **Shapes across the bands** of a loft (a window's rounded corners, a raked post): a `car.Patch` passed to `car.loft` (`patches`; "Patches" in `car.py`), a
  region between two stations and two ring points tiled in the loft's own (station,
  place along the ring) coordinates; `loft` cuts the tiles to its cells and lays them on
  the cells' surface as skin faces with insides, so the weld and `check_skin` take them
  like the quads. Round corners: `car.rounded_corner` (a quarter ellipse, metres along
  the stations and along the ring; the frame's bands round it, the glass inside, the
  body's paint filling the corner outside), reaching to an existing station and ring
  point so the round's ends cost no station; the frame's straight run along the ring is
  a ring point on its inner edge, its run across the glass the corner's patch reaching to
  the middle. (No car uses patches now: the new ones are sheets.) Stations near the arches are thinned out
  (the arch's own keep the lip round): keep a window's stations there explicitly.
- **Mirrored**: a whole piece's halves that meet flat at the middle merge into one
  n-gon across it, triangulated unevenly, and `bodies_are_closed_and_within_their_size`
  (the mean x of all corners at 0) fails. Give a crown a little peak in the middle so the halves meet at more than the merge limit
  (`dissolve_limit`).
- **Glass is single-sided** (no inside) and real body faces, not a decal over paint:
  the driver looks out through it, and an inside face would block the view. The game
  draws the `Glass` tone as glass (smooth, mirroring the sky: "Cars' meshes" in the
  `visuals` skill), so anything meant to look like glass takes that tone.
- **Decals** (`car.decal`: lamps, frames, shut lines): a polygon in a view plane, cast
  onto the body and lifted a few mm.
  - Keep it inside the surface's outline: rays that miss drop triangles.
  - Split one at a piece's edge (`car._clip`), so each half goes with its piece.
  - Near a rounded corner, where the side turns away, a decal is stretched far back or
    torn: keep front and rear decals a few cm inside the corner's outline, or paint
    round the corner on the loft's own faces (`car.Wrap`).
    Lamps on a sloping nose take a tilted view.
  - The BVH covers the right halves only: a decal on a whole, unmirrored piece
    (`pieces.whole(name)`, the Bothy's rear wiper) is drawn on the right (+X).
  - A closed `strip`'s sharp corners leave spikes: make each edge its own strip.
- **The game draws the interior** (seats, dashboard, steering wheel, roof lining:
  `mechanicals.rs`, `cockpit.rs`); a model has none of it. The dashboard is one for
  every car: a block across the cabin, a binnacle and a hood round the standard slot
  (`cockpit::SLOT`, `cluster::SLOT_WIDTH` by `SLOT_HEIGHT`) every instrument cluster
  fits (a part: "Instrument clusters" in `src/catalogue/CLAUDE.md`), so a car's model
  needs nothing for it. `cockpit.rs` draws the fitted cluster from its look when it's
  fitted (again when another is: the car isn't respawned for it): built meshes, the
  numerals a small stroke font of its own (no text rendering in the scene), the needles
  posed by transform and the lit arrows shown by visibility (`set_if_neq`), no material
  written while driving. From the seat the steering wheel's hub hides the slot's middle
  below the dials' centres: a look's arrows go between the dials' tops (or beside
  them). What that asks of the chassis:
  - The `eye` must sit far enough behind the windscreen's base that the dash (from
    `DASH_REACH` ahead of the eye, `DASH_DEPTH` deep, 0.17–0.27 m below it) stays inside the
    body, its front corners too: where the windscreen comes back at the sides they stand out through it as
    dark wedges, and the chassis' `dash_depth` makes it less deep (the Bothy). Nothing of the game's interior may come nearer the eye than `DASH_REACH`
    below its height (the gauges stand just inside it; `mechanicals.rs`' dash block
    stops there).
  - Layered interior parts (a gauge's rim, face, ticks, needle; the two dash blocks'
    rear faces) stay `cockpit::LAYER` apart or more. Far out on the map (the motorway
    is some 14 km from the origin) f32 world positions resolve only about a
    millimetre, so parts nearer than that flicker through each other (a depth bias
    can't help: the depth buffer is precise enough, the vertices themselves are off).
    A rim goes round a face as a ring, not a disc behind it.
  - Moving the eye moves the seats' mass: keep the car's centre with `mass_at`.
  - The roof lining follows `Body::roof`: the cabin outline from its first to its last
    stretch flatter than `ROOF_SLOPE` (one flat bit at the rear glass's foot takes it all the way there:
    dark slashes through the deck, and the interior mirror sees nothing). Sample both glass slopes steeper than that and the roof flatter, or a
    lining hangs under the glass into the view.
- **An open car**: the `cabin` outline is only the windscreen's foot and top (no
  greenhouse, no roof lining), the deck through the cockpit is the doors' tops, the
  first opening the tub. The game's dash ends inside the doors: where the
  doors' tops are lower than the eye's height − 0.17 m it is lower too, and as narrow as the opening
  (`Body::low_dash`). Keep the tub's front wall no more than a few cm behind the dash's front. `models_follow_their_outlines` leaves out the first tenth of an
  open car's rear deck (a bar, a folded top). A `tube`'s ring order is `Mesh.solid`'s;
  reversed, it renders inside out.
- **Names of pieces**: a saloon's boot lid is the `Hatch` and its rear glass the
  `Shell`'s; a split tailgate is one `Hatch` with a dark seam.
- **Unpainted bumpers** (the Bothy's, cladding and bright metal) still need some paint:
  `painted_pieces_have_their_insides` wants it on every painted piece. It is the towing eye's cover and the
  back's upper edge, seen with bonnet or tailgate off.
- **A bonnet bulge** is part of the model's deck (the test checks the middle's height
  against the deck). Side pipes are `mechanicals.rs`'s, not the model's.
- **An open-wheeled car** (`skerry.py`, its shape in `skerry_form.py`): regular grids (`sheet`), a
  row per place round the section, for the core and the pods; no skin welded or polished, as nothing
  is cut into it. An opening (the cockpit, the slot over the gearbox) is where the rows end
  (`share`). `sheet`'s faces point by the rows' order: one turned wrong shows in the quick sheet as
  the colour behind it. The game draws the wishbones, but not what holds them to so slim a body:
  `suspension` carries them on into it from where the game's end, worked out from copies of the
  game's numbers (`PIVOTS`, `JOINTS`, `SPREAD`, `BESIDE`). Judge the shape with `--arms 1` (stand-ins
  for what the game draws, in a file of its own). The engine cover ends at the pods' tops
  (`over_the_pod`): inside them the bay goes on. In `space.py` it is the `middle` engine's: a
  `Metal` face of its shell is suspension, no wall.
- **A car without some pieces** (the Skerry: no fenders, doors, lid, skirts, rear
  bumper): they are left out, `the_built_in_models_read_and_have_every_piece` knows
  which, and a host it hasn't got doesn't hide what's on it (`Part::paint`).
- **The outlines to copy into the chassis** are best sampled from the script's curves
  (a scratch script printing them), dense on both glass slopes:
  `models_follow_their_outlines` interpolates linearly and cuts the triangles itself,
  so the model's stations don't matter.
- Dark wedges on a sloping nose in the game under a low sun (not in the renders) are
  the game's lighting of a faceted nose, not the decals: a smooth sheet has none. A small black wedge that
  stays the same in any light is a part of the game's own under the skin (`mechanicals.rs`).

## What a new body must bring for its parts

`tools/models/space.py <car>` measures the rest off the model; nothing about a body's shape is typed into a
part. It needs:

- the pieces by their names (see "Pieces" below), each panel hollow, so taking one off shows what's
  under it, and `RearWing` standing with its feet on the lid: where any wing's stands go;
- wheel wells as `Dark` boxes, and the wings' cut round them: the wells' walls, the lips and the "wheel
  arch" edges (bolt-on flares; a formula car has none);
- a front bumper whose lower edge runs from the middle to the front wells, and with a side round the
  corner (the splitter's "lower edge", the canards' "corner 1" and "corner 2"), and a rear one with a
  lower edge (the diffuser, the tail pipes' openings; pipes that come out through the apron, as the
  Harlow's and the Pipit's, are stated in `CARS`' `tips`, side pipes in its `sides`, and in `geometry/exhaust/cars.rs`);
- the bumper's openings for air as recesses, the firewall as a flat wall across, the bonnet's inside;
- `Mirror` faces aimed from the chassis' `eye`, and that `eye` where the car's own seat has the driver.

What a model hasn't got is stated in `CARS` at the top of `space.py`. Afterwards: `geometry::` and
`catalogue::panels` tests, and a look at `cargo run --bin catalogue -- <trim>/bay`. The mounts and masses in the
catalogue's files stay.

## Rules a model must keep

- **Frame**: Blender X right, Y forward, Z up, metres; the origin on the ground midway
  between the axles. The writer turns it into the game's design frame (x right, y up,
  forward -z).
- **Pieces** are objects named as in `car.PIECES`: `Shell`, the `Panel`s, paired ones
  `.L`/`.R` (left is -X), `RearSpoiler` (the lip on the roof's edge; a saloon's or an
  open car's on the boot lid's) and `RearWing` (the wing on stands, `Dress::wing`).
  Other objects must start with `_` (not written). Every piece a stock car has plus the
  add-ons (`FrontLip`, `SideSkirt`, both spoilers, `Diffuser`) must be there; `RearDoor`
  only on a four-door. Mounted parts disappear with what they're on (mirror with its
  door, lip with the front bumper, spoiler with the hatch, diffuser with the rear
  bumper).
- **Widebody pieces** (`car.WIDE`; the Shrike's, the Corwin's, the Vireo's, the Aldine's, the Tessel's, the Harlow's and the Bothy's;
  the wide trims come with them; the Pipit has none, its one body is wide: user's decision):
  `WideFender.L`/`.R`, drawn in the fender's place when the fender fitted is a widebody
  one, and `RearFlare.L`/`.R`, drawn over the shell when flares are welded on. Without
  them a widebody fender is drawn as the stock one. Make them after the decals: the
  decals' BVH takes every half there is, and would cast onto them. `build.sh <car>
  --render DIR --wide` renders them.
  - The blueprint (`corwin.py`'s `wide_body`): the widebody fender is a stand-in
    (`Pieces.stand_in`), the stock fender's welded skin as it is (faces, insides) with
    the flare on top, so swapping fenders never opens a seam; `check_skin` checks the
    skin again with the stand-ins in place (`car.REPLACES`). The flares are solids of
    their own on the body (their foot a few mm inside it), the rear ones the same as the
    front's (`car.flare`). The Corwin's are bolt-on (a flange with
    rivets); the others' are the factory's (`rivets` None): no flange, the section
    rising gently from far out on the body, fading into the sill below the axle
    (`ends`).
  - The Harlow's (`harlow.py`'s `wide_body`) are skins, not solids: the plain sheet drawn out sideways
    round the arch (`flared`), from under the plain lip to where that is gone, its last ring 3 mm proud of
    the plain skin all the way (a ring that dives into the skin cuts it in scallops). They end before the
    doors, lamps and lids. Lip and skirts are laid by `flared` too, their backs on the plain sheet. (The 5.0 Drift has them, its
    wheels some 9 cm inside the lips: the body was drawn for wider ones.)
- **Another make of the bumpers** (`car.SPORT`; the Tessel 2.0R's, user's decision: a hot version's own
  body parts are products on the same shell, not a second model): `SportFrontBumper`, `SportRearBumper`,
  drawn in the plain ones' place when the bumper fitted says so (`sport` in its file, `Dress::sport`;
  a model without them draws the plain ones). `Pieces.other_make` welds one into the skin in the
  plain one's place, its corners on the shared edges the plain car's, so either closes the shell;
  `check_skin` checks both. So both end on lines of the sheet both versions share, settled first.
  `space.py` measures them as parts of their own (`tessel.front-bumper.sport`), with interfaces of
  their own for what goes on them; `look.sh sheet --sport` shows them with the skirts and the
  roof spoiler, `measure` counts them.
- **Tones** are the materials (`car.TONES`, their order is the file's; a new one goes
  at the end, or every model's file changes): `Paint` and `Inside` (the piece's colour,
  darker) follow the piece's paint; the rest are fixed (`Cladding`: unpainted grey plastic, lighter
  than `Trim`). The lamps: see "Lamps".
- **Lamps** (part of the blueprint, user's decision: a model says where each lamp is).
  Each lens is a decal in the tone of its job; the game puts a lens over each such face
  (`Model::lamps`, `body::model::Lens`) and lights it by what the car does:
  - `HeadLamp` (white, lit at night and in rain and fog; our car's beams start at each
    side's head lamps' centre), `FogLamp` (in front, lit in fog), `RearFog` (red,
    behind, lit in fog).
  - `TailLight` (red, lit at night only), `BrakeLamp` (red, lit braking only: a third
    brake lamp high up in the middle), `TailBrake` (one red lens doing both, brighter
    braking), `TailTurn` (one red lens for tail, brake and indicator: flashing red while
    its side's indicator is on, as on American cars).
  - `Indicator` (amber): front, rear or on the side (a repeater), any number; each
    blinks with the side its centre is on (x < 0 left).
  - `ReverseLamp` (white, lit reversing; the reverse lights start at each side's
    reverse lamps' centre).
  Any number of pieces per kind, on any piece (a lens goes with its piece: one on a panel
  is gone without it, `Model::lamps_off`; the beams still start where they did). A lamp's side is its triangles' centres', so a lens across the middle (a
  third brake lamp) is fine, but a reverse lamp there gives one light only. Give each
  lens a `Dark` or `Metal` housing under it (lifted less). A lamp
  on one side only (a rear fog lamp) is cast on the right, where the decals' BVH is, and
  mirrored onto the whole piece, with a reflector like it (`TailLamp`) on the other side
  (`car.left_only`): the model stays mirrored, as
  `bodies_are_closed_and_within_their_size` wants it.
  - Models with none of these tones (the lorry, the tractors) mark only `Lamp`
    (in the front half: the head lamps) and `TailLamp`, and the game cuts them the same
    way for all: the outer third of each the indicator, the tail lamps' inner third the
    reverse lamp (`split_heads`, `split_tail`;
    `old_models_lamps_are_cut_as_they_always_were` pins them to the bit). In a model with the job tones, `Lamp` and
    `TailLamp` are only colours (no lens): a plate lamp, a reflector.
- **Mirrors** (part of the blueprint; every car's): the reflecting glass of
  each mirror is a face in the `Mirror` tone (of `car.TONES`), and the game
  draws the world on it (see "Mirrors" in the `visuals` skill): on `Mirror.L`/`.R` the
  door mirrors, on the `Shell` the interior one (`Model::mirrors`, by the piece; a
  model with no `Mirror` faces shows no mirror and costs nothing). Without a picture
  (mirrors switched off, another player's car) the tone's own colour shows.
  - One flat glass per mirror (its faces in one plane, facing the driver; the outline
    any shape: the picture spans its rectangle). Single-sided, and nothing between it
    and the eye: a door mirror's stalk meets the cup's back (under the glass it hid the
    flank's view from the seat).
  - The aim is the model's, fixed per car design: `car.aimed` turns the glass
    halfway between the direction to the chassis' eye (`EYE`) and the view wanted. So
    the door mirrors are made per side (`pieces.whole`, not mirrored) for a driver on
    the left. Door mirrors: behind and a little out, the car's flank just in view at
    the inner edge; the interior one at the rear glass's middle as the mirror sees it.
    Check the views in the game (the `screenshots` skill's mirror recipes).
  - Door mirrors are slightly convex: `car.export(convex=(left %, right %))` writes
    the line "convex <left> <right>" after the header, how much wider each side's
    picture is than flat glass of its outline would show (`Model::convex`).
  - An interior mirror hides the cockpit's stand-in block (`cockpit::StandIn`).
  - The interior mirror (`car.interior_mirror`) hangs from the windscreen's glass on a
    stem and a pad just under the glass, far enough ahead of the eye (some 0.58 m in the
    middle, the eye 0.36 m to the left) that the whole of it shows from the seat at the
    default driver's field of view in a 16:9 window. Nearer (under the roof's edge) it is
    cut off at the picture's right edge. Check it with the cockpit recipe.
  - Old games can't read the tone or the line: a model's first mirrors go with a
    `PROTOCOL` bump.
- **Hollow**: painted panels have inside faces (`Inside` in the bay, `Trim` in the
  cabin), the floor `Carpet` on top, so a missing piece shows the bay or cabin
  (`the_shell_is_open_where_a_piece_is_missing`). Faces point out
  (`faces_point_outwards`).
- **It must agree with the outlines** (`models_follow_their_outlines`): the bonnet's
  and roof's heights along the middle and the half-width, within a few cm. The outlines
  are what the engine room, mechanicals, collision box and eyes go by, so when a model
  needs another shape, change the chassis' `deck`/`cabin`/`width`/`nose`/`tail` with it
  (and the tests that pin them). Sides the nose and tail taper can't follow (the
  Harlow's and the Pipit's waists) go into `Body::plan`, which `half_width` then follows.
- **Built around the factory wheels** (the chassis' `wheelbase`, `track`, tire radius
  and width, copied into the script): wider wheels fitted later don't move the arches.
- **Size**: under the triangle limit of `bodies_are_closed_and_within_their_size` (the
  stock pieces; aim to keep the widebody with every add-on under it too). Every station costs a whole ring of faces:
  let patches reach to stations already there rather than adding their own.
- **Details** are decals in tones, each on the piece it goes with: plate recesses in
  `Inside`, lamp housings `Dark` under the lenses (lifted less than them), a pillar's
  rake `Paint` over glass (on a welded skin, bands and patches of the loft instead). Mounted solids (mirror pod, wing, skirts, diffuser) are
  `Mesh.solid` lofts: rings counter-clockwise seen from where the loft goes
  (`car.Frame.section` for rings across the car).
- **Pieces at the ends**: the bonnet's front edge is a station; lamps between it and
  the bumper's top are on the `Shell`, so move the bonnet's edge back (`BONNET[0]`) for
  taller lamps. Below the bumper's tip the surface faces down: keep intakes above it.
- **A quarter window's foot** (the Tessel's kick-up): paint over the side glass band
  under a curve rising from the belt, glass over the pillar's paint below the rake; the
  band and the outlines' belt stay smooth.
