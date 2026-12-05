# Notes: Car models (Blender)

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when
working in `tools/models/`; keep it up to date. Open items: `docs/backlog.md`.

## What they are

Every chassis' body is a model made in Blender (low-poly, flat shaded, vertex colours by
tone, no textures; the game's own text format, no glTF):
`Body::model` is the model's fingerprint (`model::fingerprint`, FNV-1a of its text),
`src/body/model.rs` reads it and draws it with the `Dress` (`Model::mesh`) and finds its
lamps (`Model::lamps`). The chassis' outlines (`src/body.rs`) stay for everything that
isn't drawing (collision box, engine room, mechanicals, cockpit, eyes); the
model follows them. Every built-in chassis has one
(`every_built_in_chassis_has_a_model_and_every_model_a_chassis`).

- **The server has the models, the game none** (user's decision, as for the whole
  catalogue): `catalogue/models.rs` holds the built-in ones (not compiled for wasm). On
  `ToClient::Catalogue` the client asks for each it hasn't got (`ToServer::Model`); the
  server answers `ToClient::Model` (zlib, `store::pack`), the client checks the
  fingerprint and keeps it (`Model::keep`: in memory and `~/.cache/car-sim/models`, local
  storage on the web). **Until then the body isn't drawn** (no stand-in, user's decision:
  models are small and come quickly; the wheels and mechanicals are drawn meanwhile,
  the lamps and head lights come with the model); when one comes, `visuals` draws every
  car again (`Model::came`, `redraw_when_models_come`). Never build a model into the
  game. Tests take the built-in models directly (`Model::cached` under `cfg(test)`).
- **Scripts only** (user's decision: the user doesn't open Blender, they review
  renders). `tools/models/<car>.py` builds the model in Python (`bpy`) and is its only
  source; `car.py` holds what all share (tones, piece names, the writer, renders, the
  building frame `car.Frame`, `car.loft`, `car.strip`, the decal views, `car.Wrap`). Move anything a
  second car needs into it rather than copying, and rebuild the others: their `.model`
  must stay byte for byte the same (`git diff` empty).
- **Shapes** (user's decision): like a real car of its kind (the Vireo an EG hatch, the
  Tessel an EP hatch, the Merrow a Viper RT/10, the Aldine the seventh-generation Accord
  saloon, the Bothy an Element, the Harlow the sixth-generation pony car, the Corwin the first-generation pony car's 1965–66 fastback, the Linnet the first-generation small Japanese roadster), from public dimensions and photos (which stay out of
  the repo), with a nose, tail, lamps, grille and details of its own and made-up names.
  Never trace or shrinkwrap a downloaded model (their modellers own them).
- **Sized to the chassis**: the model is built on the chassis' wheelbase, track and
  wheel sizes (physics stays as it is); where its proportions need other numbers (a
  higher bonnet), the chassis' outlines change in the same commit with the tests that
  pin them.
- `tools/models/build.sh <car> [--render DIR [--add-ons] [--views a,b]]` runs Blender
  (5.2, nixpkgs, headless; first run fetches it) and writes
  `src/catalogue/models/<car>.model` (text, millimetres; the Vireo and the Tessel
  ~220 KiB, ~70 KiB packed, the Merrow 265 KiB, 83 KiB, the Aldine ~310 KiB, ~95 KiB, the Bothy ~230 KiB, ~72 KiB, the Harlow ~330 KiB, the Corwin ~265 KiB, the Linnet ~235 KiB), committed with the script. A
  new model needs a line in `catalogue/models.rs`'s `MODELS` and `models::fingerprint("<car>")` as the chassis'
  `Body::model` (`catalogue/chassis.rs`). A rebuilt model is a new fingerprint, so
  players fetch it again by themselves. The build is deterministic.
- Renders: Cycles on the CPU only (Workbench and EEVEE need OpenGL, which the sandbox
  hasn't got); six orthographic views, 960×540, ~3 s each (`car.render`; `--views`
  picks others: `car.EXTRA_VIEWS` has `low34`, `lowrear34`, `side_left`, `under`; its
  `scale` and `target` zoom in, e.g. from a scratch script calling the car's `build()`;
  such a script also prints the outlines to copy into the chassis, sampled from the
  car's curves: `deck` = `UP` before the windscreen, `side_top` along the greenhouse,
  `UP` again behind the rear glass; `cabin` = `UP` from the windscreen's base to the
  rear glass's foot, dense on both glass slopes, as `models_follow_their_outlines`
  interpolates linearly).
  Back faces render transparent, as the game culls them. Send them to the user with
  SendUserFile for review.
- In the game (`screenshots` skill): play alone with a fresh `XDG_CACHE_HOME` (the
  model comes from the game's own server), e.g. `CARCAM="-4.2,1.8,3.2"` (the start car
  is the Vireo; `CAR=2` the Tessel, `CAR=1` the Merrow, `CAR=3` the Aldine, `CAR=4` the
  Bothy, `CAR=5` the Harlow, `CAR=6` the Corwin, `CAR=7` the Skerry, `CAR=8` the Linnet), 150 frames (170 with `CAR`); the driver's view: keys `c`. `TRIM` and
  `UNFIT` dress the car the server gives (`PARKED=1`: standing, no traffic):
  the bay `PARKED=1 TRIM="0,2" UNFIT="Bonnet"
  CARCAM="-0.9,1.9,1.5,1.5"` (`TRIM="2,0"` the Tessel, `"1,0"` the Merrow, `"3,1"` the
  Aldine with `CARCAM="-1.0,2.0,1.9,1.7"`, `"4,0"` the Bothy with
  `CARCAM="-1.0,2.4,1.9,1.6"`, `"5,0"`/`"5,1"` the Harlow 2.3T/5.0 with
  `CARCAM="-1.0,2.2,2.0,1.6"`).

## How a model is built (the Vireo's way)

- **One loft** (`vireo.py`; `tessel.py` and `merrow.py` the same way): rings (the right half's
  cross-section, the same points in each) at stations from the nose's tip to the tail's. Each ring point has its own rule:
  heights from smooth side-view profiles (`car.Curve`, a monotone cubic that never
  overshoots; a kink is two close points), across from the plan (`half_width` as
  `Body::half_width`, the corners curving back by `shift`). The ends collapse to a tip
  line where the top and bottom profiles meet, so nose and tail come from the same grid.
  The bands between ring points run the length (floor, sill, crease, belt, pillars,
  roof); pieces are cut along bands and stations (`classify`), so put a station on
  every cut line. The arches are stations round the circle, their edges in pairs (just
  outside, just in).
- **Decals** (`car.decal`): lamps, frames, shut lines, the C pillar's rake: a 2D
  polygon in a view plane, cut into cells, cast onto the body (a BVH of the right
  halves) and lifted a few mm. Keep it inside the surface's outline (rays that miss
  drop triangles); split one at a piece's edge (`car._clip`) so each half goes with its
  piece.
- **Insides**: `Mesh.face(points, tone, inside)`; `Mesh.object` merges flat neighbours
  of the same tones (`dissolve_limit`, 0.5°: cheap floors and sides), triangulates, then
  adds each inside as its own turned triangle 1.5 mm in. Triangulate first: a bent quad
  and its turned copy split along different diagonals and cross; never share a face's
  vertices with its turned copy (bmesh drops the duplicate: the block-out lost every
  inside that way). `painted_pieces_have_their_insides` checks.
- **Mirrored**: `bodies_are_closed_and_within_their_size` wants the mean x of all
  stock triangles' corners within 1 mm of 0. A whole piece's halves that meet flat at
  the middle merge into one n-gon across it, triangulated unevenly: give a crown a
  little peak in the middle (the Aldine's `deck_top`, `f**1.5`) so they meet at more
  than the 0.5° merge limit.
- **Glass is single-sided** (no inside), real body faces, not a decal over paint: the
  driver looks out through it from the cabin, where every inside face would block the
  view.
- **The game draws the interior**: seats (items, taken out), dashboard
  (`mechanicals.rs`, `cockpit.rs` by the eye), steering wheel and roof lining. A model
  has none of them; the chassis' `eye` must sit far enough behind the windscreen's base
  that the cockpit's dash (from the eye 0.43–0.78 m forward, 0.17–0.27 m down) stays
  inside. Moving the eye moves the seats' mass (50 kg): keep the car's centre with
  `mass_at`, moved by -Δeye × 50 / `mass`. The roof lining follows `Body::roof`: the
  cabin outline's stretch flatter than `ROOF_SLOPE` (0.2), from the windscreen's top to
  the rear glass's, so sample both glass slopes steeper than that and the roof flatter
  (a lining under a glass slope would hang into the view). Nothing of the interior may
  come nearer the eye than `DASH_REACH` (0.43 m) below its height: the gauges stand
  0.39 m ahead (`mechanicals.rs`' dash block stops there, for a car whose eye is close
  behind its cockpit's start, the Merrow's).
- `models_follow_their_outlines` cuts the triangles at each station, so the model's
  stations don't matter; the outlines are best sampled from the script's curves.
- **An open car** (`merrow.py`): through the cockpit (`TUB`) the rings' top points run
  over the door's top, round its rim, down its inner wall to the tub's floor and over the
  tunnel (`tub_points`, `Trim` and `Carpet` facing in) instead of across the deck; a ring
  `STEP` outside each end makes the tub's front wall (its back the bay's `Inside`) and
  rear wall. Over the rear wheels the inner wall's foot comes in round the well. The
  windscreen (single-sided glass on the cowl), its frame and the sports bar are faces and
  `tube`s of the `Shell` (a `tube`'s ring order is `Mesh.solid`'s; reversed, it renders
  inside out). Outlines: `cabin` only the windscreen's foot and top (two points: no
  greenhouse, no roof lining), the deck through the cockpit the doors' tops, the first
  opening the tub; `models_follow_their_outlines` checks an open car's bonnet and rear
  deck (not its first tenth, where the bar stands). The game's dashes are 1.63 m wide and
  end inside the doors: keep the doors' tops above the eye's height − 0.17 m and the
  tub's front wall no more than a few cm behind the eye − 0.78 m.
- **Side pipes** are `mechanicals.rs`' (they follow the silencer part), outside the sill
  ahead of the rear wheel; the model has only a dark recess and a metal heat shield on
  the sill behind them, and its side skirt runs under them.
- **A saloon** (`aldine.py`): the rear glass is the `Shell`'s; the boot lid is the
  `Hatch` (the game's name), from the glass's foot over the boot and down the tail to
  the bumper, its sides at the deck's second top point (the first, the rail beside it,
  is the shell's); `RearSpoiler` is a lip on the lid's rear edge. Rear doors are
  `RearDoor.R` bands like the front ones (`door_at`); the rear door may reach over the
  arch's front (its lip band stays the shell's). The side glass band ends with the rear
  door; the small fixed light's curved rear edge is paint over the band's glass on the
  door, and the C pillar's paint narrows the rear glass's foot.
- **Painting round a corner** (`car.Wrap`, the Aldine's and the Bothy's `on_body`): a polygon in (station, place
  along the ring) is cut along the loft's own stations and ring points and laid on its
  faces (`surface`), lifted along their normal: lamps that wrap from the nose's or the
  tail's face round onto the side, where a view-plane decal would stretch or tear.
  The ring points must then spread over the corner: where the side is too low for the
  crease, the Aldine's points above the bumper line spread to the top instead of
  gathering under it.
- **Cladding** (`bothy.py`): unpainted plastic is the loft's own bands in `Trim`: three
  ring points under the paint (the cladding's rounded foot, its face, a step of
  `CLAD_STEP` back into the paint) whose top follows `clad_top` (the bumpers' line, the
  flares round the arches, a strip along the doors), so the doors carry their strip and
  the bumpers are `Trim` all over. `painted_pieces_have_their_insides` wants some paint on
  every painted piece: unpainted bumpers carry a painted insert (a decal). Square-topped
  arches: the opening and the flares' tops are `squircle`s round the axle, stations
  spread by a sine so they gather at the steep sides.
- **A split tailgate on one piece** (`bothy.py`): the `Hatch` is the upright glass and
  the lower gate under it; the split is a dark seam across at the glass's foot. The
  tail lamps stand up the D pillars: the top points' second point steps `D_PILLAR` in
  at the glass and the gate (the roof's edge widening into it over its last 0.25 m,
  `roof_edge`), so the band between is a rear face of constant width, painted with
  `on_body`.
- **A fastback with a shark nose** (`harlow.py`): the nose's tip is high (the bonnet's
  leading edge, the bonnet running to it) and the face leaning back under it is the
  underside's profile (`LOW`): a short, flat lip underside, then the face. Its floor
  bands are paint: the shell's down to `FACE_SPLIT` (the lip and the head lamps' part of
  the face, with the corners' side bands), the bumper's below to `NOSE_FACE`; the
  grille (a front-view decal) is split there. The head lamps are painted on the loft's
  faces (`on_body`): on the face by station (height) and place across, round the corner
  onto the side by the ring's place, their foot from `u_at` (a height's place on the
  side), kept above the bumper's line. The rear glass is the shell's like a saloon's; the
  sails are paint over its sides (`SAIL`), the quarter light's pointed rear end paint
  over the side glass band. The haunches: a waist in the plan (`WAIST`, `BULGES`) and
  the side's upper points standing out over the rear wheel (`SHOULDER`, `haunch`) with
  the glass's foot stepping in, so the doors are 6 cm in from the full width: the
  chassis needs a plan outline, as `Body::half_width`'s nose and tail taper has no waist.
- **A sixties fastback** (`corwin.py`, built as `harlow.py` without the waist: flat
  sides, `body_width` is `half_width`, so no plan outline): an upright face under the
  bonnet's leading edge (`FACE_SPLIT` the bumper's top, the valance below the
  bumper's), the mouth, its chrome surround and the round lamps as front-view decals on
  the shell (keep them inside 0.8 m across, or they land on the wings' sides); chrome
  bumper blades as decals on the bumpers; no quarter glass (`QUARTER_END` is the door's
  end): the louvred quarter (`LOUVRES`) is a dark panel with paint slats; the sails are
  paint over the rear glass's sides (`on_body`, as the Harlow's) in a chrome rim; the
  side scoop a dark decal ahead of the rear arch.
- **A small roadster with pop-up lamps** (`linnet.py`, the Merrow's way without the
  bulge, the gills or the sports bar): the closed lids are shut lines on the nose's top
  between the bumper and the bonnet's edge (`LIDS`, `BONNET[0]` behind them), each edge
  its own thin strip lifted 2 mm (a closed `strip`'s sharp corners leave spikes); the
  bonnet's crown is `deck_points`' `g ** 1.3` with a small peak in the middle (no
  valleys); the folded soft top is a `Trim` solid on the deck behind the tub
  (`TOP_STOWED`, inside the first tenth of the rear deck that
  `models_follow_their_outlines` leaves out for a bar). The only front `Lamp` faces are
  the bumper's lamps.
- **Dark wedges on a sloping nose in the game** (the Linnet's in front of its lids, the
  Merrow's under its lamps) under a low sun from behind, not in the Blender renders:
  the game's lighting of the faceted nose, not the decals (seen with no decal there);
  the backlog.
- **A formula car** (`skerry.py`, open wheels): no one loft but one per part: the nose
  cone (`FrontBumper`, an oval to a blunt tip), the tub (closed to the cockpit, then
  `cockpit`'s rings over the rim and down the trimmed inner wall), the sidepods (boxes
  on the tub, the shell's), the engine cover with the airbox (`Bonnet`, `cover_ring`:
  a shoulder, then a narrow fin as tall as the deck), the floor (a slab), the gearbox's
  fairing; wings (`FrontLip`, `RearWing`), mirrors and diffuser are solids. `loft`
  turns each face away from a centre, or as `classify.out` says (inner walls). Pieces
  it hasn't got (fenders, doors, lid, skirts, rear bumper, the spoiler lip) are left
  out (`the_built_in_models_read_and_have_every_piece` knows); a host it hasn't got
  doesn't hide what's on it (`Part::paint`). No head lamps; the rain light is the tail
  lamps.
- **Decals on a whole piece** (not mirrored, e.g. the Bothy's single rear wiper):
  `car.decal(pieces.whole(name), bvh, …)`; the BVH has only the right halves, so draw it
  on the right (+X).
- A bonnet bulge is part of the model's deck (the Merrow's `bulges` is empty), as the
  test checks the middle's height against the deck.

## Rules a model must keep

- **Frame**: Blender X right, Y forward, Z up, metres; the origin on the ground midway
  between the axles. The writer turns it into the game's design frame (x right, y up,
  forward -z).
- **Pieces** are objects named as in `car.PIECES`: `Shell`, the `Panel`s, paired ones
  `.L`/`.R` (left is -X), `RearSpoiler` (the lip on the roof's edge;
  a saloon's or an open car's on the boot lid's) and `RearWing` (the wing on stands, `Dress::wing`). Other objects
  must start with `_` (not written).
  Every piece a stock car has plus the add-ons (`FrontLip`, `SideSkirt`, both spoilers,
  `Diffuser`) must be there; `RearDoor` only on a four-door. Mounted parts disappear with
  what they're on (mirror with its door, lip with the front bumper, spoiler with the
  hatch, diffuser with the rear bumper).
- **Tones** are the materials (`car.TONES`, their order is the file's): `Paint` and
  `Inside` (the piece's colour, darker) follow the piece's paint; the rest are fixed.
  Lamp faces in the front half are the head lamps (lit at night, their centres the
  lights'), `TailLamp` faces the tail lamps.
- **Hollow**: painted panels have inside faces (`Inside` in the bay, `Trim` in the
  cabin), the floor `Carpet` on top, so a missing piece shows the bay or cabin
  (`the_shell_is_open_where_a_piece_is_missing`). Faces point out (`faces_point_outwards`:
  93 % of the painted area).
- **It must agree with the outlines** (`models_follow_their_outlines`): bonnet and roof
  heights along the middle and the half-width at 10 stations within 4 cm. The outlines
  are what the engine room, mechanicals, collision box and eyes go by, so when a
  model needs another shape, change the chassis' `deck`/`cabin`/`width`/`nose`/`tail`
  with it (and the tests that pin them). Sides the nose/tail taper can't follow (a
  waist between the arches, the Harlow's) go into `Body::plan`: (x, half-width) points
  under the deck, linear, which `half_width` then follows (and so the cabin
  width (`tumblehome` is the roof over 0.85 × that), mechanicals and cockpit).
- **Built around the factory wheels** (the chassis' `wheelbase`, `track`, tire radius
  and width, copied into the script): wider wheels fitted later don't move the arches.
- Under 12000 triangles (`bodies_are_closed_and_within_their_size`).
- **Details** are decals in tones, each on the piece it goes with: the plate recesses in
  `Inside` (darker paint), lamp housings `Dark` under the lenses (lifts 3 mm under 5 mm),
  the C pillar's rake `Paint` over glass. Lamp-tone faces in the front half count for the
  night lights' centres (the fog lamps too). Mounted solids (mirror pod, wing, skirts,
  diffuser) are `Mesh.solid` lofts: rings counter-clockwise seen from where the loft
  goes (`car.Frame.section` for rings across the car).
- **Pieces at the ends**: the bonnet's front edge is a station; lamps between it and the
  bumper's top are on the `Shell`, so raise the bonnet's edge (`BONNET[0]` further back)
  for taller lamps. Decals near a rounded corner where the side turns away get
  stretched far back or torn: keep front and rear decals a few cm inside the corner's
  outline (the Tessel's lamps end at 0.675 m across). Below the bumper's tip the surface
  faces down: keep intakes above it. Lamps on a sloping nose take a tilted view
  (`merrow.py`'s `NOSE_VIEW`, points given across and by station) so they aren't
  stretched along the slope.
- **The window's foot on a quarter window** (the Tessel's kick-up): paint over the
  side glass band under a curve rising from the belt, glass over the pillar's paint
  below the rake, the frame's lower rim following the same curve; the band and the
  outlines' belt stay smooth.
