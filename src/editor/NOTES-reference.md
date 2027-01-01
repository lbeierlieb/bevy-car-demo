# Reference: map editing

Reference for the notes in `src/editor/CLAUDE.md`. Read "Roads" before changing road
geometry in the bake (`tools/bake/src/roads.rs`, `profile.rs`, `corners.rs`) or the game
(`src/terrain/`); "The land" before tuning the diagonal rule or the bake's filter; what the
map takes in memory ("The map in memory"); "Streaming: how it works inside" before changing
`src/terrain/stream/`; "What the bake lays out: details" beside a bake module's header; the bake's commands; the
mapping guide (which OSM tags the bake reads and what each does) and the map editor's
keys when the user asks how to map something or which key does what.

## The bake's commands

`tools/bake` turns the map file and the survey's lidar into the baked map (from the repo's root;
wrong arguments print the usage):

```sh
cd tools/bake; nix develop ../.. -c cargo build --release
./target/release/bake ../../map/gerach.osm 50.0118569 10.8455963 ../../map/gerach.chunks ../../assets/gerach.terrain
./target/release/bake ../../map/<name>.osm <lat> <lon> <map.chunks>|<width_m>[x<height_m>] ../../assets/<name>.terrain
./target/release/bake import <lat> <lon> <map.chunks>|<width_m>[x<height_m>] ../../map/<name>.osm
./target/release/bake retag ../../map/<name>.osm [<extract.osm>]
./target/release/bake retag ../../map/<name>.osm <lat> <lon> <map.chunks>
./target/release/bake detail ../../map/<name>.osm <lat> <lon> <map.chunks>
./target/release/bake shops ../../map/<name>.osm <extract.osm>
./target/release/bake shops ../../map/<name>.osm <lat> <lon> <map.chunks>
./target/release/bake route ../../map/<name>.osm <lat> <lon> <map.chunks> <relation id>
./target/release/bake tiles <lat> <lon> <map.chunks>
./target/release/bake fetch dgm1|lod2|dop40|dom20|cir40 <lat> <lon> <map.chunks> [<east_km>_<north_km> …]
./target/release/bake canopy <east_km>_<north_km> <x> <y> <cells> <out.png>
./target/release/bake photo <east_km>_<north_km> <out.png>
./target/release/bake parcels <east>_<north> <out.png>
./target/release/bake parcels ../../map/<name>.parcels
```

- The second line is Gerach's bake, which the map editor's F5 does the same. With a chunk list, `import`
  fetches OpenStreetMap for the listed chunks the map file has nothing for yet and the bake bakes exactly the
  listed chunks; with a size, both take a rectangle round the centre.
- `route` adds a train route relation of OpenStreetMap and its tracks on the map's chunks (the line a
  train runs on). `detail` adds the smaller things OpenStreetMap has (power lines, wayside crosses, bus
  stops …) to chunks imported before `import` fetched them. `retag` adds the keys in `RETAG` that elements
  lack. `shops` puts the kinds of the shops and crafts OpenStreetMap has as points onto the buildings they
  are in (several: with `;` between).
- `tiles` and `fetch` list and download the Bavarian survey's tiles the bake reads. `canopy` draws what the
  bake finds of trees and hedges in a survey tile, `photo` what it takes of a tile's aerial photo, `parcels`
  the property lines traced from the parcel map over the photo (with the list of tiles: how good each trace is).
- The bake fetches the parcel map where `map/<name>.parcels` lists its tiles (villages whose streets, yards
  and fences follow the property lines); without the file it does without.
- Only Bavaria and Saxony have a lidar source.

## The land

Measured by `terrain::tests::land_creases` (ignored) on Gerach, as shipped (a diagonal
per cell, the bake's Gaussian near roads). Creases: the angle between the normals of two
triangles sharing an edge, per km², cells at a road's edge left out; "near" is within
20 m of a road for cars' edge. Breakovers: the change in slope between the two halves
of a 2.5 m wheelbase on `land` near roads, along 0°, 45°, 90° and 135° to the grid; the
max is always ~90° (walls, cut edges), so read the high percentiles.

| creases per km² | >5° | >10° | >15° | >20° |
|---|---|---|---|---|
| near roads | 28353 | 7027 | 2548 | 1044 |
| farther | 11701 | 3012 | 1000 | 399 |
| coarse chunks | 4478 | 1330 | 580 | 158 |

| breakover | 0° | 45° | 90° | 135° |
|---|---|---|---|---|
| share > 5° | 2.70 % | 2.87 % | 2.57 % | 2.56 % |
| share > 10° | 0.61 % | 0.65 % | 0.62 % | 0.60 % |
| p99.99 | 51.9° | 59.5° | 57.0° | 59.7° |

- With a fixed a–d diagonal and no Gaussian there were 2.7 times the creases over 5°
  near roads, and breakovers differed by direction (worst at 135°). The simpler rule
  "b–c when |b − c| < |a − d|" was worse than the shipped one.
- The filter's width is a trade: a wider one cuts a few more creases but flattens small
  real ditches further (a 2 m wide ditch keeps under half its depth as shipped, two
  thirds with the box alone). The land it changes most is the motorway's cutting and
  embankment edges.

## Roads

Roads are their own geometry. Bake: `roads.rs` (spline centrelines 1 m apart, crown,
terrain cut and filled, carved under bridge decks) and `profile.rs` (network least
squares, block SOR over chains of roads running on into each other).

- Game: `Terrain::ground(x, z, y)` blends overlapping roads (weights by each one's baked
  share, `Lie`; roads sharing a point, `Road::meets`, also out to `JOIN_REACH` (2 m) past their
  edges, each weighted by its margin + 2 m times how near both edges are: otherwise where two
  at different grades part, their edges do too). Levels: a deck carries what's within a metre below its
  surface; `sample` is the level beneath any bridge, `land` the bare terrain. Bridges
  are drawn as slab and parapets; parapets are obstacles.
- Width changes: where exactly two roads on the ground meet end to end (no road passing
  through the node) and differ by ≥ 0.25 m, the narrower widens to the wider over 8 m
  per metre of difference (6–30 m, at most half the road) with a smoothstep
  (`roads::taper`, `Road::ends`, the game's `Road::width_at`). Wherever exactly two
  road ends meet so (bridges and equal widths too; both paths or neither), each end
  knows the other (`Road::runs_into`: road, its end), so lines can carry across the
  joint; a third end at the node (a side road, a path's end) means none and no taper.
- Where road ends meet at an angle, both ribbons end on the mitre (`join_ends`), so no
  wedge opens on the outside of the bend. With more than two ends it mitres the
  straightest pair of equal width (unequal widths on a mitre leave the cut open edges),
  so a road split at a side road's node has no wedge.
- Overlapping roads are one surface in the profile solve (`tie_overlaps`): at five
  places across each road point lying ≥ 0.25 m inside another road on the ground,
  connected or not, a tie (`Problem::ties`) pulls the two surfaces (crowns included)
  together. Not where one comes to the other at a junction, or is of a lesser class: then
  the ties are one-way (`Tie::one_way`) and only the lesser one gives.
- Where roads meet (`junctions.rs`): a yielding road has a height of its own at the node,
  held to the through road's surface over its last metres (`HELD`, up to `LANDING` past the
  through road's edge), and bends freely there (`LANDING_WAVELENGTH`); then `junctions::lie`
  sets its heights inside the through road to that road's surface and its bank to that
  road's slope, both easing out. A through road bending at the node lies in the plane its
  two arms span, so its crown makes no ridge across the bend.
- Ys (`junctions::split`): each ramp starts on the two-way road's lane, half that road
  wide, along it at first and easing over to its own line; its outer half's crossfall is a
  bank there, so the two together have the two-way road's cross-section to the bit. Other
  one-way roads leaving or joining a two-way one going on (`junctions::beside`) start on
  its lane too, as side roads.
- The bake's `conform` (`Near`): under a road up to `SINK` below the lowest road over it,
  within the 1 m shoulder level with the edge, blended between several roads by inverse
  distance⁴ (so an island between roads at different heights slopes), beyond that
  `EMBANKMENT` from the nearest. A 2 m shoulder was tried and dropped (terrain rose
  under bridge ends).

**Curbed corners** (`tools/bake/src/corners.rs`): at nodes where 3+ roads on the ground
leave (none with a bridge), between each two neighbouring ones 25–160° apart, the inside
of the turn is filled to an arc of radius by the narrower road (2.5 m under 3.5 m wide,
5 m under 6 m, else 8 m; ×0.6, ×0.35 if it doesn't fit in 0.8 of the arms or its arc
reaches into a house).
- Built on the roads' edges as drawn (`Arm::stations`, across as the game's
  `Strip::side`): the arc's centre is where both edges moved out by the radius first
  cross, its ends where it touches them; the outline runs from the node out along one
  centreline, across to the arc, round it and back along the other, so all but the
  visible part is under the roads (the cut adds no outline segment lying under a road,
  `Terrain::under_road`: corners either side of a road would overlap along its
  centreline, which spade asserts on).
- The game's `Corner`s are in the road grid (entries past the roads), count as ground
  where no road covers, and are drawn in the roads' material (cut with the ground,
  `FlatMesh::take_paved`). Surfaces follow the ribbons:
  `Terrain::settle_corners` divides each spoke ~1.5 m apart at load; heights on a road =
  the roads' blend (`ground_and_roads`), off the roads every near road's drawn surface
  just inside its nearest edge, weighted 1/(distance + 0.05)² (no baked heights: those
  leaned towards the terrain); threaded natively; physics uses the same `Corner::at`.

**The ground is cut out under the roads** (`src/terrain/cut.rs`,
`RoadRibbons::ground_mesh`; no seeing under a road's edge, no terrain through it): per
chunk, the grid cells a ribbon's or corner's outline crosses go into a constrained
Delaunay triangulation (crate `spade`) with their corners, sides and diagonals (the rest
stays the grid's triangles) and the outlines (`add_constraint_and_split`). Pieces whose
centroid is inside a ribbon segment are dropped, those inside a corner fan are the
corner (road colour); a point on a ribbon outline gets the drawn ribbon's height, else
on a corner outline the corner's, else inside a corner its surface, else the grid's.
- A ribbon segment's (`Strip`)
  last row is exactly the next segment's first.
- A road's end row isn't an outline where it runs on into another road's end.
- Tests: the ground is closed up to the outlines, nothing uncovered from above (sample
  points within ~1 mm: the mesh is f32, a quarter millimetre apart at x 3000);
  `rays_never_pass_under_the_roads` casts low rays over junction blocks
  (`rays_at_many_junctions`, ignored, every hundredth junction); slits under 1 cm don't
  count (where two overlapping roads' edges cross a few mm apart in height, the ground
  can meet only one).

**No two ribbons on top of each other**: `RoadRibbons::mesh` clips each ribbon triangle
against the better roads' ribbons over it (`Strip::covered`, `outranks`: kind as
`RoadKind::ALL`, then width, then index; bridges and waterways neither), leaving
`SEAM_OVERLAP` (3 cm) under their edge against slits. The cut needs no change (the
ribbons' union is the same); the physics' surface is the best covering road's.
`where_roads_overlap_only_the_best_is_drawn` checks three chunks by colour.

## The wheels' ground

- **The wheels look among their own roads**: once a chassis step each wheel gathers
  the segments and corners that can be under it (`Terrain::ground_near`, the box round
  its hub's places at the substeps, `sim::HUB_REACH` for the suspension's motion), and
  its lookups (`ground_in`, `height_under_in`) take only those: the road grid cell's
  entries are among them, in the same order (by road, then segment), so the answers are
  the grid's to the bit (`the_wheels_ground_near_is_the_grids`; in the tests every such
  lookup asserts it's in its box). Ties between a road's segments go to the lower
  segment, never to the order they're met in. The four `GroundNear`s are refilled in place each
  step (`sim::GROUNDS`, one set a thread): a car step allocates nothing for them.
- **`Terrain::ground` is the physics' hot path**: six lookups a wheel a substep, most of
  a car step (`ground_in_a_car_step`, ignored, measures its share in the Baunach
  drive, natively or built for the web under node as `sim::same_bits` is). The cell's entries go run by run (`RoadGrid::runs_near`), a
  road's nearest box first; a segment is passed over by its box (beyond the road's
  edge, or `JOIN_REACH` past it only for a road meeting others, or no further over the
  point than one found before) before the exact reckoning (`SURE` covers the rounding),
  which is kept (`Reach`) for the height; ties keep the first in the cell's order. Only
  roads weighing anything get their height and relief, the waves are summed side by side
  (`Waves::at`) and only inside the road's edge, and the ribs and the body's box ask for
  no surface (`height_under`, `ground_under`). The ribs (most lookups) ask for the height
  alone: no slope, each wave's cosine alone (`Waves::height`, `relief::cos_turns`), the
  same bits as the full lookup's height (held by the same test). Its answers are
  held to the bit by `the_ground_is_what_it_was_to_the_bit` against the lookup as it was
  (`ground_and_roads_before` in `src/terrain/ground_before.rs`, tests only): a change
  meant to give other answers changes that copy alike, one meant to be quicker leaves it.

## Underpasses

**Underpasses** (`tools/bake/src/underpass.rs`, its header has the rules): OSM maps
one with only the lower way, in a `tunnel` (or on a lower `layer`), the road over it
untagged and crossing it without a shared node. Laid as mapped, the two were tied
into one surface (`tie_overlaps`): the road over it (the motorway too) dipped down to
it, and the lower one's traffic crossed it at grade. So the bake splits the stretch
over it off as a bridge (between new nodes, ids from `underpass::NODES`), roads,
paths and rails alike; to everything after it is a mapped bridge. The lower way lies
on the ground. A tunnel longer than `UNDERPASS` is a real one (none on Gerach): a
road's lies on the ground as mapped with nothing over it bridged, a path's is left
out. A deck never reaches a junction (a node shared with another road, path or rail,
but for a plain continuation): where it would cover one or end within `MIN_GROUND` of
one, and for a path over a path, there's no deck, and the road is kept out of the tie
with the lower way instead (`roads::profiles`' `apart`), each on its own lidar; but a
path's tunnel under a road for cars that gets no deck is left out (`unbridged`; user's
decision for the one at (2232, 4293), whose cutting bent the road above). Culverts
are never lower ways. Tests: the bake's `a_road_over_a_tunnel_keeps_its_level`,
`a_deck_stops_short_of_a_junction`, Gerach's
`the_motorway_keeps_its_level_over_what_passes_under`,
`nothing_crosses_the_motorway_at_grade` and `no_bridge_ends_at_a_junction`.

## Road markings

- How lanes are read from the tags: slight and sharp turns are folded into left and right. A one-way road's
  plain lists are its own way's; a two-way road's plain `change:lanes` lists the lanes against its points
  first, as seen along them; `lanes=2` with `change:lanes=no|no` is one lane each way that may not cross.
  Motorways and their links are one way unless `oneway=no`.
- Two tests print measurements of Gerach: `the_whole_map_is_painted_on_the_ribbons`
  (paint triangles, build times) and `gerachs_centre_lines_are_solid_where_blind` (how
  much centre line is solid, and the roads with the most).
- The ribbon itself lies off `Terrain::ground` by a few mm (centimetres at junctions),
  so paint is checked against the ribbon, not the ground.
- A junction line's `along` is its node's point, so it lies on the road exactly. Tagged
  nodes on paths, deleted ways or off the map give no line.
- A damaged server map must never panic the planning (`a_damaged_map_file_is_an_error`).

## Kerbs

`sim::kerbs` drives the default car over `Terrain::flat_road_with_sidewalk`: up the kerb
at walking pace and at 30 km/h at an angle, and along it with two wheels up. What it
holds: all four wheels get up without the car stopping, a wheel is off the ground only
for a few hundredths of a second, and at 30 km/h it is a bump, not a launch (roll of a
couple of degrees, a little drift when straddling the kerb).

## The survey's trees and hedges

How `tools/bake/src/canopy.rs` boils the DOM20 down and what it finds on Gerach (the
rules and constants are in its header; `bake canopy <e>_<n> <x> <y> <cells> <out.png>`
draws a window of a tile: heights grey, crowns' discs green, conifers' blue, hedges
yellow; houses not masked there).
- The DOM20 is matched from aerial photos: crowns come out well, thin things blur. Low
  hedges (under about 1.5 m) mostly vanish or break into bushes; hedgerows with trees in
  them come out as rows of crowns (drawn as trees, which is what they look like). Solar
  tables, poly tunnels and nursery rows come out as parallel hedges: left out as rows
  (`ROWS`; Gerach has such a field the map doesn't call a solar park).
- Some tiles' LZW chunks lack their end code (7 of Gerach's 171): `canopy::dom` reads
  those chunk by chunk, leniently.
- Roofs aren't told from crowns reliably by smoothness alone (roof planes' residual is
  a few centimetres, small crowns' not much more): the map's houses and the survey's
  footprints are masked before the segmentation (so the cache is keyed by them); what's
  left smooth is dropped.
- Gerach (one bake): 171 tiles, about 520,000 crowns on the map, about 400,000 of them
  in forest or scrub (the game's own trees there); about 43,000 trees and 5,800 bushes
  placed, 2,000 of the trees conifers; 11,700 hedge lines found (900 more left out as
  rows), 3,150 placed (29 km). The cache is about 7 MB; boiling all
  tiles takes about a minute on 8 threads.

### Placing them

- **Trees** (`country.rs`): a pointed narrow top is a `Conifer`, in an orchard `Fruit`, by a stream `Bank`,
  else `Broadleaf`; the crown's radius is in the terrain file (`Plant::crown`). Crowns under `BUSH_TALLEST`
  are bushes.
- **Hedges** become `FenceKind::Hedge` fences of their own height and width (`Fence::width`), solid, among
  the bake's generated fences (lantern and object gaps apply). A real hedge along a mapped barrier is cut there.
- **Walls and panel fences**: a line whose top isn't green in the photo (NDVI read along
  it at its top, laid along the roofs' lean: `country::wall`) is a wall or a panel
  fence of its measured height (`country::walls`), kept off the survey's footprints
  too (blurred roof edges stand up beside them) and only straight and 6 m long: few
  survive (narrow walls barely show at 20 cm, and the canopy's `LOWEST` is 1 m). They
  win over the bake's own fences as hedges do; the map's barriers win over them.
- **Keep-outs** (`Country::why_not`): the map's edge, water, forest and scrub, roads for
  cars (`ROAD_EDGE`; `JUNCTION_EDGE` within `JUNCTION` of a junction), paths, bridges,
  houses, drives and paths to doors, things and objects, pitches, cemeteries, solar
  parks, fences, the grid spots, checkpoints and drag strip starts of the `events.cfg`
  beside the output (`race_points`).

## The aerial photo

How `tools/bake/src/photo.rs`, `ground.rs` and `strips.rs` read the DOP40 and what they
find on Gerach (the rules and constants are in their headers; see "Fields").
- The DOP40 tiles are 2500² pixels of 8-bit RGB, LZW in 256² tiles; some tiles' chunks
  lack their LZW end code (as the DOM20's): read chunk by chunk, leniently. Gerach's
  photo is of high summer: most fields harvested (pale stubble), the standing grain a
  deeper yellow, beet, maize and grass green, a few dark brown ploughed.
- Shadow-dark pixels (`photo::DARK`) are mostly the forest's and the trees' and houses'
  shadows; a shaded cell away from anything tall (dark soil) keeps its colour.
- Gerach (one bake): 163 tiles, boiled down in seconds on 8 threads (cache 127 MB);
  12.7 million of 28.4 million cells masked (most of them forest and its shadows), all
  but 64,000 filled; 2,484 farmland polygons, 445 of them with no cells left (other land
  uses over them), 53 split into strips, 2,098 strips; cells ripe grain 0.89 million,
  stubble 4.17 million, ploughed 0.49 million, green crop 2.54 million; 2 meadows marked as looking ploughed. The tint is 45 MB raw, some 13 MiB of the file. A chunk's ground builds about 2 % slower with the tint (`chunk_build_costs`:
  4.2 ms mean, 10.0 ms longest; 4.1 and 9.5 with `CAR_SIM_TINT=off`).

## The survey's buildings

What `tools/bake/src/lod2.rs` reads of the LoD2 CityGML and how `shapes.rs` matches it
(the rules and constants are in their headers).
- Bavaria's tiles: `bldg:Building`s without building parts, a ground surface (a few
  with courtyards), wall and roof surfaces as planar polygons (a few with holes), all
  in UTM 32 and DHHN2016 heights (as the DGM1). Roofs model towers and spires; dormers
  rarely. The ground surface lies at one height (its "HoeheGrund"), about the lowest ground
  under the house: the game sets the ground floor at the mean ground.
- The faces' points go round counter-clockwise seen from outside (CityGML); the bake
  triangulates each face in its plane (ear clipping, holes bridged in); the game takes
  the outward normal from the points (Newell), flipping a roof facing down.
- Gerach (one bake): 56 tiles (about 460 MB of XML, boiled down in seconds on 8
  threads; the cache about 8 MB; the bake's time and peak memory barely change), 38,900
  survey buildings, 18,400 wholly on the map's chunks, 7,800 of them without an OSM
  building (left out; their footprints mask the canopy). Of 10,075 OSM buildings
  8,660 took a shape, 328 were merged into another's, 561 too thinly covered kept the
  box; 134 shapes were dropped for roads running into them (166 have a road reaching
  in; the conflicts file lists 372 roads in buildings, 146 without the shapes) and 969
  for reaching past the OSM outline near a road. 7,557 shapes (9,200 parts, 91,500
  faces) are 8 MB raw in the terrain file, 1.4 MB compressed.
- The survey's roof type (`bldg:roofType`) against its own roof faces: they agree on
  nearly all gables and most else, but the code calls a roof hipped at one end only
  hipped, calls slopes up to 9° flat and some gabled roofs sloping one way; so
  `boxes.rs` reads the faces (telling a wing's slopes from a hip). Ridges run across a
  house's longer side in one box in five (a third of the nearly square ones).
- What the buildings and parts are (one bake): 6,062 homes, 1,542 garages, 2,210 barns, 665
  sheds, 434 halls, 437 carports, 212 plain; 162 barns, halls and garages found no wall for
  a gate. Roofs' tones: 3,338 red, 4,417 weathered, 808 brown, 1,597 grey, 916 dark, 560
  metal; 1,342 of them taken from their neighbours.
- The survey's ground lies within 0.34 m of the game's mean ground under a house
  (median; 99 % within 1.9 m). The collision boxes: about 15 a part, half of them the
  walls' (142,000); a few parts need more than 64 slabs at `COVER` and get coarser ones.
- Costs (`densest_chunk`, ignored): the densest chunk's houses build in about 0.4 ms
  (simple) and 1.2 ms (detailed), the box houses' in 0.2 and 0.9 ms.

## What the bake lays out: details

What the modules' headers in `tools/bake/src/` don't say. The rules others rely on are in the notes.

### The buildings

- **Matching** (`shapes.rs`) by footprint overlap, whole OSM outlines (all their split
  pieces); several survey buildings make one shape of several parts; an OSM building
  covered by another's shape is merged into it (draws nothing, no collision of its own).
- **The boxes' roofs**: form, ridge's way, eaves and ridge are the survey's where it has a building at the
  outline; the rest keep the game's guess.
- **Solid**: one box along each wall and slabs within `buildings::COVER` of the footprint (an L's yard stays
  free).
- **Purpose**: the survey's "business" is one code for barns, workshops, sheds, shops and inns; `business`
  tells them apart by size, eave, pitch, industrial land, an address, and whether a home stands beside it
  outside an old core (a small one is its garage). The survey's barns and halls go with the nearest house's
  plot; `plots::FARM_BARNS` of them make it a farm. A gate's wall is chosen by the room before it, its drive,
  hard ground in the photo, its home and the road; none where no wall will do.
- **Roofs' tones**: the flights differ in haze and white balance; an unsure roof takes its
  building's or its neighbours' tone (`settle`).
- Old homes' front gardens often have a low wall under their fence (`FenceKind::LowWall`,
  `plots::front_style`). Hedges are drawn with a rounded top and a height and width that wander a little
  along them (`fences::hedge`), solid as a box all the same.

### The parcel map

- Each 500 m tile is one picture of the state's Parzellarkarte (a map service, no vector data), fetched once
  into the folder parcels of the bake's cache and boiled down to lines (`parcels::VERSION`). `bake parcels`
  prints how far the lines are off the picture's and draws them over the photo.
- Tiles side by side are laid as one piece, so what's far apart costs no memory in between.
  Parcels go on over a tile's edge where most of their cells there meet (`parcels::same`):
  one cell doesn't join two.
- The street's parcels are the white ones a road for cars runs in (white building plots
  aren't). Everything beside the carriageway there is paved (file: the villages' layer),
  but real verges, and any green the photo shows well away from it (`VERGE_FAR`: greens,
  playgrounds and dykes are white parcels too). Railway land is white as well, but no
  street (`Parcels::streets`).
- Edgings: a row of setts along the carriageway's edge where it's paved beside it, a narrow kerb on the
  property line between paving and green, none where paving meets paving or along
  a road in a parking lot.
- Green in the street space has its edge evened out as the yards' patches have, but a
  narrow strip well away from the carriageway stays (`VERGE_FAR`).
- Under a house's edge the ground goes on as outside its wall (`UNDER_WALL`), or a strip of
  whatever is under the house shows along it.
- A retaining wall's step isn't a bank (`yards::bank`), nor a slope right beside a house.
- A village green (a parcel with no home, mapped as grass; mapped grass in the street
  space; built-up land round it; `GREEN_MOST`) is lawn wherever the photo doesn't clearly
  show paving: its trees' shade looks like asphalt. It's traced like the yards, however
  far from a house.
- The ground's borders there are lines, not cells' steps (`tools/bake/src/outlines.rs`,
  `terrain::village::Border`): exactly the property line where
  they run along one, else straight pieces with rounded corners, up to the walls and the
  drives' slabs. Only drawn; the wheels go by the cells, which go by the lines.
- Dry grass is told from soil and paving there by its yellowish green (`DRY_GREEN` in
  `surfaces.rs`, `Sight::traced`), elsewhere not (the plots' rules were set without it).
- Drives over a yard that's paved anyway have no slab of their own (`DriveKind::Yard`);
  a drive runs on over it far enough for a car to stand off the road (`YARD_REACH`). A
  barn's paved ground is the farm's `YARD`, where parked cars stand. Bits of raised
  sidewalk that houses broke up go (`yards::sidewalk_bit`), others stay as mapped.

### Plots, drives, lanterns

- **Following the photo**: hard ground is paved or gravel (`plots::hard`; soil is left out: a lawn dried up
  in high summer looks like it). Border pieces with the same hard ground both sides go (one yard), pieces
  between lawn and hard ground move onto the edge where it's near and straight, the rest stays. Moves are
  rare: the edge must be seen straight along 6 m, and much of the ground by the borders is hidden. A big hard
  yard against a barn among several buildings, or in a mapped `landuse=farmyard`, is a farmyard
  (`farmyards`): its buildings' plots are farms.
- Plots overlapping are cut along one line both share. Towards fields a border is a hedge or a wire fence.
- **No stubs, no doubles**: a border's stretch under `SHORTEST` is dropped; borders alongside each other nearer
  than `SAME_BORDER` are one (the front fences too); a side or rear border whose ends meet nothing is dropped.
- **A drive** goes from the road's edge to the plot's garage (a mapped one, or a small
  untagged building beside the house facing the road, which the bake then makes a
  garage), else beside the house, else in front of it; a plot a mapped driveway reaches
  into keeps that one (a road as any).
- Old cores have many houses at the road with neighbours wall to wall: no room for a
  drive there, as in reality.
- **Lanterns** stand on the verge or just behind the sidewalk, in a front fence's line with a gap round the
  pole, or on a house's wall at the verge (no pole, nothing solid). A second pass fills any stretch still
  without one within `SPACING` (the roads are taken
  one by one, so a street's middle piece could find its ends lit and no room while due).
- A front garden's lawn is the whole plot where it's built-up land, not over a wood, field or green in it. A
  farm gets a gravel yard and no fence (but maybe a wall and gate: "Closed farmyards").

### Things by the way

- **Left out**: objects off the map's chunks, shrines on trees, plaques and things on walls, bus shelters
  mapped as buildings.
- **Power lines**: supports are raised by up to `RAISE_MOST` till every span's lowest wire keeps `AIM_HV` or
  `AIM_MINOR`. A minor line's span over `LONGEST_MINOR` gets the poles the map misses. Supports beyond the
  chunks are kept while the one before lies within `BEYOND` of the map, drawn as far copies seen near too, so a
  line runs on into the fog. The game's forest keeps a corridor clear under every span.
- **Graves** keep off the outline (its wall), chapels, paths, roads and trees; among each other they stand in
  rows (`Placer::why_not_among`), as solar tables do (measured from their box: its `long`). A cemetery's
  chunk is the densest.
- **Road signs**: a give-way or stop sign stands only at a mapped line, not one nearer the other end of its
  leg (traffic doesn't know those), priority signs only where another leg has a sign, a 30 zone only where the
  game's own limit is 30; none beyond the edge barricades.
- A fountain by rule keeps to open ground of nobody's plot. A fire station has red bay doors to the road, no
  other door, the word over them.

## Streaming: how it works inside

The rules are in the notes' "Streaming the map".

- **A map read whole** (`into_groups`): the file read whole
  (`Terrain::parse_whole`, used only to split it and by the tests to check against), split
  in memory (each group what `split` writes into its file: the same `carried`, the same
  roads in its blocks; nothing encoded, the chunks and lakes not copied) and put together
  as the game puts groups that came (the road grid, each group's obstacles' tile, made on
  up to `THREADS` threads). It answers as the split's files all here and as the map read
  whole. Its lists are the file's own (every thing in its place; the groups carry none), so
  `stream::Changing` refuses a change.
- **Split**, of the map read whole, so it never disagrees with the file, into
  `DIR/<fingerprint in hex>-<the files' version>/` (`stream::folder`: an older layout is never read from a cache):
  the layer (`stream::LAYER`: the rectangle, the chunks' steps, roads with their features,
  junction lines and zebras, corners as settled, lots, rails, power lines, patches, the
  lowest ground on the outline, how far things reach, the overview) and a file per group
  (`stream::group_file`: its chunks as the whole map holds them after the parse, the sides
  already shared and the splits found, their lakes; the roads and corners reaching into
  their blocks of the road grid; every house, shape, fence, plant, thing, lantern, drive
  and gate reaching within `stream::MARGIN` of its chunks, each with its place in the whole
  map's list, and what they refer to). All zlib.
- **Obstacles** are made per group as it comes (`obstacles::each` with `Which::Group`),
  each thing only if all ground it stands on is here (else left out, the group marked
  partial and made again when a group beside it comes), keyed by their place in the
  whole map's order (`obstacles::Key`), into a tile of the group's own (of a fence only the
  pieces reaching within `MARGIN` of its chunks: `Terrain::reaches_group`); every map's
  obstacles are the tiles (`Obstacles::tiled`; a made-up map's all in one,
  `obstacles::build`), `near` giving their boxes in key order,
  each once (a box two groups carry is in both tiles): any box there is the whole map's,
  in its order, so contacts come in the same order as the server's. `near` is a set of
  candidates (the tiles' cells): what filters them exactly (contacts, `any` with a
  distance test) answers the same on any tiling; what takes them raw (the rescue's cable,
  the highest top among them) depends on the tiles. The layer's
  (parapets, piers, barricades) only on chunks here, a tile made again with every change
  (`Streamed::layer_tile`). Rebuilding keeps the parked cars' grid
  (`Obstacles::keeping_parked`). A group's tile is `Boxed` (in `Streamed::boxes`, apart
  from the group: with whether it's partial and the revision it was made at); it's
  current (`Terrain::boxes_current`) unless partial with a group beside it that came
  since (`Group::came`). `Changing::new` (`change_groups`: the tests, the builder's map)
  makes them as groups come; **the game's** (`Changing::elsewhere`) doesn't: the
  chunks' builder makes the groups' near our car (`Terrain::group_boxes`, user's
  decision; see "The fetcher" in `src/net/CLAUDE.md`), put in with `put_boxes`, dropped
  with `drop_boxes`, carried over a batch by `keep_boxes_of`
  (`the_builders_collision_boxes_are_the_maps_own`: each tile the main thread's to the
  bit). `Terrain::settled` asks for the boxes too (`ground_settled` doesn't).
- The tree mask (`trees::RoadMask`) can be a window of the whole lattice
  (`Forest::within`, worked out on the whole lattice's cells; a streamed map's
  `Forest::new` is the window round the chunks here); a chunk's trees may stand up to a
  lattice cell past its side. A group's obstacles make its window's forest a few roads at
  a time (`Forest::making`, `trees::MakingForest`), then each chunk's trees a piece:
  a window per chunk would cost more in all (every road and plant looked at each time).
- **The overview** (`stream::Overview`, in the layer, worked out from the whole map by
  the consumers' own functions, so a streamed map's are the whole map's: the map view's
  image bytes and houses, the tall things with their ground, the churches, the houses'
  middles (where roads are built up: the markings' village rules), the clearances beside
  the roads with lines (`markings::clearances`: the ground beside all of a road), the
  traffic lights' heads and cycles, the parking spots; the power supports' ground goes
  into the layer's lines). The scenery's road markings are made once, from the layer, so
  nothing they need may come from the groups
  (`a_streamed_maps_chunks_from_the_builders_thread_are_the_whole_maps` checks every chunk spawned). A consumer that needs the whole map asks `Terrain::overview` and, on a
  whole map, works it out itself (`map::houses`, `things::tall::list`,
  `audio::ambience::churches`, `lights::Signalling`, `traffic::parked`'s `spots_of`)
- **The game's side** (which groups, when, fetched how, the car held where they aren't
  here): `net::map_stream`, see "The fetcher" in `src/net/CLAUDE.md`. It changes a clone
  of the map a few steps a frame on the main thread, on every platform (user's decision:
  one path, no thread), and puts it in place (`stream::put_changed`); the builder of the chunk meshes (natively a thread, on the web
  the Worker) gets the same files into a map of its own (`Terrain::drawn_only`; see "The map's chunks" in the
  `visuals` skill).
- **Groups coming and going**: `stream::change_groups` (the world's terrain's
  `Terrain::change_groups`, evicting and adding at once, then the parked cars put back
  by `traffic::parked::park`), or `put_changed` with a clone changed elsewhere. A change
  costs about what came, not what's here: a group brings its blocks of the road grid
  (`ribbons::Blocks`, put together by `RoadGrid::assemble`) and its obstacles' tile; the
  chunks and lists are gathered from the groups again (no deep copy of the lists twice);
  what looks at a window of the map passes the roads far off by (`Terrain::road_bounds`,
  the layer's: the tree mask); the edge barricades are found once, from the layer.
  `stream::Changing` takes a change a step at a time (a file inflated a piece at a time,
  read, its blocks of the road grid, the chunks, each list, the road grid, a group's
  obstacles a piece at a time, the obstacles together; `change_costs`, ignored, times
  them), for a frame to take a few (see "The fetcher" in `src/net/CLAUDE.md`): keep every
  step and piece well under 2 ms (`Changing::next_step` names each kind for the frame's
  guard); `change_groups` takes them one after another, and must stay
  equal to all the groups at once (`groups_coming_and_going_in_any_order_are_as_all_at_once`).
  Only the collision boxes are the builder's: the other steps need the group itself on
  the main thread (its chunks, lakes, road blocks and things, for the ground and the
  physics), so the builder would hand every group back whole to be gathered here all the
  same.
  Everything else made of the chunks here follows
  `Terrain::revision` (0 on a whole map, up by one with every change), **only what came
  and went** (user's decision): `stream::Following` says which groups came and went since
  a consumer last looked (`stream/follow.rs`; a group gone and come again is both, by the
  revision it came at), and each item made of the map is made again only when a group
  its making may look at (`stream::ByGroup`, a box round it: a superset) came while it
  was left out or went while it was made (`stream::to_redo`), so the result is what
  making them all at once with the groups here gives. So: the edge barricades
  (`edge::draw_barricades`), the parked cars, their grid and those drawn (by spot), the
  level crossings (`rail::keep_railway`, per segment of the line), crops' tuft tiles
  (`stream_tufts`); the ambience's places keep the houses by `Terrain::id`
  (`audio::ambience`); the scenery's chunks of groups gone despawned (its `Parts` are
  made again in the builder, off the main thread, sharing the road-only parts); the
  shops' and events' markers set down where their ground was missing set down again once
  the ground under them is here (`shops::Missed`: only those), event objects likewise; the
  lanterns' lights keep their lantern by `Terrain::id` (`place_of` back). Each has a
  test of groups coming and going in made-up orders against all at once
  (`stream::tests::comings_and_goings`, e.g.
  `the_edge_barricades_follow_the_groups_as_drawn_all_at_once`). Nothing follows
  `is_changed` on `Terrain`: anything that changes it (the fetcher's boxes, the parked
  cars) would make it all again every frame.
- `a_streamed_drive_through_baunach_has_no_long_frames` and its motorway twin print the longest frame along
  those drives and `Stats::stepped` (its steps); `LONGEST_FRAME` is a few times what they take: a
  batch's work landing on one frame shows. Putting every shop again on every batch (each a scan of all the
  map's roads) was such a frame.
- **Made watched** are: a chunk's build (`scenery::Built::missed`: a build looks about a
  chunk round, so with only its own group here a group's middle chunks build), the
  piers', track's and delineator posts' places (`Parts::ready`: their chunks are
  unsure), the parked cars, the barricades, markers, event objects, crops' tuft tiles
  (`a_streamed_maps_chunks_come_and_go_with_its_groups`).

## The map in memory

What Gerach's map takes natively (the ignored `map_memory`, release-dev; wasm32 within
a few % of it, nearly all of it flat arrays): held after each step, the step's peak over
where it began, its time on one thread. `ground_cost` (ignored) times `Terrain::ground`
along the roads and over the map (about 520 ns a call) and sums its answers: a change
that keeps every answer keeps the sum.

| What | Held | Peak | Time |
|---|---|---|---|
| The file inflated whole (`parse` never holds it so) | 182 MiB | 182 MiB | 0.41 s |
| `Terrain::parse_whole` (inflating as it reads) | 239 MiB | 317 MiB | 1.82 s |
| of it: heights 50, classes 22, tint 44, splits 3; lakes 16; the road grid 28 (12.7 M entries in 1.3 M runs); roads, buildings and the rest 73 | | | |
| `into_groups` (`Terrain::parse`'s rest: the groups, their obstacles on 4 threads) | 102 MiB | 120 MiB | 1.62 s |
| of it: the obstacles' tiles 82 (1.92 M boxes in 861 tiles, 1.73 M once each); the road grid 28 (the groups' blocks) | | | |
| (`obstacles::build`, a made-up map's: all in one tile) | 87 MiB | 140 MiB | 1.42 s |
| `Network::new` | 11 MiB | 34 MiB | 0.27 s |
| The scenery's `Parts::new` (the builder's) | 25 MiB | 43 MiB | 0.53 s |
| of it: the terrain's clone 0.2, `RoadRibbons` 3, `Fences` 1, `Forest` 11, `Buildings` 4, `Markings` 2, the rest 4 | | | |
| The map view's image (1872 × 1689) | 12 MiB | 12 MiB | 0.20 s |
| **The map's data in the running game** | **389 MiB** | | |
| The dedicated server's `Terrain::drop_tint` (it never draws) | −44 MiB | | |

The dedicated server on Gerach, no traffic, after its first frame (some 3.4 s): 438 MB resident, 465 MB
at its peak (reading the map into its groups; with more threads than `THREADS` each kept
a few MB more).

Building a chunk (`chunk_build_costs`, the 36 chunks' mean): about 7.1 ms, of it the
ground 4.1 ms and the roads 1.8, the longest 17 ms.

**Streamed** (`stream_sizes`, ignored, release-dev; see "Streaming the map" in the notes):

| What | Held | Peak | Time |
|---|---|---|---|
| `Terrain::split` (all the files, compressed; the overview's road network and parking spots too) | 86 MiB | 137 MiB | 13.4 s |
| `Terrain::from_layer`, no group here | 45 MiB | 146 MiB | 0.54 s |
| the layer and the 16 groups round the spawn (256 chunks), with obstacles (55 k) | 63 MiB | 146 MiB | 0.71 s |
| `add_group` one more (far off: the obstacles' grid stretches to it) | 10.7 MiB | 24 MiB | 0.04 s |
| `evict_group` | −10.7 MiB | | 0.02 s |
| the whole map, `parse` and `obstacles::build` (1.77 M) | 321 MiB | 340 MiB | 3.3 s |

Files: 861 groups, median 52 KB, the largest 324 KB, together 51.7 MiB (152 MiB
inflated); the layer 7.2 MiB (15.3 MiB inflated), of it the overview 0.56 MiB (3.8 MiB
inflated: the map view's image 3.2 MiB of bytes, 10 885 houses, 350 tall things, 46
churches, the houses' middles, the lined roads' clearances, 68 light heads, 916 parking
spots).

Per group coming or going, with the 256 chunks round the spawn here
(`stream_update_costs`, ignored, in `scenery.rs`; natively, the web's about twice):
`add_group` 7 ms; the builder's `Parts::again` 10 ms (the forest's mask window 6 ms,
the rest a ms or two; the markings, the posts' junctions and the ribbons' runs by chunk
kept); following a group coming, the edge barricades 0.3 ms, the parked cars with their
grid and those drawn 0.2, the level crossings 0.13 (all at once 1.1, 1.2–1.3, 1.8–2.5).
Step by step (`change_costs`, ignored, in `terrain/stream/tests.rs`: 49 groups here, one
coming and one going at a time, `Changing`'s steps, mean / longest): a slice inflated
0.33 / 0.6 ms, a file read 0.16 / 0.43, its road grid blocks 0.27 / 0.58, the chunks
0.09 / 0.12, a list 0.15 / 0.54, a slice of a group's obstacles 0.48 / 0.74, the
obstacles together 0.23 / 0.30; about 4.2 ms a batch of one. The game's batches leave
the obstacles to the builder: a batch of one 2.4–3.6 ms, a step 0.17–0.25 ms mean and
0.7–1.2 the longest; a group's boxes made in the builder 1.9 ms mean, 5.8 the longest. A streamed map's `Parts::new` holds 12 MiB (43 MiB peak, 0.4 s: the
markings over every road, once per map). The layer's peak is `find_meetings` and
`join_ends` over every road point; of what it holds, the roads are 23 MiB, the corners
6.5.

The fetcher (`net::map_stream`; `a_streamed_player_drives_across_groups_as_one_on_the_whole_map`
prints its `Stats`, natively, release-dev, its rings smaller than the game's): a join
on the motorway fetched the layer (7.5 MB) and 9 groups (1.3 MB) before the car was
placed (`HOLD`, 50 m, after some 670 frames: the builder reads the layer, about 0.9 s,
before it makes the first collision boxes); the 9 batches took some 40 ms of work
together, a few steps a frame on the main thread, and under 1 ms each putting them in
place (`stream::put_changed`; the scenery's `Parts::again` is the builder's, off the
frame). The motorway's guard rails find the ground at each post (every 2 m): a group's
obstacles 3–6 ms there, of it the fences 1.5–3.3 ms, nine tenths of that the ground
lookups (13–20 road segments near each post; `guard_rail_costs`, ignored, prints it).
A frame's steps (here and the headless drives): 1 ms most frames (`STEP_BUDGET`), hardly
any over 2 ms (`MOST_STEPPED`, `Stats::over`), 8–9 ms while the car waits
(`BEHIND_BUDGET`, `Stats::behind`), the longest otherwise 1.5–1.7 ms (a frame's first
step, or the piece past the budget; these timings jitter by a ms or two here). The
headless drives' longest frames (Baunach, the motorway at 40 m/s): about 3 ms, the
join's or a batch's. The steps' longest in `change_costs`: under 1 ms each (a group's obstacles a
piece at a time, its forest a few roads at a time and its chunks' trees one by one; a
file inflated a piece at a time, then read, then its blocks of the road grid; the lists
one by one). The web about 1.5–2.5 times (an estimate).

**The chunks' builder** (`scenery::worker`, the web's Worker, natively a thread; `worker_memory`,
ignored, release-dev; wasm32 within a few %): the layer and its parts 57 MiB held, 153
MiB at its peak (`from_layer`'s: the wasm heap keeps it), 1.0 s; the 25 groups within the
load ring 9.7 MiB more (12 at the peak), 39 ms; their parts are made again before the
next build, so the first chunk after them takes 37 ms (a village chunk's build alone
about 18), 4.8 MB handed back. The main thread keeps no `Parts` (some 12 MiB and
more per group). A chunk as arrays (`a_chunk_written_as_arrays_reads_back_the_same`,
every 40th group's chunks): 1.3 MB on average, written in 0.5 ms, read in 0.15 ms (on
the main thread, besides copying it in from the transferred buffer).

## Mapping guide: the tags the bake reads

`bake import` keeps only the tags in `KEEP` (`src/osm.rs`); our own (`ele`,
`carsim:*`, `garden=no`) are added by hand. What the bake does with them is in
`road_style` and `land_class` (`tools/bake/src/main.rs`) and the modules named here.

- **Roads**: `highway`, `width` (else guessed by kind), `surface`, `tracktype`, `lanes`,
  `oneway`, `bridge`, `tunnel`, `layer`. A way in a `tunnel` (any value but `no`) up to
  `UNDERPASS` long, or on a lower `layer`, is an underpass: it lies on the ground, and
  whatever crosses it on the ground without a shared node (a road, path or rail) is
  made a bridge over it there (`tools/bake/src/underpass.rs`), so map underpasses as
  OSM does, the lower way only. A longer tunnel isn't built: a road's lies on the
  ground as mapped, a path's is left out; culverts and rails in tunnels are left out.
  Lanes each way and what they're for:
  `lanes:forward|backward`, `turn:lanes` and `change:lanes` (each also `:forward`,
  `:backward`; they place the lane lines, turn arrows and the motorway's merge and exit
  lanes); `junction=roundabout|circular` makes a road a roundabout (one way). `smoothness` sets the bumps (`src/relief.rs`, ISO 8608):
  `excellent`, `good` (A), `intermediate` (B), `bad` (C), `very_bad` (D), `horrible`
  (E); untagged asphalt is `good`, stones `intermediate`, gravel between `intermediate`
  and `bad`, dirt between `bad` and `very_bad`. To make a stretch rougher, split the way
  and tag that part.
- **Road features** (nodes on or beside a road): `traffic_calming=bump` (0.6 m long,
  8 cm high), `hump` (3.7 m, 7 cm), `table` (8 m with 1 m ramps, 7 cm),
  `hazard=pothole` (0.8 m across, 6 cm deep); `height`, `diameter`, `depth` (m)
  override. `highway=stop|give_way` paint junction lines; `highway=traffic_signals`
  and `crossing=traffic_signals` nodes are traffic's lights; a zebra is a node with
  `crossing=zebra`, `crossing_ref=zebra`, `crossing:markings=zebra`, or
  `crossing=uncontrolled|marked` with `crossing:markings=yes`.
- **Paths**: footway 2 m, cycleway 2.5 m, path and bridleway 1.5 m, pedestrian street
  6 m (`width` wins); untagged paths and bridleways are earth. Steps aren't baked.
- **Sidewalks**: `sidewalk=both|left|right` (or `sidewalk:left` …), 1.5 m
  (`sidewalk:width`); `cycleway=track` (or `cycleway:left|right|both`) adds a 1.8 m
  cycle track beyond it. `cycleway=lane` (or `cycleway:both|left|right`; exclusive by
  `cycleway[:side]:lane=exclusive`) is a cycle lane's line, painted where the road is wide
  enough (`markings.rs`, `cycle_lanes`).
- **Parking lots**: `amenity=parking` areas (closed ways, multipolygons) wholly on the
  map's chunks, but `parking=underground|multi-storey|rooftop|carports|garage_boxes`,
  a `building` or a `layer` other than 0; their `surface` as roads' (untagged asphalt,
  `gravel_turf` gravel). `service=parking_aisle` is a flat aisle traffic keeps off
  (`tools/bake/src/lots.rs`).
- **Railways**: `railway=rail` ways are rails (not in a `tunnel`; a `bridge` stays a
  bridge), a 4.4 m bed of ballast (`tools/bake/src/rails.rs`); `type=route` +
  `route=train` relations are the lines a train runs on: their member ways (role empty)
  in order, stops the member nodes whose role starts with `stop`. `bake route` adds one
  from OSM ("The bake's commands").
- **Water**: `waterway=river` 6 m, `stream` and `canal` 1.5 m, `drain` and `ditch`
  0.8 m (culverts left out), drawn downstream; `natural=water`,
  `landuse=basin|reservoir` for lakes. All at most 0.5 m deep with gentle banks, so a
  car always gets out. A road crossing a stream without a bridge is a ford.
- **Buildings**: `building` (kind: garages, barns, sheds, churches, schools …),
  `building:levels`, `roof:shape`, `roof:colour`, `building:colour`; untagged looks are
  hashed from the id. Outlines that fill their rectangle poorly are split into
  flat-roofed pieces (`tools/bake/src/split.rs`). `garden=no` stops a front garden.
  `highway=service` + `service=driveway` is a plot's drive (a road, as mapped): the bake
  generates none for a plot it reaches into (`tools/bake/src/plots.rs`).
- **Barriers**: `barrier=fence` (`fence_type=chain_link|metal|railing|wire` thin metal,
  `panel|concrete|palisade` boards, else wooden rails), `wall`, `hedge`,
  `guard_rail`, `railing`, `jersey_barrier`; `height` (m). A `barrier=gate` (or
  `lift_gate`, `swing_gate`, `entrance`, `cattle_grid` …) node opens a 3.5 m gap
  (`width`). All solid, gates always open.
- **Trees**: none mapped are read: every tree and hedge outside the forests is the
  survey's (see "The open country" in the notes); `landuse=orchard` makes its trees
  fruit trees.
- **Objects by the way** (`tools/bake/src/wayside.rs`): `historic=wayside_cross`,
  `man_made=cross` and `memorial=cross` are crosses (`material`: `wood` a wooden one
  under a small roof, iron or metal with stone an iron cross on a pedestal, else
  sandstone; untagged hashed); `historic=wayside_shrine` a Bildstock (`material=wood` a
  Marterl; untagged a few are chapels); `historic=memorial` by `memorial` (`stone`,
  `stele`, `obelisk`, `statue`/`sculpture`/`bust`, `war_memorial`, `cross`; `plaque` and
  `support=wall_mounted` left out); `historic=tree_shrine` left out. Bus stops:
  `public_transport=platform` with `bus=yes` or `highway=bus_stop` (node or way, not
  `railway`), or a lone `highway=bus_stop` node (none of those within 25 m); `shelter`
  (`yes`, `no`, untagged hashed), `bench=yes` (a bench where no shelter);
  `amenity=shelter` with `shelter_type=public_transport` (or none, near a stop) is that
  stop's shelter, a `building` one is drawn as a building. `amenity=hunting_stand`:
  `shelter` (covered or open), `height` (the seat's, m). `direction` (compass degrees
  or N, NE …) turns an object no road is near. In the terrain file every placed thing
  (the gardens' and these) is a kind and a variant byte (`format::thing`), x, z, angle
  and height; the bake's write comment in `main.rs` has the layout.
- **Signs and village places** (`tools/bake/src/signs.rs`, `places.rs`):
  `traffic_sign=city_limit` with `name` is a village's entrance (which way is in is told by
  the houses); a `place` node (`town`, `village`, `hamlet`) says what else stands on its
  signs: `is_in:municipality` ("Markt Rattelsdorf", as it's written there; left out on the
  main place's own) and `is_in:county`, both filled in by `bake detail` from the boundary
  relations as bare names, the "Markt", "Stadt" or "Gemeinde" before them by hand.
  `maxspeed=30` gets a zone sign, `amenity=parking` (public, big enough) a parking sign.
  `amenity` `bench`, `fountain`, `drinking_water`, `post_box`, `recycling` (not
  `recycling_type=centre`), `man_made` `water_well`, `street_cabinet`, `information`
  `board`, `map`, `emergency=fire_hydrant`; `direction` as above. `amenity=fire_station` on
  a building makes it one.
- **Tall things** (`tools/bake/src/tall.rs`): `man_made=mast` (`tower:construction` or
  `structure` with `lattice` a lattice mast, `tube`/`freestanding`/`monopole`/`concrete`
  a tubular one, untagged hashed; `tower:type=advertising` a pylon with a panel),
  `man_made=tower` by `tower:type` (`communication` or `amenity=bts`: concrete or
  lattice as above; `observation` or untagged an observation tower; `bell_tower`; others
  left out; an outline that's a `building` is drawn as the building), `man_made=flagpole`,
  `height` (m; out of reason or untagged, hashed by kind). A mast or tower node in a
  building is left out. `power=substation`: a node or a small outline that isn't a
  building is a kiosk (a few in villages an old tower), a big outline a fenced yard with
  transformers and gantries; a building with `power=substation` or
  `building=transformer_tower` is drawn as the power's (`houses::kind`).
  `generator:source=wind` (with `power=generator`): `height:hub`, `rotor:diameter` (m;
  else `height` less the rotor's radius, or hashed).
- **Power lines** (`tools/bake/src/power.rs`): `power=line` (lattice towers) and
  `power=minor_line` (poles), not `location=underground` nor `line=busbar|bay`;
  `power=cable` is underground (nothing drawn). Lines: `cables` (summed over `;`;
  untagged 6 high voltage, 3 minor), `voltage` (the highest; 220 kV and more wider
  towers). Towers (`power=tower`): `design` (`donau`, `two-level`; `one-level`;
  `barrel`, `three-level`), `line_attachment=anchor`, `height` (m). Poles
  (`power=pole`): `material` (`concrete`, `steel`/`metal`, else wood), `design=triangle`,
  `line_attachment=anchor`, `height`; a pole without `material` or `design` is as most of
  its line's. `power=portal` a gantry; `power=terminal` and untagged nodes of a line are
  supports as its others. A pole transformer isn't drawn (the map tags none).
- **Sport pitches** (`tools/bake/src/sport.rs`): closed `leisure=pitch` ways wholly on
  the map's chunks; `sport` (`soccer`, `tennis`, `basketball`, `volleyball`,
  `beachvolleyball`; `multi` or a list of several: a few lines; others just the ground),
  `surface` (`grass`, `artificial_turf`, `clay` (a tennis court's `sand` too), `tartan`,
  `asphalt`/`paved`, `sand`, `dirt`, `paving_stones`, `fine_gravel`/`hartplatz` a cinder
  pitch; untagged by its sport). `leisure=track`: a closed way round a field is a running
  track's inner edge (`lanes`, else 4, or 6 for 380 m and more), else its ground. Map the
  pitch's outline as the field with its margin: the lines are fitted to its rectangle.
- **Cemeteries** (`tools/bake/src/cemetery.rs`): closed `landuse=cemetery` or
  `amenity=grave_yard` ways wholly on the map's chunks; a `barrier=gate` (`entrance`,
  `kissing_gate` …) node on the outline is the gate the main path starts at; a building
  inside is a chapel the graves keep off (an old tree beside it).
- **Solar parks and rooftop panels** (`tools/bake/src/solar.rs`): `power=generator`
  with `generator:source=solar` or `generator:method=photovoltaic`, nodes, closed ways
  and multipolygons: in a building (or `generator:place=roof`) panels on that roof (a
  way its share of the roof, a node a hashed share; `generator:place=ground` keeps one
  in a building on the ground), else on the ground: a way under 7.5 m wide is a mapped
  row of tables (map each row: the tables follow it), a wider one a block filled with
  rows facing true south. A park is a closed `power=plant` + `plant:source=solar` way
  (or multipolygon), or a closed `landuse` or `barrier` way the panels cover a tenth
  of; one without panels mapped inside is filled with rows. A `barrier=fence` outline
  untagged is drawn as a 2 m mesh fence; an outline that's no barrier (and not lined by
  mapped ones) gets one, open where roads and paths cross it and at a `barrier=gate`
  node on it (else at its point nearest a road for cars).
- **The world's detail** (the bake reads them for the objects, tall things, power
  lines, pitches, cemeteries and solar above; the rest are kept, unread): `bake detail` brought them into the map file (`detail::KINDS` says
  which elements; `import` fetches them for new areas too). Power: `power`
  (`line`, `minor_line`, `cable`, `tower`, `pole`, `portal`, `substation`,
  `transformer`, `generator`, `plant`), towers' `structure` (lattice, tubular),
  `design` (donau, one-level, barrel …), `material`, `colour`, `height`; lines'
  `voltage`, `cables`, `wires`, `line` (busbar, bay), `location` (underground cables,
  rooftop panels), insulators' `line_attachment` (suspension, anchor, pin);
  generators' `generator:source` (solar, wind), `generator:method`, `generator:type`,
  `generator:place`, `rotor:diameter`, `height:hub`; plants' `plant:source`. Tall things: `man_made`
  (mast, tower, water_tower, chimney, silo, storage_tank, cross, flagpole),
  `tower:type`, `tower:construction`. By the way: `historic` (wayside_cross,
  wayside_shrine, tree_shrine, memorial), `memorial` (stone, stele, plaque, statue …),
  `support` (wall_mounted, tree: not free-standing), `direction` (which way a cross,
  shrine or stop faces). Bus stops: `highway=bus_stop` (often a node on the road),
  `public_transport=platform` (beside it), `bus`, `shelter`, `bench`;
  `amenity=shelter` with `shelter_type` (public_transport, picnic_shelter …). Hunting
  stands: `amenity=hunting_stand`, `hunting_stand`, `shelter`, `height`. Pitches:
  `leisure=pitch|track` with `sport`.
- **Ours**: `ele` on a node (m above sea level) pins the road's height there.
  A closed way with `carsim:terrain=flatten` (to `carsim:height`), `raise` (by
  `carsim:offset`, negative lowers), `smooth` (over `carsim:radius`, default 6 m) or
  `slope` (a plane through its corners' `ele`), faded over `carsim:fade` (default
  5 m) inside the outline.
- What's left after the bake moves roads off houses (and barriers on roads, sidewalks
  cut short by a house, thin avenues) is in `map/gerach.conflicts.gpx`, deepest first:
  open it in JOSM as a layer beside the map, or step through it in the editor.

## Map editor keys

- Fly: right mouse button held to look, WASD, Q/E down and up, Shift faster, the wheel
  sets the speed; M the map, a click there flies to that spot.
- Tool 1, select: click a way or node (tags in the panel, `…` offers values); drag a
  node to move it, Ctrl+click on a way adds a node, Delete removes the node (or way), X
  splits the way at the selected node.
- Tools 2–6 draw a road, fence, building, land-use area or terrain area: click to add
  points (on a node joins it, on a way adds a shared node), Enter or a click on the last
  point finishes, a click on the first closes an area, Backspace takes a point back,
  Esc cancels.
- Tool 7 places bumps, humps, tables, potholes, gates and height pins; Page Up/Down
  move the selected node's pin 10 cm (Shift: 1 m).
- Conflicts: Previous/Next fly to the bake's markers. Ctrl+Z / Ctrl+Y undo and redo,
  Ctrl+S saves, F5 saves and bakes.
