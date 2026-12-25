# Notes: Map editing

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when
working in `src/editor/`; keep it up to date.
Reference in `src/editor/NOTES-reference.md`: how roads, curbed corners, the ground cut
and the ribbon clipping are built (read it before changing road geometry in the bake or
`src/terrain/`), the land's measured creases (before tuning the diagonal rule or the
bake's filter), what the kerb tests hold, the survey's trees, hedges and buildings and the aerial photo (what the data
gives, counts), the mapping guide (which OSM tags the bake reads)
and the map editor's keys.

## Map editing

The map is ours (user's decision): `map/gerach.osm` (imported from OSM once, edited by
the user in JOSM and our editor, committed; `upload='never'`) is the bake's only input
besides the lidar and the chunk list (`map/gerach.chunks`, see "Chunks").
- `bake import` adds new areas without touching what's there: the OSM data of the
  listed chunks that lie in none of the file's `bounds` boxes yet. Deleted elements stay
  in the file as `action='delete'`. `bake retag` adds the keys in `RETAG` that elements
  lack; it never changes a value or touches a deleted element. `bake detail`
  (`tools/bake/src/detail.rs`) adds the world's detail (power lines, crosses, bus stops
  …, `detail::KINDS`) to all listed chunks the same way: new elements by id (never a
  deleted one, nor a way needing a deleted node) and the keys in `detail::KEYS` that
  elements lack; `import` fetches the same kinds for new areas.
- **Survey tiles** (`tools/bake/src/survey.rs`): the Bavarian survey's tiles (DGM1,
  DOP40, DOM20 1 km, LoD2 2 km at even kilometres; `survey::Product`) download once
  into `tools/bake/cache` (`bake tiles` lists what a map needs and has, `bake fetch`
  downloads; a missing tile is an error naming it). The bake's lidar reaches the chunks and the ring round them
  (`survey::reach`). Only the bake reads them, never the game (user's decision).
- Only the tags in `KEEP` (`src/osm.rs`, shared with the bake) are kept: a tag the bake
  is to read goes into the map file and into `KEEP`.
- The bake is deterministic (BTreeMaps where it iterates; what it generates is hashed
  from OSM ids): the same map bakes to the same bytes. What has no id of its own (a
  road's piece, a sidewalk) is hashed from a point of it (`gardens::point_id`), never
  from its place in a list: a change anywhere (a road split differently) rolled every
  lantern after it anew.
- `src/terrain/format.rs` defines once what the bake and the game must agree on (the
  land use classes' numbers, the motorway's cross-section, the waterways' depths and
  bank and their beds' sums, `LOOK`). The bake includes it by `#[path]` (as
  `src/osm.rs`), so it uses nothing of the game and no crate; lengths are `f64`, the
  game's constants those as `f32`; a sum both need is written once and made for each by a
  macro (`water::bed_f64`, `water::bed_f32`), so each side's arithmetic stays its own
  type's. A new number both need goes there.
- The sandbox's bake of Gerach doesn't reproduce the committed `assets/gerach.terrain`
  byte for byte, not even with the code of the commit that baked it: check that a
  refactor of the bake keeps its output by comparing with a bake of the code before it,
  not with the asset.

**Surfaces**: `physics/surface.rs`, grip share and rolling resistance per `Surface`.
Road kinds come from OSM `surface`, untagged tracks from `tracktype` (the user checked:
OSM's tags are right, keep the rules); sidewalks' slabs grip as cobbles, cycle tracks as
asphalt; in villages by the villages' ground (see "Fields"); else by land use.
`Terrain::flat` is paved, so driving tests that would leave a
road use it (`flat_road` has one road).

**Fields** (user's decision: facts from the aerial photo and a subtle tint, the flat
style kept, no photo textures): the four field classes (`format::class::FARMLAND` to
`GREEN_CROP`: ripe grain, stubble, ploughed, green crop) come from the survey's aerial
photo (DOP40), Bavaria's only; the game draws a crop canopy over two of them (`crops.rs`;
see "Crops" in the `visuals` skill). A change to the classes or the rasterising changes
what grows where; it is only seen: every field drives as `Surface::Field`
(`gerachs_fields_follow_the_photo_and_drive_as_fields`).
- **The boil-down** (`tools/bake/src/photo.rs`): per 1 km tile once, into
  `tools/bake/cache/photo_<e>_<n>.bin` (kept while `VERSION` is the same): per 2 m cell
  the mean colour without shadow-dark pixels, how many were dark, the roughness. `bake
  photo <e>_<n> <out.png>` draws a tile's.
- **On the grid** (`tools/bake/src/ground.rs`, its header has the rules): the cells
  under houses (OSM's and the survey's footprints), crowns, hedges and roads masked, and
  shaded cells near something tall or the forest; masked cells filled from neighbours of
  the same kind of land. `BAKE_FIELDS=<out.png>,<x>,<z>,<cells>` (map metres) makes the
  bake draw the photo as it has it beside the classes, for tuning.
- **Villages' ground** (`tools/bake/src/surfaces.rs`, its header has the rules; the
  game's `src/terrain/village.rs`): a layer of its own at half a metre
  (`format::village`: asphalt, pavers, gravel, lawn, soil; the heights stay on the 2 m
  grid), per full-detail chunk with village land (file version 47, packed two cells a
  byte, only by the file's zlib; streamed with its chunk). Read from the photo and its
  colour infrared (`survey::Product::Cir40`, from the DOP20's map service, the same
  flight: NDVI tells dry lawn from gravel); the houses' footprints swept along the
  roofs' lean (measured per block of the photo) hide what's under the roofs in the
  photo. Two steps: what the photo shows (`surfaces::seen`) is read before the plots
  (they follow it, see "Plots"), on every chunk with a house within a plot's reach; the
  layers (`surfaces::layers`) take it on the village land at the end and rule the rest.
  The 2 m land use classes are unchanged (lanterns, parked cars, delineators read
  them); the wheels drive on the layer (`Terrain::ground`: off roads, lots, drives and
  patches); near the eye the ground draws it (see "The villages' ground" in the
  `visuals` skill), farther each 2 m cell in its most common class of it where that's
  paved, gravel or soil (`Chunk::cell_color`). Asphalt against pavers is the weak split
  (alike from above at 40 cm), and soil against gravel in farmyards. `BAKE_SURFACES=<out>,<x>,<z>,<metres>` draws a window's
  photo (footprints and their lean), NDVI and classes over it, and the bake's fences,
  drives and farmyards by rule alone and as baked (its pictures ending in -before and -after), for
  tuning; `BAKE_SURFACES_ONLY=1` reads the photo only there (a bake of minutes).
- **Strips** (`tools/bake/src/strips.rs`, its header has the rules): each farmland
  polygon is split by the photo's colours into strips (Felzenszwalb, small and thin
  pieces merged, borders straightened; a crooked border joins its pieces) and each strip
  gets the class nearest its colour (`strips::class_of`, tuned on Gerach's high-summer
  photo, most fields harvested). Deterministic. A polygon without the photo (outside
  Bavaria) keeps the old rule: in turn over the areas of the map file's first import
  (`Area::first`), by a hash of the id for later ones.
- OSM stays in charge of what's a field and what's a meadow (it decides the surface): a
  meadow the photo shows as ploughed soil stays a meadow and is marked "ploughed meadow"
  in `map/<name>.conflicts.gpx` for the map's editing. Unmapped land the photo shows as
  fields stays grass. Tracks across fields aren't made a class (in the photo they're a
  cell or two wide, noisy at 2 m): the tint shows them faintly.
- **The tint**: per cell (at the chunk's resolution; a coarse cell the mean of its block's
  cells of its class) its photo's brightness and greenness over its class's mean over
  the map (3 × 3 cells averaged), two bytes (`format::tint`, file version 46); none for
  forest, water and what's paved. The game draws a small share of it over the class's
  colour (`mesh::tinted`; see "The ground's tint" in the `visuals` skill).

**Parking lots** (`tools/bake/src/lots.rs`, its header has the rules; game:
`src/terrain/lots.rs`): for drifting and meeting (user's decision): smooth areas, no bay
markings, no parked cars, no traffic. The tags are in the mapping guide.
- The bake levels the terrain under a lot to a smooth surface (a wide Gaussian of the
  heights inside it, fading back over a band outside) before the roads are fitted, as a
  terrain area's change (`delta`, but only inside lots: a road passing one keeps its
  profile), so the roads in it follow it. Parking aisles (`Road::aisle`, flag 128) have
  no crown.
- The lot is the terrain's own triangles: the cut (`cut.rs`, `Part::Lot`) cuts the
  ground along its outline and draws the pieces inside in its kind's colour (a road's),
  heights from the grid; the physics drives on the same grid with the lot's surface
  (`ground_and_roads`). The aisles stay roads, flush on it.
- The file's land use under a lot is the class beneath it (cells the outline cuts show
  that outside it); `Terrain::land_class` says paved anywhere inside a lot (trees,
  crops, the map (M) go by it); `cell_class` is the file's.
- Traffic keeps out (see "Traffic" in `src/traffic/CLAUDE.md`).
- Where cars are put on one (`Terrain::lot_spots`: rows along its longest side facing
  its end nearer a road): the server's join and event spots when nearer than a lane
  (see "Server settings for gameplay" in `src/net/CLAUDE.md`), Infected's start.

**Railways**: rails are roads of their own kind (`RoadKind::Ballast`, paths), the lines
trains run on chained from train routes: see "Railway" in `src/rail/CLAUDE.md`.

**Road condition**: `relief.rs`, from OSM `smoothness` and `traffic_calming` and
`hazard=pothole` nodes (see the mapping guide).

**The motorway** (`tools/bake/src/motorway.rs`, its header has the rules): the
carriageways (`highway=motorway`, not links) are wider than tagged and have a hard
shoulder on the right (user's decision); a merge or exit lane takes the shoulder's
place. The cross-section is `format::motorway`, the game's `lanes::STRIP`, `FIRST_LANE`,
`LANE`, `SHOULDER`. To know:
- `width` tags on carriageways are ignored.
- The OSM line is the line between the left two lanes, not the middle: the bake moves
  each point right as driven (the left edge stays), and points shared with ramps move
  too.
- The terrain file's road flags: 16 (`Road::shoulder`, a carriageway) and 32
  (`Road::in_shoulder`, its rightmost lane in the shoulder's place).
- The bake's `motorway::goes_on` and the game's `lanes::goes_on` must agree.

**Roads off buildings**: the bake's `clearance.rs` moves roads sideways off houses and
writes what's left to `map/<name>.conflicts.gpx` (gitignored), for JOSM and the editor's
conflict markers. Most remaining overlaps are between houses nearer than the road is
wide (they want a `width` tag).

**Buildings' real shapes** (`tools/bake/src/lod2.rs`, `tools/bake/src/shapes.rs`, their
headers have the rules; drawn by `src/buildings/shaped.rs`; details in the reference,
"The survey's buildings"). User's decisions: OSM is in charge of what exists and what it
is (kind, colours, levels) where it says so; the survey's LoD2 gives the shape, and the
kind where OSM says none ("What each building is"); an OSM building without one keeps
the fitted box, a survey building without an OSM one is left out.
Plots, gardens, things, lanterns and trees keep the OSM outlines.
- **The boil-down** (`lod2.rs`): per 2 km tile once, into
  `tools/bake/cache/lod2_<e>_<n>.bin` (kept while `VERSION` is the same). Every
  survey footprint also masks the canopy (`canopy.rs`: the sheds and halls the map lacks).
- **Matching** (`shapes.rs`) by footprint overlap, whole OSM outlines (all their split
  pieces); several survey buildings make one shape of several parts; an OSM building
  covered by another's shape is merged into it (draws nothing, no collision of its own).
- Roads are cleared off the shapes' footprints too (`clearance.rs` gets both); a shape a
  road still runs into farther than into its OSM outline (`ROAD_SLACK`) is dropped,
  listed in the conflicts file; so is one reaching past its OSM outline near a road
  (`PAST_OSM`, `NEAR_ROAD`: what stands by the road was laid out by the OSM outline, and
  a house nearer trapped an AI driver).
- **The boxes' roofs** (`tools/bake/src/boxes.rs`, its header has the rules): a building
  without a shape, or whose shape was dropped, keeps its fitted walls (they stand no nearer
  to a road) but takes the survey's roof where the survey has a building at its outline:
  form, ridge's way, eaves, ridge (`Building::survey`, file version 53, stream version 10,
  drawn by `buildings::Shell`). It's read off the roof's faces, not off the survey's roof
  type code. The survey's word goes over a tagged `roof:shape`, as with the shapes; the
  rest keep the game's guess.
- In the terrain file (version 45, `Terrain::shapes`, `Building::shape`): footprints,
  the faces triangulated, heights over the mean ground at the footprint's first ring
  (the game adds its own ground there: houses stand where the bake moved the ground).
- Solid: boxes inside each part's footprint, one along each wall and slabs within
  `buildings::COVER` of them (`buildings::cover`, an L's yard stays free), in
  `obstacles::build`.
  `gerachs_shapes_are_solid_and_on_the_ground` checks Gerach.

**Fences**: `barrier` ways, baked by `tools/bake/src/fences.rs`; the game's
`src/fences.rs` draws them in pieces on `Terrain::sample` and puts a solid box per piece
in the obstacle grid.
- User's decisions: solid (not breakable), gates open, no trenches, no generated rails
  along roads; generated garden fences and hedges (the plots' borders) are allowed,
  solid like the map's.
- Hedges are drawn with a rounded top and a height and width that wander a little along
  them (`fences::hedge`); solid as a box all the same.
- Bridges draw their own railings, so mapped barriers never stand on the ground under
  or along a bridge: `drop_on_bridges` (after the motorway is widened, so decks have
  their real width) drops stretches along a deck's edge and stretches of barriers tagged
  off the ground level (`fences::layered`) near any way mapped as a bridge or tunnel.
  No hand deletions in the map file are needed.

**Closed farmyards** (`tools/bake/src/closed_yards.rs`, its header has the rules; file
version 55, stream version 12): between an old home and a barn, along the street's property
line, a masonry wall with a wooden gate, fences of kinds of their own (`FenceKind::yard`)
that carry their house and barn (`Fence::home`), whose colours `src/buildings/yard.rs` gives
them, drawn into the houses' meshes (no material or mesh of their own).
- The wall stands as a whole or not at all: borders, lanterns, trees and things yield to it
  or keep off (`country::yield_to`, `lanterns.rs`). Something new placed by the bake keeps
  off `Closed::approach`, the way in.
- Most gates stand open. A shut one has no drive, garage or parked car behind it: the bake
  knows which barns get a car (`format::parked`, shared with `src/traffic/parked.rs`).
- `src/terrain/yard_tests.rs` checks Gerach: out of the way, a car gets through every open
  gate, none is shut in.
- Old homes' front gardens often have a low wall under their fence (`FenceKind::LowWall`,
  `plots::front_style`), newer homes the fences they had.

**What each building is** (`tools/bake/src/purpose.rs`, its header has the rules; kinds are
`houses`' numbers, the game's `BuildingKind`): the map's tags where they tell something,
else the survey's purpose (`lod2::Purpose`), part by part: a home's barn, garage or carport
under one outline is a part of its own kind.
- The survey's "business" is one code for barns, workshops, sheds, shops and inns:
  `business` tells them apart by size, eave, pitch, industrial land, an address, and
  whether a home stands beside it outside an old core (a small one is its garage).
- The plots see a building through `houses::for_plots`: the survey's barns and halls are
  `OUTLYING` (no plot of their own, with the nearest house's; `plots::FARM_BARNS` of them
  make it a farm), small ones untold as before. Look at both when adding a kind.
- **Gates** (`purpose::gates`): each barn's, hall's and garage's wall for its gate, chosen
  once plots, drives and fences are known (room before it, its drive, hard ground in the
  photo, its home, the road), written as `ShapePart::way`; none where no wall will do.
  Things keep off the ground before it.

**Roofs' tones** (`tools/bake/src/roofs.rs`, its header has the method): what the aerial
photo shows of every roof, sorted into `format::looks`' few tones, which the game draws in
its own colours (`RoofTone`): never the photo's colour itself. The flights differ in haze
and white balance, so a colour only means something against the tile's darkest shadows and
the roads near. An unsure roof takes its building's or its neighbours' (`settle`).

**Homes' ages** (`tools/bake/src/ages.rs`, its header has what tells them; file version
51, stream version 8: a byte a building, `format::looks`, last in the file): a class, not a
year. Only the survey's register numbers are evidence of a new house; the rest is likely
at best, so neighbours on a street are made to agree. `BAKE_AGES=<file>` writes every
home's facts and class: look at them on a map after changing a score.

**Street space and yards by the parcel map** (`tools/bake/src/parcels.rs`,
`tools/bake/src/yards.rs`, their headers have the rules; in every village and hamlet with
streets of its own; lone farms go by the plots' rules below):
- `map/gerach.parcels` lists the 500 m tiles by place; each is one picture of the state's
  Parzellarkarte (a map service, no vector data), fetched once into the folder parcels of
  the bake's cache and boiled down to lines (`parcels::VERSION`). Check a new tile with
  `bake parcels <east>_<north> <out.png>`: it prints how far the lines are off the
  picture's and draws them over the photo; `bake parcels <map.parcels>` says it of every
  listed tile (fetching what's missing, one at a time).
- Tiles side by side are laid as one piece, so what's far apart costs no memory in between.
  Parcels go on over a tile's edge where most of their cells there meet (`parcels::same`):
  one cell doesn't join two.
- User's decision: the property lines say where the street ends, the photo what is grass
  or paving inside a yard.
- The street's parcels are the white ones a road for cars runs in (white building plots
  aren't). Everything beside the carriageway there is paved (file: the villages' layer),
  but real verges, and any green the photo shows well away from it (`VERGE_FAR`: greens,
  playgrounds and dykes are white parcels too). Railway land is white as well, but no
  street (`Parcels::streets`). Edgings (`format::edging`, the game's `src/terrain/edging.rs`: file
  version 49, by chunk): a row of setts along the carriageway's edge where it's paved
  beside it, a narrow kerb on the property line between paving and green, none where
  paving meets paving. They are paint: flush, no kerb to climb, so traffic and AI drivers
  drive as before.
- Green in the street space has its edge evened out as the yards' patches have, but a
  narrow strip well away from the carriageway stays (`VERGE_FAR`).
- Under a house's edge the ground goes on as before its wall (`UNDER_WALL`), or a strip of
  whatever is under the house shows along it.
- A bank (`yards::bank`, by the relief) is never paved in the street space, nor in a yard
  where the photo doesn't tell: trees stand on it, and their shade looks like paving. A
  retaining wall's step isn't a bank, nor a slope right beside a house.
- A village green (a parcel with no home, mapped as grass; mapped grass in the street
  space; built-up land round it; `GREEN_MOST`) is lawn wherever the photo doesn't clearly
  show paving: its trees' shade looks like asphalt. It's traced like the yards, however
  far from a house.
- The ground's borders there are lines, not cells' steps (`tools/bake/src/outlines.rs`; file
  version 54, stream version 11, `terrain::village::Border`): exactly the property line where
  they run along one, else straight pieces with rounded corners, up to the walls and the
  drives' slabs. Only drawn; the wheels go by the cells, which go by the lines.
- Dry grass is told from soil and paving there by its yellowish green (`DRY_GREEN` in
  `surfaces.rs`, `Sight::traced`), elsewhere not (the plots' rules were set without it).
- Drives over a yard that's paved anyway have no slab of their own (`DriveKind::Yard`);
  a drive runs on over it far enough for a car to stand off the road (`YARD_REACH`). A
  barn's paved ground is the farm's `YARD`, where parked cars stand. Bits of raised
  sidewalk that houses broke up go (`yards::sidewalk_bit`), others stay as mapped.
- A plot there is the house's parcel (`Plot::yard`; its ring only says how far round), with
  its homeless neighbours (`ADOPT`); barns belong to the home on their parcel; fences stand
  on the property lines (`yards::borders`), none in a yard, none before a paved one.
- What the map has standing there (fountains, crosses, benches; `places::standing`) comes
  before what the rules lay out: drives, paths to doors and gates keep off it
  (`plots::Map::stands`), or the thing has no room later and is dropped.
- A parcel reaching past the listed tiles isn't known: list a village with a margin.

**Plots** (`tools/bake/src/plots.rs`, its header has the rules; after the mapped
barriers are settled): every house with a road for cars near gets a plot, as German
village parcels lie (user's decisions): a strip at right angles to its street, side
borders halfway to the neighbours, a rear border a hashed depth behind the house, clipped
at fields, forest, water, other land uses, other roads and paths and mapped barriers;
corner houses a short rectangle, houses far from their road a rectangle round them.
- **The photo decides where it shows the ground** (user's decisions; `plots::Map::ground`,
  the villages' ground read before the plots, see "Fields"); the rules decide where it
  doesn't (under roofs and crowns, shadows, outside Bavaria). Hard ground is paved or
  gravel (`plots::hard`; soil is left out: a lawn dried up in high summer looks like
  it). Side and rear borders between plots and towards open land follow it
  (`follow_ground`): pieces with the same hard ground both sides go (one yard), pieces
  between lawn and hard ground move onto the edge where it's near and straight (borders
  may come out a little crooked or angled, user's decision), the rest stays; every
  distance rule still holds for moved points. A hard strip from the road into the plot
  is its drive (`seen_drive`, after a garage, before the rules). A big hard yard
  against a barn among several buildings, or in a mapped `landuse=farmyard`, is a
  farmyard (`farmyards`): its buildings' plots are farms. Moves are rare: the edge must
  be seen straight along 6 m, and much of the ground by the borders is hidden.
- Plots overlapping are cut along one line both share, so neighbours share one border.
  Its kind is hashed per pair of plots: a tall hedge, a low hedge, a mesh fence or a
  wooden panel fence (user's decision: a mix of tall and low); towards fields a hedge or
  a wire fence. Mapped barriers win. All go into the map's fence list (solid as any),
  `OFF_ROAD` off a road's edge (the AI drivers' lines keep that far off obstacles).
- No stubs, no doubles (`plots::one_border`, `plots::attached`): a border's stretch under
  `SHORTEST` is dropped; borders alongside each other nearer than `SAME_BORDER` are one
  (the front fences too); a side or rear border whose ends meet nothing is dropped.
  `no_two_fences_run_alongside_each_other` checks Gerach (the bake's fences carry
  `Fence::generated`: the map's own walls and guard rails stand in pairs).
- Small untold buildings (`OUTBUILDING_AREA`), garages, sheds and barns near a house are its
  outbuildings: no plot of their own. Plain buildings (shops, schools, industry) and
  churches get none; a house over `BIG_HOUSE` one without a drive (decided by Claude, to
  confirm).
- **Drives**: from the road's edge to the plot's garage (a mapped one, or a small
  untagged building beside the house facing the road, which the bake then makes a
  garage), else beside the house, else in front of it; a plot a mapped driveway reaches
  into keeps that one (a road as ever). A drive is no road: its own ground (pavers or
  concrete), not in `Terrain::roads` nor the traffic network; the game cuts it into the
  terrain's triangles as the parking lots (`src/terrain/drives.rs`). Parked cars stand on
  drives (see "Parked cars" in `src/traffic/CLAUDE.md`). The terrain file lists every
  drive (its mouth at the road) and every gate (`Terrain::drives`, `Terrain::gates`): what
  is put along streets keeps clear of them.
- Old cores have many houses at the road with neighbours wall to wall: no room for a
  drive there, as in reality.
- **Things in the gardens** (`tools/bake/src/things.rs`, its header has the rules; the
  game's `src/things.rs`): 2–4 per back garden by its size (a patio with table and
  parasol, a shed, a trampoline or swing, a raised bed, a washing line, firewood,
  bushes along the rear border), bins beside the drive and a letterbox by the gate
  in front, hay, a trailer or a manure heap on farms. All solid (user's decision): a box
  each (`format::thing::BOX`) in `obstacles::build`, so the server and every game agree
  (a pure function of the map). They keep off drives and paths (`CLEAR`: a parked car
  and the way to it stay free), borders, houses, roads (`OFF_ROAD`), water, the
  survey's trees and each other (`format::thing::REACH`). Drawn in code into the objects mesh; costs: `things_cost` (ignored).
- **Street lanterns** (`tools/bake/src/lanterns.rs`, its header has the rules; the
  game's `src/lanterns.rs`, lights in the `visuals` skill's night.md): along village
  streets (ways running on into each other are one) every `SPACING` plus up to
  `SPACING_MORE` by hash, one side or the
  other, on the verge `OFF_ROAD` off the road's edge or just behind the sidewalk; where
  the bake's front fence or a border lines the verge it stands in its line with a gap
  cut round the pole (`lanterns::cut_gaps`), where a house stands at the verge on its
  wall (no pole, nothing solid). Kept clear of drives' mouths, gates and paths (`CLEAR`), junctions
  (`JUNCTION`), races' grids and checkpoints (`RACE`, the `events.cfg` beside the output,
  as the open country and the mapped things: a bake to a folder without a copy of it keeps
  clear of none), the map's barriers, houses, things, trees and water.
  A second pass fills any stretch still without one within `SPACING` (the roads are taken
  one by one, so a street's middle piece could find its ends lit and no room while
  due). `village_streets_are_lit_every_fifty_metres` checks the gaps. The pole is solid (a
  box in `obstacles::build`): a lantern by the ring's grid once held AI racers up (if an
  AI or event test fails over a lantern, widen the keep-outs, never the test).
- **Objects by the way** (`tools/bake/src/wayside.rs`, its header has the rules; drawn
  by `src/things/wayside.rs`): wayside crosses, shrines (a hashed few as small chapels),
  memorials, bus stops (the "H" sign always, shelters, benches) and hunting stands from
  OSM, in the things list with the gardens' things (`format::thing`: kind, variant,
  position, angle, height). User's decisions: from the map, solid, no maypoles, no
  people. As mapped where they fit, facing the nearest road; on a road, path, house,
  barrier or drive they move to the verge (`OFF_ROAD` off a road for cars) or nearby;
  what finds no place is dropped into the conflicts file. Placed after the plots and
  before the gardens' things: the gardens' plants near one go, the bake's fences get a
  gap (`lanterns::cut_gaps`), things, lanterns and the open country keep off them, and
  so do the game's forest trees (`trees.rs`' mask). Off the map's chunks, shrines on
  trees, plaques and things on walls, bus shelters mapped as buildings are left out.
  **A later phase's objects** go into the same list: a kind at the end of
  `format::thing` (its `BOX`, `REACH`, `VARIANTS`), placed with `wayside::Placer`,
  drawn in `src/things/`; the file needn't change.
  `gerachs_objects_stand_off_the_roads_as_mapped` checks Gerach.
- **Tall things** (`tools/bake/src/tall.rs`, its header has the rules; drawn by
  `src/things/tall.rs`): masts, towers, flagpoles, transformer stations (kiosks, old
  transformer towers, a big substation's fenced yard with transformers and gantries) and
  wind turbines, things of the same list placed with the same `Placer` after the objects
  by the way. User's decisions: solid by their box (a lattice mast's footprint, a
  turbine's tower), heights tagged or hashed by kind. A station or tower mapped as a
  building isn't placed: the building is drawn as the power's
  (`buildings::BuildingKind::TransformerTower`, `Station`; the plots see them as
  untagged buildings, `houses::for_plots`). The only working turbine near Gerach stands
  north of its chunks: none is placed (the shots' `TURBINE` puts one in the game's map);
  Gerach has no substation yard on its chunks either (`tall_things_are_placed_from_the_map`
  checks one). `gerachs_tall_things_stand_clear` checks Gerach.
- **Power lines** (`tools/bake/src/power.rs`, its header has the rules; the game's
  `src/things/power.rs` draws the supports, `src/things/wires.rs` the wires): towers
  and poles are things of the same list (`PYLON`, `POLE`, `POLE_FRAME`), placed with the
  same `Placer` after the tall things, turned across their line (`Facing::Fixed`); the
  spans are a list of their own in the terrain file (`Terrain::power`: every support
  again, with its ground, and per span its two supports, conductors and voltage).
  User's decisions: supports solid, wires not. Where a support holds its wires is
  `format::power::head`, shared: the bake raises supports (by up to `RAISE_MOST`) till
  every span's lowest wire keeps `AIM_HV` or `AIM_MINOR` over the ground as written,
  the game hangs the wires by it. A minor line's span over `LONGEST_MINOR` gets the
  poles the map misses. Lines run on past the map's edge: supports beyond the chunks
  aren't things (nothing solid off the map) but are kept in `Terrain::power` while the
  one before lies within `BEYOND` of the map, drawn as far copies seen near too, so a
  line runs on into the fog. `gerachs_lines_stand_clear_and_their_wires_high_enough`
  checks Gerach (counts, the supports, every wire's clearance, circuits keeping their
  side); the game's forest keeps a corridor clear under every span; costs:
  `power_cost` (ignored).
- **Sport pitches** (`tools/bake/src/sport.rs`, its header has the rules; the game's
  `src/terrain/patches.rs`, `src/things/sport.rs`): each `leisure=pitch` and running
  track is a patch of ground of its own in the terrain file (`Terrain::patches`, file
  version 42: what for, surface, the fitted rectangle, a track's inner edge and lanes,
  the outline), cut into the terrain's triangles in its surface's colour like a parking
  lot and driving as it (`Patch::drives_as`: grass, `Surface::Turf` a little worse, clay
  as gravel, sand as dirt, tartan paved); its land use stays the cell's. Its lines are
  paint (the chunk's paint mesh, `Terrain::drape` lays them on the ground's triangles),
  its goals, nets, hoops and floodlight masts things of the one list (`thing::SPORT` on),
  solid by their box. Where the lines and the things go is `format::pitch` (`soccer`,
  `tennis`, `court`), shared, so the bake and the game agree. The open country keeps off
  pitches. User's decisions: goals and nets solid, lines paint only.
  `gerachs_pitches_are_painted_furnished_and_drivable` checks Gerach.
- **Cemeteries** (`tools/bake/src/cemetery.rs`, its header has the rules; drawn by
  `src/things/graves.rs`): a land use class of their own (`class::CEMETERY`, over any
  other); a main gravel path from the gate and side paths across it (patches too), graves
  in rows two back to back between them (things `thing::GRAVES` on: single, double, urn;
  their looks hashed from the cemetery's id), thuja columns by the main path
  (`PlantKind::Column`) and an old broadleaf or two. User's decisions: graves solid (a
  cemetery is closed to cars in effect), no people. Graves keep off the outline (its
  wall), buildings (chapels), paths and roads and the trees; among each other they stand
  in rows (`Placer::why_not_among`). They're drawn cheaply into the chunk's `Small` layer
  (no shadows, seen from afar); costs: `things_cost` (ignored; a cemetery's chunk is the
  densest). `gerachs_graves_stand_in_their_cemeteries_and_are_solid` checks Gerach.
- **Signs** (`tools/bake/src/signs.rs`, its header has the rules; drawn by
  `src/things/signs.rs`): yellow place-name signs with the villages' real names (user's
  decision: only there; every other name is made up), what's behind them crossed out, and
  a few road signs, all on the right as driven, facing who reads them. Things of the same
  list, placed after the solar parks; a sign's words are the file's boards
  (`Terrain::boards`, version 52, in a streamed map's layer), found by the sign's place to
  the bit. The road signs must say what the traffic does
  (`signs_say_what_the_traffic_does`): a give-way or stop sign stands only at a mapped
  line, not one nearer the other end of its leg (traffic doesn't know those), priority
  signs only where another leg has a sign, a 30 zone only where the game's own limit is 30;
  none beyond the edge barricades. If the traffic's rules change, change the bake's. No speed limit signs: the
  limits outside villages are the game's own (`network::limit`), none a sign shows.
- **Village places** (`tools/bake/src/places.rs`, its header has the rules; drawn by
  `src/things/village.rs`): benches, fountains, troughs, pumps, notice boards, bottle
  banks, post boxes, cable cabinets, hydrants' signs, as mapped or by rule. Solid by their
  box as the bus stops' signs and the lanterns are, the thin poles too. A fountain by rule
  keeps to open ground of nobody's plot. In `format::thing` the kinds from `VILLAGE` on.
- **Fire stations** (`houses::FIRE_STATION`, `BuildingKind::FireStation`): red bay doors to
  the road (`purpose::gates`, as a hall's), no other door, the word over them.
- **Solar parks** (`tools/bake/src/solar.rs`, its header has the rules; drawn by
  `src/things/solar.rs`): tables (`thing::SOLAR` on; the length is the variant's module
  columns, `format::thing::half`) in rows facing true south (the frame's grid north is
  off by the UTM convergence: `solar::south`, the game's too), mapped panel rows as
  mapped; placed with the same `Placer` after the cemeteries, measured from their box
  (`Placer::why_not_among`'s `long`), beside each other in rows. The parks' ground is
  meadow (a land use area over the rest), the open country keeps off them; a mesh fence
  and a kiosk at the gate unless mapped. User's decisions: panels' tops not solid, posts
  solid; a table's low edge is too low to drive under, so each is one solid box (from
  below its lowest corner, `things::solid`). Gerach's panels are mapped as rows in the
  south-west (`gerachs_solar_tables_stand_in_rows_facing_south_and_are_solid`); costs:
  `things_cost` (ignored). **Rooftop panels** are the file's roof list (`Building::solar`,
  version 43), laid by `buildings.rs` on the roof's sun side (`House::sun_face`).

**Front gardens** (`tools/bake/src/gardens.rs`, its header has the rules): the front of
the plot: a lawn (the whole plot is lawn where it's built-up land, not over a wood,
field or green in it), a bush or two (`Terrain::plants`, drawn with the forest; its
trees are the survey's) and a hedge, fence or low wall along
the road from side to side of the plot, a gap at the drive, a gate before the door and a
path of slabs from it to the door (a drive of its own kind); a farm gets a gravel yard
and no fence (but maybe a wall and gate: "Closed farmyards"); `garden=no` on a building
stops one. A fence stands `OFF_ROAD` off a road's edge, not nearer: the AI drivers' lines keep that far off obstacles, and nearer fences
took their room to pass. Where the photo shows the front (user's decisions): no lawn or
bush on ground seen paved or gravel, and the fence only along stretches seen as lawn
behind it (`along_lawn`; a front unseen throughout keeps the rule).

**The open country: the survey's trees and hedges** (`tools/bake/src/canopy.rs`, then
`tools/bake/src/country.rs`; their headers have the rules; details in the reference,
"The survey's trees and hedges"). User's decisions: every tree, bush and hedge outside
forest and scrub is real, from the surface model (DOM20) over the ground (DGM1), baked
in; solid trunks and hedges; the game still grows its own trees in forest and scrub.
- **The boil-down** (`canopy.rs`): per 1 km tile once, into
  `tools/bake/cache/canopy_<e>_<n>.bin` (kept while `VERSION` and the houses on the
  tile are the same: bump `VERSION` with any rule change). Crowns (top, height, radius,
  how pointed), hedges (line, height, width); the map's houses and the survey's
  footprints masked (`shapes.rs`), smooth planes
  (roofs the map lacks, cars, bales) and parallel rows (solar tables, poly tunnels) left
  out. `bake canopy` draws a tile's window with
  what it finds (for tuning). Only the bake reads the survey (Bavaria's; elsewhere no
  trees or hedges outside the forests).
- **Placed** (`country.rs`): trees after the plots, objects, pitches, cemeteries and
  solar parks and before the gardens' things and lanterns (which keep off them); checked
  again (`keep`) once the land is as the game reads it (a coarse chunk's class, the
  lakes); bushes (crowns under `BUSH_TALLEST`) last, in the open country only (the
  gardens keep their own bushes; the gardens' generated trees are gone). Kinds: a
  pointed narrow top a `Conifer`, in an orchard `Fruit`, by a stream `Bank`, else
  `Broadleaf`; the crown's radius is in the terrain file (version 44, `Plant::crown`).
- **Hedges** become `FenceKind::Hedge` fences of their own height and width (file
  version 44, `Fence::width`), solid, among the bake's generated fences (lantern and
  object gaps apply). The map's barriers win (a real hedge along one is cut there); a
  real hedge wins over the plots' and gardens' generated borders and fences
  (`country::yield_to`).
- **Walls and panel fences**: a line whose top isn't green in the photo (NDVI read along
  it at its top, laid along the roofs' lean: `country::wall`) is a wall or a panel
  fence of its measured height (`country::walls`), kept off the survey's footprints
  too (blurred roof edges stand up beside them) and only straight and 6 m long: few
  survive (narrow walls barely show at 20 cm, and the canopy's `LOWEST` is 1 m). They
  win over the bake's own fences as hedges do; the map's barriers win over them.
- Keep-outs (`Country::why_not`): the map's edge, water, forest and scrub, roads for
  cars (`ROAD_EDGE`; `JUNCTION_EDGE` within `JUNCTION` of a junction), paths, bridges,
  houses, drives and paths to doors, things and objects, pitches, cemeteries, solar
  parks, fences, the grid spots, checkpoints and drag strip starts of the `events.cfg`
  beside the output (`race_points`). The bake's log counts what each took. If an AI or
  event test fails over a tree, fix the keep-outs, never the test.

### The terrain's code

`src/terrain.rs` has `Terrain`, its chunks and `Layout`, the heights, what the ground is
(`Terrain::ground`) and the constants. The rest is in `src/terrain/`: `file.rs` (reading
the map file, inflated as it's read: never whole), `fixtures.rs` (the made-up terrains: `Terrain::flat`, `Terrain::empty`,
the tests'), `road.rs` (`Road` and its types), `ribbons.rs` (`RoadGrid`, `RoadRibbons`,
`Strip`, the clipping), `bridges.rs`, `corners.rs`, `cut.rs`, `water.rs`, `edge.rs`,
`grid.rs`, `mesh.rs` (the ground's mesh, the land use classes' colours), `lots.rs`,
`drives.rs`, `patches.rs` (sport pitches, tracks, cemeteries' paths), `rails.rs` (the
railway lines as baked), `spots.rs`
(`Spawn` and where to put a car), `format.rs` (shared with the bake, see "Map
editing"), `stream.rs` and `stream/` (the map split for streaming, and every map read into its
groups, see "Streaming the map"), `tests.rs`, `mask_tests.rs`, `ground_before.rs` (the ground lookup the tests hold
`Terrain::ground` to, see "Roads") and `memory.rs` (tests only: a counting
allocator and the ignored `map_memory`, what the map and what's built from it take in
memory and time, and `ground_cost`; re-run it after changing any of them and update the reference's "The map in
memory").

Everything the crate uses is re-exported, so paths stay `terrain::X`. The files see
`terrain.rs`'s private items (`use super::*`); what `terrain.rs` or another file needs of
theirs is `pub(super)` and imported at `terrain.rs`'s head.

### The land

The physics drives on exactly the drawn grid triangles (coarse chunks have bigger cells:
`STEP_EMPTY` in `tools/bake/src/main.rs`), so every triangle edge is a crease. Two rules
keep the land near roads drivable:
- **Diagonal per cell**: a full-detail cell is split along b–c instead of a–d where
  that follows the land better (`split_bc`), decided once in `parse` from the heights
  (`find_splits`), so it is not in the file and the bake doesn't depend on it. Coarse
  chunks stay a–d. Anything that interpolates within a cell must go through
  `cell_triangles` / `on_cell_triangles`, or physics and drawing disagree.
- **Softer lidar near roads** (`tools/bake/src/smooth.rs`): a Gaussian instead of the
  box filter near roads for cars. It runs before terrain areas and the road fitting
  (`roads::conform`), so the bake's cuts, fills and shoulders keep their shape; road
  profiles sample the raw lidar. A wider filter flattens small real ditches.
- After changing either rule or the bake's heights, re-run the ignored
  `terrain::tests::land_creases` (`-- --ignored --nocapture`) and compare with the
  reference's table.
- The bake's own grid sampling (`water::Grid::at`) always splits a–d: it samples
  working grids, not the shipped surface.

### The map's chunks in the terrain

A baked map is the chunks on it, not a whole rectangle. The file has the chunk grid's
origin, the rectangle round the chunks, a bit per chunk of it (on the map or not), then
only the chunks on it.
- **Positions never move**: the grid's origin is the chunk list's `origin` line,
  whatever the list holds. The game hashes the forest's trees and the crops from the
  grid's origin (`trees::lattice_seed`), so adding or taking away chunks moves none.
- **Chunk indices run over the rectangle** (`chunk_count`, `chunk_at`, `chunk_bounds`,
  per-chunk vectors), not over the chunks on the map: anything that iterates them must
  build nothing for a chunk that's out (`Terrain::has_chunk`; `has(x, z)` for a place).
- Each chunk keeps its own heights and splits (`Chunk`, found through `Layout::table`).
  A vertex two chunks share has one height in both (`share_edges`), so a cell reads all
  four corners from its own chunk. The heights are kept as the file has them
  (`Heights::Packed`: centimetres at the chunk's own step, the sides' vertices as `f32`
  only where `share_edges` changed them) and read through `Chunk::height`, exactly as a
  list of every vertex's `f32` would read (`every_vertex_reads_the_height_of_a_list_of_them_all`). Past the edge the ground is the nearest chunk's last
  triangles' planes (`locate`).
- Lakes keep their shore distances as the file has them (`LakeChunk::shore` reads them);
  their levels as `f32` (`LakeChunk::level`: the ground's wet colour reads one for every
  vertex, and as centimetres that slowed a lake's chunk's build).
- Everything big in `Terrain` is shared by its clones (`Arc`s; its lists and the
  obstacles' are `terrain::Shared`, read as a `Vec`, copied when changed through a clone
  that shares them): the tests clone Gerach a lot, the scenery's builds hold one, so a
  new list goes in as `Shared` too. `chunks_mut` copies the chunks for a clone that
  changes them.
- **The bake** (`tools/bake/src/chunks.rs`) bakes exactly the listed chunks (without a
  list, a rectangle round the centre). It needs lidar tiles for the ring of chunks
  round them too (a missing one fails the bake, naming the chunk).
- **The bake's memory**: its grids cover the whole rectangle round the map's chunks, most
  of it off the map. A grid per vertex that holds something only near roads, water or
  the like is a `Sparse` (`tools/bake/src/sparse.rs`: tiles allocated on first write),
  and the heights are never cloned whole (keep what a step changes, or find all new
  values before writing any). Its peak is in "Sandbox workflow" (`CLAUDE.md`).
- Tests on maps of any shape: `Terrain::masked` (a map with chunks taken away, in
  memory) and `terrain::mask_tests`.

### The map's edge

No wall (user's decision): the world ends where the map does, at the outline of its
chunks (holes too). Code: `src/terrain/edge.rs`, `src/terrain/grid.rs` and the constants
in `terrain.rs`.
- Every distance in from the edge is `Terrain::edge_distance` (`grid::distance_out`). It
  looks only `LOOK` chunks round, so every margin must stay under that. The editor's
  chunk view measures with the same function.
- **The bake** raises nothing at the edge. Roads and mapped fences are clipped
  `EDGE_CLIP` inside the chunks' outline (`Chunks::exit`; a clipped end is a node of its
  own, ids from `CLIPPED`); the open country keeps off it; buildings crossing it are
  left out.
- **Drawn**: the ground ends in a face of earth along every chunk side with a chunk out
  beyond (`Terrain::edge_skirt`). The map (M) leaves chunks that are out blank.
- **Barricades** (`Terrain::edge_barricades`): the race's `Barrier` across every road
  for cars but tracks where it crosses the line `EDGE_BARRICADES` in from the edge.
  Found from the map alone (server and game alike, nothing sent), solid as part of the
  map's obstacles (`obstacles::build`), drawn by `terrain::edge::EdgePlugin` (the
  driving apps and both editors).
- **Traffic**'s network ends `network::EDGE_IN` inside the barricades (`clip_inside`).
- **The rescue line** (`EDGE_RESCUE`, `Terrain::inside`): the server rescues a car whose
  middle is past it as if R were pressed (`Shadow::step`). Not on a map without roads
  (`Terrain::empty`, `Terrain::flat`: nowhere to take it).
- Cars are set down on the road (R, spawns) only `SET_DOWN_IN` inside
  the barricades (`Terrain::set_down_inside`), never on the stubs beyond.
- Shops and events' places must be inside the barricades (`every_shop_is_by_a_road`).

### Roads

Roads are their own geometry. Bake: `roads.rs` (centrelines, crown, the terrain cut and
filled) and `profile.rs` (the heights, a least squares over the network). Game:
`Terrain::ground(x, z, y)` blends overlapping roads; `sample` is the level beneath any
bridge, `land` the bare terrain. Curbed corners (`tools/bake/src/corners.rs`) fill the
inside of turns at junctions; the game cuts the ground out under roads and corners
(`src/terrain/cut.rs`, with the `spade` crate) and draws only the best of overlapping
ribbons (`RoadRibbons::mesh`). How each is built: the reference. Gotchas:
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
- **Paths** (footways, cycleways, paths, bridleways, pedestrian streets; `Road::path`)
  are roads in everything that builds the ground, but `Road::for_cars` is false:
  anything that looks for a road for cars (traffic, `drive_spot_along`, `road_spawns`,
  `paved_road_near`, race routes, shot spots) must filter with it. A road outranks a
  path it overlaps; paths get no curbed corners and no tapers.
- **Foot bridges**: a path's bridge over a road for cars on the ground is a real bridge
  (`Road::bridge` and `path`) with parapets, and piers under long spans
  (`Terrain::piers`, solid in `obstacles::build`). Road bridges have no piers. Paths'
  other bridges lie on the ground, or are left out when longer than `PATH_BRIDGE`.
- **Underpasses** (`tools/bake/src/underpass.rs`, its header has the rules): OSM maps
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
- **Sidewalks and cycle tracks** (`tools/bake/src/sidewalks.rs`): roads of their own
  (`Road::raised`, paths) on the road's edge + `KERB`, always with the road on their
  left (`kerbed`: the left edge is the kerb), lowered where roads and paths cross. A
  raised strip isn't blended with the roads in `ground_and_roads`: where it covers a
  point it is the ground. Not in `meets`, the corners or the map. Tests: `sim::kerbs`.
- `spade` asserts on degenerate input (an outline added twice once split), so outlines
  are deduplicated. The web build aborts on a panic; natively a failed chunk stays
  uncut. `every_chunk_is_cut` cuts the whole map.
- The ribbon segment is shared code (`Strip`), so outline and ribbon agree exactly.
  Its quads are cut into triangles one way everywhere (`ribbons::quad_triangles`: the
  drawn mesh, the cut, what better roads cover): along the diagonal inside one bent past
  convex, and a crossed one (a short road between junctions whose mitred rows cross,
  `ribbons::crossed`) as its whole hull, column by column; split differently, the cut
  left holes at junctions. `holes_at_every_junction` (ignored) checks the whole map.
- Not cut: bridges, waterways. The physics' `land` is still the grid's triangles, so
  right beside a road the drawn ground differs from it by the edge's mismatch.
- Ties at road tips in the profile are too stiff to fix a Y's edges, and a shoulder in
  `conform` raises the terrain under bridge ends: neither is used.

### Road markings

`src/markings.rs` (`Markings`, built with `RoadRibbons` in `scenery`, rebuilt on
`scenery::Reload`); its header has the painting rules, `src/lanes.rs`' header where the
lanes and lines lie. Paint only: it changes no grip, AI line or traffic.
- **Facts in the map, looks in the game**: the bake stores what each road is, the game
  decides how it's painted, so the rules are tuned without a re-bake.
- **What the bake stores per road** (`roads::Facts`):
  - its class (`RoadClass`, from `highway`, links as their road's), `lanes` (0
    untagged) and `oneway` (motorways and their links one way unless `oneway=no`), the
    roundabout flag (`Road::roundabout`), and the road each end runs on into
    (`Road::runs_into`);
  - its lanes each way (`Road::forward`/`backward`, `Lanes`: a count, 0 untagged, and
    per lane from left to right as driven its `turn` bits and its `LaneChange`), from
    `lanes:forward|backward`, `turn:lanes*`, `change:lanes*`. Slight and sharp turns are
    folded into left and right. A one-way road's plain lists are its own way's; a
    two-way road's plain `change:lanes` lists the lanes against its points first, as
    seen along them; `lanes=2` with `change:lanes=no|no` is one lane each way that may
    not cross;
  - its cycle lanes per side (`Road::cycle`, `CycleLane`), from `cycleway` or
    `cycleway:both|left|right` = `lane`: a plain one on both sides, a one-way road's on
    its right; exclusive by `cycleway[:side]:lane`.
- **Per map**: `Terrain::junction_lines` from `highway=stop|give_way` nodes,
  `Terrain::zebras` from zebra nodes (`roads::zebra`; the tags are in the mapping
  guide). Traffic signals are baked as junction lines of a third kind (`roads::SIGNALS`)
  and read into `Terrain::signals`: traffic's lights (see "Traffic lights" in
  `src/traffic/CLAUDE.md`), no paint.
- **Which roads**: lines along only on asphalt roads for cars of class motorway to
  unclassified (`lined`); junction lines, zebras and cycle lanes on any asphalt road for
  cars.
- **Solid centre lines** (`blind`: where one can't see far enough to overtake) are paint
  only: traffic keeps its own sight check, and making it respect solid lines is the
  user's call. Solid where either way is blind, no one-sided lines.
- The broad line beside a motorway's merge or exit lane ("Breitstrich") is dashed,
  never solid (user's decision), whatever `change:lanes` says.
- **Junctions** (`meeting`): another road for cars sharing a point with 3+ ways out. A
  main road's centre line runs on past side roads, tracks and driveways (decided: a gap
  at every field track looked wrong). A junction line belongs to the nearest meeting
  within `JUNCTION_REACH`; tagged on the junction's own point it is moved back off the crossing
  road, unless the road passes through there (which half is unknown: no line).
- **Drawing**: on the ribbon's own rows (`RoadRibbons::mesh_painted`, no ground
  lookups), `LIFT` above, with a material of its own and a higher `depth_bias` than the
  road's; no paint where a better road covers the ribbon (`Strip::covered`).

### Map editor

`src/bin/editor.rs` (`cargo run --bin editor`), native only, no `CorePlugin` and no cars.
Keys are in the reference. User's decisions:
- **Edits go straight into `map/gerach.osm`**: the editor reads and writes it itself
  (`src/osm.rs`), with its own undo/redo and Save; no JOSM connection. It writes as JOSM
  does (new elements with negative ids and no `version`, changed ones `action='modify'`,
  deleted ones kept as `action='delete'`), so JOSM still opens the file and `bake import`
  still merges.
- **A fly camera**; left click selects and edits; the 2D map (M) teleports.
- **It edits** tags, point features, geometry, road heights (`ele` on a node pins the
  road's height, a hard constraint in the profile solve) and **terrain areas** (closed
  ways with our `carsim:*` tags, applied to the lidar before roads are fitted; see the
  mapping guide). Heights in the map file are above sea level; the baked file stores
  `Terrain::base` to convert.
- **Maps by name** (`MapFiles`): `editor [MAP]` and `races [MAP] [ROUTE]` open Gerach by
  default, else `map/<name>.osm` with `assets/<name>.terrain`. There are no per-map
  constants: the frame and the bake's arguments come from the baked file and the chunk
  list, so a new map is baked by hand once (README). Other maps live outside the repo
  (user's decision): only Gerach is checked.
- **Re-bake on F5**: save, run the full bake with a progress bar, reload the map in
  place. The game has no map of its own (it streams the server's): a bake reaches it
  through a restarted server (`tools/dev/run-local.sh` splits the new map), no recompile.
- An inspector (what's under the cursor) and the bake's conflict markers in 3D.

Code in `src/editor/` (see the module docs). To know:
- Undo is `Change`-based, through `Doc::edit`; keys and panel share `tools.rs`'s
  `Command`.
- The app inserts `Terrain`, `MapFiles` and `Spawn::for_map` before the plugins
  (`TerrainPlugin` puts `Terrain::empty` in only when no `Terrain` is there yet).
- `bake.rs` runs `cargo build --release` in `tools/bake` without `CARGO_TARGET_DIR`
  (the dev shell's `cargo run` adds `--profile`), then the binary; on success
  `Terrain::read`, `scenery::Reload` and `MapView::rebuild`.
- `BasePlugin` is what the map editor and the race editor share;
  `MapFiles::load_or_exit` is their apps' start.
- egui input is not absorbed in the editor (bevy_egui would reset the mouse buttons
  whenever egui is over the pointer, dropping drags): systems check `EguiWantsInput`
  themselves; only the keyboard is shielded.
- The panel is an `egui::Area`: a `Window` kept its old size and scrolled.

### Chunks

Which chunks are on the map is the list `map/<name>.chunks` beside the map file
(committed; the bake bakes exactly these): an `origin x z` line (chunk (0, 0)'s corner,
metres from the frame's centre; never changed, so positions stay put), then rectangles
of chunk indices `x0 z0 x1 z1`, a line each, inclusive; `#` comments. Indices may be
negative; the grid reaches `MOST_REACH`. Without a list the selection is the baked map's
chunks.

**The chunk view** (`src/editor/chunks/`; C or the panel's "Chunks") chooses them on a
full-window map, the real country greyed round it (`overview`, an Overpass query).
"Import and bake" saves the list, runs `bake import` with it, then the bake as F5.
- While it's open the editor gets no keys (`shield`; the view reads egui's keys) and the
  pointer is the view's. Undo is `Chunks`' own steps, not the map file's.
- **The edge as it will be** (`edge`): the barricades' and the rescue line and a mark
  where a road for cars crosses the barricades' line, from `Chunks::distance_out`,
  which is the game's `grid::distance_out`. On the baked chunks the marks must be the
  game's `edge_barricades` exactly (`gerachs_chunks_have_the_games_barricades`).
- **Held chunks** (`protect`; Gerach only, as other maps' lists aren't in the repo):
  every chunk within `KEEP_IN` of a shop's or an event's marker, a race's
  grid spots, checkpoints and route, a drag strip, the spawn point and the join spots
  along its road. Taking one away is refused, saying what holds it
  (`placed_things_hold_their_chunks`).
- Warnings: parts under 3 chunks wide (`Chunks::narrow`: the barricades from both sides
  meet, none inside) and islands (`Chunks::islands`).

### Streaming the map

The game streams the map in groups of `stream::GROUP` × `GROUP` chunks (of the
rectangle, from its corner) instead of the whole file, in every build (user's decision;
no persistent cache of meshes or groups, user's decision: plain HTTP caching only). Code:
`src/terrain/stream.rs` (its header has the rules), `stream/write.rs`, `stream/read.rs`,
`stream/overview.rs`, `stream/whole.rs`.
- **One map form** (user's decision): every map read is a streamed map. The server, the
  editors and the tests read the whole file (`Terrain::parse`) into a streamed map with
  every group here (`into_groups`, `stream/whole.rs`): the file read whole
  (`Terrain::parse_whole`, used only to split it and by the tests to check against), split
  in memory (each group what `split` writes into its file: the same `carried`, the same
  roads in its blocks; nothing encoded, the chunks and lakes not copied) and put together
  as the game puts groups that came (the road grid, each group's obstacles' tile, made on
  up to `THREADS` threads). It answers as the split's files all here and as the map read
  whole, to the bit (`a_map_read_whole_is_its_groups_all_here`). Two differences: no
  overview (its consumers work it out from the map), and its lists are the file's own
  (every thing in its place; the groups carry none), so it keeps every group for good
  (`stream::Changing` refuses a change). Only the made-up maps (`Terrain::flat`,
  `Terrain::empty`, the tests' fixtures) aren't in groups; they answer as a map with every
  group here. `Terrain::is_streamed` asks whether a map streams (made from a layer, its
  groups coming and going), never of the target; code needing that is rare (the fetcher,
  `traffic::lights`): what's made of the map works the same on every map.
- **Split** (`Terrain::split`, of the map read whole, so it never disagrees with the
  file; `server [--map file] split DIR` writes `DIR/<fingerprint in hex>-<the files' version>/`, `stream::folder`: an older layout never read from a cache):
  the layer (`stream::LAYER`: the rectangle, the chunks' steps, roads with their features,
  junction lines and zebras, corners as settled, lots, rails, power lines, patches, the
  lowest ground on the outline, how far things reach, the overview) and a file per group
  (`stream::group_file`: its chunks as the whole map holds them after the parse, the sides
  already shared and the splits found, their lakes; the roads and corners reaching into
  their blocks of the road grid; every house, shape, fence, plant, thing, lantern, drive
  and gate reaching within `stream::MARGIN` of its chunks, each with its place in the whole
  map's list, and what they refer to). All zlib; reading either never panics
  (`damaged_layer_and_group_files_are_errors`).
- **A streamed `Terrain`**: `Terrain::from_layer`, then `add_groups` / `add_group` and
  `evict_group`. Its lists hold the groups' things once each, in the whole map's order,
  cross references (`Building::shape`, `Shape::building`, `Drive::house`) as places in
  them. **Anything hashed by an item's place hashes by `Terrain::id`** (the whole map's
  place; a plant's looks, a thing's), or a streamed chunk looks different.
- **On the chunks here every answer is the whole map's, to the bit**: the ground,
  surfaces, roads, the road grid, water, obstacles, the chunk's meshes
  (`every_chunk_of_gerach_answers_as_on_the_whole_map`,
  `a_streamed_chunk_is_built_as_from_the_whole_map`). `Terrain::settled` says where a car
  steps as the server's (every group within the radius and the things' reach here).
- **A query on a chunk that isn't here** answers `terrain::MISSING` heights (far below,
  never a panic) and notes it: `terrain::watch_missing` runs queries and says whether
  any needed a missing chunk; `Terrain::resident`, `chunk_resident` ask directly. A
  missing block of the road grid has no roads (and notes it). Chunk accessors return
  `Option` (`Terrain::chunk`); mesh builders build nothing for a chunk not here.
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
  (`the_layer_carries_what_the_game_needs_of_the_whole_map`). Something new of that
  kind goes there (and `stream::write::VERSION` up).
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
- **A revision's work is the frame's** (natively and on the web): what follows it must
  cost about what came, never the whole map or every item again. Putting every shop
  again on every batch (each a scan of all the map's roads) is a long frame about once a
  second while driving. `a_streamed_drive_through_baunach_has_no_long_frames`
  and `a_streamed_drive_along_the_motorway_has_no_long_frames` (ignored, each run alone)
  print the longest frame along those drives and `Stats::stepped` (the longest frame's
  steps), and fail on a frame of `LONGEST_FRAME` or more (a few times what they take: a
  batch's work landing on one frame shows). `stream_update_costs` (ignored) times the
  consumers that follow the groups, all at once against a group coming. Streaming is
  judged by its worst frames, not averages (user's decision); measuring it in a shot:
  "Measuring a drive" in the `screenshots` skill's `recipes.md`.
- **Made only with all it needs here**: what's made of ground is made watched
  (`watch_missing`) and kept only if nothing it needed was missing, else made again when
  the revision changes: a chunk's build (`scenery::Built::missed`: a build looks about a
  chunk round, so with only its own group here a group's middle chunks build), the
  piers', track's and delineator posts' places (`Parts::ready`: their chunks are
  unsure), the parked cars, the barricades, markers, event objects, crops' tuft tiles
  (`a_streamed_chunk_is_built_only_with_all_it_needs_here`,
  `a_streamed_maps_chunks_come_and_go_with_its_groups`). Anything new drawn of the map
  from the ground follows the same rule.
- Not on the client: the railway's level crossings (traffic's, the server's; the trains
  run on the layer's lines) and the road network.
