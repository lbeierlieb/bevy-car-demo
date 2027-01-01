# Notes: Map editing

Part of the repo's notes for Claude Code (conventions in the root `CLAUDE.md`). Loaded when
working in `src/editor/`; keep it up to date.
Reference in `src/editor/NOTES-reference.md`: the bake's commands; how roads, curbed corners, the
ground cut, the ribbon clipping, the wheels' ground lookup and underpasses are built (read it before
changing road geometry in the bake or `src/terrain/`); how streaming works inside (before changing
`src/terrain/stream/`); the land's measured creases (before tuning the diagonal rule or the
bake's filter), what the kerb tests hold, the survey's trees, hedges and buildings and the aerial
photo (what the data gives, counts), the mapping guide (which OSM tags the bake reads)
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
  elements lack; `import` fetches the same kinds for new areas. `bake shops`
  (`tools/bake/src/premises.rs`) puts what kind of shop or craft is in a building (mostly a
  point inside it in OSM) onto the building's own tags: never a name, a brand or an
  address (user's decision). Run it after an `import`, which doesn't.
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

**The bake's modules** (`tools/bake/src/`) each have their rules in their header: read it before changing
one. Here is only what one must know besides: the user's decisions, what other code relies on,
what a new thing must do.

**Fields** (user's decision: facts from the aerial photo and a subtle tint, the flat
style kept, no photo textures): the four field classes (`format::class::FARMLAND` to
`GREEN_CROP`: ripe grain, stubble, ploughed, green crop) come from the survey's aerial
photo (DOP40), Bavaria's only; the game draws a crop canopy over two of them (`crops.rs`;
see "Crops" in the `visuals` skill). A change to the classes or the rasterising changes
what grows where; it is only seen: every field drives as `Surface::Field`
(`gerachs_fields_follow_the_photo_and_drive_as_fields`).
- **The boil-down** (`tools/bake/src/photo.rs`): per 1 km tile once, into
  `tools/bake/cache/photo_<e>_<n>.bin`, kept while `VERSION` is the same.
- **On the grid** (`tools/bake/src/ground.rs`): `BAKE_FIELDS=<out.png>,<x>,<z>,<cells>` (map metres)
  makes the bake draw the photo as it has it beside the classes, for tuning.
- **Villages' ground** (`tools/bake/src/surfaces.rs`; the game's `src/terrain/village.rs`): a layer of
  its own at half a metre (`format::village`: asphalt, pavers, gravel, lawn, soil; the heights stay on the
  2 m grid), per full-detail chunk with village land. Two steps: what the photo shows
  (`surfaces::seen`) is read before the plots (they follow it, see "Plots"); the layers
  (`surfaces::layers`) take it on the village land at the end and rule the rest. The 2 m land use classes
  don't know of it (lanterns, parked cars, delineators read those); the wheels drive on the layer
  (`Terrain::ground`: off roads, lots, drives and patches); near the eye the ground draws it (see "The
  villages' ground" in the `visuals` skill), farther `Chunk::cell_color`. Asphalt against pavers is the
  weak split (alike from above at 40 cm), and soil against gravel in farmyards.
  `BAKE_SURFACES=<out>,<x>,<z>,<metres>` draws a window's photo, classes, fences and drives, by rule alone
  and as baked (its pictures ending in -before and -after), for tuning; `BAKE_SURFACES_ONLY=1` reads the
  photo only there (a bake of minutes).
- **Strips** (`tools/bake/src/strips.rs`): each farmland polygon is split by the photo's colours, each strip
  gets the class nearest its colour (`strips::class_of`). A polygon without the photo (outside Bavaria)
  goes by its place in the map file's first import (`Area::first`), later ones by a hash of the id.
- OSM stays in charge of what's a field and what's a meadow (it decides the surface): a
  meadow the photo shows as ploughed soil stays a meadow and is marked "ploughed meadow"
  in `map/<name>.conflicts.gpx` for the map's editing. Unmapped land the photo shows as
  fields stays grass. Tracks across fields aren't made a class (in the photo they're a
  cell or two wide, noisy at 2 m): the tint shows them faintly.
- **The tint**: per cell its photo's brightness and greenness over its class's mean over the map, two bytes
  (`format::tint`); none for forest, water and what's paved. The game draws a small share of it over the
  class's colour (`mesh::tinted`; see "The ground's tint" in the `visuals` skill).

**Parking lots** (`tools/bake/src/lots.rs`, its header has the rules; game:
`src/terrain/lots.rs`): for drifting and meeting (user's decision): smooth areas, no bay
markings, no parked cars, no traffic. The tags are in the mapping guide.
- The bake levels the terrain under a lot to a smooth surface (a wide Gaussian of the
  heights inside it, fading back over a band outside) before the roads are fitted, as a
  terrain area's change (`delta`, but only inside lots: a road passing one keeps its
  profile), so the roads in it follow it. Parking aisles (`Road::aisle`, flag 128) have
  no crown, other roads none inside a lot (`lots::lay_flat`).
- The lot is the terrain's own triangles: the cut (`cut.rs`, `Part::Lot`) cuts the
  ground along its outline and draws the pieces inside in its kind's colour (a road's),
  heights from the grid; the physics drives on the same grid with the lot's surface
  (`ground_and_roads`).
- **A lot is of one look** (user's decision): the aisles, service roads, streets and paths
  over it stay roads (the graph and the directions go by them), but there they are the lot's
  surface, drawn and driven (`Road::kind_at`, told by `lots::lay_roads` at load), whatever
  their own tag. The lot's pieces are drawn in the roads' material (`FlatMesh::take_paved`;
  the corners at junctions too), not the ground's, so the villages' ground (`ground.wesl`)
  and the rain show no strips. Test: `a_parking_lot_is_of_one_look`.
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

**The motorway** (`tools/bake/src/motorway.rs`): the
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

**Buildings' real shapes** (`tools/bake/src/lod2.rs`, `tools/bake/src/shapes.rs`,
`tools/bake/src/boxes.rs`; drawn by `src/buildings/shaped.rs`, the boxes by `buildings::Shell`; details
in the reference, "The survey's buildings"). User's decisions: OSM is in charge of what exists and what it
is (kind, colours, levels) where it says so; the survey's LoD2 gives the shape, and the
kind where OSM says none ("What each building is"); an OSM building without one keeps
the fitted box, a survey building without an OSM one is left out.
Plots, gardens, things, lanterns and trees keep the OSM outlines.
- **The boil-down** (`lod2.rs`): per 2 km tile once, into `tools/bake/cache/lod2_<e>_<n>.bin`, kept while
  `VERSION` is the same.
- Roads are cleared off the shapes' footprints too; a shape a road runs into, or one reaching past its OSM
  outline near a road, is dropped, listed in the conflicts file (`ROAD_SLACK`, `PAST_OSM`, `NEAR_ROAD`:
  what stands by the road was laid out by the OSM outline, and a house nearer trapped an AI driver).
- **The boxes' roofs** (`boxes.rs`): a building without a shape keeps its fitted walls but takes the
  survey's roof (`Building::survey`), over a tagged `roof:shape`, as the shapes do. It's read off the
  roof's faces, never off the survey's roof type code.
- A shape's heights (`Terrain::shapes`, `Building::shape`) are over the mean ground at the footprint's
  first ring: the game adds its own ground there.
- Solid: boxes inside each part's footprint (`buildings::cover`), in `obstacles::build`.
  `gerachs_shapes_are_solid_and_on_the_ground` checks Gerach.

**Fences**: `barrier` ways, baked by `tools/bake/src/fences.rs`; the game's
`src/fences.rs` draws them in pieces on `Terrain::sample` and puts a solid box per piece
in the obstacle grid.
- User's decisions: solid (not breakable), gates open, no trenches, no generated rails
  along roads; generated garden fences and hedges (the plots' borders) are allowed,
  solid like the map's.
- Bridges draw their own railings, so mapped barriers never stand on the ground under
  or along a bridge: `drop_on_bridges` (after the motorway is widened, so decks have
  their real width). No hand deletions in the map file are needed.

**Closed farmyards** (`tools/bake/src/closed_yards.rs`): between an old home and a barn, along the street's
property line, a masonry wall with a wooden gate, fences of kinds of their own (`FenceKind::yard`) drawn into
the houses' meshes (`src/buildings/yard.rs`; no material or mesh of their own).
- The wall stands as a whole or not at all: borders, lanterns, trees and things yield to it
  or keep off (`country::yield_to`, `lanterns.rs`). Something new placed by the bake keeps
  off `Closed::approach`, the way in.
- Most gates stand open. A shut one has no drive, garage or parked car behind it: the bake
  knows which barns get a car (`format::parked`, shared with `src/traffic/parked.rs`).
- `src/terrain/yard_tests.rs` checks Gerach: out of the way, a car gets through every open
  gate, none is shut in.

**What each building is** (`tools/bake/src/purpose.rs`; kinds are
`houses`' numbers, the game's `BuildingKind`): the map's tags where they tell something,
else the survey's purpose (`lod2::Purpose`), part by part.
- The plots see a building through `houses::for_plots` (barns and halls the survey tells are
  `OUTLYING`: no plot of their own). Look at both when adding a kind.
- **Gates** (`purpose::gates`): each barn's, hall's and garage's wall for its gate, chosen
  once plots, drives and fences are known, written as `ShapePart::way`. Things keep off the ground before it.
  **Fire stations** (`houses::FIRE_STATION`) have theirs as a hall.

**Shops, dealers, workshops, works** (`tools/bake/src/premises.rs`, `format::premises`): what a
building that's no home is, beside its kind, per building and per part of its shape.
- `premises::tell` has the rules (tags, land, size, the survey's purpose), in doubt nothing: an inn,
  a bank or a workshop in a home stays the house it is. `BAKE_PREMISES=<file>` writes each one's
  facts, kind and ways: look at them over the aerial photo after changing a rule.
- `premises::place` finds the ways: the front (glass) towards the parking lot, else the road; the
  delivery or roller doors on another wall with hard ground before it. A way, not a wall: the game
  takes the part's wall that faces it.
- Told after the roofs' tones and the ages, and the plots go by the kinds from before
  (`gardens::House::shop` only leaves out the front garden and the things): the ground, the
  neighbours' borders and the grip don't hang on what a building is.
- Works' halls and village shops are told and have their ways in the map, but look as their
  kind (`Premises::looks` in `src/buildings/premises.rs`).

**Roofs' tones** (`tools/bake/src/roofs.rs`): what the aerial photo shows of every roof, sorted into
`format::looks`' few tones, which the game draws in its own colours (`RoofTone`): never the photo's colour
itself. A colour only means something against its tile's darkest shadows and the roads near.

**Homes' ages** (`tools/bake/src/ages.rs`): a class (`format::looks`), not a year. Only the survey's
register numbers are evidence of a new house; the rest is likely at best. `BAKE_AGES=<file>` writes every
home's facts and class: look at them on a map after changing a score.

**Street space and yards by the parcel map** (`tools/bake/src/parcels.rs`,
`tools/bake/src/yards.rs`, `tools/bake/src/outlines.rs`; in every village and hamlet with
streets of its own; lone farms go by the plots' rules below; more in the reference, "The parcel map").
- `map/gerach.parcels` lists the 500 m tiles by place. Check a new tile with
  `bake parcels <east>_<north> <out.png>`, all listed ones with `bake parcels <map.parcels>`. A parcel
  reaching past the listed tiles isn't known: list a village with a margin.
- User's decision: the property lines say where the street ends, the photo what is grass
  or paving inside a yard.
- Edgings (`format::edging`, the game's `src/terrain/edging.rs`) are paint: flush, no kerb to climb, so
  traffic and AI drivers drive as without them. The ground's borders (`terrain::village::Border`) are only
  drawn too: the wheels go by the cells, which go by the lines.
- A bank (`yards::bank`, by the relief) is never paved in the street space, nor in a yard
  where the photo doesn't tell: trees stand on it, and their shade looks like paving.
- A plot there is the house's parcel (`Plot::yard`; its ring only says how far round), with
  its homeless neighbours (`ADOPT`); barns belong to the home on their parcel; fences stand
  on the property lines (`yards::borders`), none in a yard, none before a paved one.
- What the map has standing there (fountains, crosses, benches; `places::standing`) comes
  before what the rules lay out: drives, paths to doors and gates keep off it
  (`plots::Map::stands`), or the thing has no room later and is dropped.

**Plots** (`tools/bake/src/plots.rs`; after the mapped
barriers are settled): every house with a road for cars near gets a plot, as German
village parcels lie (user's decisions): a strip at right angles to its street, side
borders halfway to the neighbours, a rear border a hashed depth behind the house, clipped
at fields, forest, water, other land uses, other roads and paths and mapped barriers;
corner houses a short rectangle, houses far from their road a rectangle round them.
- **The photo decides where it shows the ground** (user's decisions; `plots::Map::ground`,
  see "Fields"); the rules decide where it doesn't (under roofs and crowns, shadows, outside Bavaria).
  Borders follow the hard ground's edges (`follow_ground`; they may come out a little crooked or angled,
  user's decision); every distance rule still holds for moved points. A hard strip from the road
  into the plot is its drive (`seen_drive`). Farmyards: `farmyards`.
- Neighbours share one border. Its kind is hashed per pair of plots: a tall hedge, a low hedge, a mesh
  fence or a wooden panel fence (user's decision: a mix of tall and low). Mapped barriers win. All go
  into the map's fence list (solid as any), `OFF_ROAD` off a road's edge (the AI drivers' lines keep
  that far off obstacles).
- No stubs, no doubles (`plots::one_border`, `plots::attached`):
  `no_two_fences_run_alongside_each_other` checks Gerach (the bake's fences carry
  `Fence::generated`: the map's own walls and guard rails stand in pairs).
- Small untold buildings, garages, sheds and barns near a house are its outbuildings: no plot of their
  own. Plain buildings (shops, schools, industry) and churches get none; a house over `BIG_HOUSE` one
  without a drive.
- **Drives**: a drive is no road: its own ground (pavers or
  concrete), not in `Terrain::roads` nor the traffic network; the game cuts it into the
  terrain's triangles as the parking lots (`src/terrain/drives.rs`). Parked cars stand on
  drives (see "Parked cars" in `src/traffic/CLAUDE.md`). The terrain file lists every
  drive (its mouth at the road) and every gate (`Terrain::drives`, `Terrain::gates`): what
  is put along streets keeps clear of them.

**Things** (`src/things.rs`, `src/things/`, `format::thing`): one list in the terrain file for everything that
stands about, each a kind, variant, position, angle and height, solid by its box (`format::thing::BOX` in
`obstacles::build`, a pure function of the map, so the server and every game agree), drawn in code into the
objects mesh; costs: `things_cost` (ignored).
- **New objects** go into the same list: a kind at the end of `format::thing` (its `BOX`, `REACH`,
  `VARIANTS`), placed with `wayside::Placer`, drawn in `src/things/`; the file needn't change.
- They're placed in order, each keeping off what's there: plots, objects by the way, tall things, power
  lines, pitches, cemeteries, solar parks, signs and places, the survey's trees, then the gardens' things
  and lanterns. As mapped where they fit, else moved nearby; what finds no place goes into the conflicts file.
  The bake's fences get a gap (`lanterns::cut_gaps`), the open country and the game's forest trees keep off.
- **If an AI or event test fails over a lantern, tree or thing, widen the keep-outs, never the test.**
  Races' grids and checkpoints are kept clear of by the `events.cfg` beside the output: a bake to a folder
  without a copy of it keeps clear of none.
- **Gardens** (`tools/bake/src/things.rs`): a few per back garden by its size, bins and a letterbox in front,
  hay, a trailer or a manure heap on farms. All solid (user's decision); they keep off drives and paths
  (`CLEAR`: a parked car and the way to it stay free).
- **Street lanterns** (`tools/bake/src/lanterns.rs`; the game's `src/lanterns.rs`, lights in the `visuals`
  skill's night.md): along village streets every `SPACING` or a little more; the pole is solid.
  `village_streets_are_lit_every_fifty_metres` checks the gaps.
- **Objects by the way** (`tools/bake/src/wayside.rs`, `src/things/wayside.rs`): crosses, shrines,
  memorials, bus stops, hunting stands. User's decisions: from the map, solid, no maypoles, no
  people. `gerachs_objects_stand_off_the_roads_as_mapped`.
- **Tall things** (`tools/bake/src/tall.rs`, `src/things/tall.rs`): masts, towers, flagpoles, transformer
  stations, wind turbines. User's decisions: solid by their box (a lattice mast's footprint, a
  turbine's tower), heights tagged or hashed by kind. A station or tower mapped as a building is
  drawn as the power's (`buildings::BuildingKind::TransformerTower`, `Station`). Gerach has no turbine and no
  substation yard on its chunks: `tall_things_are_placed_from_the_map` makes them up.
  `gerachs_tall_things_stand_clear`.
- **Power lines** (`tools/bake/src/power.rs`, `src/things/power.rs`, `src/things/wires.rs`): supports are
  things, the spans a list of their own (`Terrain::power`: every support again, with its ground). User's
  decisions: supports solid, wires not. Where a support holds its wires is `format::power::head`,
  shared: the bake raises supports till the wires are high enough over the ground as written, the game hangs
  them by it. Supports beyond the map's edge are in `Terrain::power` but no things (nothing solid off the
  map). `gerachs_lines_stand_clear_and_their_wires_high_enough`; costs: `power_cost` (ignored).
- **Sport pitches** (`tools/bake/src/sport.rs`, `src/terrain/patches.rs`, `src/things/sport.rs`): a patch
  of ground of its own (`Terrain::patches`), cut into the terrain's triangles like a parking lot and driving
  as its surface (`Patch::drives_as`); its land use stays the cell's. Where lines and things go is
  `format::pitch`, shared. User's decisions: goals and nets solid, lines paint only.
  `gerachs_pitches_are_painted_furnished_and_drivable`.
- **Cemeteries** (`tools/bake/src/cemetery.rs`, `src/things/graves.rs`): a land use class of their own
  (`class::CEMETERY`, over any other), graves drawn cheaply into the chunk's `Small` layer. User's decisions:
  graves solid (a cemetery is closed to cars in effect), no people.
  `gerachs_graves_stand_in_their_cemeteries_and_are_solid`.
- **Signs** (`tools/bake/src/signs.rs`, `src/things/signs.rs`): yellow place-name signs with the villages'
  real names (user's decision: only there; every other name is made up) and a few road signs. A sign's words
  are the file's boards (`Terrain::boards`), found by the sign's place to the bit. **The road signs must say
  what the traffic does** (`signs_say_what_the_traffic_does`): if the traffic's rules change, change the
  bake's. No speed limit signs: the limits outside villages are the game's own (`network::limit`).
- **Village places** (`tools/bake/src/places.rs`, `src/things/village.rs`): benches, fountains, bottle banks,
  cable cabinets …, as mapped or by rule; solid, the thin poles too.
- **Solar parks** (`tools/bake/src/solar.rs`, `src/things/solar.rs`): tables in rows facing true south (the
  frame's grid north is off by the UTM convergence: `solar::south`, the game's too). User's decisions:
  panels' tops not solid, posts solid; a table's low edge is too low to drive under, so each is one solid box
  (`things::solid`). `gerachs_solar_tables_stand_in_rows_facing_south_and_are_solid`. **Rooftop panels** are
  the file's roof list (`Building::solar`), laid by `buildings.rs` on the roof's sun side.

**Front gardens** (`tools/bake/src/gardens.rs`): the front of the plot: a lawn, a bush or two
(`Terrain::plants`, drawn with the forest; its trees are the survey's) and a hedge, fence or low wall along
the road, a gap at the drive, a gate and a path to the door; `garden=no` on a building stops one. A fence
stands `OFF_ROAD` off a road's edge, not nearer: the AI drivers' lines keep that far off obstacles, and nearer
fences took their room to pass. Where the photo shows the front (user's decisions): no lawn or
bush on ground seen paved or gravel, and the fence only along stretches seen as lawn
behind it (`along_lawn`; a front unseen throughout keeps the rule).

**The open country: the survey's trees and hedges** (`tools/bake/src/canopy.rs`, then
`tools/bake/src/country.rs`; details in the reference,
"The survey's trees and hedges"). User's decisions: every tree, bush and hedge outside
forest and scrub is real, from the surface model (DOM20) over the ground (DGM1), baked
in; solid trunks and hedges; the game still grows its own trees in forest and scrub.
- **The boil-down** (`canopy.rs`): per 1 km tile once, into
  `tools/bake/cache/canopy_<e>_<n>.bin`, kept while `VERSION` and the houses on the
  tile are the same: **bump `VERSION` with any rule change**. Only the bake reads the survey (Bavaria's;
  elsewhere no trees or hedges outside the forests).
- **Placed** (`country.rs`), and checked again (`keep`) once the land is as the game reads it (a coarse
  chunk's class, the lakes). Bushes come in the open country only: the gardens have their own.
- **Who wins**: the map's barriers over all; the survey's hedges, walls and panel fences over the plots'
  and gardens' generated ones (`country::yield_to`).
- Keep-outs: `Country::why_not`; the bake's log counts what each took.

### The terrain's code

`src/terrain.rs` has `Terrain`, its chunks and `Layout`, the heights, what the ground is
(`Terrain::ground`) and the constants; the rest is in `src/terrain/`, a file each thing (`file.rs` reads
the map file, inflated as it's read: never whole; `fixtures.rs` the made-up terrains; `mesh.rs` the ground's
mesh and the land use classes' colours; `spots.rs` where to put a car).
- `memory.rs` (tests only): the ignored `map_memory` and `ground_cost`; re-run them after changing what the
  map or what's built from it takes, and update the reference's "The map in memory".
- Everything the crate uses is re-exported, so paths stay `terrain::X`. The files see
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
- **Junctions** (`tools/bake/src/junctions.rs`, its header has the rules): the through road (by
  class, then straightness, then width) keeps its profile and its crossfall, the side roads come to its
  surface at its edge and leave the ground inside it to it. The bake tells how each road lies at each
  point (`Lie`: its bank, how much crown it has, its share in the blend), the game's
  `Terrain::ground` reads it (`Road::lying`); nothing else fades a road at its ends. A road mapped
  round a corner that another goes straight on from is two roads there (`junctions::cut`).
- **A one-way road starting on a two-way road's lane** (a Y's ramps, a slip road) starts beside the
  node: `Road::joints` has the node, and whatever asks which roads meet compares `Road::node`,
  never the end point itself.
- **`Terrain::ground` is the physics' hot path**, most of a car step (`ground_in_a_car_step`, ignored,
  measures its share); a wheel looks only among the roads gathered once a step (`Terrain::ground_near`). Its
  answers are held to the bit by `the_ground_is_what_it_was_to_the_bit` against the lookup as it was
  (`ground_and_roads_before` in `src/terrain/ground_before.rs`, tests only): **a change meant to give other
  answers changes that copy alike, one meant to be quicker leaves it.** Ties go to the lower segment, never
  to the order they're met in. How it works: the reference, "The wheels' ground".
- **Paths** (footways, cycleways, paths, bridleways, pedestrian streets; `Road::path`)
  are roads in everything that builds the ground, but `Road::for_cars` is false:
  anything that looks for a road for cars (traffic, `drive_spot_along`, `road_spawns`,
  `paved_road_near`, race routes, shot spots) must filter with it. A road outranks a
  path it overlaps; paths get no curbed corners and no tapers.
- **Foot bridges**: a path's bridge over a road for cars on the ground is a real bridge
  (`Road::bridge` and `path`) with parapets, and piers under long spans
  (`Terrain::piers`, solid in `obstacles::build`). Road bridges have no piers. Paths'
  other bridges lie on the ground, or are left out when longer than `PATH_BRIDGE`.
- **Underpasses** (`tools/bake/src/underpass.rs`; the reference's "Underpasses"): OSM maps one with only
  the lower way, so the bake splits the stretch of road over it off as a bridge. A deck never reaches a
  junction; where it would, the two are kept apart in the profile instead (`roads::profiles`' `apart`), and a
  path's tunnel under a road for cars that gets no deck is left out (user's decision). Tests:
  `the_motorway_keeps_its_level_over_what_passes_under`, `nothing_crosses_the_motorway_at_grade`,
  `no_bridge_ends_at_a_junction`.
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
- A shoulder in `conform` would raise the terrain under bridge ends: not used.

### Road markings

`src/markings.rs` (`Markings`, built with `RoadRibbons` in `scenery`, rebuilt on
`scenery::Reload`); its header has the painting rules, `src/lanes.rs`' header where the
lanes and lines lie. Paint only: it changes no grip, AI line or traffic.
- **Facts in the map, looks in the game**: the bake stores what each road is, the game
  decides how it's painted, so the rules are tuned without a re-bake.
- **What the bake stores per road**: `roads::Facts`' docs, from the tags in the mapping guide: its class,
  lanes, one-way and roundabout, the road each end runs on into (`Road::runs_into`), its lanes each way with
  their turns and changes (`Road::forward`/`backward`, left to right as driven), its cycle lanes.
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
  list, so a new map is baked by hand once (the reference's "The bake's commands"). Other maps live outside the repo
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
- The import writes the map file the editor has open: the document takes up what came
  (`Doc::take_up_import`, unsaved edits stay) and refuses saves until then.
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
  editors and the tests read the whole file (`Terrain::parse`) into one with every group here
  (`stream/whole.rs`), which answers as the map read whole, to the bit
  (`a_map_read_whole_is_its_groups_all_here`), has no overview (its consumers work it out) and keeps every
  group for good. Only the made-up maps (`Terrain::flat`, `Terrain::empty`, the tests' fixtures) aren't in
  groups. `Terrain::is_streamed` asks whether a map's groups come and go, never of the target; code needing
  that is rare: what's made of the map works the same on every map.
- **Split** (`Terrain::split`; `server [--map file] split DIR` writes them): the layer, for the whole map
  (`stream::LAYER`: roads, rails, power lines …, the overview), and a file per group (`stream::group_file`:
  its chunks, and everything reaching within `stream::MARGIN` of them). Reading either never panics
  (`damaged_layer_and_group_files_are_errors`).
- **The land's ways** (`src/terrain/ways.rs`: which way each field is ploughed, each lawn mown; only drawn,
  see "The ground's detail" in the `visuals` skill) need whole fields, so they're worked out from the whole
  map when it's split and come with the groups; on a map read whole when drawing first asks
  (`Terrain::ways`; the server never does). Not in the map file: a change there needs no re-bake, only
  `stream::write::VERSION` up.
- **A streamed `Terrain`**: `Terrain::from_layer`, then `change_groups` (the tests also `add_groups`,
  `evict_group`). Its lists hold the groups' things once each, in the whole map's order,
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
- **How it works inside** (the obstacles' tiles, the tree mask, a change step by step, what follows the
  revision): the reference's "Streaming: how it works inside", to read before changing it. The rules:
  - **Obstacles' tiles**: any box there is the whole map's, in its order, so contacts come in the same order
    as the server's. `near` is a set of candidates (the tiles' cells): what takes them raw depends on the
    tiles, so filter them exactly. The game's near our car are the chunks' builder's (user's decision; "The
    fetcher" in `src/net/CLAUDE.md`).
  - **A consumer that needs the whole map** asks `Terrain::overview` (`stream::Overview`, in the layer) and,
    on a whole map, works it out itself (`the_layer_carries_what_the_game_needs_of_the_whole_map`). Something
    new of that kind goes there (and `stream::write::VERSION` up). The road markings are made once, from the
    layer, so nothing they need may come from the groups.
  - **Groups come and go** through `stream::change_groups`, or a step at a time through `stream::Changing` on
    the main thread, on every platform (user's decision: one path, no thread). **Keep every step and piece
    well under 2 ms.** Whatever the order, the result equals all the groups at once
    (`groups_coming_and_going_in_any_order_are_as_all_at_once`).
  - **Everything else made of the chunks here follows `Terrain::revision`, only what came and went** (user's
    decision): `stream::Following`, `stream::ByGroup`, `stream::to_redo`; each has a test of groups coming and
    going against all at once (`stream::tests::comings_and_goings`). Nothing follows `is_changed` on
    `Terrain`: anything that changes it (the fetcher's boxes, the parked cars) would make it all again every
    frame.
- **A revision's work is the frame's** (natively and on the web): what follows it must
  cost about what came, never the whole map or every item again. Putting every shop
  again on every batch (each a scan of all the map's roads) is a long frame about once a
  second while driving. `a_streamed_drive_through_baunach_has_no_long_frames`
  and `a_streamed_drive_along_the_motorway_has_no_long_frames` (ignored, each run alone)
  fail on a frame of `LONGEST_FRAME` or more (they print the longest frame and its steps).
  `stream_update_costs` (ignored) times the consumers. Streaming is
  judged by its worst frames, not averages (user's decision); measuring it in a shot:
  "Measuring a drive" in the `screenshots` skill's `recipes.md`.
- **Made only with all it needs here**: what's made of ground is made watched
  (`watch_missing`) and kept only if nothing it needed was missing, else made again when
  the revision changes (`scenery::Built::missed`, `Parts::ready`;
  `a_streamed_chunk_is_built_only_with_all_it_needs_here`). Anything new drawn of the map
  from the ground follows the same rule.
- Not on the client: the railway's level crossings (traffic's, the server's; the trains
  run on the layer's lines) and the road network.
