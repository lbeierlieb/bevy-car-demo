# Plan: the villages' ground at half a metre

Villages' ground (yards, drives, gravel, lawns, beds) from the aerial photo at 0.5 m,
driven on by the wheels and (later) drawn. Heights stay on the 2 m grid; the surfaces
are a layer of their own, only where there's village.

## Format (built)

- `format::village` (shared by the bake and the game): `SUB` layer cells per grid cell
  side (0.5 m), the classes `NONE` (the 2 m cell's land use decides), `ASPHALT`,
  `PAVERS`, `GRAVEL`, `LAWN`, `SOIL`; a nibble each.
- Map file version 47: after the tint, per chunk on the map a byte (0 none, 1 a layer),
  then the layer: (`CHUNK_CELLS` · `SUB`)² cells, two a byte (the even x in the low
  nibble), rows along x. Only full-detail chunks with village land get one. Packed by
  the file's zlib (long runs).
- In memory `Chunk::village` keeps the packed bytes (empty: none), shared by clones as
  the chunk is. Group files carry it with the chunk (stream version 4).

## Bake (built: `tools/bake/src/surfaces.rs`)

- Village land: built-up land (`RESIDENTIAL`, which takes residential, farmyards,
  commercial, industrial, retail; the gardens' `LAWN` and `YARD`), and unmapped land or
  meadow in a plot or near a building.
- The photo: DOP40 RGB plus the colour-infrared (CIR) of the open DOP20 WMS
  (`by_dop20cir`, fetched at 40 cm per km tile as `Product::Cir40`, the same flight):
  NDVI separates plants (also dry lawn) from gravel and paving.
- Roofs' lean: per 250 m block of the photo the lean (m per m of height) that best fits
  the survey's footprints to the photo's edges at their eaves' height; every house's
  footprint is swept along its lean to its ridge and hides what it covers.
- Classed per 0.5 m cell against the asphalt of the roads on the same photo tile (its
  light, warmth and roughness: the photo's light differs over the map), shadows left
  unseen; cleaned (majority, small patches), hidden and unseen cells filled from their
  seen neighbours (else a farm's gravel, else lawn), drives and paths as their kind.
- Asphalt against pavers is the weak split (they look alike from above at 40 cm), and
  soil against gravel in farmyards; pictures for tuning: `BAKE_SURFACES` (the module's
  header).

## Physics (built)

`Terrain::ground` off the roads: water, lot, drive, patch, then the layer
(`Terrain::village_class`), then the cell's class (`Terrain::land_surface_at`). Integer
indexing after the f32 grid coordinates `locate` already gives: the same bits everywhere.

## For the renderer (to do)

- Draw the layer on full-detail chunks near the camera; far and coarse chunks keep the
  2 m colours (today the 2 m cell takes its layer's most common class's colour:
  `Chunk::cell_color`, a stopgap).
- One shared ground material with a texture array (or an atlas) of the chunks' layers,
  each chunk's slot passed by `MeshTag` (as the car lamps, `src/shaders/lamps.wesl`), so
  the chunks still batch. WebGL2: a `texture_2d_array` of `R8Uint` (or `R8Unorm`
  read with `textureLoad`), 192² a slot, at most 256 layers; slots reused as chunks come
  and go, no per-frame allocations, a texture written once per chunk (from the packed
  nibbles into a reused buffer).
- Soft borders: in the shader, weigh the classes of the 2 × 2 nearest cells (a
  smoothstep), each class a colour (and a subtle pattern: pavers' joints, gravel's
  grain) within the flat style (user's decision: facts and a subtle tint, no photo
  textures).
- Perf checks: a frame in Baunach (the `screenshots` skill's "Measuring a drive"), the
  WebGL draw count before and after, GPU memory of the array.
- Tire marks, spray and sound already follow the wheel's surface.
