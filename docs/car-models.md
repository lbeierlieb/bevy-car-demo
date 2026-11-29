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
- **Reference per chassis** (user to confirm or change): Vireo: EG hatch. Tessel: EP
  hatch. Merrow: Viper RT/10. Aldine and Bothy: to pick.
- **Models are Python scripts** (`tools/models/<chassis>.py`, run headless with
  `nix shell nixpkgs#blender -c blender -b --factory-startup --python …`), so they are
  reviewable and reproducible; the script also writes a `.blend` the user can open. If
  the user edits in the Blender GUI, the `.blend` becomes the source for that car and
  the script is retired for it.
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
- **The game doesn't read glTF at runtime.** The bevy features have no `bevy_gltf`;
  a bake step (a test marked `#[ignore]`, like the stock engine maps) turns the export
  into a small mesh file per chassis under `src/body/baked/`, embedded with
  `include_bytes!`, so native, wasm and Windows behave the same and nothing loads async.
- **`Body`'s outlines stay** for everything that isn't drawing: the collision box
  (`car::body_box`), `bonnet_top` (intake clearance), cockpit, `mechanicals.rs`, the
  livery's bands, `gas.rs`, `cockpit.rs`. A test checks each model against its outlines
  (bonnet height, deck, cabin, bounds within a few cm), so they can't drift apart.
- **The catalogue says which model a chassis uses** (a field on `Body`, `None` for the
  lofted one): a wire change, so `PROTOCOL` is bumped. The meshes themselves aren't on
  the wire; a server catalogue naming a model the game doesn't have falls back to the
  loft.

## Steps

1. **Pipeline spike.** A script that builds a crude block-out of the Vireo with the
   named pieces; the bake test; `Body::mesh` drawing the baked mesh with the `Dress`
   (fitted pieces, their colours, the missing ones leaving openings). Done when the
   Vireo in the game is the block-out and taking off its bonnet shows the engine.
2. **The Vireo** (the start car, so the one everyone sees). Block-out from the
   dimensions; turntable renders (front, side, rear, top, three-quarter) sent to the user
   for review before details; then the nose and tail of its own, glass, lamps, the
   wheel arches fitted to its wheels, the interior faces, the aero parts. Screenshots in
   the game next to the old body. Raise its bonnet/deck numbers as the model needs.
3. **The checks**: model vs outlines test; the livery bands and night lamps placed
   right on the model; mechanicals visible through openings without poking through.
4. **Tessel, Merrow, Aldine, Bothy**, one per step, each reviewed from renders before
   it goes in. The Merrow needs its open cockpit and side pipes; the Bothy its split
   tailgate and cladding.
5. **When all are converted**: decide whether the loft goes (traffic and AI use the
   same chassis, so they come along) or stays as the fallback; what's worth knowing
   moves into the catalogue's notes and this plan is deleted.

## Open questions

- Does the user want to edit models in the Blender GUI too (then `.blend` files are
  committed and are the source), or only review renders?
- References for the Aldine and the Bothy.
