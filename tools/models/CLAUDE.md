# Notes: Car models (Blender)

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when
working in `tools/models/`; keep it up to date. The plan being built: `docs/car-models.md`.

## What they are

A chassis' body can be a model made in Blender instead of the loft from its outlines
(`src/body.rs`): `Body::model` is the model's fingerprint (`model::fingerprint`, FNV-1a of
its text), `src/body/model.rs` reads it and draws it with the `Dress` (`Model::mesh`) and
finds its lamps (`Model::lamps`).

- **The server has the models, the game none** (user's decision, as for the whole
  catalogue): `catalogue/models.rs` holds the built-in ones (not compiled for wasm). On
  `ToClient::Catalogue` the client asks for each it hasn't got (`ToServer::Model`); the
  server answers `ToClient::Model` (zlib, `store::pack`), the client checks the
  fingerprint and keeps it (`Model::keep`: in memory and `~/.cache/car-sim/models`, local
  storage on the web). Until then the body is lofted; when one comes, `visuals` draws
  every car again (`Model::came`, `redraw_when_models_come`). Never build a model into
  the game. Tests take the built-in models directly (`Model::cached` under `cfg(test)`).
- **Scripts only** (user's decision: the user doesn't open Blender, they review
  renders). `tools/models/<car>.py` builds the model in Python (`bpy`) and is its only
  source; `car.py` holds what all share (tones, piece names, the writer, renders).
- **Shapes** (user's decision): like a real car of its kind (the Vireo an EG hatch, the
  Tessel an EP hatch, the Merrow a Viper RT/10, the Aldine the seventh-generation Accord
  saloon, the Bothy an Element), from public dimensions and photos, with a nose, tail
  and details of its own and made-up names. Never trace a downloaded model.
- `tools/models/build.sh <car> [--render DIR [--add-ons]]` runs Blender (5.2, nixpkgs,
  headless; first run fetches it) and writes `src/catalogue/models/<car>.model` (text,
  millimetres; ~60 KiB, ~15 KiB packed for the block-out), committed with the script. A
  new model needs a line in `catalogue/models.rs`'s `MODELS` and
  `models::fingerprint("<car>")` as the chassis' `Body::model` (`catalogue/chassis.rs`).
  A rebuilt model is a new fingerprint, so players fetch it again by themselves.
- Renders: Cycles on the CPU only (Workbench and EEVEE need OpenGL, which the sandbox
  hasn't got); six orthographic views, 960×540, ~3 s each. Send them to the user with
  SendUserFile for review. The game's own look is checked with the `screenshots` skill
  playing alone, not `OFFLINE` (no server, so no model: lofted), e.g.
  `CARCAM="-4.2,1.8,3.2"` (the start car is the Vireo), 150 frames.

## Rules a model must keep

- **Frame**: Blender X right, Y forward, Z up, metres; the origin on the ground midway
  between the axles. The writer turns it into the game's design frame (x right, y up,
  forward -z).
- **Pieces** are objects named as in `car.PIECES`: `Shell`, the `Panel`s, paired ones
  `.L`/`.R` (left is -X), `RearSpoiler` (the lip on the roof's edge) and `RearWing` (the
  wing on stands, `Dress::wing`). Other objects must start with `_` (not written).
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
  are what the engine room, mechanicals, livery, collision box and eyes go by, so when a
  model needs another shape, change the chassis' `deck`/`cabin`/`width`/`nose`/`tail`
  with it (and the tests that pin them).
- **Built around the factory wheels** (the chassis' `wheelbase`, `track`, tire radius
  and width, copied into the script): wider wheels fitted later don't move the arches.
- Under 12000 triangles (`bodies_are_closed_and_within_their_size`).
