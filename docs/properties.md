# Plan: villages as real properties

The user's wish: houses, their parked cars and fences stand on plain grass at random.
Villages should look like real properties: plots with borders, paved driveways, hedges
round gardens, things in the gardens. Borders needn't match reality, but must look
plausible. Three steps, each reviewed by the user (screenshots) before the next.

What the map gives: about 12,600 buildings, 11,400 only `building=yes`; 175
`building=garage` and 35 `garages`; 146 mapped driveways (`highway=service` +
`service=driveway`); few mapped barriers; residential land use is one big area per
village; no parcels. So the plots are generated, everything hashed from OSM ids (every
bake gives the same result).

## Step 1: plots, borders, driveways, parked cars on them

All in the bake (`tools/bake/src/plots.rs`, new; `gardens.rs` keeps the front garden,
now the front part of the plot), plus the drives' ground and the parked cars in the
game.

**Plots** (user's decisions):
- Strips at right angles to the street, as German village parcels: per house, its
  frontage on its road (the nearest road for cars that is no mapped driveway or parking
  aisle), side borders at right angles to the road halfway to the neighbours, a rear
  border parallel to the road a depth behind the house (hashed per house).
- Built as a rectangle in the road's frame round the house and its outbuildings, shrunk
  where it meets fields, forest, water, scrub, meadow (other land uses), other roads and
  paths, mapped barriers and buildings that aren't its own; then cut pairwise with every
  plot it overlaps along one line both share (halfway between the two houses, snapped to
  their axes when they're near parallel): neighbours along a road get their side border
  halfway, back-to-back plots their rear border halfway. Plots never cut through a
  house: a cut that can't pass between two houses isn't made.
- Corner houses (another road for cars beside the house) get a short rectangle round the
  house (sides and rear a few metres off it, clipped by the side road); houses farther
  than a front garden's depth from their road a rectangle round the house, no drive.
- Outbuildings: an untagged building under `OUTBUILDING_AREA` near a house is part of
  that house's plot, never a house with a plot of its own.
- Farms (a farm building near) keep their gravel yard, no borders, no drive; their
  parked cars stay in the yard.
- Apartments, shops, industry (`houses::kind` 5 plain, churches) get no plot: their
  surroundings are paved or public. A house over `BIG_HOUSE` (apartment blocks) gets a
  plot with borders but no drive.

**Borders**:
- Front as the front gardens have it (low fence, wall or hedge, a gate before the door,
  `OFF_ROAD` off a road, `OFF_EDGE` off a sidewalk).
- Sides and rear: one border per shared edge, its kind picked per pair of plots by hash:
  a tall hedge (1.8 m), a low hedge, a mesh fence or a wooden panel fence (user's
  decision: a mix of tall and low). Between front gardens a side border is no higher
  than the front's. The rear towards fields is a hedge or a wire fence. Mapped barriers
  win (no generated border near one). All solid, as the map's fences (in the fence
  list).
- No border crosses a road, path, mapped barrier or building (points there are left
  out, as gaps).

**Driveways**:
- Per plot with a frontage: a paved drive from the road's edge to beside the house, or
  to its garage: a mapped garage (`houses::kind` 1) or a small untagged building next to
  the house (`GARAGE_AREA`, its side facing the road; it becomes a garage, so the game
  draws its garage door). Without room beside the house, in front of it if the front
  garden is deep enough for a car; else none.
- Plots a mapped driveway serves keep it (a road as before) and get none generated.
- Its own ground: pavers or concrete (by hash), cut into the terrain's triangles as the
  parking lots are (`cut.rs`), paved land use, its own surface in the physics. NOT a road
  and not in the traffic network.
- A gap in the front fence; borders yield to it. A short paved path (slabs) runs from
  the gate to the door.
- The terrain file lists every drive (its mouth at the road, its end, width, kind, the
  house) and every gate: `Terrain::drives`, `Terrain::gates`. Step 3 keeps lanterns
  clear of them.

**Parked cars** (`traffic/parked.rs`): on the drive's far end instead of the lawn, nose
in or out; a plot without a car still has its drive. Still a pure function of the map
(server and game alike), checked against the map's obstacles as before.

**Tests**: bake unit tests (a row of houses along a road: strips that don't overlap and
border the road; one border per shared edge; a drive from road to house or garage with
a gap in the fence; no border across a road, path or mapped barrier); Gerach: every
house's parked car stands on a drive, no fence crosses a drive or a road.

Commits: this plan; the bake's plots; the terrain format and the game's drives; parked
cars on drives; the re-bake of `assets/gerach.terrain` last, with its tests passing.
Screenshots before and after (3–4 village spots, street level and from above), a recipe
in the `screenshots` skill.

## Step 2: things in the gardens

All SOLID (user's decision), simple meshes built in code, batched per chunk with the
other objects (as fences are), placed by the bake from the plots (hashed from ids) and
listed in the terrain file, or placed by the game from the plots' data (decide then:
whichever keeps server and game agreeing on obstacles without sending anything).
- Behind the house: a patio with a table and a parasol, a shed, a trampoline or a swing,
  vegetable beds, a rotary washing line, a firewood stack, fruit trees, bushes along the
  hedge.
- By the drive: bins; at the gate: a letterbox.
- Farms: hay bales, a trailer, a manure heap in the yard.
- Keep-outs: the drive, the path to the door, the border's line, the house's walls.
- Obstacles as boxes (or a trunk for trees) in `obstacles::build`; parked cars keep off
  them (they're in the map's obstacles already when spots are found).

## Step 3: street lanterns

- Generated every 30–40 m along village roads (in residential land use), on one side,
  at the sidewalk's outer part or on the verge, clear of drives' mouths and gates
  (`Terrain::drives`, `Terrain::gates`), junctions and zebras.
- Solid poles, `OFF_ROAD` off the road's edge (the AI drivers' lines), as the gardens'
  fences.
- At night (by `Darkness`): every lamp head glows (an emissive material, cheap), and a
  pool of 6–8 shadowless `SpotLight`s pointing down is moved to the lamps nearest the
  camera, each fading with distance so a light moving to another lamp doesn't pop.
- Measure the cost (frame times with `FRAMETIMES` in shots, presets low to high), WebGL 2
  limits included (the number of lights the clustered forward renderer takes there).
