# Car models from Blender

Plan: replace the lofted bodies of `src/body.rs` with low-poly models made in Blender,
shaped like real cars of their kind but with their own nose, tail and details and
made-up names (as GTA does). One chassis at a time; the procedural body stays as the
fallback until every chassis has a model.

## Assumptions (to confirm)

- **References, not copies.** Shapes come from public dimensions (length, width,
  height, wheelbase, track) and photos/side views of the real car, which stay out of the
  repo. No downloaded third-party mesh is traced or shrinkwrapped (their modellers own
  them). Front and rear ends, lamps, grille and details are our own.
- **Reference per chassis**: Vireo: EG hatch. Tessel: EP hatch. Merrow: Viper RT/10.
  Aldine: the seventh-generation Accord saloon (the K24 one). Bothy: the Element.
- **Models are Python scripts** (`tools/models/<chassis>.py`), the only source; the
  user doesn't edit in Blender (user's decision) and reviews renders. Blender 5.2 runs
  headless from nixpkgs, scripts only, Cycles on the CPU (no GPU):
  `nix shell nixpkgs#blender -c blender -b --factory-startup --python <script>`. This
  goes into `tools/models/CLAUDE.md` (listed in the main notes) in step 1.
- **Same look as now**: flat shaded, vertex colours (paint, dark trim, glass, lamps,
  metal), no textures. About 3–6k triangles per car (more than the lofts, to carry the
  curves through wings, bonnet and greenhouse).
- **Sized to the chassis, not the other way round**: the model is built on the
  chassis' wheelbase, track and wheel sizes (physics stays as it is); where a car's
  proportions need different numbers (e.g. a higher bonnet), the chassis' numbers change
  in the same commit and the tests that pin them are updated.
- **The pieces are objects** named after `items::Panel` (`FrontBumper`, `Bonnet`,
  `Fender.L`, `Door.R`, `Hatch`, `Mirror.L`, …, plus `Lip`, `SideSkirt.*`, `Spoiler`,
  `Wing`, `Diffuser`) and the shell; each piece has its inner faces (engine bay, cabin
  trim) so a missing one shows what's under it, as now. Lamps are named objects or
  empties (for `Body::lamps` and the night lights).
- **No glTF**: the script writes the game's own model file (`src/body/baked/`,
  built in with `include_bytes!`), so native, wasm and Windows behave the same and
  nothing loads async.
- **`Body`'s outlines stay** for everything that isn't drawing: the collision box
  (`car::body_box`), `bonnet_top` (intake clearance), cockpit, `mechanicals.rs`, the
  livery's bands, `gas.rs`, `cockpit.rs`. A test checks each model against its outlines
  (bonnet height, deck, cabin, bounds within a few cm), so they can't drift apart.
- **The catalogue says which model a chassis uses** (`Body::model`, empty for the
  loft). The meshes aren't on the wire; a name the game hasn't got falls back to the
  loft.

## Steps

1. **Pipeline** (done): `tools/models/` (`car.py`, `vireo.py` a block-out from the
   Vireo's outlines, `build.sh`), `src/body/model.rs`, the tests; how it works is in
   `tools/models/CLAUDE.md`.
2. **The Vireo** (the start car, so the one everyone sees). Block-out from the
   dimensions; turntable renders (front, side, rear, top, three-quarter) sent to the user
   for review before details; then the nose and tail of its own, glass, lamps, the
   wheel arches fitted to its wheels, the interior faces, the aero parts. Screenshots in
   the game next to the old body. Raise its bonnet/deck numbers as the model needs.
3. **The checks**: the livery bands and night lamps placed right on the model;
   mechanicals visible through openings without poking through. (Model vs outlines:
   `models_follow_their_outlines`, done.)
4. **Tessel, Merrow, Aldine, Bothy**, one per step, each reviewed from renders before
   it goes in. The Merrow needs its open cockpit and side pipes; the Bothy its split
   tailgate and cladding.
5. **When all are converted**: decide whether the loft goes (traffic and AI use the
   same chassis, so they come along) or stays as the fallback; what's worth knowing
   moves into the catalogue's notes and this plan is deleted.
